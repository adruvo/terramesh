//! Field boundaries anywhere on Earth from the Fields of The World global
//! predictions, 2nd edition (CC BY 4.0, ADR 0029): GeoParquet per UTM zone on
//! Source Cooperative, sorted in space, with a bounding box per row group. Only
//! the footer and the row groups over the area are read, by HTTP range
//! requests through the cache. The polygons are model predictions from
//! Sentinel-2 (10 m), not surveyed parcels, and carry no crop: they are used
//! where no surveyed register covers the area.

use std::time::Duration;

use geo::{Coord, LineString, Polygon};
use tm_cache::Cache;

use crate::geoparquet::Rings;
use tm_core::{Bbox, DataSource, LatLon, Projection};
use tm_mapdata::MapData;
use tm_mapdata::fields::{Crop, Field};

const BASE: &str = "https://data.source.coop/ftw/global-data-2e/vector";
const TTL: Duration = Duration::from_secs(180 * 24 * 3600);
// No score filter: the published extraction threshold (0.10) is enough; a
// higher one lost area and matched boundaries against INVEKOS without gaining
// precision (ADR 0029).

pub struct Applied {
    pub fields: usize,
    pub year: u32,
    pub row_groups: usize,
}

pub fn credit() -> DataSource {
    tm_core::sources::get("ftw").credit()
}

/// UTM zones (1-60) the box touches.
fn zones(b: &Bbox) -> std::ops::RangeInclusive<u32> {
    let z = |lon: f64| (((lon + 180.0) / 6.0).floor() as i64 + 1).clamp(1, 60) as u32;
    z(b.min_lon)..=z(b.max_lon)
}

/// The newest year collection in the vector catalog.
fn newest_year(cache: &Cache) -> anyhow::Result<u32> {
    let p = cache.fetch(
        &format!("{BASE}/catalog.json"),
        "fields/ftw/catalog.json",
        Duration::from_secs(30 * 24 * 3600),
    )?;
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(p)?)?;
    v["links"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|l| l["rel"].as_str() == Some("child"))
        .filter_map(|l| l["href"].as_str()?.split('/').nth(1)?.parse().ok())
        .max()
        .ok_or_else(|| anyhow::anyhow!("no year in the FTW catalog"))
}

/// Size in bytes of one zone file, from its STAC item.
fn zone_size(cache: &Cache, year: u32, zone: u32) -> anyhow::Result<u64> {
    let p = cache.fetch(
        &format!("{BASE}/{year}/utm{zone:02}/utm{zone:02}.json"),
        &format!("fields/ftw/{year}/utm{zone:02}.json"),
        TTL,
    )?;
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(p)?)?;
    v["assets"]["data"]["file:size"]
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("no file size for zone {zone}"))
}

/// Field polygons of one zone file over `bbox`: (id hash, rings in lon/lat), and
/// the number of row groups read.
fn read_zone(cache: &Cache, year: u32, zone: u32, bbox: &Bbox) -> anyhow::Result<(Vec<(i64, Rings)>, usize)> {
    let size = zone_size(cache, year, zone)?;
    let (features, groups) = crate::geoparquet::read(
        cache,
        &format!("{BASE}/{year}/zone={zone}/utm{zone:02}.parquet"),
        &format!("fields/ftw/{year}/z{zone:02}"),
        size,
        TTL,
        [bbox.min_lon, bbox.min_lat, bbox.max_lon, bbox.max_lat],
        None,
    )?;
    Ok((
        features
            .into_iter()
            .flat_map(|f| f.polygons.into_iter().map(move |p| (f.id, p)))
            .collect(),
        groups,
    ))
}

/// Load predicted field boundaries over the area into `map.fields` (crop
/// unknown). `None` when nothing covers the area or the service fails.
pub fn apply(map: &mut MapData, cache: &Cache, bbox: &Bbox, proj: &Projection) -> Option<Applied> {
    match load(cache, bbox, proj) {
        Ok((fields, year, row_groups)) => {
            let n = fields.len();
            map.fields = fields;
            (n > 0).then_some(Applied {
                fields: n,
                year,
                row_groups,
            })
        }
        Err(e) => {
            tracing::warn!(error = %e, "predicted field boundaries unavailable");
            None
        }
    }
}

fn load(cache: &Cache, bbox: &Bbox, proj: &Projection) -> anyhow::Result<(Vec<Field>, u32, usize)> {
    let year = newest_year(cache)?;
    let key = format!("ftw_{year}_{bbox}_v1").replace([',', ':'], "_");
    if let Some((f, g)) = cache.get_derived::<(Vec<Field>, usize)>("fields", &key) {
        return Ok((f, year, g));
    }
    let mut out = Vec::new();
    let mut groups = 0;
    for zone in zones(bbox) {
        let (polys, g) = read_zone(cache, year, zone, bbox)?;
        groups += g;
        for (id, rings) in polys {
            let mut it = rings.into_iter().map(|r| {
                r.into_iter()
                    .map(|(lon, lat)| {
                        let q = proj.forward(LatLon { lat, lon });
                        Coord { x: q.x, y: q.y }
                    })
                    .collect::<LineString<f64>>()
            });
            if let Some(ext) = it.next().filter(|r| r.0.len() >= 4) {
                out.push(Field {
                    id,
                    polygon: Polygon::new(ext, it.collect()),
                    crop: Crop::Unknown,
                    colour: None,
                });
            }
        }
    }
    out.sort_by_key(|f| f.id);
    out.dedup_by_key(|f| f.id);
    if let Err(e) = cache.put_derived("fields", &key, &(&out, groups)) {
        tracing::warn!(error = %e, "could not cache predicted fields");
    }
    Ok((out, year, groups))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_of_boxes() {
        let b = |a, c| Bbox {
            min_lon: a,
            min_lat: 48.0,
            max_lon: c,
            max_lat: 48.1,
        };
        assert_eq!(zones(&b(15.1, 15.2)), 33..=33);
        assert_eq!(zones(&b(17.9, 18.1)), 33..=34);
        assert_eq!(zones(&b(-180.0, -179.9)), 1..=1);
    }
}
