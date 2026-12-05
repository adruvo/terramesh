//! Copernicus GLO-30 tiles from the public AWS Open Data bucket.
//!
//! One Cloud Optimized GeoTIFF per 1x1 degree; tiles over open sea do not
//! exist and return 404, which means height 0.

use std::path::PathBuf;
use std::time::Duration;

use tm_cache::{Cache, CacheError};
use tm_core::Bbox;

use crate::{ElevationError, Result};

const BASE: &str = "https://copernicus-dem-30m.s3.amazonaws.com";
/// The dataset is static; keep tiles for a year.
const TTL: Duration = Duration::from_secs(365 * 24 * 3600);

/// Tile name for the 1x1 degree cell whose south-west corner is (lat, lon).
pub fn tile_name(lat: i32, lon: i32) -> String {
    let ns = if lat >= 0 { 'N' } else { 'S' };
    let ew = if lon >= 0 { 'E' } else { 'W' };
    format!(
        "Copernicus_DSM_COG_10_{ns}{:02}_00_{ew}{:03}_00_DEM",
        lat.abs(),
        lon.abs()
    )
}

/// Cells touching a box, south-west corners as (lat, lon).
pub fn cells(b: &Bbox) -> Vec<(i32, i32)> {
    let mut v = Vec::new();
    for lat in b.min_lat.floor() as i32..=(b.max_lat - 1e-12).floor() as i32 {
        for lon in b.min_lon.floor() as i32..=(b.max_lon - 1e-12).floor() as i32 {
            v.push((lat, lon));
        }
    }
    v
}

/// Download (or reuse) the tiles covering `b`. Sea cells are left out.
pub fn ensure_tiles(cache: &Cache, b: &Bbox) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for (lat, lon) in cells(b) {
        let name = tile_name(lat, lon);
        let url = format!("{BASE}/{name}/{name}.tif");
        match cache.fetch(&url, &format!("dem/copernicus/{name}.tif"), TTL) {
            Ok(p) => out.push(p),
            Err(CacheError::NotFound(_)) => tracing::info!(tile = %name, "no Copernicus tile (sea)"),
            Err(e) => return Err(ElevationError::Download(e.to_string())),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_cells() {
        assert_eq!(tile_name(48, 17), "Copernicus_DSM_COG_10_N48_00_E017_00_DEM");
        assert_eq!(tile_name(-34, -71), "Copernicus_DSM_COG_10_S34_00_W071_00_DEM");
        let b: Bbox = "16.9,47.95,17.2,48.2".parse().unwrap();
        assert_eq!(cells(&b), vec![(47, 16), (47, 17), (48, 16), (48, 17)]);
        let b: Bbox = "17.1,48.1,17.2,48.2".parse().unwrap();
        assert_eq!(cells(&b), vec![(48, 17)]);
    }
}
