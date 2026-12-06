//! Measured building heights from a local surface model (plan-fidelity.md M20,
//! ADR 0021).
//!
//! Per building mass: the 90th percentile of surface minus terrain inside the
//! footprint shrunk by 1 m (lean, eaves, neighbours) becomes the total height;
//! the roof keeps its shape and height unless it no longer fits. The vertical
//! offset between the surface model's datum and our terrain is the most common
//! difference over the area (open ground is the most common surface).

use geo::{Area, BoundingRect, Contains, Distance, Euclidean, Point};
use rayon::prelude::*;
use tm_core::{Heightfield, Local, Projection};
use tm_elevation::surface::Surface;
use tm_mapdata::{MapData, Provenance};

/// Shrink of the footprint before sampling, metres.
const SHRINK_M: f64 = 1.0;
/// Fewest usable samples for a measurement.
const MIN_SAMPLES: usize = 12;
/// Footprints up to this area (m2: garages, sheds) are shrunk by half as much and
/// need fewer samples, otherwise almost none of them is measured (ADR 0030).
const SMALL_M2: f64 = 60.0;
const SMALL_SHRINK_M: f64 = 0.5;
const SMALL_MIN_SAMPLES: usize = 4;
/// Outer radius of the ground ring around a footprint, metres.
const RING_M: f64 = 8.0;
/// Sample spacing on the ground ring, metres.
const RING_STEP_M: f64 = 2.0;

pub struct Measured {
    pub masses: usize,
    pub offset_m: f32,
}

/// Vertical offset surface - terrain: the mode of the differences on a 4 m grid.
fn datum_offset(surface: &Surface, hf: &Heightfield, proj: &Projection) -> Option<f32> {
    let mut bins = vec![0u32; 1600]; // -200..200 m in 0.25 m bins
    let (nx, ny) = (hf.nx, hf.ny);
    let step = (4.0 / hf.spacing).max(1.0) as usize;
    for iy in (0..ny).step_by(step) {
        let mut near = None;
        for ix in (0..nx).step_by(step) {
            let p = Local::new(
                hf.origin.x + ix as f64 * hf.spacing,
                hf.origin.y + iy as f64 * hf.spacing,
            );
            // A new affine sampler every 200 m along the row.
            if ix % (step * 50) == 0 {
                near = Some(surface.near(proj, p));
            }
            let d = near.as_ref().expect("set at ix 0").at(p) - hf.sample(p);
            if d.is_finite() {
                let b = ((d + 200.0) * 4.0).floor();
                if (0.0..1600.0).contains(&b) {
                    bins[b as usize] += 1;
                }
            }
        }
    }
    let (i, &n) = bins.iter().enumerate().max_by_key(|(_, n)| **n)?;
    (n > 100).then(|| i as f32 / 4.0 - 200.0 + 0.125)
}

pub fn building_heights(
    map: &mut MapData,
    surface: &Surface,
    hf: &Heightfield,
    proj: &Projection,
) -> Measured {
    let Some(offset) = datum_offset(surface, hf, proj) else {
        tracing::warn!("surface model does not overlap the area");
        return Measured {
            masses: 0,
            offset_m: 0.0,
        };
    };
    let step = surface.pixel_m().clamp(0.5, 1.0);
    let measured: usize = map
        .buildings
        .par_iter_mut()
        .flat_map_iter(|b| b.masses.iter_mut())
        .map(|m| {
            let Some(r) = m.footprint.bounding_rect() else {
                return 0;
            };
            let small = m.footprint.unsigned_area() <= SMALL_M2;
            let (shrink, min_samples) = if small {
                (SMALL_SHRINK_M, SMALL_MIN_SAMPLES)
            } else {
                (SHRINK_M, MIN_SAMPLES)
            };
            // About 1500 roof samples are enough for the 90th percentile.
            let step = step.max((m.footprint.unsigned_area() / 1500.0).sqrt());
            // Roof samples inside the shrunk footprint, ground samples in a ring
            // around it (the terrain may itself be a surface model, e.g. GLO-30).
            let (mut v, mut ring): (Vec<(f32, f32)>, Vec<f32>) = (Vec::new(), Vec::new());
            let c = r.center();
            let near = surface.near(proj, Local::new(c.x, c.y));
            let sample = |x: f64, y: f64| near.at(Local::new(x, y));
            // Roof samples inside the shrunk footprint.
            let mut y = r.min().y + step / 2.0;
            while y < r.max().y {
                let mut x = r.min().x + step / 2.0;
                while x < r.max().x {
                    let pt = Point::new(x, y);
                    if m.footprint.contains(&pt)
                        && Euclidean.distance(m.footprint.exterior(), &pt) > shrink
                        && m.footprint
                            .interiors()
                            .iter()
                            .all(|i| Euclidean.distance(i, &pt) > shrink)
                    {
                        let s = sample(x, y);
                        if s.is_finite() {
                            v.push((s, hf.sample(Local::new(x, y)) + offset));
                        }
                    }
                    x += step;
                }
                y += step;
            }
            // Ground samples on a coarse ring around it (the terrain may itself be
            // a surface model, e.g. GLO-30 or a local DSM given as --dem).
            let mut y = r.min().y - RING_M;
            while y < r.max().y + RING_M {
                let mut x = r.min().x - RING_M;
                while x < r.max().x + RING_M {
                    let pt = Point::new(x, y);
                    if !m.footprint.contains(&pt) {
                        let d = Euclidean.distance(m.footprint.exterior(), &pt);
                        if d > 1.5 && d < RING_M {
                            let s = sample(x, y);
                            if s.is_finite() {
                                ring.push(s);
                            }
                        }
                    }
                    x += RING_STEP_M;
                }
                y += RING_STEP_M;
            }
            let ring_ground = (ring.len() >= MIN_SAMPLES).then(|| {
                let k = ring.len() / 10;
                *ring.select_nth_unstable_by(k, f32::total_cmp).1
            });
            let mut v: Vec<f32> = v
                .into_iter()
                .map(|(s, terrain)| {
                    // The terrain wins unless it clearly contains roofs (a surface model itself).
                    let ground = match ring_ground {
                        Some(g) if terrain > g + 2.0 => g,
                        _ => terrain,
                    };
                    s - ground
                })
                .collect();
            if v.len() < min_samples {
                return 0;
            }
            let k = ((v.len() as f64 * 0.9) as usize).min(v.len() - 1);
            let total = f64::from(*v.select_nth_unstable_by(k, f32::total_cmp).1);
            if !(m.base + 2.0..=500.0).contains(&total) {
                return 0;
            }
            if m.roof.height > 0.6 * (total - m.base) {
                m.roof.height = 0.4 * (total - m.base);
            }
            m.wall_top = total - m.roof.height;
            m.height_source = Provenance::Measured;
            1
        })
        .sum();
    Measured {
        masses: measured,
        offset_m: offset,
    }
}
