//! ESA WorldCover 10 m 2021 (v200, CC BY 4.0): one 3 x 3 degree
//! cloud-optimised GeoTIFF per tile, EPSG:4326, 36000 px, one byte per
//! pixel with the class code. Used as the background under OSM land use:
//! wherever OSM maps nothing, the ground follows what the satellite saw.

use std::time::Duration;

use tm_cache::Cache;
use tm_core::{Bbox, DataSource};

use crate::Result;
use crate::cog::Cog;

const BASE: &str = "https://esa-worldcover.s3.eu-central-1.amazonaws.com/v200/2021/map";
const TTL: Duration = Duration::from_secs(365 * 24 * 3600);
const TILE_DEG: i32 = 3;
const TILE_PX: usize = 36000;

/// WorldCover classes (product legend).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Tree,
    Shrub,
    Grass,
    Crop,
    Built,
    Bare,
    Snow,
    Water,
    Wetland,
    Mangrove,
    Moss,
}

impl Class {
    pub fn from_code(c: u8) -> Option<Class> {
        Some(match c {
            10 => Class::Tree,
            20 => Class::Shrub,
            30 => Class::Grass,
            40 => Class::Crop,
            50 => Class::Built,
            60 => Class::Bare,
            70 => Class::Snow,
            80 => Class::Water,
            90 => Class::Wetland,
            95 => Class::Mangrove,
            100 => Class::Moss,
            _ => return None,
        })
    }
}

pub fn credit() -> DataSource {
    DataSource::EsaWorldCover
}

/// Class codes over a lon/lat window.
pub struct Classes {
    pub lon0: f64,
    pub lat0: f64,
    /// Degrees per pixel (the same in lon and lat).
    pub step: f64,
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Classes {
    pub fn at(&self, lon: f64, lat: f64) -> Option<Class> {
        let c = ((lon - self.lon0) / self.step).floor();
        let r = ((self.lat0 - lat) / self.step).floor();
        if c < 0.0 || r < 0.0 || c as usize >= self.width || r as usize >= self.height {
            return None;
        }
        Class::from_code(self.data[r as usize * self.width + c as usize])
    }
}

fn tile_name(lat: i32, lon: i32) -> String {
    let ns = if lat >= 0 { 'N' } else { 'S' };
    let ew = if lon >= 0 { 'E' } else { 'W' };
    format!(
        "ESA_WorldCover_10m_2021_v200_{ns}{:02}{ew}{:03}_Map",
        lat.abs(),
        lon.abs()
    )
}

pub fn classes(cache: &Cache, window: &Bbox) -> Result<Classes> {
    let step = f64::from(TILE_DEG) / TILE_PX as f64;
    let lon0 = (window.min_lon / step).floor() * step;
    let lat0 = (window.max_lat / step).ceil() * step;
    let width = ((window.max_lon - lon0) / step).ceil() as usize;
    let height = ((lat0 - window.min_lat) / step).ceil() as usize;
    let mut data = vec![0u8; width * height];
    let fl = |v: f64| (v.floor() as i32).div_euclid(TILE_DEG) * TILE_DEG;
    for tlat in (fl(window.min_lat)..=fl(window.max_lat)).step_by(TILE_DEG as usize) {
        for tlon in (fl(window.min_lon)..=fl(window.max_lon)).step_by(TILE_DEG as usize) {
            let name = tile_name(tlat, tlon);
            let cog = match Cog::open(
                cache,
                &format!("{BASE}/{name}.tif"),
                &format!("landcover/worldcover/{name}"),
                TTL,
            ) {
                Ok(c) => c,
                // Open sea has no tile.
                Err(crate::LandcoverError::Cache(tm_cache::CacheError::NotFound(_))) => continue,
                Err(e) => return Err(e),
            };
            // Pixel of the window's corner inside this tile (top-left is lon tlon, lat tlat + 3).
            let px = ((lon0 - f64::from(tlon)) / step).round() as i64;
            let py = ((f64::from(tlat + TILE_DEG) - lat0) / step).round() as i64;
            let part = cog.window(cache, px, py, width, height)?;
            for (d, s) in data.iter_mut().zip(part) {
                if s != 0 {
                    *d = s;
                }
            }
        }
    }
    Ok(Classes {
        lon0,
        lat0,
        step,
        width,
        height,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_names() {
        assert_eq!(tile_name(48, 18), "ESA_WorldCover_10m_2021_v200_N48E018_Map");
        assert_eq!(tile_name(-3, -60), "ESA_WorldCover_10m_2021_v200_S03W060_Map");
    }
}
