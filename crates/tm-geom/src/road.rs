//! Roads and railways: height profiles, terrain conforming and ribbon meshes.
//!
//! 1. Every road edge is densified to at most [`STEP_M`] between points and
//!    gets a height profile: terrain sampled along it, smoothed, grade-clamped
//!    and pinned to the height of its end nodes, so all edges meeting at a
//!    junction agree. Bridges get a deck that clears the ground with ramps at
//!    both ends; tunnels are not drawn.
//! 2. [`conform`] writes the profiles into the heightfield: the corridor is
//!    set slightly below the road surface and the shoulders blend back into
//!    the terrain (embankments and cuts).
//! 3. [`meshes`] builds ribbons with miter joins, trimmed at junctions, and
//!    fills every junction with the convex hull of the trimmed ends.
//!
//! See ADR 0005.

use std::collections::{BTreeMap, BTreeSet};

use geo::{Contains, ConvexHull, Coord, LineString, MultiPoint, Point, Polygon};
use rayon::prelude::*;
use tm_core::{ChunkGrid, ChunkId, Heightfield, Local};
use tm_mapdata::{LineKind, MapData, RoadClass, RoadEdge, RoadNetwork};

use crate::mesh::Mesh;

/// Maximum distance between profile points.
pub const STEP_M: f64 = 4.0;
/// Road surface above the profile, and terrain under the corridor below it.
const SURFACE_LIFT: f64 = 0.05;
pub const CORRIDOR_SINK: f64 = 0.3;
const SIDEWALK_W: f64 = 2.0;
const CURB_H: f64 = 0.15;
const BRIDGE_CLEARANCE: f64 = 5.0;
const DECK_THICKNESS: f64 = 0.9;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RoadMat {
    /// Asphalt with lane lines; u runs over lanes.
    Lanes,
    Asphalt,
    Paving,
    Gravel,
    Sidewalk,
    Concrete,
    Rail,
    /// Zebra crossing: white bars across the carriageway.
    Zebra,
    /// Masonry walls, city walls and retaining walls.
    Wall,
    /// Fences and guard rails (thin metal).
    Fence,
    Hedge,
    /// The dark inside of a tunnel portal.
    Dark,
}

/// A densified line with arc lengths and heights.
#[derive(Debug, Clone, Default)]
pub struct Profile {
    pub pts: Vec<Local>,
    pub s: Vec<f64>,
    pub h: Vec<f64>,
}

impl Profile {
    fn length(&self) -> f64 {
        *self.s.last().unwrap_or(&0.0)
    }

    /// Point, height and direction at arc length `t`.
    fn at(&self, t: f64) -> (Local, f64) {
        let i = self.s.partition_point(|&x| x < t).clamp(1, self.s.len() - 1);
        let (s0, s1) = (self.s[i - 1], self.s[i]);
        let f = if s1 > s0 {
            ((t - s0) / (s1 - s0)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (a, b) = (self.pts[i - 1], self.pts[i]);
        (
            Local::new(a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f),
            self.h[i - 1] + (self.h[i] - self.h[i - 1]) * f,
        )
    }

    /// The part between arc lengths `t0` and `t1`.
    fn slice(&self, t0: f64, t1: f64) -> Profile {
        let mut p = Profile::default();
        let (a, ha) = self.at(t0);
        p.pts.push(a);
        p.h.push(ha);
        p.s.push(t0);
        for i in 0..self.pts.len() {
            if self.s[i] > t0 + 1e-6 && self.s[i] < t1 - 1e-6 {
                p.pts.push(self.pts[i]);
                p.h.push(self.h[i]);
                p.s.push(self.s[i]);
            }
        }
        let (b, hb) = self.at(t1);
        p.pts.push(b);
        p.h.push(hb);
        p.s.push(t1);
        p
    }
}

/// Insert points so no segment is longer than `step`.
/// Longest one-way or link edge between two junctions that merges them.
const JUNCTION_MERGE_M: f64 = 15.0;
/// Largest extent (bounding box diagonal) of a merged junction, metres.
const JUNCTION_CLUSTER_M: f64 = 30.0;

pub fn densify(pts: &[Local], step: f64) -> (Vec<Local>, Vec<f64>) {
    let mut out = vec![pts[0]];
    let mut s = vec![0.0];
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = a.distance(b);
        let n = (len / step).ceil().max(1.0) as usize;
        for k in 1..=n {
            let f = k as f64 / n as f64;
            out.push(Local::new(a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f));
            s.push(s.last().copied().unwrap_or(0.0) + len / n as f64);
        }
    }
    (out, s)
}

/// Smoothed, grade-clamped terrain profile; ends pinned when given.
fn ground_profile(
    pts: Vec<Local>,
    s: Vec<f64>,
    hf: &Heightfield,
    ends: (Option<f64>, Option<f64>),
    max_grade: f64,
    smooth_m: f64,
) -> Profile {
    let raw: Vec<f64> = pts.iter().map(|p| hf.sample(*p) as f64).collect();
    let n = raw.len();
    let mut h = vec![0.0; n];
    let (mut lo, mut hi, mut sum) = (0usize, 0usize, 0.0);
    for i in 0..n {
        while hi < n && s[hi] <= s[i] + smooth_m {
            sum += raw[hi];
            hi += 1;
        }
        while s[lo] < s[i] - smooth_m {
            sum -= raw[lo];
            lo += 1;
        }
        h[i] = sum / (hi - lo) as f64;
    }
    let total = s[n - 1];
    let blend = (total / 2.0).clamp(1.0, 40.0);
    if let Some(a) = ends.0 {
        let d = a - h[0];
        for i in 0..n {
            h[i] += d * (1.0 - s[i] / blend).max(0.0);
        }
    }
    if let Some(b) = ends.1 {
        let d = b - h[n - 1];
        for i in 0..n {
            h[i] += d * (1.0 - (total - s[i]) / blend).max(0.0);
        }
    }
    for i in 1..n {
        let g = max_grade * (s[i] - s[i - 1]);
        h[i] = h[i].clamp(h[i - 1] - g, h[i - 1] + g);
    }
    for i in (0..n - 1).rev() {
        let g = max_grade * (s[i + 1] - s[i]);
        h[i] = h[i].clamp(h[i + 1] - g, h[i + 1] + g);
    }
    if let Some(a) = ends.0 {
        h[0] = a;
    }
    if let Some(b) = ends.1 {
        h[n - 1] = b;
    }
    Profile { pts, s, h }
}

/// Bridge deck: clears the ground by [`BRIDGE_CLEARANCE`] per layer with ramps
/// of at most `grade` from both pinned ends.
fn bridge_profile(pts: Vec<Local>, s: Vec<f64>, hf: &Heightfield, a: f64, b: f64, layer: i32) -> Profile {
    let total = *s.last().unwrap_or(&0.0);
    let clear = BRIDGE_CLEARANCE * layer.max(1) as f64;
    let grade = 0.08;
    let h = pts
        .iter()
        .zip(&s)
        .map(|(p, &t)| {
            let lin = a + (b - a) * if total > 0.0 { t / total } else { 0.0 };
            let want = lin.max(hf.sample(*p) as f64 + clear);
            want.min(a + grade * t).min(b + grade * (total - t)).max(lin)
        })
        .collect();
    Profile { pts, s, h }
}

fn max_grade(class: RoadClass) -> f64 {
    match class {
        RoadClass::Motorway | RoadClass::Trunk => 0.06,
        RoadClass::Primary | RoadClass::Secondary => 0.09,
        RoadClass::Steps => 0.6,
        RoadClass::Footway | RoadClass::Path | RoadClass::Track => 0.25,
        _ => 0.14,
    }
}

/// Profiles of all road edges (index-aligned with `net.edges`; tunnels get
/// an empty profile) and the height of every node.
pub fn road_profiles(net: &RoadNetwork, hf: &Heightfield) -> (Vec<f64>, Vec<Profile>) {
    // Node heights: terrain, but nodes used only by bridges sit on the deck.
    let mut only_bridges = vec![true; net.nodes.len()];
    for e in &net.edges {
        if !e.bridge {
            only_bridges[e.from as usize] = false;
            only_bridges[e.to as usize] = false;
        }
    }
    let node_h: Vec<f64> = net
        .nodes
        .iter()
        .zip(&only_bridges)
        .map(|(n, &b)| hf.sample(n.pos) as f64 + if b { BRIDGE_CLEARANCE } else { 0.0 })
        .collect();
    let profiles = net
        .edges
        .par_iter()
        .map(|e| {
            if e.tunnel || e.points.len() < 2 {
                return Profile::default();
            }
            let (pts, s) = densify(&e.points, STEP_M);
            let (a, b) = (node_h[e.from as usize], node_h[e.to as usize]);
            if e.bridge {
                bridge_profile(pts, s, hf, a, b, e.layer)
            } else {
                ground_profile(pts, s, hf, (Some(a), Some(b)), max_grade(e.class), 12.0)
            }
        })
        .collect();
    (node_h, profiles)
}

/// Profiles for railway lines (not trams, which run on the street).
pub fn rail_profiles(map: &MapData, hf: &Heightfield) -> Vec<(usize, Profile)> {
    map.lines
        .par_iter()
        .enumerate()
        .filter(|(_, l)| {
            matches!(
                l.kind,
                LineKind::Rail | LineKind::LightRail | LineKind::NarrowGauge
            ) && !l.tunnel
        })
        .map(|(i, l)| {
            let (pts, s) = densify(&l.points, STEP_M);
            let p = if l.bridge {
                let (a, b) = (
                    hf.sample(pts[0]) as f64,
                    hf.sample(*pts.last().expect("points")) as f64,
                );
                bridge_profile(pts, s, hf, a, b, l.layer)
            } else {
                ground_profile(pts, s, hf, (None, None), 0.04, 40.0)
            };
            (i, p)
        })
        .collect()
}

/// Corridor to conform: profile, half width of the flat part, and shoulder width.
pub struct Corridor<'a> {
    pub profile: &'a Profile,
    pub half: f64,
    pub shoulder: f64,
    /// Terrain target below the profile (roads: [`CORRIDOR_SINK`]; rivers: their depth).
    pub sink: f64,
    /// Only lower the terrain (river beds), never raise it.
    pub only_lower: bool,
}

/// Write corridors into the heightfield. Where corridors overlap, the
/// nearest centre line wins; shoulders blend to the original terrain.
pub fn conform(hf: &mut Heightfield, corridors: &[Corridor]) {
    // Segments bucketed into bands of rows; bands run in parallel and see
    // their segments in corridor order, so the result does not depend on
    // the thread count.
    const BAND: usize = 32;
    struct Seg {
        a: Local,
        b: Local,
        ha: f64,
        hb: f64,
        half: f64,
        shoulder: f64,
        sink: f64,
        lower: bool,
        x0: usize,
        x1: usize,
        y0: usize,
        y1: usize,
    }
    let (nx, ny, s, origin) = (hf.nx, hf.ny, hf.spacing, hf.origin);
    let bands = ny.div_ceil(BAND);
    let mut buckets: Vec<Vec<Seg>> = (0..bands).map(|_| Vec::new()).collect();
    for c in corridors {
        let p = c.profile;
        let reach = c.half + c.shoulder;
        for i in 1..p.pts.len() {
            let (a, b) = (p.pts[i - 1], p.pts[i]);
            let x1 = ((a.x.max(b.x) + reach - origin.x) / s).ceil();
            let y1 = ((a.y.max(b.y) + reach - origin.y) / s).ceil();
            if x1 < 0.0 || y1 < 0.0 {
                continue;
            }
            let seg = Seg {
                a,
                b,
                ha: p.h[i - 1],
                hb: p.h[i],
                half: c.half,
                shoulder: c.shoulder,
                sink: c.sink,
                lower: c.only_lower,
                x0: ((a.x.min(b.x) - reach - origin.x) / s).floor().max(0.0) as usize,
                x1: (x1 as usize).min(nx - 1),
                y0: ((a.y.min(b.y) - reach - origin.y) / s).floor().max(0.0) as usize,
                y1: (y1 as usize).min(ny - 1),
            };
            if seg.y0 > seg.y1 || seg.x0 > seg.x1 {
                continue;
            }
            for bucket in &mut buckets[seg.y0 / BAND..=seg.y1 / BAND] {
                bucket.push(Seg { ..seg });
            }
        }
    }
    hf.data
        .par_chunks_mut(nx * BAND)
        .zip(buckets.par_iter())
        .enumerate()
        .for_each(|(band, (rows, segs))| {
            if segs.is_empty() {
                return;
            }
            let row0 = band * BAND;
            let n = rows.len();
            let mut best_d = vec![f32::INFINITY; n];
            let mut target = vec![0.0f32; n];
            let mut weight = vec![0.0f32; n];
            let mut lower_only = vec![false; n];
            for g in segs {
                let (dx, dy) = (g.b.x - g.a.x, g.b.y - g.a.y);
                let len2 = (dx * dx + dy * dy).max(1e-12);
                let reach = g.half + g.shoulder;
                for iy in g.y0.max(row0)..=g.y1.min(row0 + n / nx - 1) {
                    let qy = origin.y + iy as f64 * s;
                    for ix in g.x0..=g.x1 {
                        let qx = origin.x + ix as f64 * s;
                        let t = (((qx - g.a.x) * dx + (qy - g.a.y) * dy) / len2).clamp(0.0, 1.0);
                        let (px, py) = (g.a.x + t * dx - qx, g.a.y + t * dy - qy);
                        let d = (px * px + py * py).sqrt();
                        if d > reach {
                            continue;
                        }
                        let k = (iy - row0) * nx + ix;
                        if (d as f32) < best_d[k] {
                            best_d[k] = d as f32;
                            target[k] = (g.ha + (g.hb - g.ha) * t - g.sink) as f32;
                            lower_only[k] = g.lower;
                            weight[k] = if d <= g.half {
                                1.0
                            } else {
                                let f = ((d - g.half) / g.shoulder.max(1e-6)) as f32;
                                // Smoothstep from road to terrain.
                                1.0 - f * f * (3.0 - 2.0 * f)
                            };
                        }
                    }
                }
            }
            for (k, v) in rows.iter_mut().enumerate() {
                if weight[k] > 0.0 {
                    let blended = *v * (1.0 - weight[k]) + target[k] * weight[k];
                    *v = if lower_only[k] { v.min(blended) } else { blended };
                }
            }
        });
}

/// Corridors of all drawn roads and railways.
pub fn corridors<'a>(
    net: &RoadNetwork,
    roads: &'a [Profile],
    rails: &'a [(usize, Profile)],
) -> Vec<Corridor<'a>> {
    let mut out: Vec<Corridor> = net
        .edges
        .iter()
        .zip(roads)
        .filter(|(e, p)| !e.bridge && !e.tunnel && p.pts.len() >= 2)
        .map(|(e, p)| Corridor {
            profile: p,
            // 1.5 m beyond the kerb: junction hull corners lie on the diagonal (ADR 0025).
            half: e.width / 2.0 + sidewalk_width(e, true).max(sidewalk_width(e, false)) + 1.5,
            shoulder: 6.0,
            sink: CORRIDOR_SINK,
            only_lower: false,
        })
        .collect();
    out.extend(
        rails
            .iter()
            .filter(|(_, p)| p.pts.len() >= 2)
            .map(|(_, p)| Corridor {
                profile: p,
                half: 2.5,
                shoulder: 6.0,
                sink: CORRIDOR_SINK,
                only_lower: false,
            }),
    );
    out
}

fn sidewalk_width(e: &RoadEdge, left: bool) -> f64 {
    let has = if left { e.sidewalk_left } else { e.sidewalk_right };
    if has && e.class.is_vehicular() {
        SIDEWALK_W
    } else {
        0.0
    }
}

fn surface_mat(e: &RoadEdge) -> RoadMat {
    match e.surface.as_deref() {
        Some(
            "unpaved" | "gravel" | "fine_gravel" | "dirt" | "ground" | "grass" | "compacted" | "earth"
            | "sand" | "mud" | "pebblestone" | "woodchips",
        ) => return RoadMat::Gravel,
        Some("paving_stones" | "sett" | "cobblestone" | "unhewn_cobblestone" | "bricks" | "stone") => {
            return RoadMat::Paving;
        }
        _ => {}
    }
    match e.class {
        RoadClass::Path | RoadClass::Track => RoadMat::Gravel,
        RoadClass::Footway | RoadClass::Pedestrian | RoadClass::Steps => RoadMat::Paving,
        RoadClass::Cycleway | RoadClass::LivingStreet | RoadClass::Service | RoadClass::Bus => {
            RoadMat::Asphalt
        }
        _ if e.lanes >= 2 => RoadMat::Lanes,
        _ => RoadMat::Asphalt,
    }
}

#[inline]
fn gl(p: Local, h: f64, o: Local) -> [f32; 3] {
    [(p.x - o.x) as f32, h as f32, -(p.y - o.y) as f32]
}

/// Unit left normals per point (miter direction and length factor).
fn miters(pts: &[Local]) -> Vec<((f64, f64), f64)> {
    let n = pts.len();
    let seg = |i: usize| {
        let (a, b) = (pts[i], pts[i + 1]);
        let l = a.distance(b).max(1e-9);
        (-(b.y - a.y) / l, (b.x - a.x) / l)
    };
    (0..n)
        .map(|i| {
            let (n1, n2) = (seg(i.saturating_sub(1).min(n - 2)), seg(i.min(n - 2)));
            let (mx, my) = (n1.0 + n2.0, n1.1 + n2.1);
            let l = mx.hypot(my);
            if l < 1e-6 {
                return (n2, 1.0);
            }
            let m = (mx / l, my / l);
            let cos = (m.0 * n2.0 + m.1 * n2.1).max(0.5);
            (m, 1.0 / cos)
        })
        .collect()
}

/// A strip between lateral offsets `o0` and `o1` (left positive) at height
/// `lift` above the profile. `u` runs from `u0` to `u1` across, `v` along.
#[allow(clippy::too_many_arguments)]
pub(crate) fn strip(
    mesh: &mut Mesh,
    p: &Profile,
    o0: f64,
    o1: f64,
    lift: f64,
    u: (f32, f32),
    v_scale: f64,
    origin: Local,
) {
    let base = mesh.positions.len() as u32;
    for (i, (m, k)) in miters(&p.pts).into_iter().enumerate() {
        let c = p.pts[i];
        for (off, uu) in [(o0, u.0), (o1, u.1)] {
            let q = Local::new(c.x + m.0 * off * k, c.y + m.1 * off * k);
            mesh.positions.push(gl(q, p.h[i] + lift, origin));
            mesh.normals.push([0.0, 1.0, 0.0]);
            mesh.uvs.push([uu, (p.s[i] / v_scale) as f32]);
        }
    }
    // Vertex 0 of each pair is at `o0`; with `o0` on the left the pair order is left, right.
    let left_first = o0 > o1;
    for i in 0..p.pts.len() as u32 - 1 {
        let (a, b, c, d) = (base + 2 * i, base + 2 * i + 1, base + 2 * i + 2, base + 2 * i + 3);
        // Counter-clockwise seen from above (+y) in glTF axes.
        if !left_first {
            mesh.indices.extend([a, c, b, b, c, d]);
        } else {
            mesh.indices.extend([a, b, c, b, d, c]);
        }
    }
}

/// A vertical wall along a lateral offset, from `lift0` to `lift1` above the
/// profile, facing left when `face_left`.
fn wall(mesh: &mut Mesh, p: &Profile, off: f64, lift0: f64, lift1: f64, face_left: bool, origin: Local) {
    let ms = miters(&p.pts);
    for i in 0..p.pts.len() - 1 {
        let q = |j: usize| {
            let (m, k) = ms[j];
            Local::new(p.pts[j].x + m.0 * off * k, p.pts[j].y + m.1 * off * k)
        };
        let (a, b) = (q(i), q(i + 1));
        let (m, _) = ms[i];
        let out = if face_left {
            [m.0 as f32, 0.0, -m.1 as f32]
        } else {
            [-m.0 as f32, 0.0, m.1 as f32]
        };
        let (ha, hb) = (p.h[i], p.h[i + 1]);
        let pa0 = gl(a, ha + lift0, origin);
        let pb0 = gl(b, hb + lift0, origin);
        let pa1 = gl(a, ha + lift1, origin);
        let pb1 = gl(b, hb + lift1, origin);
        let (v0, v1) = (lift0 as f32, lift1 as f32);
        let (s0, s1) = ((p.s[i] / 4.0) as f32, (p.s[i + 1] / 4.0) as f32);
        mesh.push_tri([pa0, pb0, pb1], [[s0, v0], [s1, v0], [s1, v1]], out);
        mesh.push_tri([pa0, pb1, pa1], [[s0, v0], [s1, v1], [s0, v1]], out);
    }
}

fn add(out: &mut BTreeMap<ChunkId, Vec<(RoadMat, Mesh)>>, id: ChunkId, k: RoadMat, m: Mesh) {
    if m.is_empty() {
        return;
    }
    let list = out.entry(id).or_default();
    match list.iter_mut().find(|(key, _)| *key == k) {
        Some((_, e)) => e.append(&m),
        None => list.push((k, m)),
    }
}

/// Cut a profile into pieces per chunk (by segment midpoint).
pub(crate) fn by_chunk(p: &Profile, grid: &ChunkGrid) -> Vec<(ChunkId, Profile)> {
    let mut out: Vec<(ChunkId, Profile)> = Vec::new();
    for i in 0..p.pts.len() - 1 {
        let (a, b) = (p.pts[i], p.pts[i + 1]);
        let id = grid.chunk_of(Local::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
        match out.last_mut() {
            Some((cur, piece)) if *cur == id => {
                piece.pts.push(b);
                piece.h.push(p.h[i + 1]);
                piece.s.push(p.s[i + 1]);
            }
            _ => out.push((
                id,
                Profile {
                    pts: vec![a, b],
                    h: vec![p.h[i], p.h[i + 1]],
                    s: vec![p.s[i], p.s[i + 1]],
                },
            )),
        }
    }
    out
}

/// Road, sidewalk, bridge and railway meshes per chunk.
/// Junction areas (ADR 0025): trim radius per node, clusters of junctions,
/// hull corners with the road height at each, and the hull per cluster root.
struct Junctions {
    has_vehicular: Vec<bool>,
    radius: Vec<f64>,
    root: Vec<usize>,
    members_of: std::collections::HashMap<usize, Vec<usize>>,
    corners: Vec<Vec<Coord<f64>>>,
    corner_hs: Vec<Vec<f64>>,
    node_vehicular: Vec<bool>,
    hulls: Vec<Option<Polygon<f64>>>,
}

fn junction_geometry(net: &RoadNetwork, roads: &[Profile]) -> Junctions {
    // Trim radius per node: junctions of 3+ edges keep the widest half width clear.
    // Where roads for vehicles meet, they alone shape the junction; footways
    // and paths only join it, so the hull does not spread over verges.
    let mut has_vehicular = vec![false; net.nodes.len()];
    for e in net.edges.iter().filter(|e| e.class.is_vehicular()) {
        has_vehicular[e.from as usize] = true;
        has_vehicular[e.to as usize] = true;
    }
    let shapes = |e: &RoadEdge, n: u32| e.class.is_vehicular() || !has_vehicular[n as usize];
    let mut radius = vec![0.0f64; net.nodes.len()];
    for e in &net.edges {
        let hw = e.width / 2.0;
        for n in [e.from, e.to] {
            if net.nodes[n as usize].degree >= 3 && shapes(e, n) {
                radius[n as usize] = radius[n as usize].max(hw + 1.0);
            }
        }
    }
    // Junction clusters (ADR 0025): junctions joined by a short vehicular edge
    // that is one half of a dual carriageway (oneway or link), or whose areas
    // overlap, become one junction; the edges inside are covered by its hull.
    let mut parent: Vec<usize> = (0..net.nodes.len()).collect();
    fn find(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut internal = vec![false; net.edges.len()];
    // Bounds of each cluster (min x, min y, max x, max y), kept at the root.
    let mut ext: Vec<[f64; 4]> = net
        .nodes
        .iter()
        .map(|n| [n.pos.x, n.pos.y, n.pos.x, n.pos.y])
        .collect();
    for (k, (e, p)) in net.edges.iter().zip(roads).enumerate() {
        let (a, b) = (e.from as usize, e.to as usize);
        if a == b || !e.class.is_vehicular() || radius[a] == 0.0 || radius[b] == 0.0 || p.pts.len() < 2 {
            continue;
        }
        let len = p.length();
        let dual = (e.oneway || e.link) && len <= JUNCTION_MERGE_M;
        if dual || len < radius[a] + radius[b] + 0.3 {
            let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
            if ra != rb {
                let (x, y) = (ext[ra], ext[rb]);
                let u = [x[0].min(y[0]), x[1].min(y[1]), x[2].max(y[2]), x[3].max(y[3])];
                if (u[2] - u[0]).hypot(u[3] - u[1]) > JUNCTION_CLUSTER_M {
                    continue;
                }
                parent[ra] = rb;
                ext[rb] = u;
            }
            internal[k] = true;
        }
    }
    let root: Vec<usize> = (0..net.nodes.len()).map(|i| find(&mut parent, i)).collect();
    let mut members_of: std::collections::HashMap<usize, Vec<usize>> = Default::default();
    for (k, &r) in root.iter().enumerate() {
        members_of.entry(r).or_default().push(k);
    }

    // Junction corners collected from trimmed edge ends.
    let mut corners: Vec<Vec<Coord<f64>>> = vec![Vec::new(); net.nodes.len()];
    let mut node_vehicular = vec![false; net.nodes.len()];
    // Road height at each corner, so the hull follows the slopes it joins.
    let mut corner_hs: Vec<Vec<f64>> = vec![Vec::new(); net.nodes.len()];

    // Junction polygons, one per cluster.
    for ((e, p), &inside) in net.edges.iter().zip(roads).zip(&internal) {
        if p.pts.len() < 2 || inside {
            continue;
        }
        let hw = e.width / 2.0;
        let len = p.length();
        for (node, t, dir) in [
            (e.from, radius[e.from as usize].min(len), 1.0),
            (e.to, (len - radius[e.to as usize]).max(0.0), -1.0),
        ] {
            if net.nodes[node as usize].degree < 2 || !shapes(e, node) {
                continue;
            }
            let (c, ch) = p.at(t);
            let (c2, _) = p.at((t + dir * 0.5).clamp(0.0, len));
            let (dx, dy) = (c2.x - c.x, c2.y - c.y);
            let l = dx.hypot(dy).max(1e-9);
            let nrm = (-dy / l, dx / l);
            let r = root[node as usize];
            corner_hs[r].extend([ch, ch]);
            corners[r].push(Coord {
                x: c.x + nrm.0 * hw,
                y: c.y + nrm.1 * hw,
            });
            corners[r].push(Coord {
                x: c.x - nrm.0 * hw,
                y: c.y - nrm.1 * hw,
            });
            node_vehicular[r] |= e.class.is_vehicular();
        }
    }
    // Hull per cluster root, so paths that only join a junction stop at its edge.
    let hulls: Vec<Option<Polygon<f64>>> = corners
        .iter()
        .map(|cs| {
            (cs.len() >= 4)
                .then(|| MultiPoint::new(cs.iter().map(|c| Point::from(*c)).collect()).convex_hull())
        })
        .collect();
    Junctions {
        has_vehicular,
        radius,
        root,
        members_of,
        corners,
        corner_hs,
        node_vehicular,
        hulls,
    }
}

/// Profiles across every junction hull (centre to each corner, and along the
/// hull ring) with the hull's heights, for conforming the terrain under it.
pub fn junction_spokes(net: &RoadNetwork, roads: &[Profile]) -> Vec<Profile> {
    let j = junction_geometry(net, roads);
    let mut out = Vec::new();
    let line = |a: Local, ha: f64, b: Local, hb: f64| {
        let d = (b.x - a.x).hypot(b.y - a.y);
        Profile {
            pts: vec![a, b],
            s: vec![0.0, d.max(1e-6)],
            h: vec![ha, hb],
        }
    };
    let mut roots: Vec<usize> = j.members_of.keys().copied().collect();
    roots.sort_unstable();
    for r in roots {
        let Some(hull) = &j.hulls[r] else { continue };
        let (cs, hs) = (&j.corners[r], &j.corner_hs[r]);
        let hc = hs.iter().sum::<f64>() / hs.len().max(1) as f64;
        let at = |q: Coord<f64>| cs.iter().position(|c| *c == q).map(|k| hs[k]).unwrap_or(hc);
        let m = &j.members_of[&r];
        let n = m.len() as f64;
        let centre = Local::new(
            m.iter().map(|&k| net.nodes[k].pos.x).sum::<f64>() / n,
            m.iter().map(|&k| net.nodes[k].pos.y).sum::<f64>() / n,
        );
        for w in hull.exterior().0.windows(2) {
            let (a, b) = (Local::new(w[0].x, w[0].y), Local::new(w[1].x, w[1].y));
            out.push(line(centre, hc, a, at(w[0])));
            out.push(line(a, at(w[0]), b, at(w[1])));
        }
    }
    out
}

pub fn meshes(
    map: &MapData,
    node_h: &[f64],
    roads: &[Profile],
    rails: &[(usize, Profile)],
    hf: &Heightfield,
    grid: &ChunkGrid,
    chunks: &[ChunkId],
) -> BTreeMap<ChunkId, Vec<(RoadMat, Mesh)>> {
    let net = &map.roads;
    let wanted: BTreeSet<ChunkId> = chunks.iter().copied().collect();
    let mut out: BTreeMap<ChunkId, Vec<(RoadMat, Mesh)>> = BTreeMap::new();
    let Junctions {
        has_vehicular,
        radius,
        root,
        members_of,
        corners,
        corner_hs,
        node_vehicular,
        hulls,
    } = junction_geometry(net, roads);
    let shapes = |e: &RoadEdge, n: u32| e.class.is_vehicular() || !has_vehicular[n as usize];
    // Trim at one end: the junction radius, or for a path that does not shape the
    // junction, the distance where it leaves the junction hull.
    let trim = |e: &RoadEdge, p: &Profile, n: u32, from_start: bool| -> f64 {
        let r = radius[n as usize];
        if r == 0.0 || shapes(e, n) {
            return r;
        }
        let Some(h) = &hulls[root[n as usize]] else {
            return r;
        };
        let len = p.length();
        let mut d = 0.0;
        while d < len {
            let (c, _) = p.at(if from_start { d } else { len - d });
            if !h.contains(&Point::new(c.x, c.y)) {
                return d;
            }
            d += 0.25;
        }
        len
    };
    // Junction nodes with traffic signals within 12 m get stop lines (ADR 0025).
    let signals: Vec<Local> = map
        .points
        .iter()
        .filter(|p| p.kind == tm_mapdata::PointKind::TrafficSignals)
        .map(|p| p.pos)
        .collect();
    let signalled: Vec<bool> = net
        .nodes
        .iter()
        .enumerate()
        .map(|(k, n)| radius[k] > 0.0 && signals.iter().any(|s| s.distance(n.pos) < SIGNAL_NODE_M))
        .collect();
    let pieces: Vec<Vec<(ChunkId, RoadMat, Mesh)>> = net
        .edges
        .par_iter()
        .zip(roads.par_iter())
        .map(|(e, p)| {
            let mut v = Vec::new();
            if p.pts.len() < 2 {
                return v;
            }
            let (r0, r1) = (trim(e, p, e.from, true), trim(e, p, e.to, false));
            if p.length() - r0 - r1 < 0.3 {
                return v;
            }
            let t = p.slice(r0, p.length() - r1);
            let hw = e.width / 2.0;
            let mat = surface_mat(e);
            if e.class.is_vehicular() && !e.tunnel && e.width >= 4.0 && t.length() > 6.0 {
                // Stop lines across the inbound lanes where the edge meets a signalled junction.
                let (fwd, back) = lane_split(e);
                let n = e.lanes.max(1) as f64;
                let centre = -hw + fwd as f64 * e.width / n;
                for (end, node) in [(true, e.to), (false, e.from)] {
                    if !signalled[node as usize] || (!end && back == 0) {
                        continue;
                    }
                    let along = if end { t.length() - 0.6 } else { 0.6 };
                    // Inbound lanes: right of the way at its end, left of it at its start.
                    let (c0, c1) = if e.oneway {
                        (-hw, hw)
                    } else if end {
                        (-hw, centre)
                    } else {
                        (centre, hw)
                    };
                    let (c, h) = t.at(along);
                    let id = grid.chunk_of(c);
                    if wanted.contains(&id) {
                        let mut m = Mesh::default();
                        stop_bar(&mut m, &t, along, c0, c1, h, grid.origin(id));
                        v.push((id, RoadMat::Zebra, m));
                    }
                }
            }
            if mat == RoadMat::Lanes && e.markings.drawn && !e.tunnel && t.length() > 20.0 {
                // Turn arrows 6 m before the end of each direction's lanes.
                let mut am = Mesh::default();
                turn_arrows(&mut am, e, &t);
                let id = grid.chunk_of(t.at(t.length() / 2.0).0);
                if !am.positions.is_empty() && wanted.contains(&id) {
                    let o = grid.origin(id);
                    for q in am.positions.iter_mut() {
                        // turn_arrows wrote absolute metres; move to the chunk origin.
                        q[0] -= o.x as f32;
                        q[2] += o.y as f32;
                    }
                    v.push((id, RoadMat::Zebra, am));
                }
            }
            let u1 = if mat == RoadMat::Lanes {
                e.lanes as f32
            } else {
                (e.width / 4.0) as f32
            };
            for (id, part) in by_chunk(&t, grid) {
                if !wanted.contains(&id) {
                    continue;
                }
                let o = grid.origin(id);
                let mut m = Mesh::default();
                // Lane textures repeat every 8 m (dash pattern), other surfaces are 4 m tiles.
                let v_scale = if mat == RoadMat::Lanes { 8.0 } else { 4.0 };
                strip(&mut m, &part, hw, -hw, SURFACE_LIFT, (0.0, u1), v_scale, o);
                v.push((id, mat, m));
                if mat == RoadMat::Lanes && e.markings.drawn && !e.tunnel {
                    let mut lm = Mesh::default();
                    lane_lines(&mut lm, e, &part, o);
                    if !lm.positions.is_empty() {
                        v.push((id, RoadMat::Zebra, lm));
                    }
                }
                if e.bridge {
                    let mut c = Mesh::default();
                    let edge = hw + sidewalk_width(e, true).max(sidewalk_width(e, false));
                    wall(&mut c, &part, edge, -DECK_THICKNESS, SURFACE_LIFT + 0.9, true, o);
                    wall(
                        &mut c,
                        &part,
                        -edge,
                        -DECK_THICKNESS,
                        SURFACE_LIFT + 0.9,
                        false,
                        o,
                    );
                    strip(&mut c, &part, -edge, edge, -DECK_THICKNESS, (0.0, 1.0), 4.0, o);
                    piers(&mut c, &part, hf, o);
                    v.push((id, RoadMat::Concrete, c));
                }
            }
            // Sidewalks stop further from junctions so they stay off the crossing carriageway.
            let q0 = if r0 > 0.0 { r0 + SIDEWALK_W } else { 0.0 };
            let q1 = if r1 > 0.0 { r1 + SIDEWALK_W } else { 0.0 };
            if p.length() - q0 - q1 > 0.5 {
                for (id, part) in by_chunk(&p.slice(q0, p.length() - q1), grid) {
                    if !wanted.contains(&id) {
                        continue;
                    }
                    let o = grid.origin(id);
                    let mut sw = Mesh::default();
                    for left in [true, false] {
                        let w = sidewalk_width(e, left);
                        if w <= 0.0 {
                            continue;
                        }
                        let (a, b) = if left { (hw + w, hw) } else { (-hw, -hw - w) };
                        let kerb = if left {
                            e.markings.kerb_left
                        } else {
                            e.markings.kerb_right
                        }
                        .unwrap_or(CURB_H);
                        strip(
                            &mut sw,
                            &part,
                            a,
                            b,
                            SURFACE_LIFT + kerb.max(0.005),
                            (0.0, (w / 2.0) as f32),
                            2.0,
                            o,
                        );
                        let curb = if left { hw } else { -hw };
                        if kerb > 0.0 {
                            wall(&mut sw, &part, curb, SURFACE_LIFT, SURFACE_LIFT + kerb, !left, o);
                        }
                    }
                    v.push((id, RoadMat::Sidewalk, sw));
                }
            }
            v
        })
        .collect();
    for list in pieces {
        for (id, k, m) in list {
            add(&mut out, id, k, m);
        }
    }

    for (i, cs) in corners.iter().enumerate() {
        let Some(hull) = &hulls[i] else { continue };
        // Cluster centre and height: mean of its nodes.
        let members = &members_of[&i];
        let n = members.len().max(1) as f64;
        let centre = Local::new(
            members.iter().map(|&k| net.nodes[k].pos.x).sum::<f64>() / n,
            members.iter().map(|&k| net.nodes[k].pos.y).sum::<f64>() / n,
        );
        let id = grid.chunk_of(centre);
        if !wanted.contains(&id) {
            continue;
        }
        let ring: &LineString<f64> = hull.exterior();
        if ring.0.len() < 4 {
            continue;
        }
        let o = grid.origin(id);
        let lift = SURFACE_LIFT + 0.01;
        let hs = &corner_hs[i];
        let at = |q: Coord<f64>| {
            cs.iter()
                .position(|c| *c == q)
                .map(|k| hs[k])
                .unwrap_or_else(|| members.iter().map(|&k| node_h[k]).sum::<f64>() / n)
                + lift
        };
        let hc = hs.iter().sum::<f64>() / hs.len().max(1) as f64 + lift;
        let mut m = Mesh::default();
        for w in ring.0.windows(2) {
            let (a, b) = (Local::new(w[0].x, w[0].y), Local::new(w[1].x, w[1].y));
            let uv = |q: Local| [(q.x / 4.0) as f32, (-q.y / 4.0) as f32];
            m.push_tri(
                [gl(centre, hc, o), gl(a, at(w[0]), o), gl(b, at(w[1]), o)],
                [uv(centre), uv(a), uv(b)],
                [0.0, 1.0, 0.0],
            );
        }
        let mat = if node_vehicular[i] {
            RoadMat::Asphalt
        } else {
            RoadMat::Paving
        };
        add(&mut out, id, mat, m);
    }

    // Railways and tram tracks.
    for (li, p) in rails {
        let line = &map.lines[*li];
        for (id, part) in by_chunk(p, grid) {
            if !wanted.contains(&id) {
                continue;
            }
            let o = grid.origin(id);
            let mut m = Mesh::default();
            strip(&mut m, &part, 1.6, -1.6, 0.1, (0.0, 1.0), 3.0, o);
            add(&mut out, id, RoadMat::Rail, m);
            if line.bridge {
                let mut c = Mesh::default();
                wall(&mut c, &part, 2.2, -DECK_THICKNESS, 0.3, true, o);
                wall(&mut c, &part, -2.2, -DECK_THICKNESS, 0.3, false, o);
                strip(&mut c, &part, -2.2, 2.2, -DECK_THICKNESS, (0.0, 1.0), 4.0, o);
                strip(&mut c, &part, 2.2, 1.6, 0.0, (0.0, 1.0), 4.0, o);
                strip(&mut c, &part, -1.6, -2.2, 0.0, (0.0, 1.0), 4.0, o);
                piers(&mut c, &part, hf, o);
                add(&mut out, id, RoadMat::Concrete, c);
            }
        }
    }
    for l in map.lines.iter().filter(|l| l.kind == LineKind::Tram && !l.tunnel) {
        let (pts, s) = densify(&l.points, STEP_M);
        let h = pts.iter().map(|q| hf.sample(*q) as f64 + CORRIDOR_SINK).collect();
        let p = Profile { pts, s, h };
        for (id, part) in by_chunk(&p, grid) {
            if !wanted.contains(&id) {
                continue;
            }
            let mut m = Mesh::default();
            strip(
                &mut m,
                &part,
                1.0,
                -1.0,
                SURFACE_LIFT + 0.03,
                (0.25, 0.75),
                3.0,
                grid.origin(id),
            );
            add(&mut out, id, RoadMat::Rail, m);
        }
    }
    barriers(map, hf, grid, &wanted, &mut out);
    crossings(map, hf, grid, &wanted, &mut out);
    wires(map, hf, grid, &wanted, &mut out);
    portals(map, node_h, hf, grid, &wanted, &mut out);
    for list in out.values_mut() {
        list.sort_by_key(|(k, _)| *k);
    }
    out
}

/// Walls, fences, hedges and guard rails mapped in OSM, standing on the terrain.
fn barriers(
    map: &MapData,
    hf: &Heightfield,
    grid: &ChunkGrid,
    wanted: &BTreeSet<ChunkId>,
    out: &mut BTreeMap<ChunkId, Vec<(RoadMat, Mesh)>>,
) {
    let pieces: Vec<(ChunkId, RoadMat, Mesh)> = map
        .lines
        .par_iter()
        .filter(|l| !l.tunnel && l.points.len() >= 2)
        .flat_map_iter(|l| {
            // (material, half thickness, height above ground, sink below)
            let (mat, half, height) = match l.kind {
                LineKind::Wall => (RoadMat::Wall, 0.15, l.size),
                LineKind::CityWall => (RoadMat::Wall, 0.9, l.size),
                LineKind::RetainingWall => (RoadMat::Wall, 0.2, l.size.min(1.0)),
                LineKind::Fence => (RoadMat::Fence, 0.03, l.size),
                LineKind::GuardRail => (RoadMat::Fence, 0.05, l.size),
                LineKind::Hedge => (RoadMat::Hedge, 0.5, l.size),
                _ => return Vec::new().into_iter(),
            };
            let (pts, s) = densify(&l.points, 2.0);
            if pts.len() < 2 {
                return Vec::new().into_iter();
            }
            let h = pts.iter().map(|q| hf.sample(*q) as f64).collect();
            let p = Profile { pts, s, h };
            let mut v = Vec::new();
            for (id, part) in by_chunk(&p, grid) {
                if !wanted.contains(&id) {
                    continue;
                }
                let o = grid.origin(id);
                let mut m = Mesh::default();
                // Walls follow the ground; their foot sinks 0.5 m so slopes leave no gap.
                wall(&mut m, &part, half, -0.5, height, true, o);
                wall(&mut m, &part, -half, -0.5, height, false, o);
                strip(&mut m, &part, half, -half, height, (0.0, 1.0), 4.0, o);
                v.push((id, mat, m));
            }
            v.into_iter()
        })
        .collect();
    for (id, k, m) in pieces {
        add(out, id, k, m);
    }
}

/// Zebra crossings where a marked `highway=crossing` node lies on a road for vehicles.
fn crossings(
    map: &MapData,
    hf: &Heightfield,
    grid: &ChunkGrid,
    wanted: &BTreeSet<ChunkId>,
    out: &mut BTreeMap<ChunkId, Vec<(RoadMat, Mesh)>>,
) {
    use tm_mapdata::PointKind;
    // Vehicular segments in 25 m cells, to find the road under each crossing.
    const CELL: f64 = 25.0;
    let mut cells: BTreeMap<(i64, i64), Vec<(usize, usize)>> = BTreeMap::new();
    let key = |p: Local| ((p.x / CELL).floor() as i64, (p.y / CELL).floor() as i64);
    for (ei, e) in map.roads.edges.iter().enumerate() {
        if !e.class.is_vehicular() || e.tunnel || e.bridge {
            continue;
        }
        for si in 0..e.points.len().saturating_sub(1) {
            let (a, b) = (e.points[si], e.points[si + 1]);
            let mid = Local::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            let (cx, cy) = key(mid);
            let r = (a.distance(b) / 2.0 / CELL).ceil() as i64;
            for dx in -r..=r {
                for dy in -r..=r {
                    cells.entry((cx + dx, cy + dy)).or_default().push((ei, si));
                }
            }
        }
    }
    for pt in &map.points {
        let signal = pt.kind == PointKind::TrafficSignals;
        if pt.kind != (PointKind::Crossing { marked: true }) && !signal {
            continue;
        }
        let mut best: Option<(f64, usize, usize)> = None;
        let (cx, cy) = key(pt.pos);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for &(ei, si) in cells.get(&(cx + dx, cy + dy)).map(Vec::as_slice).unwrap_or(&[]) {
                    let e = &map.roads.edges[ei];
                    let (a, b) = (e.points[si], e.points[si + 1]);
                    let (vx, vy) = (b.x - a.x, b.y - a.y);
                    let l2 = (vx * vx + vy * vy).max(1e-9);
                    let t = (((pt.pos.x - a.x) * vx + (pt.pos.y - a.y) * vy) / l2).clamp(0.0, 1.0);
                    let d = (a.x + vx * t - pt.pos.x).hypot(a.y + vy * t - pt.pos.y);
                    if d < 1.5 && best.is_none_or(|(bd, ..)| d < bd) {
                        best = Some((d, ei, si));
                    }
                }
            }
        }
        let Some((_, ei, si)) = best else { continue };
        let e = &map.roads.edges[ei];
        let (a, b) = (e.points[si], e.points[si + 1]);
        let l = a.distance(b).max(1e-9);
        let (dx, dy) = ((b.x - a.x) / l, (b.y - a.y) / l);
        // 4 m wide band along the road, as long as the carriageway is wide.
        let hw = e.width / 2.0;
        let c = pt.pos;
        if signal {
            // Stop lines 3 m before a signal that is not at a junction (ADR 0025):
            // solid white 0.4 m bars across the carriageway, upstream only on one-way roads.
            let (first, last) = (e.points[0], e.points[e.points.len() - 1]);
            if c.distance(first) < SIGNAL_NODE_M || c.distance(last) < SIGNAL_NODE_M {
                continue;
            }
            let sides: &[f64] = if e.oneway { &[-3.0] } else { &[-3.0, 3.0] };
            for &off in sides {
                let q = Local::new(c.x + dx * off, c.y + dy * off);
                let id = grid.chunk_of(q);
                if !wanted.contains(&id) {
                    continue;
                }
                let o = grid.origin(id);
                let corner = |along: f64, across: f64| {
                    let p = Local::new(q.x + dx * along - dy * across, q.y + dy * along + dx * across);
                    gl(p, hf.sample(p) as f64 + CORRIDOR_SINK + SURFACE_LIFT + 0.08, o)
                };
                let (a0, a1, b1, b0) = (
                    corner(-0.2, hw),
                    corner(0.2, hw),
                    corner(0.2, -hw),
                    corner(-0.2, -hw),
                );
                // v = 0.25 is inside the white bar of the zebra texture.
                let uv = |u: f32| [u, 0.25];
                let mut m = Mesh::default();
                m.push_tri([a0, a1, b1], [uv(0.0), uv(0.1), uv(0.1)], [0.0, 1.0, 0.0]);
                m.push_tri([a0, b1, b0], [uv(0.0), uv(0.1), uv(0.0)], [0.0, 1.0, 0.0]);
                add(out, id, RoadMat::Zebra, m);
            }
            continue;
        }
        let id = grid.chunk_of(c);
        if !wanted.contains(&id) {
            continue;
        }
        let o = grid.origin(id);
        let p = Profile {
            pts: vec![
                Local::new(c.x - dy * hw, c.y + dx * hw),
                Local::new(c.x + dy * hw, c.y - dx * hw),
            ],
            s: vec![0.0, e.width],
            h: vec![hf.sample(c) as f64; 2],
        };
        let p = Profile {
            h: p.pts
                .iter()
                .map(|q| hf.sample(*q) as f64 + CORRIDOR_SINK)
                .collect(),
            ..p
        };
        let mut m = Mesh::default();
        // u across the bars (one bar plus gap per metre of road), v along the road.
        strip(&mut m, &p, 2.0, -2.0, SURFACE_LIFT + 0.08, (0.0, 1.0), 1.0, o);
        add(out, id, RoadMat::Zebra, m);
    }
}

/// A traffic signal this close to a junction node controls it.
const SIGNAL_NODE_M: f64 = 12.0;

/// A 0.4 m solid bar across the profile at arc length `along`, between lateral
/// offsets `c0` and `c1` (left positive).
fn stop_bar(m: &mut Mesh, p: &Profile, along: f64, c0: f64, c1: f64, h: f64, o: Local) {
    let (a, _) = p.at(along - 0.2);
    let (b, _) = p.at(along + 0.2);
    let l = a.distance(b).max(1e-9);
    let (dx, dy) = ((b.x - a.x) / l, (b.y - a.y) / l);
    let q = |base: Local, off: f64| {
        gl(
            Local::new(base.x - dy * off, base.y + dx * off),
            h + PAINT_LIFT,
            o,
        )
    };
    let quad = [q(a, c0), q(b, c0), q(b, c1), q(a, c1)];
    let uv = [[0.0, 0.25]; 3];
    m.push_tri([quad[0], quad[1], quad[2]], uv, [0.0, 1.0, 0.0]);
    m.push_tri([quad[0], quad[2], quad[3]], uv, [0.0, 1.0, 0.0]);
}

/// Height of painted markings over the road surface.
const PAINT_LIFT: f64 = SURFACE_LIFT + 0.08;
/// Lane line width, dash and gap (dashed lines 3 m / 6 m).
const LINE_HALF_W: f64 = 0.06;
const DASH_M: f64 = 3.0;
const GAP_M: f64 = 6.0;

/// Lanes on the right of the way direction (forward) and on the left (backward).
fn lane_split(e: &RoadEdge) -> (u32, u32) {
    if e.oneway {
        return (e.lanes, 0);
    }
    let b = e.markings.backward.unwrap_or(e.lanes / 2).min(e.lanes);
    (e.lanes - b, b)
}

/// A painted line of half width `hw` at lateral offset `off` (left positive),
/// between arc lengths `t0` and `t1` of the profile.
fn paint(m: &mut Mesh, p: &Profile, off: f64, hw: f64, t0: f64, t1: f64, o: Local) {
    if t1 - t0 < 0.05 {
        return;
    }
    let mut q = p.slice(t0, t1);
    // Constant v = 0.25 lies inside the white bar of the zebra texture.
    q.s.iter_mut().for_each(|s| *s = 0.25);
    strip(m, &q, off + hw, off - hw, PAINT_LIFT, (0.0, 0.1), 1.0, o);
}

/// Lane lines of one road part (ADR 0025): dashed between lanes of one
/// direction, the centre line between directions solid with `overtaking=no`
/// and doubled on roads of four or more lanes. Right-hand traffic.
fn lane_lines(m: &mut Mesh, e: &RoadEdge, p: &Profile, o: Local) {
    let n = e.lanes.max(1);
    if n < 2 {
        return;
    }
    let lw = e.width / n as f64;
    let hw = e.width / 2.0;
    let (fwd, back) = lane_split(e);
    let (t0, t1) = (p.s[0], *p.s.last().unwrap_or(&0.0));
    let dashed = |m: &mut Mesh, off: f64| {
        // Dashes keyed to the arc length so they continue across chunks.
        let mut s = (t0 / (DASH_M + GAP_M)).floor() * (DASH_M + GAP_M);
        while s < t1 {
            paint(m, p, off, LINE_HALF_W, s.max(t0), (s + DASH_M).min(t1), o);
            s += DASH_M + GAP_M;
        }
    };
    for k in 1..n {
        let off = -hw + k as f64 * lw;
        if !e.oneway && k == fwd && back > 0 {
            if n >= 4 {
                paint(m, p, off - 0.12, LINE_HALF_W, t0, t1, o);
                paint(m, p, off + 0.12, LINE_HALF_W, t0, t1, o);
            } else if e.markings.solid_centre {
                paint(m, p, off, LINE_HALF_W, t0, t1, o);
            } else {
                dashed(m, off);
            }
        } else {
            dashed(m, off);
        }
    }
}

/// Arrow outline per turn value in a lane frame: (along, left) metres, the tip
/// pointing along +x; triangles as point triples.
fn arrow_tris(turn: &str) -> Vec<[(f64, f64); 3]> {
    let rect =
        |a0: f64, a1: f64, c0: f64, c1: f64| [[(a0, c0), (a1, c0), (a1, c1)], [(a0, c0), (a1, c1), (a0, c1)]];
    let mut out: Vec<[(f64, f64); 3]> = Vec::new();
    let mut shaft = false;
    for v in turn.split(';') {
        match v.trim() {
            "through" => {
                shaft = true;
                out.extend(rect(2.6, 3.6, -0.08, 0.08));
                out.push([(3.6, -0.3), (5.0, 0.0), (3.6, 0.3)]);
            }
            v @ ("left" | "slight_left" | "sharp_left" | "right" | "slight_right" | "sharp_right") => {
                shaft = true;
                let s: f64 = if v.ends_with("left") { 1.0 } else { -1.0 };
                let (c0, c1) = (0.08 * s, 0.55 * s);
                out.extend(rect(2.2, 2.38, c0.min(c1), c0.max(c1)));
                out.push([(1.95, c1), (2.29, c1 + 0.6 * s), (2.63, c1)]);
            }
            _ => {}
        }
    }
    if shaft {
        out.extend(rect(0.0, 2.6, -0.08, 0.08));
    }
    // Wind every triangle counter-clockwise seen from above (x along, y left).
    for t in out.iter_mut() {
        let [a, b, c] = *t;
        if (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0) < 0.0 {
            *t = [a, c, b];
        }
    }
    out
}

/// Turn arrows from `turn:lanes` (ADR 0025), 6 m before the end of the lanes
/// in each travel direction; positions in absolute metres (glTF axes, origin 0).
fn turn_arrows(m: &mut Mesh, e: &RoadEdge, p: &Profile) {
    let n = e.lanes.max(1);
    let lw = e.width / n as f64;
    let hw = e.width / 2.0;
    let (fwd, back) = lane_split(e);
    let len = p.length();
    let zero = Local::new(0.0, 0.0);
    // (turns, lanes, forward?): forward lanes run left to right from the centre to the right kerb.
    for (turns, count, forward) in [
        (&e.markings.turn_forward, fwd, true),
        (&e.markings.turn_backward, back, false),
    ] {
        if turns.len() != count as usize || count == 0 {
            continue;
        }
        // Arrow base 11 m from the end it points to, tip 6 m from it.
        let base_t = if forward { len - 11.0 } else { 11.0 };
        let (c, h) = p.at(base_t);
        let (c2, _) = p.at(if forward { base_t + 1.0 } else { base_t - 1.0 });
        let l = c.distance(c2).max(1e-9);
        let (dx, dy) = ((c2.x - c.x) / l, (c2.y - c.y) / l);
        for (k, turn) in turns.iter().enumerate() {
            // Lane k counted from the left in travel direction; its centre offset
            // across the road (left of the way positive).
            let off = if forward {
                -hw + (fwd as f64 - k as f64 - 0.5) * lw
            } else {
                hw - (back as f64 - k as f64 - 0.5) * lw
            };
            // Travel-frame left (-dy, dx); lateral position relative to the way's left.
            let way_left = if forward { (-dy, dx) } else { (dy, -dx) };
            let centre = Local::new(c.x + way_left.0 * off, c.y + way_left.1 * off);
            for tri in arrow_tris(turn) {
                let q = tri.map(|(a, l)| {
                    let pt = Local::new(centre.x + dx * a - dy * l, centre.y + dy * a + dx * l);
                    gl(pt, h + PAINT_LIFT, zero)
                });
                m.push_tri(q, [[0.0, 0.25]; 3], [0.0, 1.0, 0.0]);
            }
        }
    }
}

/// Tunnel portals (ADR 0025): a concrete frame with a dark opening where a
/// mapped road or railway tunnel meets an open way. Only where tunnels are mapped.
fn portals(
    map: &MapData,
    node_h: &[f64],
    hf: &Heightfield,
    grid: &ChunkGrid,
    wanted: &BTreeSet<ChunkId>,
    out: &mut BTreeMap<ChunkId, Vec<(RoadMat, Mesh)>>,
) {
    let net = &map.roads;
    // (position, unit direction into the tunnel, base height, half width, opening height)
    type End = (Local, (f64, f64), f64, f64, f64);
    let mut ends: Vec<End> = Vec::new();
    let mut open = vec![false; net.nodes.len()];
    for e in net.edges.iter().filter(|e| !e.tunnel) {
        open[e.from as usize] = true;
        open[e.to as usize] = true;
    }
    for e in net
        .edges
        .iter()
        .filter(|e| e.tunnel && e.class.is_vehicular() && e.points.len() >= 2)
    {
        let half = e.width / 2.0 + sidewalk_width(e, true).max(sidewalk_width(e, false)) + 0.3;
        for (node, a, b) in [
            (e.from, e.points[0], e.points[1]),
            (e.to, e.points[e.points.len() - 1], e.points[e.points.len() - 2]),
        ] {
            if open[node as usize] {
                let l = a.distance(b).max(1e-9);
                ends.push((
                    a,
                    ((b.x - a.x) / l, (b.y - a.y) / l),
                    node_h[node as usize],
                    half,
                    4.8,
                ));
            }
        }
    }
    let rails: Vec<&tm_mapdata::Line> = map
        .lines
        .iter()
        .filter(|l| {
            matches!(
                l.kind,
                LineKind::Rail
                    | LineKind::Tram
                    | LineKind::LightRail
                    | LineKind::NarrowGauge
                    | LineKind::Subway
            )
        })
        .filter(|l| l.points.len() >= 2)
        .collect();
    for l in rails.iter().filter(|l| l.tunnel) {
        let n = l.points.len();
        for (a, b) in [(l.points[0], l.points[1]), (l.points[n - 1], l.points[n - 2])] {
            let joins_open = rails.iter().filter(|o| !o.tunnel).any(|o| {
                [o.points[0], o.points[o.points.len() - 1]]
                    .iter()
                    .any(|q| q.distance(a) < 0.5)
            });
            if joins_open {
                let len = a.distance(b).max(1e-9);
                ends.push((
                    a,
                    ((b.x - a.x) / len, (b.y - a.y) / len),
                    hf.sample(a) as f64,
                    2.6,
                    6.2,
                ));
            }
        }
    }
    for (c, (dx, dy), h, half, height) in ends {
        let id = grid.chunk_of(c);
        if !wanted.contains(&id) {
            continue;
        }
        let o = grid.origin(id);
        let (mut frame, mut dark) = (Mesh::default(), Mesh::default());
        // Point at `along` into the tunnel, `left` of its axis, `up` over the base.
        let at = |along: f64, left: f64, up: f64| {
            gl(
                Local::new(c.x + dx * along - dy * left, c.y + dy * along + dx * left),
                h + up,
                o,
            )
        };
        let face = |m: &mut Mesh, q: [[f32; 3]; 4], n: [f32; 3]| {
            let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
            m.push_tri([q[0], q[1], q[2]], [uv[0], uv[1], uv[2]], n);
            m.push_tri([q[0], q[2], q[3]], [uv[0], uv[2], uv[3]], n);
        };
        // Outward normals in glTF axes for the directions along, left and up.
        let n_along = [dx as f32, 0.0, -dy as f32];
        let n_left = [-dy as f32, 0.0, -dx as f32];
        let solid = |m: &mut Mesh, a0: f64, a1: f64, l0: f64, l1: f64, z0: f64, z1: f64| {
            face(
                m,
                [at(a0, l0, z0), at(a0, l1, z0), at(a0, l1, z1), at(a0, l0, z1)],
                n_along.map(|v| -v),
            );
            face(
                m,
                [at(a1, l0, z0), at(a1, l1, z0), at(a1, l1, z1), at(a1, l0, z1)],
                n_along,
            );
            face(
                m,
                [at(a0, l1, z0), at(a1, l1, z0), at(a1, l1, z1), at(a0, l1, z1)],
                n_left,
            );
            face(
                m,
                [at(a0, l0, z0), at(a1, l0, z0), at(a1, l0, z1), at(a0, l0, z1)],
                n_left.map(|v| -v),
            );
            face(
                m,
                [at(a0, l0, z1), at(a1, l0, z1), at(a1, l1, z1), at(a0, l1, z1)],
                [0.0, 1.0, 0.0],
            );
        };
        // Pillars, header and head wall reaching into the slope above.
        solid(&mut frame, 0.0, 1.2, half, half + 1.5, -0.5, height + 2.5);
        solid(&mut frame, 0.0, 1.2, -half - 1.5, -half, -0.5, height + 2.5);
        solid(&mut frame, 0.0, 1.2, -half, half, height, height + 2.5);
        // Dark opening 1.2 m inside, facing out.
        face(
            &mut dark,
            [
                at(1.2, -half, -0.3),
                at(1.2, half, -0.3),
                at(1.2, half, height),
                at(1.2, -half, height),
            ],
            n_along.map(|v| -v),
        );
        add(out, id, RoadMat::Concrete, frame);
        add(out, id, RoadMat::Dark, dark);
    }
}

/// Overhead wires of mapped power lines between their supports (ADR 0025):
/// three conductors on transmission lines (cross arm tips at +-4.5 m and the
/// top at +4 m), two on minor lines; each sags 3 % of the span in a parabola.
fn wires(
    map: &MapData,
    hf: &Heightfield,
    grid: &ChunkGrid,
    wanted: &BTreeSet<ChunkId>,
    out: &mut BTreeMap<ChunkId, Vec<(RoadMat, Mesh)>>,
) {
    for l in map
        .lines
        .iter()
        .filter(|l| matches!(l.kind, LineKind::PowerLine | LineKind::MinorLine))
    {
        let conductors: &[(f64, f64)] = if l.kind == LineKind::PowerLine {
            &[(-4.5, 0.0), (4.5, 0.0), (0.0, 4.0)]
        } else {
            &[(-0.8, 0.0), (0.8, 0.0)]
        };
        for w in l.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            let span = a.distance(b);
            if span < 1.0 || span > 800.0 {
                continue;
            }
            let (dx, dy) = ((b.x - a.x) / span, (b.y - a.y) / span);
            let (ha, hb) = (hf.sample(a) as f64 + l.size, hf.sample(b) as f64 + l.size);
            let steps = (span / 10.0).ceil().max(2.0) as usize;
            for &(side, up) in conductors {
                let pts: Vec<(Local, f64)> = (0..=steps)
                    .map(|k| {
                        let f = k as f64 / steps as f64;
                        let p = Local::new(
                            a.x + (b.x - a.x) * f - dy * side,
                            a.y + (b.y - a.y) * f + dx * side,
                        );
                        let sag = 4.0 * 0.03 * span * f * (1.0 - f);
                        (p, ha + (hb - ha) * f + up - sag)
                    })
                    .collect();
                for s in pts.windows(2) {
                    let ((p0, h0), (p1, h1)) = (s[0], s[1]);
                    let mid = Local::new((p0.x + p1.x) / 2.0, (p0.y + p1.y) / 2.0);
                    let id = grid.chunk_of(mid);
                    if !wanted.contains(&id) {
                        continue;
                    }
                    let o = grid.origin(id);
                    // A thin cross-shaped ribbon (3 cm), visible from every side.
                    let r = 0.015;
                    let mut m = Mesh::default();
                    for (ox, oy, oz) in [(-dy * r, dx * r, 0.0), (0.0, 0.0, r)] {
                        let q = |p: Local, h: f64, sgn: f64| {
                            gl(Local::new(p.x + ox * sgn, p.y + oy * sgn), h + oz * sgn, o)
                        };
                        let quad = [q(p0, h0, -1.0), q(p1, h1, -1.0), q(p1, h1, 1.0), q(p0, h0, 1.0)];
                        let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
                        let nrm = if oz == 0.0 {
                            [0.0, 1.0, 0.0]
                        } else {
                            [dy as f32, 0.0, dx as f32]
                        };
                        for n in [nrm, nrm.map(|c| -c)] {
                            m.push_tri([quad[0], quad[1], quad[2]], [uv[0], uv[1], uv[2]], n);
                            m.push_tri([quad[0], quad[2], quad[3]], [uv[0], uv[2], uv[3]], n);
                        }
                    }
                    add(out, id, RoadMat::Fence, m);
                }
            }
        }
    }
}

/// Simple square piers every 25 m where the deck is well above the ground.
fn piers(mesh: &mut Mesh, p: &Profile, hf: &Heightfield, o: Local) {
    let start = (p.s[0] / 25.0).ceil() * 25.0;
    let end = *p.s.last().unwrap_or(&0.0);
    let mut t = start;
    while t < end {
        let (c, h) = p.at(t);
        let g = hf.sample(c) as f64;
        let top = h - DECK_THICKNESS;
        if top - g > 2.0 {
            let r = 0.6;
            let q = |dx: f64, dy: f64| Local::new(c.x + dx, c.y + dy);
            let sides = [
                (q(-r, -r), q(r, -r), [0.0, 0.0, 1.0f32]),
                (q(r, -r), q(r, r), [1.0, 0.0, 0.0]),
                (q(r, r), q(-r, r), [0.0, 0.0, -1.0]),
                (q(-r, r), q(-r, -r), [-1.0, 0.0, 0.0]),
            ];
            for (a, b, n) in sides {
                let (pa0, pb0, pa1, pb1) =
                    (gl(a, g - 0.5, o), gl(b, g - 0.5, o), gl(a, top, o), gl(b, top, o));
                let hgt = (top - g) as f32 / 4.0;
                mesh.push_tri([pa0, pb0, pb1], [[0.0, 0.0], [0.5, 0.0], [0.5, hgt]], n);
                mesh.push_tri([pa0, pb1, pa1], [[0.0, 0.0], [0.5, hgt], [0.0, hgt]], n);
            }
        }
        t += 25.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(h: f32) -> Heightfield {
        Heightfield::new(Local::new(-100.0, -100.0), 2.0, 101, 101, h)
    }

    #[test]
    fn profile_pins_ends_and_clamps_grade() {
        let mut hf = flat(0.0);
        // A 10 m spike in the middle of the road.
        for iy in 45..56 {
            for ix in 48..53 {
                hf.set(ix, iy, 10.0);
            }
        }
        let (pts, s) = densify(&[Local::new(-80.0, 0.0), Local::new(80.0, 0.0)], STEP_M);
        let p = ground_profile(pts, s, &hf, (Some(0.0), Some(1.0)), 0.1, 12.0);
        assert_eq!(p.h[0], 0.0);
        assert_eq!(*p.h.last().unwrap(), 1.0);
        for i in 1..p.h.len() {
            let g = (p.h[i] - p.h[i - 1]).abs() / (p.s[i] - p.s[i - 1]);
            assert!(g <= 0.1 + 1e-9, "grade {g}");
        }
        assert!(
            p.h.iter().cloned().fold(f64::MIN, f64::max) < 6.0,
            "spike not smoothed"
        );
    }

    #[test]
    fn bridge_clears_valley_with_ramps() {
        // Over flat ground (e.g. crossing another road) the deck rises by the clearance.
        let hf = flat(0.0);
        let (pts, s) = densify(&[Local::new(-90.0, 0.0), Local::new(90.0, 0.0)], STEP_M);
        let p = bridge_profile(pts, s, &hf, 0.0, 0.0, 1);
        assert_eq!(p.h[0], 0.0);
        assert!(p.h.iter().all(|&h| h >= 0.0));
        let mid = p.h[p.h.len() / 2];
        assert!(mid > 4.0, "deck {mid}");
    }

    #[test]
    fn conform_flattens_corridor() {
        let mut hf = flat(0.0);
        for iy in 0..101 {
            for ix in 0..101 {
                hf.set(ix, iy, iy as f32 * 0.5); // slope across the road
            }
        }
        let (pts, s) = densify(&[Local::new(-60.0, 0.0), Local::new(60.0, 0.0)], STEP_M);
        let p = Profile {
            h: vec![25.0; pts.len()],
            pts,
            s,
        };
        conform(
            &mut hf,
            &[Corridor {
                profile: &p,
                half: 4.0,
                shoulder: 6.0,
                sink: CORRIDOR_SINK,
                only_lower: false,
            }],
        );
        let at = |y: f64| hf.sample(Local::new(0.0, y));
        assert!((at(0.0) - (25.0 - CORRIDOR_SINK) as f32).abs() < 0.01);
        assert!((at(2.0) - (25.0 - CORRIDOR_SINK) as f32).abs() < 0.01);
        assert!(
            (at(30.0) - 32.5).abs() < 0.01,
            "far terrain untouched: {}",
            at(30.0)
        );
    }

    #[test]
    fn strip_faces_up() {
        let (pts, s) = densify(
            &[
                Local::new(0.0, 0.0),
                Local::new(10.0, 0.0),
                Local::new(10.0, 10.0),
            ],
            STEP_M,
        );
        let p = Profile {
            h: vec![0.0; pts.len()],
            pts,
            s,
        };
        let mut m = Mesh::default();
        strip(&mut m, &p, 3.0, -3.0, 0.0, (0.0, 1.0), 8.0, Local::new(0.0, 0.0));
        for t in m.indices.chunks(3) {
            let q = |i: u32| m.positions[i as usize];
            let (a, b, c) = (q(t[0]), q(t[1]), q(t[2]));
            let ny = (b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]);
            assert!(ny > 0.0, "strip triangle faces down");
        }
    }
}
