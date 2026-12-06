//! Building meshes: walls standing on the terrain and roofs.
//!
//! Roofs are a height function over the footprint's minimum rotated
//! rectangle. Each shape has a few planar faces (regions); every region is
//! clipped with the footprint and triangulated, so roofs also work on
//! L-shaped or irregular footprints. Wall tops follow the same function, so
//! gable ends close by themselves. See ADR 0004.

use geo::{
    Area, BooleanOps, Coord, LineString, MinimumRotatedRect, MultiPolygon, Polygon, TriangulateEarcut,
};
use tm_core::{Heightfield, Local};
use tm_mapdata::{Building, Mass, RoofShape};

use crate::mesh::Mesh;

/// Width of one window bay and height of one storey in the facade texture.
pub const BAY_M: f64 = 3.2;
pub const STOREY_M: f64 = 3.0;
/// Size of one roof texture tile in metres.
pub const ROOF_TILE_M: f64 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FacadeStyle {
    Residential,
    Commercial,
    Industrial,
    Stone,
    /// Ground floor with a shop window (a shop is mapped in the building).
    Shop,
    /// Prefabricated concrete panel blocks (1955-1995 estates).
    Panel,
    /// Glass curtain wall, only where `building:material` is glass or mirror.
    Glass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RoofStyle {
    Flat,
    Tiles,
    /// Sheet metal (`roof:material` metal, tin, copper, zinc...).
    Metal,
    Slate,
}

fn roof_style(shape_flat: bool, material: Option<&str>) -> RoofStyle {
    match material {
        Some("metal" | "tin" | "copper" | "zinc" | "steel" | "aluminium" | "metal_sheet") => RoofStyle::Metal,
        Some("slate") => RoofStyle::Slate,
        Some("roof_tiles" | "tiles" | "tile" | "clay" | "concrete_tiles") if !shape_flat => RoofStyle::Tiles,
        _ if shape_flat => RoofStyle::Flat,
        _ => RoofStyle::Tiles,
    }
}

/// Material of a mesh part: style plus an sRGB tint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MatKey {
    Facade(FacadeStyle, [u8; 3]),
    Roof(RoofStyle, [u8; 3]),
}

/// Parse an OSM colour (`#rrggbb`, `#rgb` or a common name).
pub fn parse_colour(v: &str) -> Option<[u8; 3]> {
    let s = v.trim().to_ascii_lowercase();
    if let Some(h) = s.strip_prefix('#') {
        let hex = |x: &str| u8::from_str_radix(x, 16).ok();
        return match h.len() {
            6 => Some([hex(&h[0..2])?, hex(&h[2..4])?, hex(&h[4..6])?]),
            3 => {
                let d = |i: usize| hex(&h[i..i + 1]).map(|x| x * 17);
                Some([d(0)?, d(1)?, d(2)?])
            }
            _ => None,
        };
    }
    Some(match s.as_str() {
        "white" => [240, 238, 232],
        "black" => [40, 40, 40],
        "grey" | "gray" => [150, 150, 148],
        "lightgrey" | "lightgray" | "silver" => [196, 196, 192],
        "darkgrey" | "darkgray" => [100, 100, 100],
        "red" => [170, 60, 50],
        "darkred" | "maroon" => [120, 40, 35],
        "brown" => [125, 85, 60],
        "orange" => [215, 140, 70],
        "yellow" => [225, 205, 110],
        "beige" => [225, 210, 175],
        "cream" | "ivory" => [238, 230, 205],
        "tan" => [205, 180, 140],
        "green" => [100, 140, 90],
        "darkgreen" => [60, 95, 60],
        "blue" => [90, 120, 170],
        "lightblue" => [160, 190, 215],
        "pink" => [225, 170, 170],
        "salmon" => [225, 150, 125],
        "terracotta" => [170, 85, 60],
        _ => return None,
    })
}

// Plaster tones of Central European towns: off-white, ochre, pale yellow, grey, peach.
const PLASTER: [[u8; 3]; 8] = [
    [226, 216, 194],
    [214, 198, 166],
    [232, 228, 216],
    [206, 188, 156],
    [198, 194, 184],
    [222, 198, 160],
    [210, 206, 196],
    [226, 204, 182],
];
// Terracotta, dark red, anthracite, brown and weathered clay tiles.
/// Light greys and pastels of renovated panel blocks.
const PANEL: [[u8; 3]; 6] = [
    [214, 212, 204],
    [226, 214, 186],
    [206, 214, 206],
    [222, 200, 180],
    [200, 206, 214],
    [230, 222, 206],
];

const ROOF_TILES: [[u8; 3]; 5] = [
    [150, 72, 52],
    [122, 60, 46],
    [74, 72, 72],
    [104, 78, 62],
    [138, 86, 64],
];

/// Roof colour of a mass (sRGB): `roof:colour`, else the default for its roof
/// material, varied by the building's OSM id. Also used by tools/fidelity.
pub fn roof_colour(building_id: i64, m: &Mass) -> [u8; 3] {
    let seed = hash(building_id);
    let roof_style = roof_style(m.roof.shape == RoofShape::Flat, m.roof.material.as_deref());
    m.roof
        .colour
        .as_deref()
        .and_then(parse_colour)
        .unwrap_or(match roof_style {
            RoofStyle::Flat => [118, 116, 112],
            RoofStyle::Tiles => ROOF_TILES[((seed >> 8) % ROOF_TILES.len() as u64) as usize],
            RoofStyle::Metal if m.roof.material.as_deref() == Some("copper") => [96, 150, 128],
            RoofStyle::Metal => [150, 153, 156],
            RoofStyle::Slate => [84, 88, 96],
        })
}

fn hash(id: i64) -> u64 {
    let mut h = (id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 31;
    h.wrapping_mul(0xBF58_476D_1CE4_E5B9) >> 17
}

/// Snap a colour to 5 bits per channel so similar colours share a material.
fn quantise(c: [u8; 3]) -> [u8; 3] {
    c.map(|v| (v & 0xF8) | 4)
}

fn facade_style(kind: &str, material: Option<&str>, levels: Option<f64>, year: Option<i32>) -> FacadeStyle {
    if matches!(material, Some("glass" | "mirror")) {
        return FacadeStyle::Glass;
    }
    if matches!(material, Some("panel" | "concrete_panel" | "prefabricated")) {
        return FacadeStyle::Panel;
    }
    // Tall blocks of flats from the panel era; the year rules out older or newer ones
    // when it is tagged.
    if matches!(kind, "apartments" | "residential" | "dormitory")
        && levels.unwrap_or(0.0) >= 7.0
        && year.is_none_or(|y| (1955..=1995).contains(&y))
        && material.is_none_or(|m| m == "concrete")
    {
        return FacadeStyle::Panel;
    }
    if matches!(
        material,
        Some("stone") | Some("brick") | Some("sandstone") | Some("limestone")
    ) {
        return FacadeStyle::Stone;
    }
    match kind {
        "commercial" | "office" | "retail" | "hotel" | "hospital" | "university" | "train_station" => {
            FacadeStyle::Commercial
        }
        "industrial" | "warehouse" | "manufacture" | "hangar" | "garage" | "garages" | "shed" | "hut"
        | "barn" | "stable" | "farm_auxiliary" | "service" | "transformer_tower" | "carport" | "kiosk"
        | "roof" | "greenhouse" | "storage_tank" | "parking" => FacadeStyle::Industrial,
        "church" | "chapel" | "cathedral" | "castle" | "temple" | "mosque" | "synagogue" | "ruins" => {
            FacadeStyle::Stone
        }
        _ => FacadeStyle::Residential,
    }
}

/// Roof height above the wall top at a point, for a given roof frame.
struct RoofFrame {
    shape: RoofShape,
    height: f64,
    centre: Local,
    /// Unit vector along the ridge, and across it.
    u: (f64, f64),
    v: (f64, f64),
    /// Half lengths along `u` and `v`.
    hl: f64,
    hw: f64,
}

impl RoofFrame {
    fn st(&self, x: f64, y: f64) -> (f64, f64) {
        let (dx, dy) = (x - self.centre.x, y - self.centre.y);
        (dx * self.u.0 + dy * self.u.1, dx * self.v.0 + dy * self.v.1)
    }

    fn world(&self, s: f64, t: f64) -> Coord<f64> {
        Coord {
            x: self.centre.x + s * self.u.0 + t * self.v.0,
            y: self.centre.y + s * self.u.1 + t * self.v.1,
        }
    }

    fn h(&self, x: f64, y: f64) -> f64 {
        let (s, t) = self.st(x, y);
        let (hl, hw, h) = (self.hl, self.hw, self.height);
        let v = match self.shape {
            RoofShape::Flat => 0.0,
            RoofShape::Skillion => h * (0.5 - t / (2.0 * hw)),
            RoofShape::Gabled => h * (1.0 - t.abs() / hw),
            RoofShape::Round => h * (1.0 - (t / hw).powi(2)).max(0.0).sqrt(),
            RoofShape::Hipped if hl > hw => h * (1.0 - t.abs() / hw).min((hl - s.abs()) / hw),
            _ => h * (1.0 - s.abs() / hl).min(1.0 - t.abs() / hw),
        };
        v.clamp(0.0, h)
    }

    /// Planar regions of the roof in world coordinates (slightly enlarged).
    fn regions(&self) -> Vec<Polygon<f64>> {
        let (l, w) = (self.hl * 1.002 + 0.01, self.hw * 1.002 + 0.01);
        let poly = |pts: &[(f64, f64)]| {
            let mut c: Vec<Coord<f64>> = pts.iter().map(|&(s, t)| self.world(s, t)).collect();
            c.push(c[0]);
            Polygon::new(LineString::new(c), vec![])
        };
        match self.shape {
            RoofShape::Flat | RoofShape::Skillion => vec![poly(&[(-l, -w), (l, -w), (l, w), (-l, w)])],
            RoofShape::Round => (0..8)
                .map(|i| {
                    let (t0, t1) = (-w + 2.0 * w * i as f64 / 8.0, -w + 2.0 * w * (i + 1) as f64 / 8.0);
                    poly(&[(-l, t0), (l, t0), (l, t1), (-l, t1)])
                })
                .collect(),
            RoofShape::Gabled => vec![
                poly(&[(-l, 0.0), (l, 0.0), (l, w), (-l, w)]),
                poly(&[(-l, -w), (l, -w), (l, 0.0), (-l, 0.0)]),
            ],
            RoofShape::Hipped if self.hl > self.hw => {
                let r = l - w;
                vec![
                    poly(&[(-r, 0.0), (r, 0.0), (l, w), (-l, w)]),
                    poly(&[(-l, -w), (l, -w), (r, 0.0), (-r, 0.0)]),
                    poly(&[(r, 0.0), (l, -w), (l, w)]),
                    poly(&[(-r, 0.0), (-l, w), (-l, -w)]),
                ]
            }
            _ => vec![
                poly(&[(0.0, 0.0), (l, -w), (l, w)]),
                poly(&[(0.0, 0.0), (l, w), (-l, w)]),
                poly(&[(0.0, 0.0), (-l, w), (-l, -w)]),
                poly(&[(0.0, 0.0), (-l, -w), (l, -w)]),
            ],
        }
    }
}

fn roof_frame(m: &Mass) -> RoofFrame {
    // Fallback for shapes the skeleton or radial roofs did not build
    // (and the main method for flat, skillion and round roofs).
    let shape = match m.roof.shape {
        RoofShape::Flat => RoofShape::Flat,
        RoofShape::Skillion => RoofShape::Skillion,
        RoofShape::Round => RoofShape::Round,
        RoofShape::Gabled | RoofShape::Gambrel | RoofShape::Saltbox => RoofShape::Gabled,
        RoofShape::Hipped | RoofShape::HalfHipped | RoofShape::Mansard => RoofShape::Hipped,
        RoofShape::Pyramidal | RoofShape::Dome | RoofShape::Onion => RoofShape::Pyramidal,
    };
    let fallback = RoofFrame {
        shape: RoofShape::Flat,
        height: 0.0,
        centre: Local::new(0.0, 0.0),
        u: (1.0, 0.0),
        v: (0.0, 1.0),
        hl: 1.0,
        hw: 1.0,
    };
    if shape == RoofShape::Flat || m.roof.height <= 0.0 {
        return fallback;
    }
    let Some(rect) = m.footprint.exterior().minimum_rotated_rect() else {
        return fallback;
    };
    let c = &rect.exterior().0;
    if c.len() < 4 {
        return fallback;
    }
    let e1 = (c[1].x - c[0].x, c[1].y - c[0].y);
    let e2 = (c[2].x - c[1].x, c[2].y - c[1].y);
    let (l1, l2) = (e1.0.hypot(e1.1), e2.0.hypot(e2.1));
    if l1 < 0.5 || l2 < 0.5 {
        return fallback;
    }
    let centre = Local::new((c[0].x + c[2].x) / 2.0, (c[0].y + c[2].y) / 2.0);
    // Ridge along the long side, unless roof:orientation=across.
    let (mut long, mut short, mut hl, mut hw) =
        ((e1.0 / l1, e1.1 / l1), (e2.0 / l2, e2.1 / l2), l1 / 2.0, l2 / 2.0);
    if l2 > l1 {
        std::mem::swap(&mut long, &mut short);
        std::mem::swap(&mut hl, &mut hw);
    }
    if m.roof.across == Some(true) {
        std::mem::swap(&mut long, &mut short);
        std::mem::swap(&mut hl, &mut hw);
    }
    let mut frame = RoofFrame {
        shape,
        height: m.roof.height,
        centre,
        u: long,
        v: short,
        hl,
        hw,
    };
    // The slope faces `dir`: for skillion roofs the high side is opposite,
    // for gabled and round roofs the ridge runs across it.
    if matches!(shape, RoofShape::Skillion | RoofShape::Gabled | RoofShape::Round)
        && let Some(dir) = m.roof.direction
    {
        // The roof faces `dir` (downhill), so the high side is opposite.
        let a = dir.to_radians();
        let down = (a.sin(), a.cos());
        let (d1, d2) = (
            down.0 * long.0 + down.1 * long.1,
            down.0 * short.0 + down.1 * short.1,
        );
        if d1.abs() > d2.abs() {
            frame.u = short;
            frame.v = if d1 > 0.0 { long } else { (-long.0, -long.1) };
            frame.hl = hw;
            frame.hw = hl;
        } else {
            frame.v = if d2 > 0.0 { short } else { (-short.0, -short.1) };
        }
    }
    frame
}

#[inline]
fn gl(x: f64, y: f64, h: f64, o: Local) -> [f32; 3] {
    [(x - o.x) as f32, h as f32, -(y - o.y) as f32]
}

/// Intersection parameter of segment a-b with segment c-d, if any.
fn seg_hit(a: Coord<f64>, b: Coord<f64>, c: Coord<f64>, d: Coord<f64>) -> Option<f64> {
    let r = (b.x - a.x, b.y - a.y);
    let s = (d.x - c.x, d.y - c.y);
    let den = r.0 * s.1 - r.1 * s.0;
    if den.abs() < 1e-12 {
        return None;
    }
    let q = (c.x - a.x, c.y - a.y);
    let t = (q.0 * s.1 - q.1 * s.0) / den;
    let u = (q.0 * r.1 - q.1 * r.0) / den;
    (t > 1e-6 && t < 1.0 - 1e-6 && (-1e-9..=1.0 + 1e-9).contains(&u)).then_some(t)
}

/// Meshes of one building, keyed by material, relative to `origin`.
pub fn building_meshes(b: &Building, hf: &Heightfield, origin: Local) -> Vec<(MatKey, Mesh)> {
    let mut out: Vec<(MatKey, Mesh)> = Vec::new();
    let mut put = |k: MatKey, m: Mesh| {
        if m.is_empty() {
            return;
        }
        match out.iter_mut().find(|(key, _)| *key == k) {
            Some((_, e)) => e.append(&m),
            None => out.push((k, m)),
        }
    };
    // One ground reference per building, so parts line up: the lowest
    // terrain along the outline, sampled at least every 2 m.
    let mut ground = f64::MAX;
    for w in b.outline.exterior().0.windows(2) {
        let (a, c) = (w[0], w[1]);
        let steps = ((c.x - a.x).hypot(c.y - a.y) / 2.0).ceil().max(1.0) as usize;
        for i in 0..steps {
            let t = i as f64 / steps as f64;
            let h = hf.sample(Local::new(a.x + (c.x - a.x) * t, a.y + (c.y - a.y) * t)) as f64;
            ground = ground.min(h);
        }
    }
    if !ground.is_finite() {
        return out;
    }
    let seed = hash(b.osm_id);
    for m in &b.masses {
        // A shop front on the lowest storey of masses that stand on the ground.
        let shop_h = (b.shopfront && m.base < 0.5 && m.wall_top - m.base >= 5.0)
            .then(|| (m.wall_top - m.base) / ((m.wall_top - m.base) / STOREY_M).round().max(1.0));
        let (walls, shop, roof) = match &m.lod2 {
            Some(l) => {
                let (w, r) = lod2_meshes(l, ground, origin);
                (w, Mesh::default(), r)
            }
            None => mass_meshes_split(m, ground, origin, shop_h),
        };
        let style = facade_style(&b.kind, m.material.as_deref(), m.levels, b.year);
        let wall_colour = m.colour.as_deref().and_then(parse_colour).unwrap_or(match style {
            FacadeStyle::Industrial => [196, 194, 188],
            FacadeStyle::Stone => [206, 196, 176],
            FacadeStyle::Glass => [150, 162, 170],
            FacadeStyle::Panel => PANEL[(seed % PANEL.len() as u64) as usize],
            _ => PLASTER[(seed % PLASTER.len() as u64) as usize],
        });
        let roof_style = roof_style(m.roof.shape == RoofShape::Flat, m.roof.material.as_deref());
        let roof_colour = roof_colour(b.osm_id, m);
        put(MatKey::Facade(FacadeStyle::Shop, quantise(wall_colour)), shop);
        put(MatKey::Facade(style, quantise(wall_colour)), walls);
        put(MatKey::Roof(roof_style, quantise(roof_colour)), roof);
    }
    out
}

/// Walls and roof from surveyed LoD2 triangles (z above `ground`). Walls get
/// facade UVs (bays along the wall, storeys up), roofs the planar tile UVs.
pub fn lod2_meshes(l: &tm_mapdata::buildings::Lod2, ground: f64, origin: Local) -> (Mesh, Mesh) {
    let mut walls = Mesh::default();
    let mut roof = Mesh::default();
    let normal = |t: &[[f64; 3]; 3]| {
        let u = [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]];
        let v = [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        n.map(|c| c / len)
    };
    for t in &l.walls {
        let n = normal(t);
        // Horizontal direction along the wall.
        let (hx, hy) = {
            let (x, y) = (-n[1], n[0]);
            let len = x.hypot(y);
            if len < 1e-6 {
                (1.0, 0.0)
            } else {
                (x / len, y / len)
            }
        };
        let pos = t.map(|p| gl(p[0], p[1], ground + p[2], origin));
        let uv = t.map(|p| {
            [
                ((p[0] * hx + p[1] * hy) / BAY_M) as f32,
                (-p[2] / STOREY_M) as f32,
            ]
        });
        walls.push_tri(pos, uv, [n[0] as f32, n[2] as f32, -n[1] as f32]);
    }
    for t in &l.roof {
        let n = normal(t);
        let pos = t.map(|p| gl(p[0], p[1], ground + p[2], origin));
        let uv = t.map(|p| [(p[0] / ROOF_TILE_M) as f32, (-p[1] / ROOF_TILE_M) as f32]);
        let up = if n[2] < 0.0 { n.map(|c| -c) } else { n };
        roof.push_tri(pos, uv, [up[0] as f32, up[2] as f32, -up[1] as f32]);
    }
    (walls, roof)
}

/// Walls and roof of one mass. `ground` is the lowest terrain height under
/// the building outline.
/// Roof built from the skeleton or as rings, when the shape and footprint allow it.
fn built_roof(m: &Mass) -> Option<crate::roof::RoofGeom> {
    use crate::roof::{radial_roof, skeleton_roof};
    let (fp, h) = (&m.footprint, m.roof.height);
    if h <= 0.0 {
        return None;
    }
    match m.roof.shape {
        RoofShape::Flat | RoofShape::Skillion | RoofShape::Round => None,
        RoofShape::Pyramidal | RoofShape::Dome | RoofShape::Onion => {
            radial_roof(fp, m.roof.shape, h).or_else(|| skeleton_roof(fp, RoofShape::Hipped, h))
        }
        // roof:orientation=across and a tagged slope direction are defined on
        // rectangles: the frame handles them.
        _ if m.roof.across == Some(true) => None,
        RoofShape::Gabled | RoofShape::Gambrel | RoofShape::Saltbox if m.roof.direction.is_some() => None,
        s => skeleton_roof(fp, s, h).or_else(|| {
            // No clean gable ends (squares, courtyards): rectangles use the
            // frame below, other outlines a skeleton hip of the same profile.
            let rect = fp
                .exterior()
                .minimum_rotated_rect()
                .map(|r| fp.unsigned_area() / r.unsigned_area().max(1e-9))
                .unwrap_or(0.0);
            let hip = if s == RoofShape::Gambrel {
                RoofShape::Mansard
            } else {
                RoofShape::Hipped
            };
            (rect < 0.9 || !fp.interiors().is_empty())
                .then(|| skeleton_roof(fp, hip, h))
                .flatten()
        }),
    }
}

pub fn mass_meshes(m: &Mass, ground: f64, origin: Local) -> (Mesh, Mesh) {
    let (walls, _, roof) = mass_meshes_split(m, ground, origin, None);
    (walls, roof)
}

/// Like [`mass_meshes`], with the walls below `split` metres above the mass base
/// returned separately (the ground floor), as (upper walls, ground floor, roof).
pub fn mass_meshes_split(m: &Mass, ground: f64, origin: Local, split: Option<f64>) -> (Mesh, Mesh, Mesh) {
    let built = built_roof(m);
    let frame = if built.is_some() {
        RoofFrame {
            shape: RoofShape::Flat,
            height: 0.0,
            centre: Local::new(0.0, 0.0),
            u: (1.0, 0.0),
            v: (0.0, 1.0),
            hl: 1.0,
            hw: 1.0,
        }
    } else {
        roof_frame(m)
    };
    let bottom = if m.base > 0.0 {
        ground + m.base
    } else {
        ground - 0.3
    };
    let v0 = ground + m.base;
    let top = ground + m.wall_top;
    let storeys = ((m.wall_top - m.base) / STOREY_M).round().max(1.0);
    let storey = (m.wall_top - m.base) / storeys;
    let regions = frame.regions();
    let breaks: Vec<(Coord<f64>, Coord<f64>)> = if frame.shape == RoofShape::Flat {
        Vec::new()
    } else {
        regions
            .iter()
            .flat_map(|r| r.exterior().lines().map(|l| (l.start, l.end)))
            .collect()
    };

    let mut walls = Mesh::default();
    let mut lower = Mesh::default();
    let split_h = split.map(|s| ground + m.base + s);
    let rings = std::iter::once(m.footprint.exterior()).chain(m.footprint.interiors());
    for ring in rings {
        for w in ring.0.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = (b.x - a.x).hypot(b.y - a.y);
            if len < 0.05 {
                continue;
            }
            // Outward normal for counter-clockwise exteriors and clockwise holes.
            let n2 = ((b.y - a.y) / len, -(b.x - a.x) / len);
            let outward = [n2.0 as f32, 0.0, -n2.1 as f32];
            let mut ts = vec![0.0, 1.0];
            for (c, d) in &breaks {
                if let Some(t) = seg_hit(a, b, *c, *d) {
                    ts.push(t);
                }
            }
            ts.sort_by(f64::total_cmp);
            ts.dedup_by(|x, y| (*x - *y).abs() < 1e-6);
            let bays = (len / BAY_M).round().max(1.0);
            for pair in ts.windows(2) {
                let p = |t: f64| Coord {
                    x: a.x + (b.x - a.x) * t,
                    y: a.y + (b.y - a.y) * t,
                };
                let (p0, p1) = (p(pair[0]), p(pair[1]));
                let (h0, h1) = (top + frame.h(p0.x, p0.y), top + frame.h(p1.x, p1.y));
                let (u0, u1) = ((pair[0] * bays) as f32, (pair[1] * bays) as f32);
                let v = |h: f64| (-(h - v0) / storey) as f32;
                let q = [
                    gl(p0.x, p0.y, bottom, origin),
                    gl(p1.x, p1.y, bottom, origin),
                    gl(p1.x, p1.y, h1, origin),
                    gl(p0.x, p0.y, h0, origin),
                ];
                // Ground floor band, if any, when the wall rises well above it.
                let lo = match split_h {
                    Some(s) if s < h0.min(h1) - 0.5 => {
                        let g = [q[0], q[1], gl(p1.x, p1.y, s, origin), gl(p0.x, p0.y, s, origin)];
                        let guv = [[u0, v(bottom)], [u1, v(bottom)], [u1, v(s)], [u0, v(s)]];
                        lower.push_tri([g[0], g[1], g[2]], [guv[0], guv[1], guv[2]], outward);
                        lower.push_tri([g[0], g[2], g[3]], [guv[0], guv[2], guv[3]], outward);
                        Some(s)
                    }
                    _ => None,
                };
                let (q, uv) = match lo {
                    Some(s) => (
                        [gl(p0.x, p0.y, s, origin), gl(p1.x, p1.y, s, origin), q[2], q[3]],
                        [[u0, v(s)], [u1, v(s)], [u1, v(h1)], [u0, v(h0)]],
                    ),
                    None => (q, [[u0, v(bottom)], [u1, v(bottom)], [u1, v(h1)], [u0, v(h0)]]),
                };
                walls.push_tri([q[0], q[1], q[2]], [uv[0], uv[1], uv[2]], outward);
                walls.push_tri([q[0], q[2], q[3]], [uv[0], uv[2], uv[3]], outward);
            }
        }
    }

    let mut roof = Mesh::default();
    if let Some(g) = built {
        let v = |h: f64| (-(h - v0) / storey) as f32;
        for (tri, n) in &g.gables {
            let outward = [n[0] as f32, 0.0, -n[1] as f32];
            let along = |p: &[f64; 3]| ((p[0] * -n[1] + p[1] * n[0]) / BAY_M) as f32;
            let pos = tri.map(|p| gl(p[0], p[1], top + p[2], origin));
            let uv = tri.map(|p| [along(&p), v(top + p[2])]);
            walls.push_tri(pos, uv, outward);
        }
        for (tri, uv) in &g.roof {
            let pos = tri.map(|p| gl(p[0], p[1], top + p[2], origin));
            let uv = uv.map(|q| [(q[0] / ROOF_TILE_M) as f32, (-q[1] / ROOF_TILE_M) as f32]);
            roof.push_tri(pos, uv, [0.0, 1.0, 0.0]);
        }
        return (walls, lower, roof);
    }
    let fp = MultiPolygon::new(vec![m.footprint.clone()]);
    let pieces: Vec<Polygon<f64>> = if frame.shape == RoofShape::Flat {
        vec![m.footprint.clone()]
    } else {
        regions
            .iter()
            .flat_map(|r| fp.intersection(&MultiPolygon::new(vec![r.clone()])).0)
            .collect()
    };
    for piece in pieces {
        let tri = piece.earcut_triangulation();
        for t in tri.triangle_indices.chunks(3) {
            let p = |i: usize| {
                let [x, y] = tri.vertices[t[i]];
                (
                    gl(x, y, top + frame.h(x, y), origin),
                    [(x / ROOF_TILE_M) as f32, (-y / ROOF_TILE_M) as f32],
                )
            };
            let (a, b, c) = (p(0), p(1), p(2));
            roof.push_tri([a.0, b.0, c.0], [a.1, b.1, c.1], [0.0, 1.0, 0.0]);
        }
    }
    (walls, lower, roof)
}

/// Chunk a building belongs to (that of an interior point of its outline),
/// if that chunk is wanted. The bounding box test first skips buildings far
/// from the wanted chunks cheaply, which matters when a large level is built
/// tile by tile.
fn home_chunk(
    b: &Building,
    grid: &tm_core::ChunkGrid,
    wanted: &std::collections::BTreeSet<tm_core::ChunkId>,
    extent: (Local, Local),
) -> Option<tm_core::ChunkId> {
    use geo::{BoundingRect, InteriorPoint};
    let r = b.outline.bounding_rect()?;
    if r.max().x < extent.0.x || r.min().x > extent.1.x || r.max().y < extent.0.y || r.min().y > extent.1.y {
        return None;
    }
    let p = b.outline.interior_point()?;
    let id = grid.chunk_of(Local::new(p.x(), p.y()));
    wanted.contains(&id).then_some(id)
}

fn chunk_extent(grid: &tm_core::ChunkGrid, chunks: &[tm_core::ChunkId]) -> (Local, Local) {
    let mut lo = Local::new(f64::MAX, f64::MAX);
    let mut hi = Local::new(f64::MIN, f64::MIN);
    for id in chunks {
        let o = grid.origin(*id);
        lo = Local::new(lo.x.min(o.x), lo.y.min(o.y));
        hi = Local::new(hi.x.max(o.x + grid.size), hi.y.max(o.y + grid.size));
    }
    (lo, hi)
}

/// Cut buildings that reach past the chunks at the chunk edge (there is no
/// terrain under the rest): outline and masses become their largest piece inside;
/// masses with nothing inside are dropped. Buildings fully inside are untouched.
pub fn clip_to_chunks(buildings: &mut Vec<Building>, grid: &tm_core::ChunkGrid, chunks: &[tm_core::ChunkId]) {
    use geo::{Area, BooleanOps, BoundingRect, Coord, Rect};
    if chunks.is_empty() {
        return;
    }
    let (lo, hi) = chunk_extent(grid, chunks);
    let rect = Rect::new(Coord { x: lo.x, y: lo.y }, Coord { x: hi.x, y: hi.y });
    let clip = rect.to_polygon();
    let inside = |p: &geo::Polygon<f64>| {
        p.bounding_rect()
            .is_some_and(|r| r.min().x >= lo.x && r.min().y >= lo.y && r.max().x <= hi.x && r.max().y <= hi.y)
    };
    let cut = |p: &geo::Polygon<f64>| -> Option<geo::Polygon<f64>> {
        p.intersection(&clip)
            .into_iter()
            .filter(|q| q.unsigned_area() >= 4.0)
            .max_by(|a, b| a.unsigned_area().total_cmp(&b.unsigned_area()))
    };
    buildings.retain_mut(|b| {
        if inside(&b.outline) {
            return true;
        }
        let Some(o) = cut(&b.outline) else {
            return false;
        };
        b.outline = o;
        b.masses.retain_mut(|m| {
            if inside(&m.footprint) {
                return true;
            }
            match cut(&m.footprint) {
                Some(f) => {
                    m.footprint = f;
                    // Surveyed surfaces cannot be cut cleanly: keep the mass as a
                    // prism with the surveyed wall and roof heights.
                    m.lod2 = None;
                    true
                }
                None => false,
            }
        });
        !b.masses.is_empty()
    });
}

/// Building meshes for all buildings, grouped per chunk and material and
/// positioned relative to their chunk. A building belongs to the chunk of an
/// interior point of its outline; buildings outside `chunks` are skipped.
pub fn per_chunk(
    buildings: &[Building],
    hf: &Heightfield,
    grid: &tm_core::ChunkGrid,
    chunks: &[tm_core::ChunkId],
) -> std::collections::BTreeMap<tm_core::ChunkId, Vec<(MatKey, Mesh)>> {
    use rayon::prelude::*;
    let wanted: std::collections::BTreeSet<_> = chunks.iter().copied().collect();
    let extent = chunk_extent(grid, chunks);
    let built: Vec<(tm_core::ChunkId, Vec<(MatKey, Mesh)>)> = buildings
        .par_iter()
        .filter_map(|b| {
            let id = home_chunk(b, grid, &wanted, extent)?;
            Some((id, building_meshes(b, hf, grid.origin(id))))
        })
        .collect();
    let mut out: std::collections::BTreeMap<tm_core::ChunkId, Vec<(MatKey, Mesh)>> = Default::default();
    for (id, parts) in built {
        let list = out.entry(id).or_default();
        for (k, m) in parts {
            match list.iter_mut().find(|(key, _)| *key == k) {
                Some((_, e)) => e.append(&m),
                None => list.push((k, m)),
            }
        }
    }
    for list in out.values_mut() {
        list.sort_by_key(|(k, _)| *k);
    }
    out
}

/// Collision boxes per chunk: one oriented box per mass (minimum rotated
/// rectangle from 0.3 m below the lowest ground to the top of the roof).
/// Returned per chunk as one mesh of boxes and as separate convex boxes.
pub fn collision_boxes(
    buildings: &[Building],
    hf: &Heightfield,
    grid: &tm_core::ChunkGrid,
    chunks: &[tm_core::ChunkId],
) -> std::collections::BTreeMap<tm_core::ChunkId, Vec<Mesh>> {
    use rayon::prelude::*;
    let wanted: std::collections::BTreeSet<_> = chunks.iter().copied().collect();
    let extent = chunk_extent(grid, chunks);
    let built: Vec<(tm_core::ChunkId, Vec<Mesh>)> = buildings
        .par_iter()
        .filter_map(|b| {
            let id = home_chunk(b, grid, &wanted, extent)?;
            Some((id, building_boxes(b, hf, grid.origin(id))))
        })
        .collect();
    let mut out: std::collections::BTreeMap<tm_core::ChunkId, Vec<Mesh>> = Default::default();
    for (id, boxes) in built {
        out.entry(id).or_default().extend(boxes);
    }
    out
}

/// Convex collision parts per mass of a building, relative to the chunk origin `o`:
/// the footprint (courtyards included) cut into convex pieces, each a prism from
/// 0.3 m below the lowest ground to the top of the roof. Masses that would need
/// more than [`MAX_PARTS`] pieces fall back to one oriented box.
fn building_boxes(b: &Building, hf: &Heightfield, o: Local) -> Vec<Mesh> {
    let mut out = Vec::new();
    let ground = b
        .outline
        .exterior()
        .0
        .iter()
        .map(|c| hf.sample(Local::new(c.x, c.y)) as f64)
        .fold(f64::MAX, f64::min);
    for m in &b.masses {
        let (z0, z1) = (ground - 0.3 + m.base.max(0.0), ground + m.total_height());
        let pieces = match convex_parts(&m.footprint) {
            Some(p) if p.len() <= MAX_PARTS => p,
            _ => match m.footprint.exterior().minimum_rotated_rect() {
                Some(r) => vec![r.exterior().0.iter().take(4).copied().collect()],
                None => continue,
            },
        };
        for ring in pieces {
            if ring.len() >= 3 {
                out.push(prism_mesh(&ring, z0, z1, o));
            }
        }
    }
    out
}

/// Most convex pieces per mass before falling back to a box.
const MAX_PARTS: usize = 24;

fn cross(a: Coord<f64>, b: Coord<f64>, c: Coord<f64>) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn is_convex(ring: &[Coord<f64>]) -> bool {
    let n = ring.len();
    (0..n).all(|i| cross(ring[i], ring[(i + 1) % n], ring[(i + 2) % n]) >= -1e-6)
}

/// Counter-clockwise convex pieces of a polygon: an ear-cut triangulation whose
/// triangles are merged across shared edges while the result stays convex
/// (Hertel-Mehlhorn style, greedy).
pub fn convex_parts(poly: &Polygon<f64>) -> Option<Vec<Vec<Coord<f64>>>> {
    use geo::TriangulateEarcut;
    let tri = poly.earcut_triangulation();
    let v: Vec<Coord<f64>> = tri.vertices.iter().map(|&[x, y]| Coord { x, y }).collect();
    if tri.triangle_indices.is_empty() {
        return None;
    }
    let mut parts: Vec<Vec<usize>> = tri
        .triangle_indices
        .chunks(3)
        .map(|t| {
            let mut r = vec![t[0], t[1], t[2]];
            if cross(v[r[0]], v[r[1]], v[r[2]]) < 0.0 {
                r.swap(1, 2);
            }
            r
        })
        .collect();
    let mut merged = true;
    while merged {
        merged = false;
        'outer: for i in 0..parts.len() {
            for j in (i + 1)..parts.len() {
                if let Some(r) = merge(&parts[i], &parts[j]) {
                    let pts: Vec<Coord<f64>> = r.iter().map(|&k| v[k]).collect();
                    if is_convex(&pts) {
                        parts[i] = r;
                        parts.swap_remove(j);
                        merged = true;
                        break 'outer;
                    }
                }
            }
        }
    }
    Some(
        parts
            .into_iter()
            .map(|r| r.into_iter().map(|k| v[k]).collect())
            .collect(),
    )
}

/// Join two counter-clockwise rings that share an edge (u -> v in `a`, v -> u in `b`).
fn merge(a: &[usize], b: &[usize]) -> Option<Vec<usize>> {
    let (na, nb) = (a.len(), b.len());
    for i in 0..na {
        let (u, w) = (a[i], a[(i + 1) % na]);
        for j in 0..nb {
            if b[j] == w && b[(j + 1) % nb] == u {
                // a from w round to u, then b from u (exclusive) round to w (exclusive).
                let mut r: Vec<usize> = (0..na).map(|k| a[(i + 1 + k) % na]).collect();
                r.extend((1..nb - 1).map(|k| b[(j + 1 + k) % nb]));
                return Some(r);
            }
        }
    }
    None
}

/// A closed prism over a convex ring between heights `z0` and `z1`.
fn prism_mesh(c: &[Coord<f64>], z0: f64, z1: f64, o: Local) -> Mesh {
    let n = c.len();
    let (cx, cy) = (
        c.iter().map(|p| p.x).sum::<f64>() / n as f64,
        c.iter().map(|p| p.y).sum::<f64>() / n as f64,
    );
    let mid = [(cx - o.x) as f32, ((z0 + z1) / 2.0) as f32, -(cy - o.y) as f32];
    let p = |k: usize, z: f64| gl(c[k].x, c[k].y, z, o);
    let mut mesh = Mesh::default();
    let tri = |mesh: &mut Mesh, a: [f32; 3], b: [f32; 3], d: [f32; 3]| {
        let cen = [
            (a[0] + b[0] + d[0]) / 3.0,
            (a[1] + b[1] + d[1]) / 3.0,
            (a[2] + b[2] + d[2]) / 3.0,
        ];
        let out = [cen[0] - mid[0], cen[1] - mid[1], cen[2] - mid[2]];
        mesh.push_tri([a, b, d], [[0.0; 2]; 3], out);
    };
    for k in 0..n {
        let m = (k + 1) % n;
        tri(&mut mesh, p(k, z0), p(m, z0), p(m, z1));
        tri(&mut mesh, p(k, z0), p(m, z1), p(k, z1));
    }
    for k in 1..n - 1 {
        tri(&mut mesh, p(0, z1), p(k, z1), p(k + 1, z1));
        tri(&mut mesh, p(0, z0), p(k + 1, z0), p(k, z0));
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_shape_splits_into_two_convex_parts() {
        let l = Polygon::new(
            LineString::from(vec![
                (0.0, 0.0),
                (20.0, 0.0),
                (20.0, 8.0),
                (8.0, 8.0),
                (8.0, 20.0),
                (0.0, 20.0),
                (0.0, 0.0),
            ]),
            vec![],
        );
        let parts = convex_parts(&l).unwrap();
        assert_eq!(parts.len(), 2, "{parts:?}");
        assert!(parts.iter().all(|r| is_convex(r)));
        let area: f64 = parts
            .iter()
            .map(|r| Polygon::new(LineString::from(r.clone()), vec![]).unsigned_area())
            .sum();
        assert!((area - 256.0).abs() < 1e-6);
    }
    use geo::polygon;
    use tm_mapdata::Roof;

    fn mass(shape: RoofShape, roof_h: f64) -> Mass {
        Mass {
            osm_id: 1,
            footprint: polygon![(x: 0.0, y: 0.0), (x: 12.0, y: 0.0), (x: 12.0, y: 8.0), (x: 0.0, y: 8.0), (x: 0.0, y: 0.0)],
            base: 0.0,
            wall_top: 6.0,
            roof: Roof {
                shape,
                height: roof_h,
                direction: None,
                across: None,
                colour: None,
                material: None,
                tagged: true,
                colour_source: Default::default(),
            },
            colour: None,
            material: None,
            levels: None,
            height_source: Default::default(),
            lod2: None,
        }
    }

    fn area_xz(m: &Mesh) -> f64 {
        m.indices
            .chunks(3)
            .map(|t| {
                let p = |i: u32| m.positions[i as usize];
                let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
                (((b[0] - a[0]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[0] - a[0])) as f64).abs() / 2.0
            })
            .sum()
    }

    #[test]
    fn flat_box() {
        let (w, r) = mass_meshes(&mass(RoofShape::Flat, 0.0), 100.0, Local::new(0.0, 0.0));
        assert_eq!(w.triangle_count(), 8);
        assert!((area_xz(&r) - 96.0).abs() < 1e-3);
        assert!(r.positions.iter().all(|p| (p[1] - 106.0).abs() < 1e-4));
        assert!(r.normals.iter().all(|n| n[1] > 0.99));
        // Walls face outwards: the south wall (z = 0 side, y = 0) normal points to +z.
        assert!(w.normals.iter().any(|n| n[2] > 0.99));
        assert!(w.positions.iter().map(|p| p[1]).fold(f32::MAX, f32::min) < 100.0);
    }

    #[test]
    fn gabled_and_hipped_cover_footprint() {
        for shape in [
            RoofShape::Gabled,
            RoofShape::Hipped,
            RoofShape::Pyramidal,
            RoofShape::Skillion,
        ] {
            let (w, r) = mass_meshes(&mass(shape, 3.0), 0.0, Local::new(0.0, 0.0));
            assert!(
                (area_xz(&r) - 96.0).abs() < 0.05,
                "{shape:?} area {}",
                area_xz(&r)
            );
            let top = r.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
            assert!(
                (top - 9.0).abs() < 0.01 || shape == RoofShape::Skillion,
                "{shape:?} top {top}"
            );
            assert!(r.normals.iter().all(|n| n[1] > 0.0), "{shape:?} roof faces down");
            // Wall tops reach the roof: the highest wall vertex is above the eaves.
            let wtop = w.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
            if shape == RoofShape::Gabled || shape == RoofShape::Skillion {
                assert!(wtop > 6.5, "{shape:?} gable missing");
            }
        }
    }

    #[test]
    fn building_on_slope_neither_floats_nor_sinks() {
        // Terrain rising 1 m per 2 m eastwards, building 12 m wide.
        let mut hf = Heightfield::new(Local::new(-20.0, -20.0), 2.0, 41, 41, 0.0);
        for iy in 0..41 {
            for ix in 0..41 {
                hf.set(ix, iy, ix as f32);
            }
        }
        let b = Building {
            osm_id: 7,
            kind: "house".into(),
            outline: mass(RoofShape::Flat, 0.0).footprint,
            masses: vec![mass(RoofShape::Gabled, 3.0)],
            shopfront: false,
            year: None,
        };
        let parts = building_meshes(&b, &hf, Local::new(0.0, 0.0));
        let walls = &parts
            .iter()
            .find(|(k, _)| matches!(k, MatKey::Facade(..)))
            .unwrap()
            .1;
        let lowest = walls.positions.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
        // Lowest terrain under the outline is at x = 0: height 10.
        assert!((9.5..=10.0).contains(&lowest), "lowest wall {lowest}");
        // Roof sits on top of the walls (6 m above the reference).
        let roof = &parts
            .iter()
            .find(|(k, _)| matches!(k, MatKey::Roof(..)))
            .unwrap()
            .1;
        let eave = roof.positions.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
        assert!((eave - 16.0).abs() < 0.01, "eave {eave}");
    }

    #[test]
    fn colours() {
        assert_eq!(parse_colour("#ff8000"), Some([255, 128, 0]));
        assert_eq!(parse_colour("#f80"), Some([255, 136, 0]));
        assert_eq!(parse_colour("Beige"), Some([225, 210, 175]));
        assert_eq!(parse_colour("nonsense"), None);
    }
}
