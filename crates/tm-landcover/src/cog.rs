//! Reading windows of a cloud-optimised GeoTIFF over HTTP range requests:
//! the header once, then only the internal tiles a window touches, each
//! cached as its own file. Supports what the datasets we use need: classic
//! little-endian TIFF, tiled, 8-bit single band, no, deflate or LZW compression,
//! optionally with the horizontal predictor.

use std::io::Read;
use std::time::Duration;

use tm_cache::Cache;

use crate::{LandcoverError, Result};

const HEADER_BYTES: u64 = 1 << 17;

/// Makes the extra headers of one request (e.g. a fresh signature).
pub type Signer = std::sync::Arc<dyn Fn() -> Vec<(String, String)> + Send + Sync>;

pub struct Cog {
    url: String,
    signer: Option<Signer>,
    key: String,
    ttl: Duration,
    pub width: usize,
    pub height: usize,
    tile_w: usize,
    tile_h: usize,
    offsets: Vec<u64>,
    counts: Vec<u64>,
    /// TIFF compression code: 1 none, 5 LZW, 8 deflate.
    compression: u32,
    /// Horizontal differencing (TIFF predictor 2).
    predictor: bool,
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

fn bad(msg: &str) -> LandcoverError {
    LandcoverError::Format(msg.to_string())
}

impl Cog {
    /// Read the header of `url`; downloads are cached under `key/`.
    pub fn open(cache: &Cache, url: &str, key: &str, ttl: Duration) -> Result<Self> {
        Self::open_signed(cache, url, key, ttl, None)
    }

    /// [`Cog::open`] with request headers from `signer` on every download.
    pub fn open_signed(
        cache: &Cache,
        url: &str,
        key: &str,
        ttl: Duration,
        signer: Option<Signer>,
    ) -> Result<Self> {
        let hdr = || signer.as_ref().map(|s| s()).unwrap_or_default();
        let head = cache.fetch_range_with(url, 0, HEADER_BYTES, &format!("{key}/header.bin"), ttl, &hdr())?;
        if head.get(..4) != Some(&[73, 73, 42, 0]) {
            return Err(bad("not a little-endian classic TIFF"));
        }
        let ifd = u32_at(&head, 4).ok_or_else(|| bad("short header"))? as usize;
        let n = u16_at(&head, ifd).ok_or_else(|| bad("short header"))? as usize;
        let (mut w, mut h, mut tw, mut th, mut comp, mut bits, mut spp, mut pred) = (0, 0, 0, 0, 1, 8, 1, 1);
        let mut arrays: [(u64, usize, u16); 2] = [(0, 0, 0); 2];
        for k in 0..n {
            let e = ifd + 2 + 12 * k;
            let (tag, ty, count) = (
                u16_at(&head, e).ok_or_else(|| bad("short IFD"))?,
                u16_at(&head, e + 2).ok_or_else(|| bad("short IFD"))?,
                u32_at(&head, e + 4).ok_or_else(|| bad("short IFD"))? as usize,
            );
            let val = if ty == 3 {
                u32::from(u16_at(&head, e + 8).unwrap_or(0))
            } else {
                u32_at(&head, e + 8).unwrap_or(0)
            };
            match tag {
                256 => w = val as usize,
                257 => h = val as usize,
                258 => bits = val,
                259 => comp = val,
                317 => pred = val,
                277 => spp = val,
                322 => tw = val as usize,
                323 => th = val as usize,
                324 => arrays[0] = (u64::from(val), count, ty),
                325 => arrays[1] = (u64::from(val), count, ty),
                _ => {}
            }
        }
        if tw == 0 || th == 0 || bits != 8 || spp != 1 || !matches!(comp, 1 | 5 | 8) || !matches!(pred, 1 | 2)
        {
            return Err(bad(
                "unsupported layout (need tiled 8-bit single band, none, LZW or deflate)",
            ));
        }
        let read_array = |(off, count, ty): (u64, usize, u16), name: &str| -> Result<Vec<u64>> {
            let size = if ty == 16 { 8 } else { 4 };
            let bytes = if count == 1 {
                return Ok(vec![off]);
            } else if off + (count * size) as u64 <= head.len() as u64 {
                head[off as usize..off as usize + count * size].to_vec()
            } else {
                cache.fetch_range_with(
                    url,
                    off,
                    (count * size) as u64,
                    &format!("{key}/{name}.bin"),
                    ttl,
                    &hdr(),
                )?
            };
            Ok(bytes
                .chunks_exact(size)
                .map(|c| {
                    if size == 8 {
                        u64::from_le_bytes(c.try_into().expect("8 bytes"))
                    } else {
                        u64::from(u32::from_le_bytes(c.try_into().expect("4 bytes")))
                    }
                })
                .collect())
        };
        let offsets = read_array(arrays[0], "offsets")?;
        let counts = read_array(arrays[1], "counts")?;
        Ok(Self {
            url: url.to_string(),
            signer,
            key: key.to_string(),
            ttl,
            width: w,
            height: h,
            tile_w: tw,
            tile_h: th,
            offsets,
            counts,
            compression: comp,
            predictor: pred == 2,
        })
    }

    fn tile(&self, cache: &Cache, tx: usize, ty: usize) -> Result<Vec<u8>> {
        let per_row = self.width.div_ceil(self.tile_w);
        let i = ty * per_row + tx;
        let (off, len) = (self.offsets[i], self.counts[i]);
        let n = self.tile_w * self.tile_h;
        if len == 0 {
            return Ok(vec![0; n]);
        }
        let hdr = self.signer.as_ref().map(|s| s()).unwrap_or_default();
        let raw = cache.fetch_range_with(
            &self.url,
            off,
            len,
            &format!("{}/t{i}.bin", self.key),
            self.ttl,
            &hdr,
        )?;
        let mut out = match self.compression {
            8 => {
                let mut out = Vec::with_capacity(n);
                flate2::read::ZlibDecoder::new(&raw[..])
                    .read_to_end(&mut out)
                    .map_err(|e| bad(&format!("deflate: {e}")))?;
                out
            }
            5 => weezl::decode::Decoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8)
                .decode(&raw)
                .map_err(|e| bad(&format!("lzw: {e}")))?,
            _ => raw,
        };
        out.resize(n, 0);
        if self.predictor {
            for row in out.chunks_mut(self.tile_w) {
                for x in 1..row.len() {
                    row[x] = row[x].wrapping_add(row[x - 1]);
                }
            }
        }
        Ok(out)
    }

    /// Pixels of the window `x0..x0 + w`, `y0..y0 + h` (clipped to the image; outside = 0).
    pub fn window(&self, cache: &Cache, x0: i64, y0: i64, w: usize, h: usize) -> Result<Vec<u8>> {
        use rayon::prelude::*;
        let mut out = vec![0u8; w * h];
        let cx0 = x0.max(0) as usize;
        let cy0 = y0.max(0) as usize;
        let cx1 = ((x0 + w as i64).max(0) as usize).min(self.width);
        let cy1 = ((y0 + h as i64).max(0) as usize).min(self.height);
        if cx0 >= cx1 || cy0 >= cy1 {
            return Ok(out);
        }
        let tiles: Vec<(usize, usize)> = (cy0 / self.tile_h..=(cy1 - 1) / self.tile_h)
            .flat_map(|ty| (cx0 / self.tile_w..=(cx1 - 1) / self.tile_w).map(move |tx| (tx, ty)))
            .collect();
        let data = tiles
            .par_iter()
            .map(|&(tx, ty)| self.tile(cache, tx, ty).map(|d| ((tx, ty), d)))
            .collect::<Result<Vec<_>>>()?;
        for ((tx, ty), d) in data {
            for r in 0..self.tile_h {
                let gy = ty * self.tile_h + r;
                if gy < cy0 || gy >= cy1 {
                    continue;
                }
                for c in 0..self.tile_w {
                    let gx = tx * self.tile_w + c;
                    if gx < cx0 || gx >= cx1 {
                        continue;
                    }
                    out[(gy as i64 - y0) as usize * w + (gx as i64 - x0) as usize] = d[r * self.tile_w + c];
                }
            }
        }
        Ok(out)
    }
}
