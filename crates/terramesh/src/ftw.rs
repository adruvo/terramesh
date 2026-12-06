//! Field boundaries anywhere on Earth from the Fields of The World global
//! predictions, 2nd edition (CC BY 4.0, ADR 0029): GeoParquet per UTM zone on
//! Source Cooperative, sorted in space, with a bounding box per row group. Only
//! the footer and the row groups over the area are read, by HTTP range
//! requests through the cache. The polygons are model predictions from
//! Sentinel-2 (10 m), not surveyed parcels, and carry no crop: they are used
//! where no surveyed register covers the area.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use geo::{Coord, LineString, Polygon};
use parquet::file::reader::{ChunkReader, FileReader, Length, SerializedFileReader};
use parquet::file::statistics::Statistics;
use parquet::record::Field as Value;
use parquet::schema::types::Type;
use tm_cache::Cache;
use tm_core::{Bbox, DataSource, LatLon, Projection};
use tm_mapdata::MapData;
use tm_mapdata::fields::{Crop, Field};

const BASE: &str = "https://data.source.coop/ftw/global-data-2e/vector";
const TTL: Duration = Duration::from_secs(180 * 24 * 3600);
/// Fields with a lower mean model probability (x 100) are dropped. 0: the
/// published extraction threshold (0.10) is enough; a higher one lost area and
/// matched boundaries against INVEKOS without gaining precision (ADR 0029).
const MIN_SCORE: i32 = 0;

pub struct Applied {
    pub fields: usize,
    pub year: u32,
    pub row_groups: usize,
}

pub fn credit() -> DataSource {
    tm_core::sources::get("ftw").credit()
}

/// A remote file read through the cache, one cached file per byte range.
/// Reads that stream from an offset (`get_read`) are served only from column
/// chunks fetched beforehand with [`Remote::prefetch`], never by a download to
/// the end of the multi-gigabyte file.
struct Remote {
    cache: Cache,
    url: String,
    key: String,
    size: u64,
    blocks: std::sync::Mutex<Vec<(u64, Bytes)>>,
}

impl Remote {
    fn prefetch(&self, start: u64, len: u64) -> parquet::errors::Result<()> {
        let b = self.fetch(start, len as usize)?;
        self.blocks.lock().expect("lock").push((start, b));
        Ok(())
    }

    fn clear(&self) {
        self.blocks.lock().expect("lock").clear();
    }

    /// The prefetched bytes from `start` to the end of their block.
    fn cached(&self, start: u64, len: Option<usize>) -> Option<Bytes> {
        let blocks = self.blocks.lock().expect("lock");
        let (s, b) = blocks
            .iter()
            .find(|(s, b)| start >= *s && start < *s + b.len() as u64)?;
        let from = (start - s) as usize;
        let to = len.map_or(b.len(), |l| from + l);
        (to <= b.len()).then(|| b.slice(from..to))
    }

    fn fetch(&self, start: u64, length: usize) -> parquet::errors::Result<Bytes> {
        let rel = format!("{}/r{start}_{length}.bin", self.key);
        self.cache
            .fetch_range_with(&self.url, start, length as u64, &rel, TTL, &[])
            .map(Bytes::from)
            .map_err(|e| parquet::errors::ParquetError::External(Box::new(e)))
    }
}

/// Shared handle, so the row-group loop can prefetch into the reader's source.
struct Shared(Arc<Remote>);

impl Length for Shared {
    fn len(&self) -> u64 {
        self.0.size
    }
}

impl ChunkReader for Shared {
    type T = bytes::buf::Reader<Bytes>;

    fn get_read(&self, start: u64) -> parquet::errors::Result<Self::T> {
        use bytes::Buf;
        if let Some(b) = self.0.cached(start, None) {
            return Ok(b.reader());
        }
        // The footer is read this way: allowed near the end of the file only.
        let rest = self.0.size.saturating_sub(start);
        if rest <= 1 << 24 {
            return Ok(self.0.fetch(start, rest as usize)?.reader());
        }
        Err(parquet::errors::ParquetError::General(format!(
            "read at {start} outside the prefetched column chunks"
        )))
    }

    fn get_bytes(&self, start: u64, length: usize) -> parquet::errors::Result<Bytes> {
        match self.0.cached(start, Some(length)) {
            Some(b) => Ok(b),
            None => self.0.fetch(start, length),
        }
    }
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

/// Polygons of a little-endian or big-endian WKB Polygon or MultiPolygon, as
/// rings of (lon, lat).
/// Rings of one polygon, (lon, lat).
type Rings = Vec<Vec<(f64, f64)>>;

fn wkb_polygons(b: &[u8]) -> Option<Vec<Rings>> {
    struct R<'a> {
        b: &'a [u8],
        p: usize,
        le: bool,
    }
    impl R<'_> {
        fn u8(&mut self) -> Option<u8> {
            let v = *self.b.get(self.p)?;
            self.p += 1;
            Some(v)
        }
        fn u32(&mut self) -> Option<u32> {
            let s: [u8; 4] = self.b.get(self.p..self.p + 4)?.try_into().ok()?;
            self.p += 4;
            Some(if self.le {
                u32::from_le_bytes(s)
            } else {
                u32::from_be_bytes(s)
            })
        }
        fn f64(&mut self) -> Option<f64> {
            let s: [u8; 8] = self.b.get(self.p..self.p + 8)?.try_into().ok()?;
            self.p += 8;
            Some(if self.le {
                f64::from_le_bytes(s)
            } else {
                f64::from_be_bytes(s)
            })
        }
        fn header(&mut self) -> Option<u32> {
            self.le = self.u8()? == 1;
            Some(self.u32()? % 1000)
        }
        fn polygon(&mut self) -> Option<Rings> {
            let n = self.u32()? as usize;
            (0..n)
                .map(|_| {
                    let m = self.u32()? as usize;
                    (0..m).map(|_| Some((self.f64()?, self.f64()?))).collect()
                })
                .collect()
        }
    }
    let mut r = R { b, p: 0, le: true };
    match r.header()? {
        3 => Some(vec![r.polygon()?]),
        6 => {
            let n = r.u32()? as usize;
            (0..n)
                .map(|_| {
                    (r.header()? == 3).then_some(())?;
                    r.polygon()
                })
                .collect()
        }
        _ => None,
    }
}

fn stat(s: Option<&Statistics>, max: bool) -> Option<f64> {
    match s? {
        Statistics::Double(v) => if max { v.max_opt() } else { v.min_opt() }.copied(),
        Statistics::Float(v) => if max { v.max_opt() } else { v.min_opt() }.map(|&x| f64::from(x)),
        _ => None,
    }
}

/// Field polygons of one zone file over `bbox`: (id hash, rings in lon/lat), and
/// the number of row groups read.
fn read_zone(cache: &Cache, year: u32, zone: u32, bbox: &Bbox) -> anyhow::Result<(Vec<(i64, Rings)>, usize)> {
    let size = zone_size(cache, year, zone)?;
    let remote = Remote {
        cache: cache.clone(),
        url: format!("{BASE}/{year}/zone={zone}/utm{zone:02}.parquet"),
        key: format!("fields/ftw/{year}/z{zone:02}"),
        size,
        blocks: Default::default(),
    };
    let remote = Arc::new(remote);
    let reader = SerializedFileReader::new(Shared(Arc::clone(&remote)))?;
    let meta = reader.metadata();
    let schema = meta.file_metadata().schema_descr();
    let col = |name: &str| (0..schema.num_columns()).find(|&i| schema.column(i).path().string() == name);
    let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
        col("bbox.xmin"),
        col("bbox.ymin"),
        col("bbox.xmax"),
        col("bbox.ymax"),
    ) else {
        anyhow::bail!("FTW file without bbox columns");
    };
    let wanted: Vec<Arc<Type>> = schema
        .root_schema()
        .get_fields()
        .iter()
        .filter(|f| matches!(f.name(), "id" | "geometry" | "bbox" | "score"))
        .cloned()
        .collect();
    let projection = Type::group_type_builder("schema").with_fields(wanted).build()?;
    let mut out = Vec::new();
    let mut groups = 0;
    for i in 0..meta.num_row_groups() {
        let rg = meta.row_group(i);
        let s = |c: usize, max: bool| stat(rg.column(c).statistics(), max);
        let hit = (|| {
            Some(
                s(x0, false)? < bbox.max_lon
                    && s(x1, true)? > bbox.min_lon
                    && s(y0, false)? < bbox.max_lat
                    && s(y1, true)? > bbox.min_lat,
            )
        })()
        .unwrap_or(true);
        if !hit {
            continue;
        }
        groups += 1;
        // One request for the row group's projected column chunks (they are
        // adjacent: id, collection, geometry, bbox ... score).
        let cols: Vec<(u64, u64)> = (0..rg.num_columns())
            .filter(|&c| {
                let p = rg.column(c).column_path().string();
                ["id", "geometry", "bbox", "score"]
                    .iter()
                    .any(|w| p == *w || p.starts_with(&format!("{w}.")))
            })
            .map(|c| rg.column(c).byte_range())
            .collect();
        let first = cols.iter().map(|c| c.0).min().unwrap_or(0);
        let last = cols.iter().map(|c| c.0 + c.1).max().unwrap_or(0);
        remote.clear();
        remote.prefetch(first, last - first)?;
        let group = reader.get_row_group(i)?;
        let rows = group.get_row_iter(Some(projection.clone()))?;
        for row in rows {
            let row = row?;
            let (mut id, mut geom, mut score, mut b) = (None, None, 100, None);
            for (name, v) in row.get_column_iter() {
                match (name.as_str(), v) {
                    ("id", Value::Str(s)) => id = Some(s.clone()),
                    ("geometry", Value::Bytes(g)) => geom = Some(g.data().to_vec()),
                    ("score", Value::UByte(s)) => score = i32::from(*s),
                    ("score", Value::Int(s)) => score = *s,
                    ("bbox", Value::Group(g)) => {
                        let f: Vec<f64> = g
                            .get_column_iter()
                            .filter_map(|(_, v)| match v {
                                Value::Double(d) => Some(*d),
                                Value::Float(d) => Some(f64::from(*d)),
                                _ => None,
                            })
                            .collect();
                        b = (f.len() == 4).then(|| [f[0], f[1], f[2], f[3]]);
                    }
                    _ => {}
                }
            }
            if score < MIN_SCORE {
                continue;
            }
            if let Some([a, c, d, e]) = b
                && (a > bbox.max_lon || d < bbox.min_lon || c > bbox.max_lat || e < bbox.min_lat)
            {
                continue;
            }
            let Some(polys) = geom.as_deref().and_then(wkb_polygons) else {
                continue;
            };
            let h = tm_cache::key(&[id.unwrap_or_default().as_bytes()]);
            let id = i64::from_str_radix(&h[..15], 16).unwrap_or(0);
            for p in polys {
                out.push((id, p));
            }
        }
    }
    Ok((out, groups))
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
    fn wkb_polygon_and_multipolygon() {
        let ring = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 0.0)];
        let mut p = vec![1u8];
        p.extend(3u32.to_le_bytes());
        p.extend(1u32.to_le_bytes());
        p.extend(4u32.to_le_bytes());
        for (x, y) in ring {
            p.extend(f64::to_le_bytes(x));
            p.extend(f64::to_le_bytes(y));
        }
        assert_eq!(wkb_polygons(&p).unwrap(), vec![vec![ring.to_vec()]]);
        let mut m = vec![1u8];
        m.extend(6u32.to_le_bytes());
        m.extend(2u32.to_le_bytes());
        m.extend(&p);
        m.extend(&p);
        assert_eq!(wkb_polygons(&m).unwrap().len(), 2);
        assert!(wkb_polygons(&[1, 1, 0, 0, 0]).is_none());
    }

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
