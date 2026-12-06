//! Trees from the Meta / WRI Canopy Height Map v2: Cloud-optimised GeoTIFFs,
//! one per zoom-10 Web Mercator tile (named by quadkey), 32768 px of about
//! 1.19 Mercator metres, uint8 metres of canopy above ground.
//!
//! Individual trees are local maxima of the lightly smoothed height model,
//! at least 2 m high, each the highest point within a radius that grows with
//! the height (crowns of tall trees are wider), the usual local-maximum
//! method of tree detection from canopy height models.

use std::time::Duration;

use tm_cache::Cache;
use tm_core::{Bbox, DataSource};

use crate::Result;
use crate::cog::Cog;

const BASE: &str =
    "https://dataforgood-fb-data.s3.amazonaws.com/forests/v2/global/dinov3_global_chm_v2_ml3/chm";
const TTL: Duration = Duration::from_secs(365 * 24 * 3600);
const ZOOM: u32 = 10;
const TILE_PX: usize = 32768;

/// A detected tree: position in lon/lat and canopy height in metres.
#[derive(Debug, Clone, Copy)]
pub struct Tree {
    pub lon: f64,
    pub lat: f64,
    pub height: f32,
    /// Crown diameter in metres from crown segmentation (0 = not measured).
    pub crown: f32,
}

pub fn credit() -> DataSource {
    DataSource::Other {
        name: "Trees".into(),
        attribution: "Meta and World Resources Institute (WRI) - 2026. Version 2 High Resolution Canopy Height Maps (CHMv2). Source imagery for CHM © 2016 Vantor. CC BY 4.0".into(),
    }
}

fn quadkey(x: u32, y: u32) -> String {
    (1..=ZOOM)
        .rev()
        .map(|i| {
            let m = 1 << (i - 1);
            char::from(b'0' + u8::from(x & m != 0) + 2 * u8::from(y & m != 0))
        })
        .collect()
}

/// Global pixel (all zoom-10 tiles side by side) of lon/lat.
fn global_px(lon: f64, lat: f64) -> (f64, f64) {
    let n = f64::from(1u32 << ZOOM) * TILE_PX as f64;
    let x = (lon + 180.0) / 360.0 * n;
    let y = (1.0 - lat.to_radians().tan().asinh() / std::f64::consts::PI) / 2.0 * n;
    (x, y)
}

fn px_lonlat(x: f64, y: f64) -> (f64, f64) {
    let n = f64::from(1u32 << ZOOM) * TILE_PX as f64;
    let lon = x / n * 360.0 - 180.0;
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * y / n))
        .sinh()
        .atan()
        .to_degrees();
    (lon, lat)
}

/// Canopy heights over `window`: (global x0, y0, width, height, metres).
pub fn heights(cache: &Cache, window: &Bbox) -> Result<(i64, i64, usize, usize, Vec<u8>)> {
    let (ax, ay) = global_px(window.min_lon, window.max_lat);
    let (bx, by) = global_px(window.max_lon, window.min_lat);
    let (x0, y0) = (ax.floor() as i64, ay.floor() as i64);
    let (w, h) = ((bx.ceil() as i64 - x0) as usize, (by.ceil() as i64 - y0) as usize);
    let mut out = vec![0u8; w * h];
    let t = TILE_PX as i64;
    for ty in y0.div_euclid(t)..=(y0 + h as i64 - 1).div_euclid(t) {
        for tx in x0.div_euclid(t)..=(x0 + w as i64 - 1).div_euclid(t) {
            let q = quadkey(tx as u32, ty as u32);
            let cog = match Cog::open(
                cache,
                &format!("{BASE}/{q}.tif"),
                &format!("canopy/chmv2/{q}"),
                TTL,
            ) {
                Ok(c) => c,
                Err(crate::LandcoverError::Cache(tm_cache::CacheError::NotFound(_))) => continue,
                Err(e) => return Err(e),
            };
            // Window inside this tile.
            let (lx0, ly0) = ((x0 - tx * t).max(0), (y0 - ty * t).max(0));
            let (lx1, ly1) = ((x0 + w as i64 - tx * t).min(t), (y0 + h as i64 - ty * t).min(t));
            let part = cog.window(cache, lx0, ly0, (lx1 - lx0) as usize, (ly1 - ly0) as usize)?;
            let pw = (lx1 - lx0) as usize;
            for r in 0..(ly1 - ly0) as usize {
                let gy = (ty * t + ly0) as usize + r - y0 as usize;
                let gx = (tx * t + lx0) as usize - x0 as usize;
                out[gy * w + gx..][..pw].copy_from_slice(&part[r * pw..][..pw]);
            }
        }
    }
    Ok((x0, y0, w, h, out))
}

/// Individual trees in `window`.
pub fn trees(cache: &Cache, window: &Bbox) -> Result<Vec<Tree>> {
    let t0 = std::time::Instant::now();
    let (x0, y0, w, h, raw) = heights(cache, window)?;
    tracing::debug!(ms = t0.elapsed().as_millis() as u64, w, h, "canopy read");
    if raw.iter().all(|&v| v == 0) {
        return Ok(Vec::new());
    }
    // Ground metres per pixel at this latitude.
    let lat = (window.min_lat + window.max_lat) / 2.0;
    let m_px = 40_075_016.686 * lat.to_radians().cos() / (f64::from(1u32 << ZOOM) * TILE_PX as f64);
    // 3x3 mean against single-pixel noise.
    let at = |x: usize, y: usize| f32::from(raw[y * w + x]);
    use rayon::prelude::*;
    let mut s = vec![0f32; w * h];
    s.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        if y == 0 || y + 1 >= h {
            return;
        }
        for (x, out) in row.iter_mut().enumerate().take(w.saturating_sub(1)).skip(1) {
            let mut acc = 0.0;
            for dy in 0..3 {
                for dx in 0..3 {
                    acc += at(x + dx - 1, y + dy - 1);
                }
            }
            *out = acc / 9.0;
        }
    });
    let found: Vec<Tree> = (1..h.saturating_sub(1))
        .into_par_iter()
        .flat_map_iter(|y| {
            let (s, raw) = (&s, &raw);
            (1..w.saturating_sub(1)).filter_map(move |x| {
                let v = s[y * w + x];
                if v < 2.0 {
                    return None;
                }
                // Cheap reject first: most pixels are not even a 3 x 3 maximum.
                if [
                    (-1i64, -1i64),
                    (0, -1),
                    (1, -1),
                    (-1, 0),
                    (1, 0),
                    (-1, 1),
                    (0, 1),
                    (1, 1),
                ]
                .iter()
                .any(|&(dx, dy)| s[(y as i64 + dy) as usize * w + (x as i64 + dx) as usize] > v)
                {
                    return None;
                }
                // Crown radius grows with height: about 1.5 m + 8 % of the height.
                let r = ((1.5 + 0.08 * f64::from(v)) / m_px).round().max(1.0) as i64;
                for dy in -r..=r {
                    for dx in -r..=r {
                        if dx * dx + dy * dy > r * r || (dx == 0 && dy == 0) {
                            continue;
                        }
                        let (xx, yy) = (x as i64 + dx, y as i64 + dy);
                        if xx < 0 || yy < 0 || xx >= w as i64 || yy >= h as i64 {
                            continue;
                        }
                        let o = s[yy as usize * w + xx as usize];
                        // Ties broken by position so a flat top yields one tree.
                        if o > v || (o == v && (dy, dx) < (0, 0)) {
                            return None;
                        }
                    }
                }
                let (lon, lat) = px_lonlat(x0 as f64 + x as f64 + 0.5, y0 as f64 + y as f64 + 0.5);
                Some(Tree {
                    lon,
                    lat,
                    height: f32::from(raw[y * w + x]).max(v),
                    crown: 0.0,
                })
            })
        })
        .collect();
    tracing::debug!(
        ms = t0.elapsed().as_millis() as u64,
        n = found.len(),
        "canopy maxima"
    );
    let mut all = fill_closed_canopy(found, x0, y0, w, h, &s, m_px);
    tracing::debug!(
        ms = t0.elapsed().as_millis() as u64,
        n = all.len(),
        "canopy filled"
    );
    crowns(&mut all, x0, y0, w, h, &s, m_px);
    tracing::debug!(ms = t0.elapsed().as_millis() as u64, "crowns segmented");
    Ok(all)
}

/// Crown diameter of every tree by seeded region growing on the smoothed
/// canopy model (after Dalponte and Coomes 2016, simplified): pixels are taken
/// from the highest down (bucket queue, 0.25 m steps); a pixel joins the crown
/// of an already labelled 4-neighbour when it is at least 45 % of that crown's
/// top and within its maximum radius (0.6 x height, at most 12 m). Diameter =
/// 2 sqrt(area / pi), clamped to 0.25-1.0 x height.
fn crowns(trees: &mut [Tree], x0: i64, y0: i64, w: usize, h: usize, s: &[f32], m_px: f64) {
    const NONE: u32 = u32::MAX;
    let mut label = vec![NONE; w * h];
    let mut seed = Vec::with_capacity(trees.len());
    let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); 1024];
    let bucket = |v: f32| ((v * 4.0) as usize).min(1023);
    for (i, t) in trees.iter().enumerate() {
        let (gx, gy) = global_px(t.lon, t.lat);
        let (x, y) = (gx.floor() as i64 - x0, gy.floor() as i64 - y0);
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            seed.push((x, y));
            continue;
        }
        let k = y as usize * w + x as usize;
        if label[k] == NONE {
            label[k] = i as u32;
            buckets[bucket(s[k])].push(k as u32);
        }
        seed.push((x, y));
    }
    let max_r2: Vec<f64> = trees
        .iter()
        .map(|t| {
            let r = (0.6 * f64::from(t.height)).min(12.0) / m_px;
            r * r
        })
        .collect();
    let mut area = vec![0u32; trees.len()];
    for b in (0..buckets.len()).rev() {
        while let Some(k) = buckets[b].pop() {
            let k = k as usize;
            let l = label[k] as usize;
            area[l] += 1;
            let (x, y) = ((k % w) as i64, (k / w) as i64);
            for (dx, dy) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                    continue;
                }
                let n = ny as usize * w + nx as usize;
                if label[n] != NONE || s[n] < 0.45 * trees[l].height || s[n] < 1.5 {
                    continue;
                }
                let (sx, sy) = seed[l];
                let d2 = ((nx - sx) * (nx - sx) + (ny - sy) * (ny - sy)) as f64;
                if d2 > max_r2[l] {
                    continue;
                }
                label[n] = l as u32;
                // Never above the current level: keeps the queue monotonic.
                buckets[bucket(s[n]).min(b)].push(n as u32);
            }
        }
    }
    for (t, a) in trees.iter_mut().zip(area) {
        if a > 0 {
            let d = 2.0 * ((f64::from(a) * m_px * m_px) / std::f64::consts::PI).sqrt();
            let hgt = f64::from(t.height);
            t.crown = d.clamp(0.25 * hgt, hgt) as f32;
        }
    }
}

/// Closed stands blur into one surface at this resolution, so maxima alone
/// leave holes where the model clearly says "canopy". Every 3.5 m cell whose
/// highest point is at least 5 m and has no tree within 3.5 m gets one there.
fn fill_closed_canopy(
    mut trees: Vec<Tree>,
    x0: i64,
    y0: i64,
    w: usize,
    h: usize,
    s: &[f32],
    m_px: f64,
) -> Vec<Tree> {
    use rayon::prelude::*;
    let cell = (3.5 / m_px).round().max(2.0) as usize;
    let (cw, ch) = (w / cell, h / cell);
    if cw == 0 || ch == 0 {
        return trees;
    }
    // Highest point per cell, in parallel.
    let best: Vec<(f32, usize, usize)> = (0..ch)
        .into_par_iter()
        .flat_map_iter(|cy| {
            (0..cw).map(move |cx| {
                let mut b = (0f32, 0, 0);
                for y in cy * cell..(cy + 1) * cell {
                    for x in cx * cell..(cx + 1) * cell {
                        if s[y * w + x] > b.0 {
                            b = (s[y * w + x], x, y);
                        }
                    }
                }
                b
            })
        })
        .collect();
    let mut occupied: Vec<Vec<(f64, f64)>> = vec![Vec::new(); cw * ch];
    for t in &trees {
        let (x, y) = global_px(t.lon, t.lat);
        let (cx, cy) = (
            ((x - x0 as f64).max(0.0) as usize) / cell,
            ((y - y0 as f64).max(0.0) as usize) / cell,
        );
        if cx < cw && cy < ch {
            occupied[cy * cw + cx].push((x - x0 as f64, y - y0 as f64));
        }
    }
    let r2 = (3.5 / m_px).powi(2);
    let mut added = Vec::new();
    for cy in 0..ch {
        for cx in 0..cw {
            let (v, bx, by) = best[cy * cw + cx];
            if v < 5.0 {
                continue;
            }
            let (fx, fy) = (bx as f64 + 0.5, by as f64 + 0.5);
            let taken = (cy.saturating_sub(1)..=(cy + 1).min(ch - 1)).any(|yy| {
                (cx.saturating_sub(1)..=(cx + 1).min(cw - 1)).any(|xx| {
                    occupied[yy * cw + xx]
                        .iter()
                        .any(|&(x, y)| (x - fx).powi(2) + (y - fy).powi(2) < r2)
                })
            });
            if taken {
                continue;
            }
            occupied[cy * cw + cx].push((fx, fy));
            let (lon, lat) = px_lonlat(x0 as f64 + fx, y0 as f64 + fy);
            added.push(Tree {
                lon,
                lat,
                height: v,
                crown: 0.0,
            });
        }
    }
    trees.extend(added);
    trees
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quadkeys_match_bing() {
        // Bratislava old town, zoom 10.
        let (x, y) = global_px(17.109, 48.144);
        let (tx, ty) = ((x / TILE_PX as f64) as u32, (y / TILE_PX as f64) as u32);
        assert_eq!(quadkey(tx, ty), "1202310022");
        let (lon, lat) = px_lonlat(x, y);
        assert!((lon - 17.109).abs() < 1e-9 && (lat - 48.144).abs() < 1e-9);
    }
}
