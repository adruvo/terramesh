//! Surveyed field parcels with crops (ADR 0026). Austria: INVEKOS Schläge of the
//! Agrarmarkt Austria (CC BY 4.0 AT) through its OGC API Features service.

use std::time::Duration;

use geo::{Coord, LineString, Polygon};
use tm_cache::Cache;
use tm_core::{Bbox, DataSource, LatLon, Projection};
use tm_mapdata::MapData;
use tm_mapdata::fields::{Crop, Field};

const TTL: Duration = Duration::from_secs(90 * 24 * 3600);
const API: &str = "https://gis.lfrz.gv.at/api/geodata/i009501/ogc/features/v1";
/// Austria's extent; areas outside get no request.
const AUSTRIA: (f64, f64, f64, f64) = (9.5, 46.35, 17.2, 49.05);
const PAGE: usize = 100;

pub struct Applied {
    pub fields: usize,
    pub collection: String,
}

pub fn credit() -> DataSource {
    DataSource::Other {
        name: "Field parcels".into(),
        attribution: "INVEKOS Schläge, Agrarmarkt Austria (AMA), CC BY 4.0 AT".into(),
    }
}

/// Load the parcels over the map's area into `map.fields`. `None` when no
/// source covers the area or the service fails (the level is still built).
pub fn apply(map: &mut MapData, cache: &Cache, bbox: &Bbox, proj: &Projection) -> Option<Applied> {
    let (x0, y0, x1, y1) = AUSTRIA;
    if bbox.max_lon < x0 || bbox.min_lon > x1 || bbox.max_lat < y0 || bbox.min_lat > y1 {
        return None;
    }
    match austria(cache, bbox, proj) {
        Ok((fields, collection)) => {
            let n = fields.len();
            map.fields = fields;
            (n > 0).then_some(Applied {
                fields: n,
                collection,
            })
        }
        Err(e) => {
            tracing::warn!(error = %e, "field parcels unavailable");
            None
        }
    }
}

/// The newest `invekos_schlaege_*_polygon` collection.
fn newest_collection(cache: &Cache) -> anyhow::Result<String> {
    let p = cache.fetch(
        &format!("{API}/collections?f=json"),
        "fields/ama/collections.json",
        Duration::from_secs(7 * 24 * 3600),
    )?;
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(p)?)?;
    v["collections"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["id"].as_str())
        .filter(|id| id.contains("invekos_schlaege_") && id.ends_with("_polygon"))
        .max_by_key(|id| {
            // invekos_schlaege_2025_2_polygon -> (2025, 2)
            let parts: Vec<u32> = id.split('_').filter_map(|s| s.parse().ok()).collect();
            (
                parts.first().copied().unwrap_or(0),
                parts.get(1).copied().unwrap_or(0),
            )
        })
        .map(str::to_string)
        .ok_or_else(|| anyhow::anyhow!("no INVEKOS Schläge collection"))
}

fn austria(cache: &Cache, bbox: &Bbox, proj: &Projection) -> anyhow::Result<(Vec<Field>, String)> {
    let coll = newest_collection(cache)?;
    let key = format!("{}_{bbox}_v1", coll.replace(':', "_")).replace(',', "_");
    if let Some(f) = cache.get_derived::<Vec<Field>>("fields", &key) {
        return Ok((f, coll));
    }
    let b = format!(
        "{:.5},{:.5},{:.5},{:.5}",
        bbox.min_lon, bbox.min_lat, bbox.max_lon, bbox.max_lat
    );
    let mut out = Vec::new();
    let mut offset = 0usize;
    loop {
        let url = format!("{API}/collections/{coll}/items?f=json&limit={PAGE}&startIndex={offset}&bbox={b}");
        let p = cache.fetch(
            &url,
            &format!(
                "fields/ama/{}/{}/{offset}.json",
                coll.replace(':', "_"),
                b.replace(',', "_")
            ),
            TTL,
        )?;
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(p)?)?;
        let feats = v["features"].as_array().cloned().unwrap_or_default();
        for f in &feats {
            let crop = Crop::from_ama(f["properties"]["snar_bezeichnung"].as_str().unwrap_or(""));
            let id = f["properties"]["geo_id"].as_i64().unwrap_or(0);
            let g = &f["geometry"];
            let polys: Vec<&serde_json::Value> = match g["type"].as_str() {
                Some("Polygon") => vec![&g["coordinates"]],
                Some("MultiPolygon") => g["coordinates"]
                    .as_array()
                    .map(|a| a.iter().collect())
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            for rings in polys {
                let rings: Vec<LineString<f64>> = rings
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|r| {
                        r.as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|c| {
                                let (lon, lat) = (c[0].as_f64()?, c[1].as_f64()?);
                                let q = proj.forward(LatLon { lat, lon });
                                Some(Coord { x: q.x, y: q.y })
                            })
                            .collect()
                    })
                    .collect();
                let mut it = rings.into_iter();
                if let Some(ext) = it.next().filter(|r| r.0.len() >= 4) {
                    out.push(Field {
                        id,
                        polygon: Polygon::new(ext, it.collect()),
                        crop,
                    });
                }
            }
        }
        // The server caps the page size: follow its "next" link (by offset).
        let has_next = v["links"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|l| l["rel"].as_str() == Some("next"));
        if feats.is_empty() || !has_next {
            break;
        }
        offset += feats.len();
    }
    out.sort_by_key(|f| f.id);
    if let Err(e) = cache.put_derived("fields", &key, &out) {
        tracing::warn!(error = %e, "could not cache field parcels");
    }
    Ok((out, coll))
}
