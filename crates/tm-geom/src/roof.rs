//! Roofs on any footprint, built on the straight skeleton.
//!
//! Every footprint edge sweeps one skeleton face; a point of that face at
//! skeleton time `t` (its distance to the edge line) gets the height
//! `profile(t)`. A profile is piecewise linear, so faces are split into bands
//! at its breakpoints and every band stays planar:
//!
//! - hipped: one slope, capped at the roof height (large blocks get a flat top);
//! - mansard and gambrel: a steep lower slope and a shallow upper one;
//! - gabled, gambrel, saltbox: the triangular end faces of the skeleton are
//!   turned into vertical gables by moving their apex onto the footprint
//!   edge, which also handles L, T and U shapes;
//! - half-hipped: the apex moves half way, giving a steep short hip.
//!
//! Pyramidal, dome and onion roofs on convex footprints are rings scaled
//! towards the centroid. Everything here works in world xy with heights
//! relative to the wall top; `building.rs` turns it into meshes.
//! See ADR 0006.

use geo::{Area, Centroid, ConvexHull, Coord, LineString, Polygon, TriangulateEarcut};
use geo_straight_skeleton::Skeleton;
use tm_mapdata::RoofShape;

/// A point with height above the wall top.
pub type P3 = [f64; 3];

/// Roof triangles and vertical gable triangles.
#[derive(Debug, Default, Clone)]
pub struct RoofGeom {
    /// Triangles with texture coordinates (metres along the eave, metres up the slope).
    pub roof: Vec<([P3; 3], [[f64; 2]; 3])>,
    /// Vertical triangles that belong to the walls, with their outward normal (x, y).
    pub gables: Vec<([P3; 3], [f64; 2])>,
}

/// Footprints with more points than this skip the skeleton.
pub const MAX_POINTS: usize = 600;
/// Roofs with more triangles than this fall back.
pub const MAX_TRIANGLES: usize = 6000;
/// Slopes of skeleton roofs are at least this steep, so large blocks get a
/// flat top instead of a very shallow roof.
const MIN_PITCH_DEG: f64 = 25.0;

/// Piecewise linear height over skeleton time; constant after the last point.
struct Profile(Vec<(f64, f64)>);

impl Profile {
    fn h(&self, t: f64) -> f64 {
        let p = &self.0;
        if t <= p[0].0 {
            return p[0].1;
        }
        for w in p.windows(2) {
            if t <= w[1].0 {
                let f = (t - w[0].0) / (w[1].0 - w[0].0).max(1e-12);
                return w[0].1 + (w[1].1 - w[0].1) * f;
            }
        }
        p[p.len() - 1].1
    }

    fn breaks(&self) -> Vec<f64> {
        self.0.iter().skip(1).map(|p| p.0).collect()
    }
}

fn profile(shape: RoofShape, height: f64, max_t: f64) -> Profile {
    let k = (height / max_t.max(1e-6)).max(MIN_PITCH_DEG.to_radians().tan());
    let reach = (height / k).min(max_t);
    match shape {
        RoofShape::Mansard | RoofShape::Gambrel => {
            // Lower part: 30 % of the reach rising to 70 % of the height.
            let t1 = reach * 0.3;
            Profile(vec![(0.0, 0.0), (t1, height * 0.7), (reach, height)])
        }
        _ => Profile(vec![(0.0, 0.0), (reach, height)]),
    }
}

/// Clip a polygon given as (x, y, t) points to `lo <= t <= hi`.
fn clip_band(poly: &[P3], lo: f64, hi: f64) -> Vec<P3> {
    fn cut(poly: &[P3], keep: impl Fn(f64) -> bool, at: f64) -> Vec<P3> {
        let mut out = Vec::with_capacity(poly.len() + 2);
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            let (ka, kb) = (keep(a[2]), keep(b[2]));
            if ka {
                out.push(a);
            }
            if ka != kb {
                let f = (at - a[2]) / (b[2] - a[2]);
                out.push([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, at]);
            }
        }
        out
    }
    let p = cut(poly, |t| t >= lo - 1e-9, lo);
    if p.len() < 3 {
        return p;
    }
    cut(&p, |t| t <= hi + 1e-9, hi)
}

/// Triangulate a simple polygon of (x, y, *) points; returns index triples.
fn triangulate(poly: &[P3]) -> Vec<[usize; 3]> {
    if poly.len() == 3 {
        return vec![[0, 1, 2]];
    }
    let mut ring: Vec<Coord<f64>> = poly.iter().map(|p| Coord { x: p[0], y: p[1] }).collect();
    ring.push(ring[0]);
    let tri = Polygon::new(LineString::new(ring), vec![]).earcut_triangulation();
    tri.triangle_indices
        .chunks(3)
        .map(|c| [c[0], c[1], c[2]])
        .collect()
}

fn rings_of(fp: &Polygon<f64>) -> Vec<Vec<[f64; 2]>> {
    std::iter::once(fp.exterior())
        .chain(fp.interiors())
        .map(|r| {
            let mut v: Vec<[f64; 2]> = r.0.iter().map(|c| [c.x, c.y]).collect();
            if v.len() > 1 && v.first() == v.last() {
                v.pop();
            }
            v
        })
        .collect()
}

/// Skeleton roof for hipped, gabled, half-hipped, gambrel, mansard and
/// saltbox shapes. `None` when the skeleton fails or the result is invalid.
pub fn skeleton_roof(fp: &Polygon<f64>, shape: RoofShape, height: f64) -> Option<RoofGeom> {
    let rings = rings_of(fp);
    if rings.iter().map(Vec::len).sum::<usize>() > MAX_POINTS {
        return None;
    }
    // The skeleton crate is checked by our fuzzing, but a panic there must
    // never take the whole run down: treat it as a failed roof.
    let sk = std::panic::catch_unwind(|| Skeleton::build(&rings)).ok()?.ok()?;
    let mut verts: Vec<[f64; 3]> = sk.vertices.clone();
    if verts.iter().any(|v| !v.iter().all(|c| c.is_finite())) {
        return None;
    }
    let max_t = verts.iter().map(|v| v[2]).fold(0.0, f64::max);
    if max_t <= 1e-6 {
        return None;
    }
    let prof = profile(shape, height, max_t);

    // Gables: triangular end faces whose apex is not shared with another candidate.
    let gable_frac = match shape {
        RoofShape::Gabled | RoofShape::Gambrel | RoofShape::Saltbox => 1.0,
        RoofShape::HalfHipped => 0.5,
        _ => 0.0,
    };
    let mut gable_faces = Vec::new();
    if gable_frac > 0.0 {
        let mut cands: Vec<(usize, usize)> = Vec::new(); // (face, apex)
        for (fi, f) in sk.faces.iter().enumerate() {
            if f.vertices.len() != 3 {
                continue;
            }
            let (a, b) = (sk.vertices[f.edge.0], sk.vertices[f.edge.1]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            let apex = f.vertices[1];
            if len >= 2.0 && sk.vertices[apex][2] >= 0.35 * len {
                cands.push((fi, apex));
            }
        }
        for &(fi, apex) in &cands {
            if cands.iter().filter(|c| c.1 == apex).count() == 1 {
                gable_faces.push(fi);
            }
        }
        if gable_faces.is_empty() {
            return None; // e.g. a square: the rectangle method handles it
        }
        for &fi in &gable_faces {
            let f = &sk.faces[fi];
            let (a, b) = (sk.vertices[f.edge.0], sk.vertices[f.edge.1]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            let e = ((b[0] - a[0]) / len, (b[1] - a[1]) / len);
            let apex = f.vertices[1];
            let v = sk.vertices[apex];
            // Interior is on the left of the edge: move against the left normal.
            let d = v[2] * gable_frac;
            verts[apex] = [v[0] + e.1 * d, v[1] - e.0 * d, v[2]];
        }
    }

    let mut out = RoofGeom::default();
    let breaks = prof.breaks();
    for (fi, f) in sk.faces.iter().enumerate() {
        if f.vertices.len() < 3 {
            continue;
        }
        let (a, b) = (verts[f.edge.0], verts[f.edge.1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        if len < 1e-9 {
            continue;
        }
        let e = ((b[0] - a[0]) / len, (b[1] - a[1]) / len);
        if gable_faces.contains(&fi) && gable_frac >= 1.0 {
            gable(&mut out, a, b, verts[f.vertices[1]], &prof, &breaks, e);
            continue;
        }
        let poly: Vec<P3> = f
            .vertices
            .iter()
            .map(|&i| verts[i]) // [x, y, skeleton time]
            .collect();
        let mut lo = 0.0;
        for hi in breaks.iter().copied().chain(std::iter::once(f64::INFINITY)) {
            let band = clip_band(&poly, lo, hi);
            lo = hi;
            if band.len() < 3 {
                continue;
            }
            for [i, j, k] in triangulate(&band) {
                let p = |n: usize| {
                    let q = band[n];
                    let h = prof.h(q[2]);
                    let along = (q[0] - a[0]) * e.0 + (q[1] - a[1]) * e.1;
                    ([q[0], q[1], h], [along, q[2].hypot(h)])
                };
                let (pa, pb, pc) = (p(i), p(j), p(k));
                out.roof.push(([pa.0, pb.0, pc.0], [pa.1, pb.1, pc.1]));
            }
        }
    }
    validate(fp, &out).then_some(out)
}

/// Vertical gable from eave corners `a`, `b` up to `apex` (already on the edge
/// line), following the profile of the neighbouring faces.
fn gable(out: &mut RoofGeom, a: P3, b: P3, apex: P3, prof: &Profile, breaks: &[f64], e: (f64, f64)) {
    let t_apex = apex[2];
    let mut pts: Vec<P3> = vec![[a[0], a[1], 0.0]];
    for (from, to, rev) in [(a, apex, false), (b, apex, true)] {
        let mut side: Vec<P3> = breaks
            .iter()
            .filter(|&&t| t > 0.0 && t < t_apex)
            .map(|&t| {
                let f = t / t_apex;
                [
                    from[0] + (to[0] - from[0]) * f,
                    from[1] + (to[1] - from[1]) * f,
                    prof.h(t),
                ]
            })
            .collect();
        if rev {
            side.reverse();
            pts.push([apex[0], apex[1], prof.h(t_apex)]);
            pts.extend(side);
            pts.push([b[0], b[1], 0.0]);
        } else {
            pts.extend(side);
        }
    }
    let base = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, 0.0];
    let normal = [e.1, -e.0];
    for w in pts.windows(2) {
        out.gables.push(([base, w[0], w[1]], normal));
    }
}

/// Covered area must match the footprint and heights must be sane.
fn validate(fp: &Polygon<f64>, g: &RoofGeom) -> bool {
    if g.roof.is_empty() || g.roof.len() > MAX_TRIANGLES {
        return false;
    }
    let mut area = 0.0;
    for (t, _) in &g.roof {
        if t.iter().flatten().any(|c| !c.is_finite()) {
            return false;
        }
        area += ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1])).abs()
            / 2.0;
    }
    let want = fp.unsigned_area();
    (area - want).abs() <= want * 0.02 + 0.5
}

/// Pyramidal, dome or onion roof as rings scaled towards the centroid; only
/// for footprints that are close to convex. `None` otherwise.
pub fn radial_roof(fp: &Polygon<f64>, shape: RoofShape, height: f64) -> Option<RoofGeom> {
    let hull = fp.exterior().convex_hull();
    if fp.unsigned_area() < hull.unsigned_area() * 0.95 || !fp.interiors().is_empty() {
        return None;
    }
    let c = fp.centroid()?;
    // (scale of the footprint, height fraction) from the eave up.
    let prof: Vec<(f64, f64)> = match shape {
        RoofShape::Dome => (0..=8)
            .map(|i| {
                let a = i as f64 / 8.0 * std::f64::consts::FRAC_PI_2;
                (a.cos(), a.sin())
            })
            .collect(),
        RoofShape::Onion => vec![
            (1.0, 0.0),
            (1.12, 0.12),
            (1.18, 0.25),
            (1.12, 0.4),
            (0.9, 0.55),
            (0.55, 0.7),
            (0.25, 0.82),
            (0.1, 0.92),
            (0.0, 1.0),
        ],
        _ => vec![(1.0, 0.0), (0.0, 1.0)],
    };
    let ring: Vec<Coord<f64>> = {
        let mut r = fp.exterior().0.clone();
        r.pop();
        r
    };
    let at =
        |p: Coord<f64>, s: f64, h: f64| [c.x() + (p.x - c.x()) * s, c.y() + (p.y - c.y()) * s, h * height];
    let mut out = RoofGeom::default();
    let perim: Vec<f64> = std::iter::once(0.0)
        .chain(
            ring.iter()
                .zip(ring.iter().cycle().skip(1))
                .scan(0.0, |acc, (a, b)| {
                    *acc += (b.x - a.x).hypot(b.y - a.y);
                    Some(*acc)
                }),
        )
        .collect();
    for w in prof.windows(2) {
        let ((s0, h0), (s1, h1)) = (w[0], w[1]);
        let slope = ((h1 - h0) * height).hypot(s0 - s1);
        for i in 0..ring.len() {
            let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
            let (u0, u1) = (perim[i], perim[i + 1]);
            let (v0, v1) = (h0 * height * 2.0, h0 * height * 2.0 + slope * 4.0);
            let (a, b, cc, d) = (at(p, s0, h0), at(q, s0, h0), at(q, s1, h1), at(p, s1, h1));
            out.roof.push(([a, b, cc], [[u0, v0], [u1, v0], [u1, v1]]));
            if s1 > 1e-9 {
                out.roof.push(([a, cc, d], [[u0, v0], [u1, v1], [u0, v1]]));
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::polygon;

    fn max_h(g: &RoofGeom) -> f64 {
        g.roof
            .iter()
            .flat_map(|(t, _)| t.iter().map(|p| p[2]))
            .fold(0.0, f64::max)
    }

    fn l_shape() -> Polygon<f64> {
        polygon![(x: 0.0, y: 0.0), (x: 20.0, y: 0.0), (x: 20.0, y: 8.0), (x: 8.0, y: 8.0), (x: 8.0, y: 20.0), (x: 0.0, y: 20.0)]
    }

    #[test]
    fn hipped_rectangle_reaches_height() {
        let p = polygon![(x: 0.0, y: 0.0), (x: 20.0, y: 0.0), (x: 20.0, y: 10.0), (x: 0.0, y: 10.0)];
        let g = skeleton_roof(&p, RoofShape::Hipped, 4.0).unwrap();
        assert!((max_h(&g) - 4.0).abs() < 1e-6);
        assert!(g.gables.is_empty());
    }

    #[test]
    fn l_shaped_gabled_has_two_gables_and_one_height() {
        let g = skeleton_roof(&l_shape(), RoofShape::Gabled, 3.0).unwrap();
        // Both ends of the L become vertical gables.
        let tops: Vec<f64> = g.gables.iter().map(|(t, _)| t[1][2].max(t[2][2])).collect();
        assert!(g.gables.len() >= 2, "gables {}", g.gables.len());
        assert!(tops.iter().all(|h| (h - 3.0).abs() < 1e-6));
        // Ridge reaches the gable wall: some roof vertex lies on the end edge x = 20.
        assert!(g.roof.iter().any(|(t, _)| {
            t.iter()
                .any(|p| (p[0] - 20.0).abs() < 1e-6 && (p[2] - 3.0).abs() < 1e-6)
        }));
    }

    #[test]
    fn courtyard_block_gets_flat_top_with_min_pitch() {
        let p = Polygon::new(
            LineString::from(vec![
                (0.0, 0.0),
                (80.0, 0.0),
                (80.0, 80.0),
                (0.0, 80.0),
                (0.0, 0.0),
            ]),
            vec![LineString::from(vec![
                (30.0, 30.0),
                (30.0, 50.0),
                (50.0, 50.0),
                (50.0, 30.0),
                (30.0, 30.0),
            ])],
        );
        let g = skeleton_roof(&p, RoofShape::Hipped, 5.0).unwrap();
        assert!((max_h(&g) - 5.0).abs() < 1e-6);
    }

    #[test]
    fn mansard_has_kink() {
        let p = polygon![(x: 0.0, y: 0.0), (x: 20.0, y: 0.0), (x: 20.0, y: 12.0), (x: 0.0, y: 12.0)];
        let g = skeleton_roof(&p, RoofShape::Mansard, 5.0).unwrap();
        let hs: Vec<f64> = g.roof.iter().flat_map(|(t, _)| t.iter().map(|p| p[2])).collect();
        assert!(hs.iter().any(|h| (h - 3.5).abs() < 1e-6), "no kink at 70 %");
    }

    #[test]
    fn radial_roofs() {
        let p = polygon![(x: 0.0, y: 0.0), (x: 10.0, y: 0.0), (x: 10.0, y: 10.0), (x: 0.0, y: 10.0)];
        for s in [RoofShape::Pyramidal, RoofShape::Dome, RoofShape::Onion] {
            let g = radial_roof(&p, s, 6.0).unwrap();
            assert!((max_h(&g) - 6.0).abs() < 1e-9);
        }
        assert!(radial_roof(&l_shape(), RoofShape::Dome, 6.0).is_none());
    }
}
