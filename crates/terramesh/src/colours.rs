//! Roof colours from open orthophotos (plan-fidelity.md M22, ADR 0022).
//!
//! Per building mass: the pixels inside the footprint shrunk by 1.5 m (lean of
//! the building in the photo, eaves, shadows on the edge), of those the brighter
//! half (the sunlit side of pitched roofs), and of those the median per channel.
//! Only this colour goes into the level.
//!
//! Ground (ADR 0032): per field and per open-ground area (grass, park, pitch,
//! meadow, farmland, orchard, vineyard, scrub, sand, parking, plaza), the median
//! per channel of the pixels inside the polygon shrunk by 2 m.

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

const GROUND_SHRINK_M: f64 = 2.0;

pub struct Ground {
    pub source: &'static Source,
    pub tiles: usize,
    pub fields: usize,
    pub areas: usize,
    /// Median CIE76 delta E between the measured colours and the colours the
    /// ground had before (crop or class colours).
    pub delta_e_before: f64,
}

/// Areas whose ground the orthophoto shows (not built-up land, forest canopy or water).
fn measured_kind(k: tm_mapdata::AreaKind) -> bool {
    use tm_mapdata::AreaKind::*;
    matches!(
        k,
        Grass
            | Park
            | Pitch
            | Meadow
            | Farmland
            | Orchard
            | Vineyard
            | Scrub
            | Heath
            | Sand
            | Parking
            | Plaza
    )
}

/// Median colour of the orthophoto inside `poly` shrunk by [`GROUND_SHRINK_M`].
fn polygon_colour(
    poly: &geo::Polygon<f64>,
    ortho: &Ortho,
    proj: &Projection,
    inside: &(dyn Fn(Local) -> bool + Sync),
) -> Option<[u8; 3]> {
    let r = poly.bounding_rect()?;
    if !inside(Local::new(r.center().x, r.center().y)) {
        return None;
    }
    let step = 1.0f64.max((poly.unsigned_area() / TARGET_SAMPLES).sqrt());
    let mut px: Vec<[u8; 3]> = Vec::new();
    let mut y = r.min().y + step / 2.0;
    while y < r.max().y {
        let mut x = r.min().x + step / 2.0;
        while x < r.max().x {
            let pt = Point::new(x, y);
            if poly.contains(&pt) && Euclidean.distance(poly.exterior(), &pt) > GROUND_SHRINK_M {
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
        return None;
    }
    let median = |i: usize| {
        let mut v: Vec<u8> = px.iter().map(|c| c[i]).collect();
        let k = v.len() / 2;
        *v.select_nth_unstable(k).1
    };
    Some([median(0), median(1), median(2)])
}

/// CIE L*a*b* of an sRGB colour (D65).
fn lab(c: [u8; 3]) -> [f64; 3] {
    let l = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (l(c[0]), l(c[1]), l(c[2]));
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
    let f = |t: f64| {
        if t > 0.008856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    [116.0 * f(y) - 16.0, 500.0 * (f(x) - f(y)), 200.0 * (f(y) - f(z))]
}

fn delta_e(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (p, q) = (lab(a), lab(b));
    ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
}

/// sRGB of a ground class colour (stored linear).
fn class_srgb(g: tm_geom::ground::Ground) -> [u8; 3] {
    g.color().map(|v| {
        let s = if v <= 0.003_130_8 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0).round().clamp(0.0, 255.0) as u8
    })
}

/// Fetch the orthophoto tiles over `bbox` and measure the colour of fields and
/// open-ground areas.
pub fn ground_colours(map: &mut MapData, cache: &Cache, bbox: &Bbox, proj: &Projection) -> Option<Ground> {
    let source = Source::for_area(bbox)?;
    let inside = |p: Local| {
        let ll = proj.inverse(p);
        ll.lon >= bbox.min_lon && ll.lon <= bbox.max_lon && ll.lat >= bbox.min_lat && ll.lat <= bbox.max_lat
    };
    let (x0, y1) = ortho::pixel(bbox.min_lon, bbox.min_lat);
    let (x1, y0) = ortho::pixel(bbox.max_lon, bbox.max_lat);
    let tiles: Vec<(u32, u32)> = ((y0 / 256.0) as u32..=(y1 / 256.0) as u32)
        .flat_map(|y| ((x0 / 256.0) as u32..=(x1 / 256.0) as u32).map(move |x| (x, y)))
        .collect();
    let ortho = Ortho::fetch(cache, source, &tiles);
    if ortho.tile_count() == 0 {
        return None;
    }
    let mut before = Vec::new();
    let fields: Vec<Option<[u8; 3]>> = map
        .fields
        .par_iter()
        .map(|f| polygon_colour(&f.polygon, &ortho, proj, &inside))
        .collect();
    let mut nf = 0;
    for (f, c) in map.fields.iter_mut().zip(fields) {
        if let Some(c) = c {
            let old = if f.crop == tm_mapdata::fields::Crop::Unknown {
                class_srgb(tm_geom::ground::Ground::Farmland)
            } else {
                f.crop.colour()
            };
            before.push(delta_e(old, c));
            f.colour = Some(c);
            nf += 1;
        }
    }
    let areas: Vec<Option<[u8; 3]>> = map
        .areas
        .par_iter()
        .map(|a| {
            if a.layer < 0 || !measured_kind(a.kind) {
                return None;
            }
            polygon_colour(&a.polygon, &ortho, proj, &inside)
        })
        .collect();
    let mut na = 0;
    for (a, c) in map.areas.iter_mut().zip(areas) {
        if let Some(c) = c {
            if let Some(g) = tm_geom::ground::Ground::of_area(a.kind) {
                before.push(delta_e(class_srgb(g), c));
            }
            a.colour = Some(c);
            na += 1;
        }
    }
    before.sort_by(f64::total_cmp);
    Some(Ground {
        source,
        tiles: ortho.tile_count(),
        fields: nf,
        areas: na,
        delta_e_before: before.get(before.len() / 2).copied().unwrap_or(0.0),
    })
}
