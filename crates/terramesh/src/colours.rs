//! Roof colours from open orthophotos (plan-fidelity.md M22, ADR 0022).
//!
//! Per building mass: the pixels inside the footprint shrunk by 1.5 m (lean of
//! the building in the photo, eaves, shadows on the edge), of those the brighter
//! half (the sunlit side of pitched roofs), and of those the median per channel.
//! Only this colour goes into the level.

use geo::{Area, BoundingRect, Contains, Distance, Euclidean, Point};
use rayon::prelude::*;
use tm_cache::Cache;
use tm_core::{Bbox, Local, Projection};
use tm_landcover::ortho::{self, Ortho, Source};
use tm_mapdata::{MapData, Provenance};

const SHRINK_M: f64 = 1.5;
const STEP_M: f64 = 0.4;
const MIN_SAMPLES: usize = 24;
/// About this many samples per roof are enough for a median.
const TARGET_SAMPLES: f64 = 400.0;

pub struct Coloured {
    pub source: &'static Source,
    pub tiles: usize,
    pub masses: usize,
}

/// Fetch the orthophoto tiles under the buildings inside `bbox` and colour their roofs.
pub fn roof_colours(map: &mut MapData, cache: &Cache, bbox: &Bbox, proj: &Projection) -> Option<Coloured> {
    let source = Source::for_area(bbox)?;
    let inside = |p: Local| {
        let ll = proj.inverse(p);
        ll.lon >= bbox.min_lon && ll.lon <= bbox.max_lon && ll.lat >= bbox.min_lat && ll.lat <= bbox.max_lat
    };
    // Tiles under building footprints.
    let mut tiles: Vec<(u32, u32)> = map
        .buildings
        .iter()
        .flat_map(|b| b.masses.iter())
        .filter_map(|m| m.footprint.bounding_rect())
        .filter(|r| inside(Local::new(r.center().x, r.center().y)))
        .flat_map(|r| {
            let a = proj.inverse(Local::new(r.min().x, r.min().y));
            let b = proj.inverse(Local::new(r.max().x, r.max().y));
            let (x0, y1) = ortho::pixel(a.lon, a.lat);
            let (x1, y0) = ortho::pixel(b.lon, b.lat);
            let (tx0, tx1, ty0, ty1) = (
                (x0 / 256.0) as u32,
                (x1 / 256.0) as u32,
                (y0 / 256.0) as u32,
                (y1 / 256.0) as u32,
            );
            (ty0..=ty1).flat_map(move |y| (tx0..=tx1).map(move |x| (x, y)))
        })
        .collect();
    tiles.sort_unstable();
    tiles.dedup();
    let t0 = std::time::Instant::now();
    let ortho = Ortho::fetch(cache, source, &tiles);
    tracing::debug!(
        ms = t0.elapsed().as_millis() as u64,
        tiles = tiles.len(),
        "orthophoto tiles"
    );
    if ortho.tile_count() == 0 {
        return None;
    }
    let masses = map
        .buildings
        .par_iter_mut()
        .flat_map_iter(|b| b.masses.iter_mut())
        .map(|m| {
            let Some(r) = m.footprint.bounding_rect() else {
                return 0;
            };
            if !inside(Local::new(r.center().x, r.center().y)) {
                return 0;
            }
            let step = STEP_M.max((m.footprint.unsigned_area() / TARGET_SAMPLES).sqrt());
            let mut px: Vec<[u8; 3]> = Vec::new();
            let mut y = r.min().y + step / 2.0;
            while y < r.max().y {
                let mut x = r.min().x + step / 2.0;
                while x < r.max().x {
                    let pt = Point::new(x, y);
                    if m.footprint.contains(&pt) && Euclidean.distance(m.footprint.exterior(), &pt) > SHRINK_M
                    {
                        let ll = proj.inverse(Local::new(x, y));
                        let (gx, gy) = ortho::pixel(ll.lon, ll.lat);
                        if let Some(c) = ortho.rgb(gx, gy) {
                            px.push(c);
                        }
                    }
                    x += step;
                }
                y += step;
            }
            if px.len() < MIN_SAMPLES {
                return 0;
            }
            let lum = |c: &[u8; 3]| 2126 * u32::from(c[0]) + 7152 * u32::from(c[1]) + 722 * u32::from(c[2]);
            px.sort_unstable_by_key(lum);
            let bright = &px[px.len() / 2..];
            let median = |i: usize| {
                let mut v: Vec<u8> = bright.iter().map(|c| c[i]).collect();
                let k = v.len() / 2;
                *v.select_nth_unstable(k).1
            };
            m.roof.colour = Some(format!("#{:02x}{:02x}{:02x}", median(0), median(1), median(2)));
            m.roof.colour_source = Provenance::Measured;
            1
        })
        .sum();
    Some(Coloured {
        source,
        tiles: ortho.tile_count(),
        masses,
    })
}
