//! Elevation for Terramesh: load rasters for an area and resample them onto
//! the local [`Heightfield`].
//!
//! Sources: local GeoTIFF files given by the user; Mapterhorn tiles (the
//! default: national terrain models where published, GLO-30 elsewhere,
//! ADR 0014); Copernicus GLO-30 tiles (also the fallback when Mapterhorn
//! cannot be reached). Copernicus is a surface model, so buildings and other
//! narrow peaks are removed with a small morphological opening before
//! resampling (ADR 0003); national terrain models are used as they are.

pub mod copernicus;
pub mod mapterhorn;
pub mod raster;
pub mod surface;

use std::path::PathBuf;

use rayon::prelude::*;
use tm_cache::Cache;
use tm_core::{Bbox, DataSource, Heightfield, LatLon, Local, Projection};

pub use raster::GeoRaster;

#[derive(Debug, thiserror::Error)]
pub enum ElevationError {
    #[error("io error reading {0}: {1}")]
    Io(String, std::io::Error),
    #[error("tiff error: {0}")]
    Tiff(String),
    #[error("unsupported raster: {0}")]
    Format(String),
    #[error("download failed: {0}")]
    Download(String),
}

pub type Result<T> = std::result::Result<T, ElevationError>;

#[derive(Debug, Clone)]
pub enum Source {
    /// GeoTIFF files in lon/lat, used as they are (assumed to be terrain models).
    Local(Vec<PathBuf>),
    /// Copernicus GLO-30 surface model, downloaded per 1x1 degree tile.
    Copernicus,
    /// Mapterhorn terrain tiles; falls back to Copernicus if they cannot be loaded.
    Mapterhorn,
}

/// A loaded raster in either geographic or Web Mercator pixels.
enum Raster {
    Geo(GeoRaster),
    Merc(mapterhorn::MercRaster),
}

impl Raster {
    fn covers(&self, lon: f64, lat: f64) -> bool {
        match self {
            Raster::Geo(r) => r.covers(lon, lat),
            Raster::Merc(r) => r.covers(lon, lat),
        }
    }

    fn sample(&self, lon: f64, lat: f64) -> f32 {
        match self {
            Raster::Geo(r) => r.sample(lon, lat),
            Raster::Merc(r) => r.sample(lon, lat),
        }
    }
}

/// What [`load`] returns besides the grid.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub heightfield: Heightfield,
    /// Every source that contributed (for the credits).
    pub sources: Vec<DataSource>,
    /// The heights are a surface model (GLO-30): forest canopy is still in them.
    pub surface_model: bool,
    /// Samples that had no data and were filled from neighbours.
    pub filled: usize,
}

/// Every how many samples the exact projection is computed; positions in
/// between are interpolated (the projection is smooth at this scale).
const LATTICE: usize = 16;

/// Build a heightfield of `nx` x `ny` samples starting at `origin`.
pub fn load(
    source: &Source,
    cache: &Cache,
    proj: &Projection,
    origin: Local,
    spacing: f64,
    nx: usize,
    ny: usize,
) -> Result<Loaded> {
    let _span = tracing::info_span!("elevation").entered();
    // Lon/lat window of the grid with a small margin.
    let corners = [(0, 0), (nx - 1, 0), (0, ny - 1), (nx - 1, ny - 1)].map(|(ix, iy)| {
        proj.inverse(Local::new(
            origin.x + ix as f64 * spacing,
            origin.y + iy as f64 * spacing,
        ))
    });
    let window = Bbox {
        min_lon: corners.iter().map(|c| c.lon).fold(f64::MAX, f64::min),
        min_lat: corners.iter().map(|c| c.lat).fold(f64::MAX, f64::min),
        max_lon: corners.iter().map(|c| c.lon).fold(f64::MIN, f64::max),
        max_lat: corners.iter().map(|c| c.lat).fold(f64::MIN, f64::max),
    }
    .buffered(100.0);

    let mut sources = Vec::new();
    let mut surface_model = false;
    let mut rasters: Vec<Raster> = Vec::new();
    let mut source = source.clone();
    if let Source::Mapterhorn = source {
        match mapterhorn::load(cache, &window, spacing) {
            Ok(mut m) => {
                // Only GLO-30 here: a surface model, remove buildings as for Copernicus.
                if m.finest_m >= 10.0 {
                    surface_model = true;
                    raster::open3_grid(m.raster.width, m.raster.height, &mut m.raster.data);
                }
                sources = m.sources;
                rasters.push(Raster::Merc(m.raster));
            }
            Err(e) => {
                tracing::warn!(error = %e, "Mapterhorn unavailable, using Copernicus GLO-30");
                source = Source::Copernicus;
            }
        }
    }
    let files = match &source {
        Source::Local(p) => {
            sources.push(DataSource::Other {
                name: "Local elevation".into(),
                attribution: "Elevation data supplied by the user".into(),
            });
            Some((p.clone(), false))
        }
        Source::Copernicus => {
            sources.push(DataSource::CopernicusGlo30);
            surface_model = true;
            Some((copernicus::ensure_tiles(cache, &window)?, true))
        }
        Source::Mapterhorn => None,
    };
    if let Some((paths, open)) = files {
        let mut geo: Vec<GeoRaster> = paths
            .par_iter()
            .map(|p| raster::read_window(p, &window))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect();
        if open {
            geo.par_iter_mut().for_each(|r| r.open3());
        }
        rasters.extend(geo.into_iter().map(Raster::Geo));
    }

    // Exact lon/lat on a coarse lattice.
    let lx = (nx - 1).div_ceil(LATTICE) + 1;
    let ly = (ny - 1).div_ceil(LATTICE) + 1;
    let lattice: Vec<LatLon> = (0..ly * lx)
        .into_par_iter()
        .map(|i| {
            let (ix, iy) = ((i % lx) * LATTICE, (i / lx) * LATTICE);
            proj.inverse(Local::new(
                origin.x + ix as f64 * spacing,
                origin.y + iy as f64 * spacing,
            ))
        })
        .collect();

    let mut hf = Heightfield::new(origin, spacing, nx, ny, f32::NAN);
    hf.data.par_chunks_mut(nx).enumerate().for_each(|(iy, row)| {
        let (gy, ty) = (iy / LATTICE, (iy % LATTICE) as f64 / LATTICE as f64);
        let gy1 = (gy + 1).min(ly - 1);
        for (ix, out) in row.iter_mut().enumerate() {
            let (gx, tx) = (ix / LATTICE, (ix % LATTICE) as f64 / LATTICE as f64);
            let gx1 = (gx + 1).min(lx - 1);
            let l = |x: usize, y: usize| lattice[y * lx + x];
            let (a, b, c, d) = (l(gx, gy), l(gx1, gy), l(gx, gy1), l(gx1, gy1));
            let lon = (a.lon * (1.0 - tx) + b.lon * tx) * (1.0 - ty) + (c.lon * (1.0 - tx) + d.lon * tx) * ty;
            let lat = (a.lat * (1.0 - tx) + b.lat * tx) * (1.0 - ty) + (c.lat * (1.0 - tx) + d.lat * tx) * ty;
            *out = rasters
                .iter()
                .filter(|r| r.covers(lon, lat))
                .map(|r| r.sample(lon, lat))
                .find(|v| !v.is_nan())
                .unwrap_or(f32::NAN);
        }
    });
    let filled = fill_gaps(&mut hf);
    Ok(Loaded {
        heightfield: hf,
        sources,
        surface_model,
        filled,
    })
}

/// Replace NaN samples by repeatedly averaging known neighbours. If nothing
/// is known at all (open sea), the grid becomes 0.
pub fn fill_gaps(hf: &mut Heightfield) -> usize {
    let missing = hf.data.iter().filter(|v| v.is_nan()).count();
    if missing == 0 {
        return 0;
    }
    if missing == hf.data.len() {
        hf.data.iter_mut().for_each(|x| *x = 0.0);
        return missing;
    }
    let (nx, ny) = (hf.nx, hf.ny);
    loop {
        let src = hf.data.clone();
        let mut changed = false;
        let mut left = 0;
        for iy in 0..ny {
            for ix in 0..nx {
                if !src[iy * nx + ix].is_nan() {
                    continue;
                }
                let (mut sum, mut n) = (0.0f32, 0);
                for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                    let (x, y) = (ix as i64 + dx, iy as i64 + dy);
                    if x >= 0 && y >= 0 && (x as usize) < nx && (y as usize) < ny {
                        let v = src[y as usize * nx + x as usize];
                        if !v.is_nan() {
                            sum += v;
                            n += 1;
                        }
                    }
                }
                if n > 0 {
                    hf.data[iy * nx + ix] = sum / n as f32;
                    changed = true;
                } else {
                    left += 1;
                }
            }
        }
        if left == 0 || !changed {
            break;
        }
    }
    missing
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn fixture_dem_resamples() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/old-town.dem.tif");
        let bbox: Bbox = "17.100,48.138,17.118,48.150".parse().unwrap();
        let proj = Projection::centered(bbox.center());
        let cache = Cache::locate(Some(&std::env::temp_dir().join("tm-elev-test"))).unwrap();
        let l = load(
            &Source::Local(vec![path]),
            &cache,
            &proj,
            Local::new(-512.0, -512.0),
            2.0,
            513,
            513,
        )
        .unwrap();
        let (lo, hi) = l.heightfield.min_max();
        // Danube about 130 m, castle hill about 210 m (surface model).
        assert!(lo > 120.0 && lo < 145.0, "min {lo}");
        assert!(hi > 160.0 && hi < 260.0, "max {hi}");
        assert_eq!(l.filled, 0);
    }

    #[test]
    fn fills_gaps() {
        let mut h = Heightfield::new(Local::new(0.0, 0.0), 1.0, 3, 1, 1.0);
        h.data[1] = f32::NAN;
        h.data[2] = 3.0;
        assert_eq!(fill_gaps(&mut h), 1);
        assert_eq!(h.data[1], 2.0);
    }
}
