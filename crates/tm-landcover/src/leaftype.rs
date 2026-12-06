//! Dominant leaf type (broadleaf / coniferous) from the Copernicus High
//! Resolution Layer, 10 m, 2024 (plan-fidelity.md M23, ADR 0023).
//!
//! The layer is a COG per 100 km tile of the ETRS89-LAEA grid (EPSG:3035) on the
//! Copernicus Data Space `eodata` S3 store, which needs a free account: the
//! keys come from `CDSE_S3_ACCESS_KEY` / `CDSE_S3_SECRET_KEY`. Without them the
//! leaf type stays with OpenStreetMap's `leaf_type`.

use std::time::Duration;

use tm_cache::Cache;
use tm_core::{Bbox, DataSource};

use crate::Result;
use crate::cog::Cog;
use crate::s3::{Credentials, sign_headers};

const TTL: Duration = Duration::from_secs(365 * 24 * 3600);
const HOST: &str = "eodata.dataspace.copernicus.eu";
const YEAR: u32 = 2024;
const PX: f64 = 10.0;
const TILE_M: f64 = 100_000.0;

/// Leaf type of a pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leaf {
    Broadleaf,
    Coniferous,
}

pub fn credit() -> DataSource {
    DataSource::Other {
        name: "Leaf type".into(),
        attribution: "Copernicus Land Monitoring Service, High Resolution Layer Dominant Leaf Type 2024 (European Union, EEA)".into(),
    }
}

/// ETRS89-LAEA (EPSG:3035) forward on GRS80, EPSG guidance note 7-2.
pub fn laea(lon: f64, lat: f64) -> (f64, f64) {
    let a = 6_378_137.0_f64;
    let f: f64 = 1.0 / 298.257_222_101;
    let e2 = f * (2.0 - f);
    let e = e2.sqrt();
    let q = |phi: f64| {
        let s = phi.sin();
        (1.0 - e2) * (s / (1.0 - e2 * s * s) - (1.0 / (2.0 * e)) * ((1.0 - e * s) / (1.0 + e * s)).ln())
    };
    let (phi0, lam0) = (52.0_f64.to_radians(), 10.0_f64.to_radians());
    let qp = q(std::f64::consts::FRAC_PI_2);
    let rq = a * (qp / 2.0).sqrt();
    let beta = |phi: f64| (q(phi) / qp).asin();
    let b0 = beta(phi0);
    let d = a * (phi0.cos() / (1.0 - e2 * phi0.sin().powi(2)).sqrt()) / (rq * b0.cos());
    let (phi, lam) = (lat.to_radians(), lon.to_radians());
    let b = beta(phi);
    let bb = rq * (2.0 / (1.0 + b0.sin() * b.sin() + b0.cos() * b.cos() * (lam - lam0).cos())).sqrt();
    let x = 4_321_000.0 + bb * d * b.cos() * (lam - lam0).sin();
    let y = 3_210_000.0 + (bb / d) * (b0.cos() * b.sin() - b0.sin() * b.cos() * (lam - lam0).cos());
    (x, y)
}

/// Leaf type over a window, as a raster in LAEA metres.
pub struct LeafTypes {
    x0: f64,
    y1: f64,
    w: usize,
    h: usize,
    data: Vec<u8>,
}

impl LeafTypes {
    pub fn at(&self, lon: f64, lat: f64) -> Option<Leaf> {
        let (x, y) = laea(lon, lat);
        let (c, r) = ((x - self.x0) / PX, (self.y1 - y) / PX);
        if c < 0.0 || r < 0.0 || c >= self.w as f64 || r >= self.h as f64 {
            return None;
        }
        match self.data[r as usize * self.w + c as usize] {
            1 => Some(Leaf::Broadleaf),
            2 => Some(Leaf::Coniferous),
            _ => None,
        }
    }
}

/// Read the leaf type over `window`; `None` without credentials.
pub fn leaf_types(cache: &Cache, window: &Bbox, creds: &Credentials) -> Result<LeafTypes> {
    let corners = [
        laea(window.min_lon, window.min_lat),
        laea(window.min_lon, window.max_lat),
        laea(window.max_lon, window.min_lat),
        laea(window.max_lon, window.max_lat),
    ];
    let x0 = (corners.iter().map(|c| c.0).fold(f64::MAX, f64::min) / PX).floor() * PX - PX;
    let x1 = (corners.iter().map(|c| c.0).fold(f64::MIN, f64::max) / PX).ceil() * PX + PX;
    let y0 = (corners.iter().map(|c| c.1).fold(f64::MAX, f64::min) / PX).floor() * PX - PX;
    let y1 = (corners.iter().map(|c| c.1).fold(f64::MIN, f64::max) / PX).ceil() * PX + PX;
    let (w, h) = (((x1 - x0) / PX) as usize, ((y1 - y0) / PX) as usize);
    let mut data = vec![0u8; w * h];
    for te in (x0 / TILE_M).floor() as i64..=((x1 - 1.0) / TILE_M).floor() as i64 {
        for tn in (y0 / TILE_M).floor() as i64..=((y1 - 1.0) / TILE_M).floor() as i64 {
            let name = format!("CLMS_HRLVLCC_DLT_S{YEAR}_R10m_E{te:02}N{tn:02}_03035_V01_R00");
            let path = format!(
                "/eodata/CLMS/landcover_landuse/dominant_leaf_type/clms_vlcc_dominant-leaf-type_europe_10m_yearly_v1/{YEAR}/01/01/{name}/{name}.tif"
            );
            let url = format!("https://{HOST}{path}");
            let (c, p) = (creds.clone(), path.clone());
            let signer: crate::cog::Signer = std::sync::Arc::new(move || {
                let unix = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                sign_headers(HOST, &p, "default", &c, unix, &[])
            });
            let cog = match Cog::open_signed(cache, &url, &format!("landcover/dlt/{name}"), TTL, Some(signer))
            {
                Ok(c) => c,
                Err(crate::LandcoverError::Cache(tm_cache::CacheError::NotFound(_))) => continue,
                Err(e) => return Err(e),
            };
            // Tile top-left corner: (te * 100 km, (tn + 1) * 100 km).
            let (tx0, ty1) = (te as f64 * TILE_M, (tn + 1) as f64 * TILE_M);
            let px = ((x0 - tx0) / PX).round() as i64;
            let py = ((ty1 - y1) / PX).round() as i64;
            let part = cog.window(cache, px, py, w, h)?;
            // Pixels outside this tile come back as 0: merge by taking non-zero values.
            for (d, s) in data.iter_mut().zip(part) {
                if s != 0 && s != 255 {
                    *d = s;
                }
            }
        }
    }
    Ok(LeafTypes { x0, y1, w, h, data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laea_matches_proj() {
        // pyproj 3.6: EPSG:4326 -> EPSG:3035 (always_xy).
        let (x, y) = laea(17.107, 48.144);
        assert!(
            (x - 4_849_209.363).abs() < 0.05 && (y - 2_806_602.171).abs() < 0.05,
            "{x} {y}"
        );
    }
}
