//! Choosing and downloading a Geofabrik regional extract.
//!
//! The Geofabrik index (`index-v1.json`) lists every extract with its outline.
//! We take the smallest one whose outline contains the whole area, so a
//! request in Bratislava downloads Slovakia, not Europe.

use std::path::PathBuf;
use std::time::Duration;

use geo::{Area, Contains, Coord, LineString, MultiPolygon, Polygon};
use serde_json::Value;
use tm_cache::{Cache, CacheError};
use tm_core::Bbox;

use crate::{OsmError, Result};

pub const INDEX_URL: &str = "https://download.geofabrik.de/index-v1.json";
const INDEX_TTL: Duration = Duration::from_secs(7 * 24 * 3600);
/// Extracts are refreshed daily upstream; a month-old copy is still fine for levels.
pub const EXTRACT_TTL: Duration = Duration::from_secs(30 * 24 * 3600);

/// One entry of the index.
#[derive(Debug, Clone)]
pub struct Extract {
    pub id: String,
    pub name: String,
    pub pbf_url: String,
    pub outline: MultiPolygon<f64>,
    /// Outline area in square degrees, used only to rank extracts.
    pub area: f64,
}

/// Parse the index document.
pub fn parse_index(json: &str) -> Result<Vec<Extract>> {
    let v: Value = serde_json::from_str(json).map_err(|e| OsmError::BadData(e.to_string()))?;
    let features = v["features"]
        .as_array()
        .ok_or_else(|| OsmError::BadData("index has no features".into()))?;
    let mut out = Vec::new();
    for f in features {
        let p = &f["properties"];
        let (Some(id), Some(url)) = (p["id"].as_str(), p["urls"]["pbf"].as_str()) else {
            continue;
        };
        let Some(outline) = geometry(&f["geometry"]) else {
            continue;
        };
        let area = outline.unsigned_area();
        out.push(Extract {
            id: id.to_string(),
            name: p["name"].as_str().unwrap_or(id).to_string(),
            pbf_url: url.to_string(),
            outline,
            area,
        });
    }
    Ok(out)
}

fn ring(v: &Value) -> Option<LineString<f64>> {
    let pts = v.as_array()?;
    let c: Vec<Coord<f64>> = pts
        .iter()
        .filter_map(|p| {
            Some(Coord {
                x: p[0].as_f64()?,
                y: p[1].as_f64()?,
            })
        })
        .collect();
    (c.len() >= 4).then(|| LineString::new(c))
}

fn polygon(v: &Value) -> Option<Polygon<f64>> {
    let rings = v.as_array()?;
    let ext = ring(rings.first()?)?;
    let holes = rings.iter().skip(1).filter_map(ring).collect();
    Some(Polygon::new(ext, holes))
}

fn geometry(g: &Value) -> Option<MultiPolygon<f64>> {
    match g["type"].as_str()? {
        "Polygon" => Some(MultiPolygon::new(vec![polygon(&g["coordinates"])?])),
        "MultiPolygon" => Some(MultiPolygon::new(
            g["coordinates"].as_array()?.iter().filter_map(polygon).collect(),
        )),
        _ => None,
    }
}

/// Smallest extract containing the whole bbox.
pub fn pick(extracts: &[Extract], bbox: &Bbox) -> Option<Extract> {
    let corners = [
        Coord {
            x: bbox.min_lon,
            y: bbox.min_lat,
        },
        Coord {
            x: bbox.max_lon,
            y: bbox.min_lat,
        },
        Coord {
            x: bbox.max_lon,
            y: bbox.max_lat,
        },
        Coord {
            x: bbox.min_lon,
            y: bbox.max_lat,
        },
    ];
    extracts
        .iter()
        .filter(|e| corners.iter().all(|c| e.outline.contains(c)))
        .min_by(|a, b| a.area.total_cmp(&b.area).then_with(|| a.id.cmp(&b.id)))
        .cloned()
}

/// Download (or reuse) the extract covering `bbox` and return its local path.
pub fn ensure_extract(cache: &Cache, bbox: &Bbox) -> Result<(Extract, PathBuf)> {
    let index_path = cache
        .fetch(INDEX_URL, "osm/geofabrik/index-v1.json", INDEX_TTL)
        .map_err(dl)?;
    let json = std::fs::read_to_string(&index_path)?;
    let extracts = parse_index(&json)?;
    let e = pick(&extracts, bbox).ok_or_else(|| OsmError::NoExtract(bbox.to_string()))?;
    let rel = format!("osm/geofabrik/{}.osm.pbf", e.id.replace('/', "_"));
    tracing::info!(extract = %e.id, "using Geofabrik extract");
    let path = cache.fetch(&e.pbf_url, &rel, EXTRACT_TTL).map_err(dl)?;
    Ok((e, path))
}

fn dl(e: CacheError) -> OsmError {
    OsmError::Download(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX: &str = r#"{"type":"FeatureCollection","features":[
      {"type":"Feature","properties":{"id":"europe","name":"Europe","urls":{"pbf":"https://x/europe.osm.pbf"}},
       "geometry":{"type":"Polygon","coordinates":[[[-30,30],[50,30],[50,72],[-30,72],[-30,30]]]}},
      {"type":"Feature","properties":{"id":"slovakia","name":"Slovakia","urls":{"pbf":"https://x/slovakia.osm.pbf"}},
       "geometry":{"type":"MultiPolygon","coordinates":[[[[16.8,47.7],[22.6,47.7],[22.6,49.7],[16.8,49.7],[16.8,47.7]]]]}},
      {"type":"Feature","properties":{"id":"no-pbf","name":"Broken"},"geometry":{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,0]]]}}
    ]}"#;

    #[test]
    fn picks_smallest_covering() {
        let ex = parse_index(INDEX).unwrap();
        assert_eq!(ex.len(), 2);
        let ba: Bbox = "17.10,48.13,17.12,48.15".parse().unwrap();
        assert_eq!(pick(&ex, &ba).unwrap().id, "slovakia");
        let vienna: Bbox = "16.3,48.1,16.4,48.2".parse().unwrap();
        assert_eq!(pick(&ex, &vienna).unwrap().id, "europe");
        let ny: Bbox = "-74.1,40.6,-73.9,40.8".parse().unwrap();
        assert!(pick(&ex, &ny).is_none());
    }
}
