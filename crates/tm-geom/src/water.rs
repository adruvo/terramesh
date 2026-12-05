//! Rivers, streams and lakes: surface heights, carved beds and water meshes.
//!
//! - Waterway lines get a surface profile sampled from the terrain and made
//!   monotonic (never rising) in their drawing direction, which in OSM is
//!   the flow direction. The bed is carved below it with [`crate::road::conform`]
//!   in lower-only mode, so water never runs uphill and terrain is only cut.
//! - Water areas take their surface from the nearest waterway profile when a
//!   waterway runs through them (river areas), else they are lakes at the
//!   lowest terrain height of their shore. Terrain inside is lowered below
//!   the surface, deepening away from the shore.
//! - Meshes: area surfaces clipped per chunk and triangulated; waterways
//!   without an area get a ribbon. See ADR 0007.

use std::collections::{BTreeMap, HashMap};

use geo::{
    BooleanOps, BoundingRect, Coord, Intersects, LineString, MultiPolygon, Polygon, Rect, TriangulateEarcut,
};
use rayon::prelude::*;
use tm_core::{ChunkGrid, ChunkId, Heightfield, Local};
use tm_mapdata::{AreaKind, Line, LineKind, MapData};

use crate::ground::{Spec, fill_polygon};
use crate::mesh::Mesh;
use crate::road::{Corridor, Profile, STEP_M, by_chunk, densify, strip};

/// Water surface sits this far below the bank terrain.
const SURFACE_DROP: f64 = 0.3;
/// Lakes and river areas are this deep at full depth, reached this far from the shore.
const AREA_DEPTH: f64 = 1.8;
const AREA_SHORE_M: f64 = 6.0;

fn is_waterway(k: LineKind) -> bool {
    matches!(
        k,
        LineKind::River | LineKind::Stream | LineKind::Canal | LineKind::Ditch
    )
}

/// Bed depth below the surface for a waterway of width `w`.
fn depth(w: f64) -> f64 {
    (w * 0.12).clamp(0.4, 3.0)
}

/// Surface profiles of waterways (line index, profile), monotonic along the line.
pub fn waterway_profiles(lines: &[Line], hf: &Heightfield) -> Vec<(usize, Profile)> {
    lines
        .par_iter()
        .enumerate()
        .filter(|(_, l)| is_waterway(l.kind) && !l.tunnel && l.points.len() >= 2)
        .map(|(i, l)| {
            let (pts, s) = densify(&l.points, STEP_M);
            // Lowest terrain across the bed, so banks do not lift the surface.
            let half = l.size / 2.0;
            let mut h: Vec<f64> = pts
                .iter()
                .enumerate()
                .map(|(k, p)| {
                    let (a, b) = (pts[k.saturating_sub(1)], pts[(k + 1).min(pts.len() - 1)]);
                    let (dx, dy) = (b.x - a.x, b.y - a.y);
                    let len = dx.hypot(dy).max(1e-9);
                    let n = (-dy / len * half, dx / len * half);
                    [0.0, 1.0, -1.0]
                        .iter()
                        .map(|f| hf.sample(Local::new(p.x + n.0 * f, p.y + n.1 * f)) as f64)
                        .fold(f64::MAX, f64::min)
                        - SURFACE_DROP
                })
                .collect();
            for k in 1..h.len() {
                h[k] = h[k].min(h[k - 1]);
            }
            (i, Profile { pts, s, h })
        })
        .collect()
}

/// Bed corridors for the waterway profiles.
pub fn corridors<'a>(lines: &[Line], profiles: &'a [(usize, Profile)]) -> Vec<Corridor<'a>> {
    profiles
        .iter()
        .map(|(i, p)| {
            let w = lines[*i].size;
            Corridor {
                profile: p,
                half: w / 2.0,
                shoulder: (w * 0.6).clamp(2.0, 12.0),
                sink: depth(w),
                only_lower: true,
            }
        })
        .collect()
}

/// Nearest-point lookup over waterway profile points (32 m buckets).
/// Point, surface height and line index, bucketed by position.
type Buckets = HashMap<(i64, i64), Vec<(Local, f64, usize)>>;

pub struct SurfaceIndex {
    /// Point, surface height, line index.
    cells: Buckets,
}

const BUCKET: f64 = 32.0;

impl SurfaceIndex {
    pub fn new(profiles: &[(usize, Profile)]) -> Self {
        let mut cells: Buckets = HashMap::new();
        for (i, p) in profiles {
            for (q, h) in p.pts.iter().zip(&p.h) {
                let k = ((q.x / BUCKET).floor() as i64, (q.y / BUCKET).floor() as i64);
                cells.entry(k).or_default().push((*q, *h, *i));
            }
        }
        Self { cells }
    }

    /// Surface height of the nearest point of the `lines` within `max_d`.
    pub fn nearest(&self, p: Local, max_d: f64, lines: &[usize]) -> Option<f64> {
        let r = (max_d / BUCKET).ceil() as i64;
        let (cx, cy) = ((p.x / BUCKET).floor() as i64, (p.y / BUCKET).floor() as i64);
        let mut best: Option<(f64, f64)> = None;
        // Rings of buckets outwards; stop once no closer point can follow.
        for ring in 0..=r {
            if best.is_some_and(|b| b.0 < (ring - 1).max(0) as f64 * BUCKET) {
                break;
            }
            for dy in -ring..=ring {
                for dx in -ring..=ring {
                    if dx.abs() != ring && dy.abs() != ring {
                        continue;
                    }
                    let Some(v) = self.cells.get(&(cx + dx, cy + dy)) else {
                        continue;
                    };
                    for (q, h, i) in v {
                        if !lines.contains(i) {
                            continue;
                        }
                        let d = q.distance(p);
                        if d <= max_d && best.is_none_or(|b| d < b.0) {
                            best = Some((d, *h));
                        }
                    }
                }
            }
        }
        best.map(|b| b.1)
    }
}

/// How a water area gets its surface height.
#[derive(Debug, Clone)]
pub enum Level {
    /// Flat lake at this height.
    Flat(f64),
    /// Follows the nearest point of these waterways (the ones running through
    /// the area: rivers and canals, or streams when there are none).
    River(Vec<usize>),
}

/// A water area to carve and draw.
pub struct WaterArea {
    pub polygon: Polygon<f64>,
    pub level: Level,
}

/// Water areas with their levels (computed on the original terrain).
pub fn water_areas(map: &MapData, profiles: &[(usize, Profile)], hf: &Heightfield) -> Vec<WaterArea> {
    map.areas
        .par_iter()
        .filter(|a| a.kind == AreaKind::Water)
        .map(|a| {
            let crossing = |kinds: &[LineKind]| -> Vec<usize> {
                profiles
                    .iter()
                    .filter(|(i, p)| {
                        kinds.contains(&map.lines[*i].kind)
                            && LineString::from(p.pts.iter().map(|q| (q.x, q.y)).collect::<Vec<_>>())
                                .intersects(&a.polygon)
                    })
                    .map(|(i, _)| *i)
                    .collect()
            };
            // The sea lies at sea level (0 m in every supported elevation source).
            if a.osm_id == tm_mapdata::coast::SEA_ID {
                return WaterArea {
                    polygon: a.polygon.clone(),
                    level: Level::Flat(-SURFACE_DROP),
                };
            }
            let mut through = crossing(&[LineKind::River, LineKind::Canal]);
            if through.is_empty() {
                through = crossing(&[LineKind::Stream]);
            }
            let level = if !through.is_empty() {
                Level::River(through)
            } else {
                let mut lo = f64::MAX;
                for l in a.polygon.exterior().lines() {
                    let n = (l.dx().hypot(l.dy()) / 4.0).ceil().max(1.0) as usize;
                    for k in 0..n {
                        let f = k as f64 / n as f64;
                        let q = Local::new(l.start.x + l.dx() * f, l.start.y + l.dy() * f);
                        lo = lo.min(hf.sample(q) as f64);
                    }
                }
                Level::Flat(lo - SURFACE_DROP)
            };
            WaterArea {
                polygon: a.polygon.clone(),
                level,
            }
        })
        .collect()
}

fn surface_at(level: &Level, idx: &SurfaceIndex, p: Local, fallback: f64) -> f64 {
    match level {
        Level::Flat(h) => *h,
        Level::River(lines) => idx.nearest(p, 400.0, lines).unwrap_or(fallback),
    }
}

/// Lower the terrain under water areas below their surface.
pub fn carve_areas(hf: &mut Heightfield, areas: &[WaterArea], idx: &SurfaceIndex) {
    // Heightfield samples as cell centres of a shifted spec.
    let spec = Spec {
        origin: Local::new(hf.origin.x - hf.spacing / 2.0, hf.origin.y - hf.spacing / 2.0),
        spacing: hf.spacing,
        nx: hf.nx,
        ny: hf.ny,
    };
    let n = hf.nx * hf.ny;
    let mut inside = vec![false; n];
    let mut area_of = vec![u32::MAX; n];
    for (ai, a) in areas.iter().enumerate() {
        fill_polygon(&spec, &a.polygon, |ix, iy| {
            inside[iy * hf.nx + ix] = true;
            area_of[iy * hf.nx + ix] = ai as u32;
        });
    }
    // Chamfer distance to the shore (in samples) inside the water mask.
    let (nx, ny) = (hf.nx, hf.ny);
    let mut d = vec![0.0f32; n];
    for k in 0..n {
        d[k] = if inside[k] { f32::MAX } else { 0.0 };
    }
    for iy in 0..ny {
        for ix in 0..nx {
            let k = iy * nx + ix;
            if d[k] > 0.0 {
                if ix > 0 {
                    d[k] = d[k].min(d[k - 1] + 1.0);
                }
                if iy > 0 {
                    d[k] = d[k].min(d[k - nx] + 1.0);
                }
            }
        }
    }
    for iy in (0..ny).rev() {
        for ix in (0..nx).rev() {
            let k = iy * nx + ix;
            if d[k] > 0.0 {
                if ix + 1 < nx {
                    d[k] = d[k].min(d[k + 1] + 1.0);
                }
                if iy + 1 < ny {
                    d[k] = d[k].min(d[k + nx] + 1.0);
                }
            }
        }
    }
    let spacing = hf.spacing;
    let (origin, w) = (hf.origin, hf.nx);
    hf.data.par_iter_mut().enumerate().for_each(|(k, v)| {
        if !inside[k] {
            return;
        }
        let p = Local::new(
            origin.x + (k % w) as f64 * spacing,
            origin.y + (k / w) as f64 * spacing,
        );
        let s = surface_at(&areas[area_of[k] as usize].level, idx, p, *v as f64);
        let f = ((d[k] as f64 * spacing) / AREA_SHORE_M).min(1.0);
        let bed = s - 0.2 - (AREA_DEPTH - 0.2) * f;
        *v = v.min(bed as f32);
    });
}

fn rect_poly(r: Rect<f64>) -> MultiPolygon<f64> {
    MultiPolygon::new(vec![r.to_polygon()])
}

/// Densify a ring so no edge is longer than `step`.
fn densify_ring(ls: &LineString<f64>, step: f64) -> LineString<f64> {
    let mut out = Vec::new();
    for l in ls.lines() {
        let n = (l.dx().hypot(l.dy()) / step).ceil().max(1.0) as usize;
        for k in 0..n {
            let f = k as f64 / n as f64;
            out.push(Coord {
                x: l.start.x + l.dx() * f,
                y: l.start.y + l.dy() * f,
            });
        }
    }
    if let Some(&first) = out.first() {
        out.push(first);
    }
    LineString::new(out)
}

/// Water surface meshes per chunk.
pub fn meshes(
    map: &MapData,
    areas: &[WaterArea],
    profiles: &[(usize, Profile)],
    idx: &SurfaceIndex,
    grid: &ChunkGrid,
    chunks: &[ChunkId],
) -> BTreeMap<ChunkId, Mesh> {
    let mut out: BTreeMap<ChunkId, Mesh> = BTreeMap::new();
    let parts: Vec<(ChunkId, Mesh)> = chunks
        .par_iter()
        .filter_map(|&id| {
            let o = grid.origin(id);
            let size = grid.size;
            let rect = Rect::new(
                Coord { x: o.x, y: o.y },
                Coord {
                    x: o.x + size,
                    y: o.y + size,
                },
            );
            let clip = rect_poly(rect);
            let mut m = Mesh::default();
            for a in areas {
                let Some(bb) = a.polygon.bounding_rect() else {
                    continue;
                };
                if bb.max().x < rect.min().x
                    || bb.min().x > rect.max().x
                    || bb.max().y < rect.min().y
                    || bb.min().y > rect.max().y
                {
                    continue;
                }
                let dense = Polygon::new(
                    densify_ring(a.polygon.exterior(), 16.0),
                    a.polygon
                        .interiors()
                        .iter()
                        .map(|r| densify_ring(r, 16.0))
                        .collect(),
                );
                for piece in MultiPolygon::new(vec![dense]).intersection(&clip) {
                    let tri = piece.earcut_triangulation();
                    let fallback = match a.level {
                        Level::Flat(h) => h,
                        Level::River(_) => 0.0,
                    };
                    for t in tri.triangle_indices.chunks(3) {
                        let p = |i: usize| {
                            let [x, y] = tri.vertices[t[i]];
                            let h = surface_at(&a.level, idx, Local::new(x, y), fallback);
                            (
                                [(x - o.x) as f32, h as f32, -(y - o.y) as f32],
                                [(x / 8.0) as f32, (-y / 8.0) as f32],
                            )
                        };
                        let (pa, pb, pc) = (p(0), p(1), p(2));
                        m.push_tri([pa.0, pb.0, pc.0], [pa.1, pb.1, pc.1], [0.0, 1.0, 0.0]);
                    }
                }
            }
            (!m.is_empty()).then_some((id, m))
        })
        .collect();
    for (id, m) in parts {
        out.insert(id, m);
    }
    // Waterways not covered by an area: ribbons on the surface profile.
    let wanted: std::collections::BTreeSet<ChunkId> = chunks.iter().copied().collect();
    let area_mask: Vec<&Polygon<f64>> = areas.iter().map(|a| &a.polygon).collect();
    for (i, p) in profiles {
        if map.lines[*i].intermittent {
            // A dry bed: carved and textured, but no water surface.
            continue;
        }
        let w = map.lines[*i].size;
        for (id, part) in by_chunk(p, grid) {
            if !wanted.contains(&id) {
                continue;
            }
            let mid = part.pts[part.pts.len() / 2];
            let covered = area_mask
                .iter()
                .any(|a| a.intersects(&geo::Point::new(mid.x, mid.y)));
            if covered {
                continue;
            }
            let mut m = Mesh::default();
            strip(
                &mut m,
                &part,
                w / 2.0,
                -w / 2.0,
                0.0,
                (0.0, (w / 8.0) as f32),
                8.0,
                grid.origin(id),
            );
            match out.get_mut(&id) {
                Some(e) => e.append(&m),
                None => {
                    out.insert(id, m);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn river_profile_never_rises() {
        // Terrain with a bump in the middle of the river course.
        let mut hf = Heightfield::new(Local::new(-100.0, -100.0), 2.0, 101, 101, 0.0);
        for iy in 0..101 {
            for ix in 0..101 {
                let x = ix as f32 * 2.0 - 100.0;
                let bump = if (-10.0..10.0).contains(&x) { 4.0 } else { 0.0 };
                hf.set(ix, iy, 20.0 - x * 0.05 + bump);
            }
        }
        let lines = vec![Line {
            osm_id: 1,
            kind: LineKind::River,
            points: vec![Local::new(-80.0, 0.0), Local::new(80.0, 0.0)],
            size: 10.0,
            layer: 0,
            bridge: false,
            tunnel: false,
            intermittent: false,
        }];
        let ps = waterway_profiles(&lines, &hf);
        let (_, p) = &ps[0];
        assert!(p.h.windows(2).all(|w| w[1] <= w[0]));
        let cs = corridors(&lines, &ps);
        let before = hf.sample(Local::new(0.0, 0.0));
        crate::road::conform(&mut hf, &cs);
        // The bump is cut through, below the upstream surface.
        assert!(hf.sample(Local::new(0.0, 0.0)) < before - 3.0);
    }
}
