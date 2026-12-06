//! Building heights from national lidar surface models downloaded per area
//! (plan-coverage.md M28, ADR 0030): the tiles over the area are fetched through
//! the cache, mosaicked, and each building measured as in ADR 0021.
//!
//! Sources (registry kind `SurfaceModel`):
//! - `nrw-dom1`: North Rhine-Westphalia DOM1, 1 km GeoTIFF tiles in ETRS89 / UTM 32N,
//!   listed in an XML index (`dom1_32_<east km>_<north km>_1_nw_<year>.tif`).
//! - `cz-dmp1g`: Czech DMP 1G, LAZ point clouds (about one point per 5 m2) per SM5
//!   map sheet (2.5 x 2 km) in S-JTSK, listed in the ČÚZK ATOM feed with a lon/lat
//!   polygon each; rasterised here to 1 m (highest point per cell, gaps up to 3 m
//!   filled from neighbours).
//! - `ch-swisssurface3d`: swissSURFACE3D Raster, 0.5 m Cloud-optimised GeoTIFF per
//!   1 km tile in LV95, found through swisstopo's STAC API (newest year per tile).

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
            "cz-dmp1g" => czech(cache, window),
            "ch-swisssurface3d" => swiss(cache, window),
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

fn czech(cache: &Cache, window: &Bbox) -> anyhow::Result<Option<(Surface, usize)>> {
    const FEED: &str = "https://atom.cuzk.cz/DMP1G-SJTSK/DMP1G-SJTSK.xml";
    const DATA: &str = "https://openzu.cuzk.cz/opendata/DMP1G/epsg-5514";
    let feed = cache.fetch(FEED, "dsm/cz/feed.xml", Duration::from_secs(90 * 24 * 3600))?;
    let sheets: Vec<(String, Bbox)> = cz_sheets(&std::fs::read_to_string(feed)?)
        .into_iter()
        .filter(|(_, b)| {
            b.min_lon < window.max_lon
                && b.max_lon > window.min_lon
                && b.min_lat < window.max_lat
                && b.max_lat > window.min_lat
        })
        .collect();
    if sheets.is_empty() {
        return Ok(None);
    }
    if sheets.len() * 5 > MAX_TILES {
        anyhow::bail!("{} map sheets, too large an area", sheets.len());
    }
    let crs = Crs::from_epsg(5514).expect("Krovak");
    // Grid over the window's projected extent, 1 m, top-left origin.
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for fx in [0.0, 0.5, 1.0] {
        for fy in [0.0, 0.5, 1.0] {
            let (x, y) = crs.forward(
                window.min_lon + fx * (window.max_lon - window.min_lon),
                window.min_lat + fy * (window.max_lat - window.min_lat),
            );
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
        }
    }
    let (x0, y1) = (x0.floor() - 2.0, y1.ceil() + 2.0);
    let (w, h) = ((x1 - x0).ceil() as usize + 3, (y1 - y0).ceil() as usize + 3);
    let mut grid = vec![f32::NAN; w * h];
    for (code, _) in &sheets {
        let path = cache.fetch(&format!("{DATA}/{code}.zip"), &format!("dsm/cz/{code}.zip"), TTL)?;
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path)?)?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut zip.by_index(0)?, &mut bytes)?;
        let mut reader = las::Reader::new(std::io::Cursor::new(bytes))?;
        let pts = reader.read_all()?;
        for ((px, py), pz) in pts.x().zip(pts.y()).zip(pts.z()) {
            let (c, r) = ((px - x0).floor(), (y1 - py).floor());
            if c < 0.0 || r < 0.0 || c >= w as f64 || r >= h as f64 {
                continue;
            }
            let cell = &mut grid[r as usize * w + c as usize];
            let z = pz as f32;
            if cell.is_nan() || z > *cell {
                *cell = z;
            }
        }
    }
    fill_gaps(&mut grid, w, 3);
    Ok(Some((
        Surface::from_grid(crs, x0, y1, 1.0, 1.0, w, grid),
        sheets.len(),
    )))
}

fn swiss(cache: &Cache, window: &Bbox) -> anyhow::Result<Option<(Surface, usize)>> {
    const STAC: &str =
        "https://data.geo.admin.ch/api/stac/v0.9/collections/ch.swisstopo.swisssurface3d-raster/items";
    // Tile id ("2682-1247") -> (year, GeoTIFF URL), newest year wins.
    let mut tiles: HashMap<String, (u32, String)> = HashMap::new();
    let mut url = format!(
        "{STAC}?bbox={:.5},{:.5},{:.5},{:.5}&limit=100",
        window.min_lon, window.min_lat, window.max_lon, window.max_lat
    );
    for page in 0.. {
        if page * 100 > MAX_TILES * 8 {
            anyhow::bail!("too many swissSURFACE3D items");
        }
        let key = format!("dsm/ch/stac/{}.json", tm_cache::key(&[url.as_bytes()]));
        let p = cache.fetch(&url, &key, INDEX_TTL)?;
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(p)?)?;
        for f in v["features"].as_array().into_iter().flatten() {
            let Some(id) = f["id"].as_str() else { continue };
            // swisssurface3d-raster_<year>_<tile>
            let mut parts = id.rsplitn(3, '_');
            let (Some(tile), Some(year)) = (parts.next(), parts.next().and_then(|y| y.parse::<u32>().ok()))
            else {
                continue;
            };
            let href = f["assets"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(_, a)| a["href"].as_str())
                .find(|h| h.ends_with(".tif"));
            if let Some(h) = href
                && tiles.get(tile).is_none_or(|(y, _)| year > *y)
            {
                tiles.insert(tile.to_string(), (year, h.to_string()));
            }
        }
        match v["links"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|l| l["rel"].as_str() == Some("next"))
            .and_then(|l| l["href"].as_str())
        {
            Some(next) => url = next.to_string(),
            None => break,
        }
    }
    if tiles.len() > MAX_TILES {
        anyhow::bail!("{} surface tiles, more than {MAX_TILES}", tiles.len());
    }
    let mut list: Vec<(String, (u32, String))> = tiles.into_iter().collect();
    list.sort();
    let mut parts = Vec::new();
    for (tile, (year, href)) in &list {
        let path = cache.fetch(href, &format!("dsm/ch/{year}_{tile}.tif"), TTL)?;
        if let Some(s) = read_surface(&path, window, Some(2056))? {
            parts.push(s);
        }
    }
    let n = parts.len();
    Ok(mosaic(parts).map(|s| (s, n)))
}

/// Fill empty cells from the mean of their filled neighbours, `passes` times
/// (each pass reaches one cell further).
fn fill_gaps(g: &mut [f32], w: usize, passes: usize) {
    let h = g.len() / w;
    for _ in 0..passes {
        let src = g.to_vec();
        for r in 0..h {
            for c in 0..w {
                if !src[r * w + c].is_nan() {
                    continue;
                }
                let (mut s, mut n) = (0.0f32, 0u32);
                for (dr, dc) in [
                    (-1i64, -1i64),
                    (-1, 0),
                    (-1, 1),
                    (0, -1),
                    (0, 1),
                    (1, -1),
                    (1, 0),
                    (1, 1),
                ] {
                    let (rr, cc) = (r as i64 + dr, c as i64 + dc);
                    if rr >= 0 && cc >= 0 && (rr as usize) < h && (cc as usize) < w {
                        let v = src[rr as usize * w + cc as usize];
                        if !v.is_nan() {
                            s += v;
                            n += 1;
                        }
                    }
                }
                if n > 0 {
                    g[r * w + c] = s / n as f32;
                }
            }
        }
    }
}

/// (sheet code, lon/lat box) of every entry of the ČÚZK ATOM feed.
fn cz_sheets(xml: &str) -> Vec<(String, Bbox)> {
    xml.split("<entry>")
        .skip(1)
        .filter_map(|e| {
            let code = e
                .split("<inspire_dls:spatial_dataset_identifier_code>")
                .nth(1)?
                .split('<')
                .next()?
                .rsplit('_')
                .next()?
                .to_string();
            let poly: Vec<f64> = e
                .split("<georss:polygon>")
                .nth(1)?
                .split('<')
                .next()?
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect();
            let lats = poly.iter().step_by(2);
            let lons = poly.iter().skip(1).step_by(2);
            let b = Bbox {
                min_lat: lats.clone().copied().fold(f64::MAX, f64::min),
                max_lat: lats.copied().fold(f64::MIN, f64::max),
                min_lon: lons.clone().copied().fold(f64::MAX, f64::min),
                max_lon: lons.copied().fold(f64::MIN, f64::max),
            };
            (poly.len() >= 8 && code.chars().all(|c| c.is_ascii_alphanumeric())).then_some((code, b))
        })
        .collect()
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
    fn czech_feed_entries() {
        let xml = "<feed><entry><inspire_dls:spatial_dataset_identifier_code>CZ-00025712-CUZK_DMP1G-SJTSK_BENE09</inspire_dls:spatial_dataset_identifier_code>
            <georss:polygon>49.7764 14.6982 49.7764 14.7363 49.7972 14.7363 49.7972 14.6982 49.7764 14.6982</georss:polygon></entry></feed>";
        let s = cz_sheets(xml);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].0, "BENE09");
        assert!((s[0].1.min_lon - 14.6982).abs() < 1e-9 && (s[0].1.max_lat - 49.7972).abs() < 1e-9);
    }

    #[test]
    fn gaps_filled_from_neighbours() {
        let mut g = vec![
            1.0,
            f32::NAN,
            3.0,
            f32::NAN,
            f32::NAN,
            f32::NAN,
            f32::NAN,
            f32::NAN,
            f32::NAN,
        ];
        fill_gaps(&mut g, 3, 1);
        assert_eq!(g[1], 2.0);
        assert!(g[7].is_nan());
        fill_gaps(&mut g, 3, 1);
        assert!(g.iter().all(|v| v.is_finite()));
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
