//! Building heights from national lidar surface models downloaded per area
//! (plan-coverage.md M28, ADR 0030): the tiles over the area are fetched through
//! the cache, mosaicked, and each building measured as in ADR 0021.
//!
//! Sources (registry kind `SurfaceModel`):
//! - `nrw-dom1`: North Rhine-Westphalia DOM1, 1 km GeoTIFF tiles in ETRS89 / UTM 32N,
//!   listed in an XML index (`dom1_32_<east km>_<north km>_1_nw_<year>.tif`).

use std::collections::HashMap;
use std::time::Duration;

use tm_cache::Cache;
use tm_core::{Bbox, DataSource, Heightfield, Projection};
use tm_elevation::surface::{Crs, Surface, mosaic, read_surface};
use tm_mapdata::MapData;

const TTL: Duration = Duration::from_secs(365 * 24 * 3600);
const INDEX_TTL: Duration = Duration::from_secs(30 * 24 * 3600);
/// More tiles than this (1 km each) means the area is too large to measure.
const MAX_TILES: usize = 400;

pub struct Applied {
    pub source: &'static str,
    pub tiles: usize,
    pub masses: usize,
    pub offset_m: f32,
}

pub fn credit(id: &str) -> DataSource {
    tm_core::sources::get(id).credit()
}

/// Measure building heights from the first surface model covering the area.
/// `None` when no source covers it or the download fails (the level is still
/// built with tagged or default heights).
pub fn apply(
    map: &mut MapData,
    cache: &Cache,
    bbox: &Bbox,
    window: &Bbox,
    hf: &Heightfield,
    proj: &Projection,
) -> Option<Applied> {
    for src in tm_core::sources::for_area(tm_core::sources::Kind::SurfaceModel, bbox) {
        let read = match src.id {
            "nrw-dom1" => nrw(cache, window),
            _ => continue,
        };
        match read {
            Ok(Some((surface, tiles))) => {
                let r = crate::measure::building_heights(map, &surface, hf, proj);
                return (r.masses > 0).then_some(Applied {
                    source: src.id,
                    tiles,
                    masses: r.masses,
                    offset_m: r.offset_m,
                });
            }
            Ok(None) => {}
            Err(e) => tracing::warn!(source = src.id, error = %e, "surface model unavailable"),
        }
    }
    None
}

/// Kilometre tiles (east, north) of a projected window.
fn km_tiles(crs: Crs, window: &Bbox) -> Vec<(i64, i64)> {
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for (lon, lat) in [
        (window.min_lon, window.min_lat),
        (window.max_lon, window.min_lat),
        (window.min_lon, window.max_lat),
        (window.max_lon, window.max_lat),
    ] {
        let (x, y) = crs.forward(lon, lat);
        (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
    }
    let k = |v: f64| (v / 1000.0).floor() as i64;
    (k(y0)..=k(y1))
        .flat_map(|n| (k(x0)..=k(x1)).map(move |e| (e, n)))
        .collect()
}

fn nrw(cache: &Cache, window: &Bbox) -> anyhow::Result<Option<(Surface, usize)>> {
    const BASE: &str = "https://www.opengeodata.nrw.de/produkte/geobasis/hm/dom1_tiff/dom1_tiff";
    let crs = Crs::from_epsg(25832).expect("UTM 32N");
    let tiles = km_tiles(crs, window);
    if tiles.len() > MAX_TILES {
        anyhow::bail!("{} surface tiles, more than {MAX_TILES}", tiles.len());
    }
    let index = cache.fetch(&format!("{BASE}/"), "dsm/nrw/index.xml", INDEX_TTL)?;
    let names = nrw_names(&std::fs::read_to_string(index)?);
    let mut parts = Vec::new();
    for t in &tiles {
        let Some(name) = names.get(t) else { continue };
        let path = cache.fetch(&format!("{BASE}/{name}"), &format!("dsm/nrw/{name}"), TTL)?;
        if let Some(s) = read_surface(&path, window, Some(25832))? {
            parts.push(s);
        }
    }
    let n = parts.len();
    Ok(mosaic(parts).map(|s| (s, n)))
}

/// Tile (east km, north km) -> file name, from the NRW index (newest year wins).
fn nrw_names(xml: &str) -> HashMap<(i64, i64), String> {
    let mut out: HashMap<(i64, i64), String> = HashMap::new();
    for part in xml.split("name=\"").skip(1) {
        let Some(name) = part.split('"').next() else {
            continue;
        };
        let f: Vec<&str> = name.trim_end_matches(".tif").split('_').collect();
        if f.len() != 7 || f[0] != "dom1" || !name.ends_with(".tif") {
            continue;
        }
        let (Ok(e), Ok(n)) = (f[2].parse(), f[3].parse()) else {
            continue;
        };
        let newer = out.get(&(e, n)).is_none_or(|old| old.as_str() < name);
        if newer {
            out.insert((e, n), name.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nrw_index_names() {
        let xml = r#"<files><file name="dom1_32_280_5652_1_nw_2022.tif" size="1"/>
            <file name="dom1_32_280_5652_1_nw_2024.tif" size="1"/>
            <file name="dom1_32_281_5652_1_nw_2021.tif" size="1"/><metafile name="dom1_meta.zip"/></files>"#;
        let m = nrw_names(xml);
        assert_eq!(m.len(), 2);
        assert_eq!(m[&(280, 5652)], "dom1_32_280_5652_1_nw_2024.tif");
    }

    #[test]
    fn tiles_of_a_window() {
        let crs = Crs::from_epsg(25832).unwrap();
        let b = Bbox {
            min_lon: 6.95,
            min_lat: 50.93,
            max_lon: 6.97,
            max_lat: 50.94,
        };
        let t = km_tiles(crs, &b);
        assert!(t.len() >= 2 && t.len() <= 6, "{t:?}");
        assert!(
            t.iter()
                .all(|&(e, n)| (354..=358).contains(&e) && (5642..=5646).contains(&n)),
            "{t:?}"
        );
    }
}
