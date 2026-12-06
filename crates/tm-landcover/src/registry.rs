//! City tree registers: surveyed street and park trees with genus, height and
//! crown classes (plan-fidelity.md M23, ADR 0023). Each register is open data
//! that allows derived works; the coverage box decides when it is asked.

use std::time::Duration;

use tm_cache::Cache;
use tm_core::{Bbox, DataSource};

use crate::{LandcoverError, Result};

const TTL: Duration = Duration::from_secs(90 * 24 * 3600);

/// One surveyed tree.
#[derive(Debug, Clone)]
pub struct RegisterTree {
    pub lon: f64,
    pub lat: f64,
    /// Botanical genus, e.g. "Acer".
    pub genus: Option<String>,
    /// Height class, metres (from, to).
    pub height: Option<(f32, f32)>,
    /// Crown diameter class, metres (from, to).
    pub crown: Option<(f32, f32)>,
}

struct Register {
    id: &'static str,
    /// Coverage: min lon, min lat, max lon, max lat.
    area: [f64; 4],
    name: &'static str,
    attribution: &'static str,
}

const REGISTERS: &[Register] = &[Register {
    id: "wien",
    area: [16.18, 48.11, 16.58, 48.33],
    name: "Vienna tree register",
    attribution: "Stadt Wien - data.wien.gv.at, Baumkataster (CC BY 4.0)",
}];

fn overlaps(a: [f64; 4], b: &Bbox) -> bool {
    a[0] < b.max_lon && a[2] > b.min_lon && a[1] < b.max_lat && a[3] > b.min_lat
}

/// Credits of the registers covering `bbox`.
pub fn credits(bbox: &Bbox) -> Vec<DataSource> {
    REGISTERS
        .iter()
        .filter(|r| overlaps(r.area, bbox))
        .map(|r| DataSource::Other {
            name: r.name.into(),
            attribution: r.attribution.into(),
        })
        .collect()
}

/// "11-15 m" -> (11, 15); "> 35 m" -> (35, 40); "0-3 m" -> (0, 3); unknown -> None.
fn class(text: Option<&str>) -> Option<(f32, f32)> {
    let t = text?;
    let n: Vec<f32> = t
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();
    match n.as_slice() {
        [a, b, ..] => Some((*a, *b)),
        [a] if t.contains('>') => Some((*a, *a + 5.0)),
        [a] => Some((0.0, *a)),
        _ => None,
    }
}

fn parse_wien(json: &[u8]) -> Result<Vec<RegisterTree>> {
    let v: serde_json::Value =
        serde_json::from_slice(json).map_err(|e| LandcoverError::Format(format!("tree register: {e}")))?;
    let mut out = Vec::new();
    for f in v["features"].as_array().into_iter().flatten() {
        let c = &f["geometry"]["coordinates"];
        let (Some(lon), Some(lat)) = (c[0].as_f64(), c[1].as_f64()) else {
            continue;
        };
        let p = &f["properties"];
        out.push(RegisterTree {
            lon,
            lat,
            genus: p["GATTUNG_ART"]
                .as_str()
                .and_then(|s| s.split_whitespace().next())
                .filter(|g| g.chars().next().is_some_and(char::is_uppercase))
                .map(str::to_string),
            height: class(p["BAUMHOEHE_TXT"].as_str()),
            crown: class(p["KRONENDURCHMESSER_TXT"].as_str()),
        });
    }
    Ok(out)
}

/// Surveyed trees inside `bbox` from every register that covers it.
pub fn trees(cache: &Cache, bbox: &Bbox) -> Result<Vec<RegisterTree>> {
    let mut out = Vec::new();
    for r in REGISTERS.iter().filter(|r| overlaps(r.area, bbox)) {
        let url = match r.id {
            "wien" => format!(
                "https://data.wien.gv.at/daten/geo?service=WFS&request=GetFeature&version=1.1.0&typeName=ogdwien:BAUMKATOGD&srsName=EPSG:4326&outputFormat=json&bbox={:.6},{:.6},{:.6},{:.6},urn:ogc:def:crs:EPSG::4326",
                bbox.min_lat, bbox.min_lon, bbox.max_lat, bbox.max_lon
            ),
            _ => continue,
        };
        let key = format!(
            "registry/{}/{:.5}_{:.5}_{:.5}_{:.5}.json",
            r.id, bbox.min_lon, bbox.min_lat, bbox.max_lon, bbox.max_lat
        );
        let path = cache.fetch(&url, &key, TTL)?;
        let bytes =
            std::fs::read(&path).map_err(|e| LandcoverError::Format(format!("{}: {e}", path.display())))?;
        out.extend(parse_wien(&bytes)?.into_iter().filter(|t| {
            t.lon >= bbox.min_lon && t.lon <= bbox.max_lon && t.lat >= bbox.min_lat && t.lat <= bbox.max_lat
        }));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes() {
        assert_eq!(class(Some("11-15 m")), Some((11.0, 15.0)));
        assert_eq!(class(Some("> 35 m")), Some((35.0, 40.0)));
        assert_eq!(class(Some(">21 m")), Some((21.0, 26.0)));
        assert_eq!(class(Some("nicht bekannt")), None);
    }

    #[test]
    fn parses_wien_feature() {
        let j = br#"{"features":[{"geometry":{"type":"Point","coordinates":[16.36,48.21]},"properties":{"GATTUNG_ART":"Acer platanoides (Spitzahorn)","BAUMHOEHE_TXT":"6-10 m","KRONENDURCHMESSER_TXT":"4-6 m"}}]}"#;
        let t = parse_wien(j).unwrap();
        assert_eq!(t[0].genus.as_deref(), Some("Acer"));
        assert_eq!(t[0].height, Some((6.0, 10.0)));
        assert_eq!(t[0].crown, Some((4.0, 6.0)));
    }
}
