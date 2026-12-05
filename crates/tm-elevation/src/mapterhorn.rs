//! Mapterhorn terrain tiles (<https://mapterhorn.com>): Copernicus GLO-30
//! everywhere plus national terrain models (often 1 m LiDAR) where countries
//! publish them, as Terrarium-encoded lossless WebP, 512 px, Web Mercator.
//!
//! - Zoom: the coarsest zoom whose pixels are at most the terrain spacing,
//!   capped by the highest zoom Mapterhorn has for the area
//!   (`download_urls.json`). A missing tile falls back to its parent.
//! - Credits: `coverage-index.pmtiles` holds, per zoom-12 tile, the sources
//!   used there with name, producer, licence and website (ADR 0014).

use std::collections::BTreeMap;
use std::io::Read;
use std::time::Duration;

use rayon::prelude::*;
use serde::Deserialize;
use tm_cache::{Cache, CacheError};
use tm_core::{Bbox, DataSource};

use crate::{ElevationError, Result};

const TILES: &str = "https://tiles.mapterhorn.com";
const DOWNLOAD: &str = "https://download.mapterhorn.com";
/// Tiles and indexes change rarely; refresh them monthly.
const TTL: Duration = Duration::from_secs(30 * 24 * 3600);
const TILE_PX: usize = 512;
/// Zoom of the coverage index and of the global (GLO-30) data.
const INDEX_ZOOM: u8 = 12;
/// More tiles than this lowers the zoom (about 13 MB of tiles at 50 kB each).
const MAX_TILES: usize = 256;

/// A mosaic of tiles at one zoom. Pixel `(c, r)` has its centre at global
/// pixel `(px0 + c + 0.5, py0 + r + 0.5)`.
#[derive(Debug, Clone)]
pub struct MercRaster {
    pub zoom: u8,
    pub px0: f64,
    pub py0: f64,
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

fn world_px(zoom: u8) -> f64 {
    (TILE_PX as f64) * f64::from(1u32 << zoom)
}

/// Global pixel position of lon/lat at `zoom`.
pub fn lonlat_to_px(lon: f64, lat: f64, zoom: u8) -> (f64, f64) {
    let n = world_px(zoom);
    let x = (lon + 180.0) / 360.0 * n;
    let y = (1.0 - lat.to_radians().tan().asinh() / std::f64::consts::PI) / 2.0 * n;
    (x, y)
}

impl MercRaster {
    fn cell(&self, lon: f64, lat: f64) -> (f64, f64) {
        let (x, y) = lonlat_to_px(lon, lat, self.zoom);
        (x - self.px0 - 0.5, y - self.py0 - 0.5)
    }

    pub fn covers(&self, lon: f64, lat: f64) -> bool {
        let (c, r) = self.cell(lon, lat);
        c >= -0.5 && r >= -0.5 && c <= self.width as f64 - 0.5 && r <= self.height as f64 - 0.5
    }

    /// Bilinear value at lon/lat; NaN where any neighbour is missing.
    pub fn sample(&self, lon: f64, lat: f64) -> f32 {
        let (c, r) = self.cell(lon, lat);
        let c = c.clamp(0.0, (self.width - 1) as f64);
        let r = r.clamp(0.0, (self.height - 1) as f64);
        let (c0, r0) = (c.floor() as usize, r.floor() as usize);
        let (c1, r1) = ((c0 + 1).min(self.width - 1), (r0 + 1).min(self.height - 1));
        let (tx, ty) = ((c - c0 as f64) as f32, (r - r0 as f64) as f32);
        let v = |c: usize, r: usize| self.data[r * self.width + c];
        let a = v(c0, r0) * (1.0 - tx) + v(c1, r0) * tx;
        let b = v(c0, r1) * (1.0 - tx) + v(c1, r1) * tx;
        a * (1.0 - ty) + b * ty
    }
}

/// What Mapterhorn provides for an area.
pub struct Loaded {
    pub raster: MercRaster,
    pub sources: Vec<DataSource>,
    /// Finest source resolution in metres (30 = only Copernicus GLO-30, a surface model).
    pub finest_m: f64,
}

/// Load the area `window` (lon/lat) at about `spacing_m` metres per pixel.
pub fn load(cache: &Cache, window: &Bbox, spacing_m: f64) -> Result<Loaded> {
    let meta = coverage(cache, window)?;
    let finest_m = meta.values().map(|m| m.resolution).fold(f64::MAX, f64::min);
    let lat = window.center().lat;
    let max_zoom = max_zoom(cache, window).unwrap_or(INDEX_ZOOM);
    // Metres per pixel at zoom 0 at this latitude.
    let m0 = 40_075_016.686 * lat.to_radians().cos() / TILE_PX as f64;
    let mut zoom = ((m0 / spacing_m).log2().ceil().max(0.0) as u8).min(max_zoom);
    // Never finer than the data: 30 m data gains nothing above zoom 12.
    if finest_m >= 10.0 {
        zoom = zoom.min(INDEX_ZOOM);
    }
    let tiles = loop {
        let t = tile_range(window, zoom);
        if t.len() <= MAX_TILES || zoom == 0 {
            break t;
        }
        zoom -= 1;
    };
    tracing::info!(zoom, tiles = tiles.len(), finest_m, "mapterhorn tiles");
    let decoded: Vec<((u32, u32), Vec<f32>)> = tiles
        .par_iter()
        .map(|&(x, y)| tile_or_parent(cache, zoom, x, y).map(|d| ((x, y), d)))
        .collect::<Result<_>>()?;
    let (x0, y0) = (
        tiles.iter().map(|t| t.0).min().expect("tiles"),
        tiles.iter().map(|t| t.1).min().expect("tiles"),
    );
    let (x1, y1) = (
        tiles.iter().map(|t| t.0).max().expect("tiles"),
        tiles.iter().map(|t| t.1).max().expect("tiles"),
    );
    let (w, h) = ((x1 - x0 + 1) as usize * TILE_PX, (y1 - y0 + 1) as usize * TILE_PX);
    let mut data = vec![f32::NAN; w * h];
    for ((x, y), d) in decoded {
        let (ox, oy) = ((x - x0) as usize * TILE_PX, (y - y0) as usize * TILE_PX);
        for r in 0..TILE_PX {
            data[(oy + r) * w + ox..][..TILE_PX].copy_from_slice(&d[r * TILE_PX..][..TILE_PX]);
        }
    }
    let raster = MercRaster {
        zoom,
        px0: f64::from(x0) * TILE_PX as f64,
        py0: f64::from(y0) * TILE_PX as f64,
        width: w,
        height: h,
        data,
    };
    let sources = meta
        .into_values()
        .map(|m| DataSource::Other {
            name: format!("Elevation: {}", m.name),
            attribution: format!("© {}, {} ({}), via Mapterhorn", m.producer, m.license, m.website),
        })
        .collect();
    Ok(Loaded {
        raster,
        sources,
        finest_m,
    })
}

fn tile_range(window: &Bbox, zoom: u8) -> Vec<(u32, u32)> {
    let n = 1u32 << zoom;
    let t = |lon: f64, lat: f64| {
        let (x, y) = lonlat_to_px(lon, lat, zoom);
        let c = |v: f64| ((v / TILE_PX as f64).floor().max(0.0) as u32).min(n - 1);
        (c(x), c(y))
    };
    let (xa, ya) = t(window.min_lon, window.max_lat);
    let (xb, yb) = t(window.max_lon, window.min_lat);
    (ya..=yb).flat_map(|y| (xa..=xb).map(move |x| (x, y))).collect()
}

/// Heights of tile `(x, y)` at `zoom`, upsampled from the nearest existing parent if missing.
fn tile_or_parent(cache: &Cache, zoom: u8, x: u32, y: u32) -> Result<Vec<f32>> {
    for up in 0..=zoom {
        let (z, px, py) = (zoom - up, x >> up, y >> up);
        let url = format!("{TILES}/{z}/{px}/{py}.webp");
        match cache.fetch(&url, &format!("dem/mapterhorn/{z}/{px}/{py}.webp"), TTL) {
            Ok(path) => {
                let bytes =
                    std::fs::read(&path).map_err(|e| ElevationError::Io(path.display().to_string(), e))?;
                let full = decode_terrarium(&bytes)?;
                if up == 0 {
                    return Ok(full);
                }
                // The quarter (or smaller part) of the parent that covers this tile, nearest neighbour.
                let f = 1usize << up;
                let size = TILE_PX / f;
                let (ox, oy) = ((x as usize % f) * size, (y as usize % f) * size);
                return Ok((0..TILE_PX * TILE_PX)
                    .map(|i| {
                        let (c, r) = (i % TILE_PX, i / TILE_PX);
                        full[(oy + r * size / TILE_PX) * TILE_PX + ox + c * size / TILE_PX]
                    })
                    .collect());
            }
            Err(CacheError::NotFound(_)) => continue,
            Err(e) => return Err(ElevationError::Download(e.to_string())),
        }
    }
    Ok(vec![f32::NAN; TILE_PX * TILE_PX])
}

/// Terrarium: height = R * 256 + G + B / 256 - 32768 metres.
pub fn decode_terrarium(webp: &[u8]) -> Result<Vec<f32>> {
    let mut dec = image_webp::WebPDecoder::new(std::io::Cursor::new(webp))
        .map_err(|e| ElevationError::Format(format!("webp: {e}")))?;
    let (w, h) = dec.dimensions();
    if (w as usize, h as usize) != (TILE_PX, TILE_PX) {
        return Err(ElevationError::Format(format!(
            "tile is {w}x{h}, expected {TILE_PX}"
        )));
    }
    let bpp = if dec.has_alpha() { 4 } else { 3 };
    let mut buf = vec![0u8; w as usize * h as usize * bpp];
    dec.read_image(&mut buf)
        .map_err(|e| ElevationError::Format(format!("webp: {e}")))?;
    Ok(buf
        .chunks_exact(bpp)
        .map(|p| f32::from(p[0]) * 256.0 + f32::from(p[1]) + f32::from(p[2]) / 256.0 - 32768.0)
        .collect())
}

#[derive(Debug, Deserialize)]
struct DownloadIndex {
    items: Vec<DownloadItem>,
}

#[derive(Debug, Deserialize)]
struct DownloadItem {
    min_lon: f64,
    min_lat: f64,
    max_lon: f64,
    max_lat: f64,
    min_zoom: u8,
    max_zoom: u8,
}

/// Highest zoom available at the window's centre (from the PMTiles download index).
fn max_zoom(cache: &Cache, window: &Bbox) -> Option<u8> {
    let path = cache
        .fetch(
            &format!("{DOWNLOAD}/download_urls.json"),
            "dem/mapterhorn/download_urls.json",
            TTL,
        )
        .ok()?;
    let idx: DownloadIndex = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let c = window.center();
    idx.items
        .iter()
        .filter(|i| i.min_lon <= c.lon && c.lon <= i.max_lon && i.min_lat <= c.lat && c.lat <= i.max_lat)
        .filter(|i| i.min_zoom > 0)
        .map(|i| i.max_zoom)
        .max()
}

#[derive(Debug, Clone, Deserialize)]
pub struct SourceMeta {
    pub name: String,
    pub website: String,
    pub license: String,
    pub producer: String,
    pub resolution: f64,
}

/// Sources used in the zoom-12 tiles over `window`, by source id.
fn coverage(cache: &Cache, window: &Bbox) -> Result<BTreeMap<String, SourceMeta>> {
    let path = cache
        .fetch(
            &format!("{DOWNLOAD}/coverage-index.pmtiles"),
            "dem/mapterhorn/coverage-index.pmtiles",
            TTL,
        )
        .map_err(|e| ElevationError::Download(e.to_string()))?;
    let bytes = std::fs::read(&path).map_err(|e| ElevationError::Io(path.display().to_string(), e))?;
    let pm = Pmtiles::new(&bytes)?;
    let mut out = BTreeMap::new();
    for (x, y) in tile_range(window, INDEX_ZOOM) {
        if let Some(t) = pm.get(INDEX_ZOOM, x, y)? {
            let m: BTreeMap<String, SourceMeta> = serde_json::from_slice(&t)
                .map_err(|e| ElevationError::Format(format!("coverage index: {e}")))?;
            out.extend(m);
        }
    }
    if out.is_empty() {
        return Err(ElevationError::Format(
            "no Mapterhorn coverage for this area".into(),
        ));
    }
    Ok(out)
}

/// Minimal reader of a PMTiles v3 archive held in memory.
struct Pmtiles<'a> {
    b: &'a [u8],
    root: (usize, usize),
    leaves: usize,
    data: usize,
    gzip_dirs: bool,
    gzip_tiles: bool,
}

fn u64_at(b: &[u8], o: usize) -> usize {
    u64::from_le_bytes(b[o..o + 8].try_into().expect("8 bytes")) as usize
}

impl<'a> Pmtiles<'a> {
    fn new(b: &'a [u8]) -> Result<Self> {
        if b.len() < 127 || &b[..7] != b"PMTiles" || b[7] != 3 {
            return Err(ElevationError::Format("not a PMTiles v3 archive".into()));
        }
        Ok(Self {
            b,
            root: (u64_at(b, 8), u64_at(b, 16)),
            leaves: u64_at(b, 40),
            data: u64_at(b, 56),
            gzip_dirs: b[97] == 2,
            gzip_tiles: b[98] == 2,
        })
    }

    fn bytes(&self, off: usize, len: usize, gzip: bool) -> Result<Vec<u8>> {
        let raw = self
            .b
            .get(off..off + len)
            .ok_or_else(|| ElevationError::Format("PMTiles offset out of range".into()))?;
        if !gzip {
            return Ok(raw.to_vec());
        }
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(raw)
            .read_to_end(&mut out)
            .map_err(|e| ElevationError::Format(format!("PMTiles gzip: {e}")))?;
        Ok(out)
    }

    fn get(&self, z: u8, x: u32, y: u32) -> Result<Option<Vec<u8>>> {
        let id = tile_id(z, x, y);
        let (mut off, mut len) = self.root;
        for _ in 0..4 {
            let dir = parse_dir(&self.bytes(off, len, self.gzip_dirs)?)?;
            let Some(e) = dir.iter().rev().find(|e| e.0 <= id) else {
                return Ok(None);
            };
            if e.1 == 0 {
                (off, len) = (self.leaves + e.3, e.2);
                continue;
            }
            if id < e.0 + e.1 as u64 {
                return Ok(Some(self.bytes(self.data + e.3, e.2, self.gzip_tiles)?));
            }
            return Ok(None);
        }
        Ok(None)
    }
}

/// Directory entries: (tile id, run length, length, offset).
fn parse_dir(d: &[u8]) -> Result<Vec<(u64, usize, usize, usize)>> {
    let mut i = 0;
    let mut next = || -> Result<u64> {
        let (mut v, mut s) = (0u64, 0);
        loop {
            let b = *d
                .get(i)
                .ok_or_else(|| ElevationError::Format("PMTiles directory truncated".into()))?;
            i += 1;
            v |= u64::from(b & 0x7f) << s;
            if b < 0x80 {
                return Ok(v);
            }
            s += 7;
        }
    };
    let n = next()? as usize;
    let mut ids = Vec::with_capacity(n);
    let mut last = 0;
    for _ in 0..n {
        last += next()?;
        ids.push(last);
    }
    let runs = (0..n)
        .map(|_| next().map(|v| v as usize))
        .collect::<Result<Vec<_>>>()?;
    let lens = (0..n)
        .map(|_| next().map(|v| v as usize))
        .collect::<Result<Vec<_>>>()?;
    let mut offs: Vec<usize> = Vec::with_capacity(n);
    for k in 0..n {
        let v = next()? as usize;
        offs.push(if v == 0 && k > 0 {
            offs[k - 1] + lens[k - 1]
        } else {
            v.saturating_sub(1)
        });
    }
    Ok((0..n).map(|k| (ids[k], runs[k], lens[k], offs[k])).collect())
}

/// PMTiles tile id: tiles of all lower zooms, then the Hilbert index. Signed
/// arithmetic on purpose: the reference rotation may go below zero and keeps
/// working on the two's complement bits.
fn tile_id(z: u8, x: u32, y: u32) -> u64 {
    let acc = ((1i64 << (2 * u32::from(z))) - 1) / 3;
    let (mut x, mut y) = (i64::from(x), i64::from(y));
    let mut d = 0i64;
    let mut s = (1i64 << z) / 2;
    while s > 0 {
        let rx = i64::from(x & s != 0);
        let ry = i64::from(y & s != 0);
        d += s * s * ((3 * rx) ^ ry);
        if ry == 0 {
            if rx == 1 {
                x = s - 1 - x;
                y = s - 1 - y;
            }
            std::mem::swap(&mut x, &mut y);
        }
        s /= 2;
    }
    (acc + d) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_ids_follow_the_spec() {
        // Same values as the reference implementation (pmtiles zxyToTileId).
        assert_eq!(tile_id(0, 0, 0), 0);
        assert_eq!(tile_id(1, 0, 0), 1);
        assert_eq!(tile_id(1, 0, 1), 2);
        assert_eq!(tile_id(1, 1, 1), 3);
        assert_eq!(tile_id(1, 1, 0), 4);
        assert_eq!(tile_id(2, 0, 0), 5);
        assert_eq!(tile_id(12, 3423, 1763), 19078479);
        // Bratislava: this id holds the Slovak DMR 5.0 entry in the coverage index.
        assert_eq!(tile_id(12, 2242, 1421), 19820620);
    }

    #[test]
    fn terrarium_pixel() {
        // R=128, G=0, B=0 is sea level.
        let h = |r: u8, g: u8, b: u8| f32::from(r) * 256.0 + f32::from(g) + f32::from(b) / 256.0 - 32768.0;
        assert_eq!(h(128, 0, 0), 0.0);
        assert_eq!(h(128, 137, 176), 137.6875);
    }
}
