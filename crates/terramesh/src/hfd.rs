//! Surveyed field parcels with crops across Europe from the Fields of The World
//! harmonized field data (plan-coverage.md M30, ADR 0031): one fiboa GeoParquet
//! per national or state register on Source Cooperative, crops as HCAT names.
//! The registry lists the collections whose licence allows a redistributed
//! derived level (CC0, CC BY 4.0, dl-de) and whose CRS is supported; the newest
//! edition is read by HTTP range requests over the area (`geoparquet`).

use std::time::Duration;

use geo::{Coord, LineString, Polygon};
use tm_cache::Cache;
use tm_core::{Bbox, DataSource, LatLon, Projection};
use tm_elevation::surface::Crs;
use tm_mapdata::MapData;
use tm_mapdata::fields::{Crop, Field};

const BASE: &str = "https://data.source.coop/ftw/harmonized-field-data";
const TTL: Duration = Duration::from_secs(180 * 24 * 3600);
const INDEX_TTL: Duration = Duration::from_secs(30 * 24 * 3600);
/// Registry ids are `hfd-<collection>`.
const PREFIX: &str = "hfd-";

pub struct Applied {
    pub source: &'static str,
    pub fields: usize,
    pub row_groups: usize,
}

pub fn credit(id: &str) -> DataSource {
    tm_core::sources::get(id).credit()
}

/// Load the parcels of the first registered collection with fields over the area.
pub fn apply(map: &mut MapData, cache: &Cache, bbox: &Bbox, proj: &Projection) -> Option<Applied> {
    for src in tm_core::sources::for_area(tm_core::sources::Kind::Fields, bbox) {
        let Some(coll) = src.id.strip_prefix(PREFIX) else {
            continue;
        };
        match load(cache, coll, bbox, proj) {
            Ok((fields, row_groups)) if !fields.is_empty() => {
                let n = fields.len();
                map.fields = fields;
                return Some(Applied {
                    source: src.id,
                    fields: n,
                    row_groups,
                });
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(source = src.id, error = %e, "field register unavailable"),
        }
    }
    None
}

fn load(cache: &Cache, coll: &str, bbox: &Bbox, proj: &Projection) -> anyhow::Result<(Vec<Field>, usize)> {
    let p = cache.fetch(
        &format!("{BASE}/{coll}/collection.json"),
        &format!("fields/hfd/{coll}/collection.json"),
        INDEX_TTL,
    )?;
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(p)?)?;
    let data = &v["assets"]["data"];
    let href = data["href"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("no data asset"))?;
    let size = data["file:size"]
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("no file size"))?;
    let epsg: u32 = data["proj:code"]
        .as_str()
        .and_then(|c| c.strip_prefix("EPSG:"))
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| anyhow::anyhow!("no EPSG code"))?;
    let crs = Crs::from_epsg(epsg).ok_or_else(|| anyhow::anyhow!("EPSG:{epsg} not supported"))?;
    let key = format!("hfd_{coll}_{size}_{bbox}_v1").replace([',', ':'], "_");
    if let Some(got) = cache.get_derived::<(Vec<Field>, usize)>("fields", &key) {
        return Ok(got);
    }
    // The area in the file's CRS.
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for (lon, lat) in [
        (bbox.min_lon, bbox.min_lat),
        (bbox.max_lon, bbox.min_lat),
        (bbox.min_lon, bbox.max_lat),
        (bbox.max_lon, bbox.max_lat),
    ] {
        let (x, y) = crs.forward(lon, lat);
        b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }
    let url = format!("{BASE}/{coll}/{}", href.trim_start_matches("./"));
    let (features, groups) = crate::geoparquet::read(
        cache,
        &url,
        &format!("fields/hfd/{coll}/{size}"),
        size,
        TTL,
        b,
        Some("hcat:name"),
    )?;
    let affine = crate::lod2::Affine::fit(bbox, crs, proj);
    let to_local = |x: f64, y: f64| -> Coord<f64> {
        if crs == Crs::Geographic {
            let q = proj.forward(LatLon { lat: y, lon: x });
            Coord { x: q.x, y: q.y }
        } else {
            let (u, v) = affine.apply(x, y);
            Coord { x: u, y: v }
        }
    };
    let mut out = Vec::new();
    for f in features {
        let crop = f.extra.as_deref().map_or(Crop::Other, Crop::from_hcat);
        for rings in f.polygons {
            let mut it = rings.into_iter().map(|r| {
                r.into_iter()
                    .map(|(x, y)| to_local(x, y))
                    .collect::<LineString<f64>>()
            });
            if let Some(ext) = it.next().filter(|r| r.0.len() >= 4) {
                out.push(Field {
                    id: f.id,
                    polygon: Polygon::new(ext, it.collect()),
                    crop,
                    colour: None,
                });
            }
        }
    }
    out.sort_by_key(|f| f.id);
    if let Err(e) = cache.put_derived("fields", &key, &(&out, groups)) {
        tracing::warn!(error = %e, "could not cache field parcels");
    }
    Ok((out, groups))
}
