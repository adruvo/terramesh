//! Reading the features of a remote GeoParquet file over an area: only the footer
//! and the row groups whose bounding-box statistics meet the area are fetched,
//! by HTTP range requests through the cache (ADR 0029). Used for the Fields of
//! The World predictions and the harmonized field registers.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use parquet::file::reader::{ChunkReader, FileReader, Length, SerializedFileReader};
use parquet::file::statistics::Statistics;
use parquet::record::Field as Value;
use parquet::schema::types::Type;
use tm_cache::Cache;

/// A remote file read through the cache, one cached file per byte range.
/// Reads that stream from an offset (`get_read`) are served only from column
/// chunks fetched beforehand with [`Remote::prefetch`], never by a download to
/// the end of the multi-gigabyte file.
struct Remote {
    ttl: Duration,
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
            .fetch_range_with(&self.url, start, length as u64, &rel, self.ttl, &[])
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

/// Rings of one polygon, (x, y) in the file's CRS.
pub type Rings = Vec<Vec<(f64, f64)>>;

/// Polygons of a little-endian or big-endian WKB Polygon or MultiPolygon.
pub fn wkb_polygons(b: &[u8]) -> Option<Vec<Rings>> {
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

/// One feature: an id hashed to an integer, its polygons, and the text of the
/// requested extra column (e.g. a crop name).
pub struct Feature {
    pub id: i64,
    pub polygons: Vec<Rings>,
    pub extra: Option<String>,
}

/// Features of the file at `url` (`size` bytes) whose bbox meets `b` = (xmin, ymin,
/// xmax, ymax) in the file's CRS, and the number of row groups read. The file needs
/// `id`, `geometry` (WKB) and a `bbox` struct column; `extra` names a text column
/// to return. Byte ranges are cached under `key`.
pub fn read(
    cache: &Cache,
    url: &str,
    key: &str,
    size: u64,
    ttl: Duration,
    b: [f64; 4],
    extra: Option<&str>,
) -> anyhow::Result<(Vec<Feature>, usize)> {
    let remote = Arc::new(Remote {
        ttl,
        cache: cache.clone(),
        url: url.to_string(),
        key: key.to_string(),
        size,
        blocks: Default::default(),
    });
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
        anyhow::bail!("GeoParquet file without bbox columns");
    };
    let names: Vec<&str> = ["id", "geometry", "bbox"].into_iter().chain(extra).collect();
    let wanted: Vec<Arc<Type>> = schema
        .root_schema()
        .get_fields()
        .iter()
        .filter(|f| names.contains(&f.name()))
        .cloned()
        .collect();
    let projection = Type::group_type_builder("schema").with_fields(wanted).build()?;
    let mut out = Vec::new();
    let mut groups = 0;
    for i in 0..meta.num_row_groups() {
        let rg = meta.row_group(i);
        let s = |c: usize, max: bool| stat(rg.column(c).statistics(), max);
        let hit = (|| {
            Some(s(x0, false)? < b[2] && s(x1, true)? > b[0] && s(y0, false)? < b[3] && s(y1, true)? > b[1])
        })()
        .unwrap_or(true);
        if !hit {
            continue;
        }
        groups += 1;
        // One request spanning the row group's wanted column chunks.
        let cols: Vec<(u64, u64)> = (0..rg.num_columns())
            .filter(|&c| {
                let p = rg.column(c).column_path().string();
                names.iter().any(|w| p == *w || p.starts_with(&format!("{w}.")))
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
            let (mut id, mut geom, mut bb, mut text) = (String::new(), None, None, None);
            for (name, v) in row.get_column_iter() {
                match (name.as_str(), v) {
                    ("id", Value::Str(s)) => id = s.clone(),
                    ("id", Value::Long(n)) => id = n.to_string(),
                    ("id", Value::Int(n)) => id = n.to_string(),
                    ("id", Value::ULong(n)) => id = n.to_string(),
                    ("geometry", Value::Bytes(g)) => geom = Some(g.data().to_vec()),
                    ("bbox", Value::Group(g)) => {
                        let f: Vec<f64> = g
                            .get_column_iter()
                            .filter_map(|(_, v)| match v {
                                Value::Double(d) => Some(*d),
                                Value::Float(d) => Some(f64::from(*d)),
                                _ => None,
                            })
                            .collect();
                        bb = (f.len() == 4).then(|| [f[0], f[1], f[2], f[3]]);
                    }
                    (n, Value::Str(s)) if Some(n) == extra => text = Some(s.clone()),
                    _ => {}
                }
            }
            if let Some([a, c, d, e]) = bb
                && (a > b[2] || d < b[0] || c > b[3] || e < b[1])
            {
                continue;
            }
            let Some(polygons) = geom.as_deref().and_then(wkb_polygons) else {
                continue;
            };
            let h = tm_cache::key(&[id.as_bytes()]);
            out.push(Feature {
                id: i64::from_str_radix(&h[..15], 16).unwrap_or(0),
                polygons,
                extra: text,
            });
        }
    }
    Ok((out, groups))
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
}
