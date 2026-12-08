//! Ground classes on the terrain grid, rasterised from map areas and roads.
//! Used for vertex colours now and for splat maps in the engine profiles.

use geo::{LineString, Polygon};
use rayon::prelude::*;
use tm_core::{ChunkGrid, ChunkId, Local};
use tm_mapdata::{AreaKind, MapData, RoadClass};

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Ground {
    Grass = 0,
    Forest,
    Meadow,
    Farmland,
    Scrub,
    Sand,
    Rock,
    Water,
    Urban,
    Industrial,
    Paved,
    Asphalt,
    Path,
    Rail,
    Wetland,
}

impl Ground {
    /// Vegetation and soil, whose borders are soft in reality.
    pub fn is_natural(self) -> bool {
        matches!(
            self,
            Ground::Grass
                | Ground::Forest
                | Ground::Meadow
                | Ground::Farmland
                | Ground::Scrub
                | Ground::Sand
                | Ground::Rock
                | Ground::Wetland
        )
    }

    pub const ALL: [Ground; 15] = [
        Ground::Grass,
        Ground::Forest,
        Ground::Meadow,
        Ground::Farmland,
        Ground::Scrub,
        Ground::Sand,
        Ground::Rock,
        Ground::Water,
        Ground::Urban,
        Ground::Industrial,
        Ground::Paved,
        Ground::Asphalt,
        Ground::Path,
        Ground::Rail,
        Ground::Wetland,
    ];

    /// Linear RGB colour used for vertex colours.
    pub fn color(self) -> [f32; 3] {
        let srgb: [u8; 3] = match self {
            Ground::Grass => [104, 138, 72],
            Ground::Forest => [62, 92, 50],
            Ground::Meadow => [128, 150, 84],
            Ground::Farmland => [150, 140, 96],
            Ground::Scrub => [96, 112, 70],
            Ground::Sand => [204, 190, 150],
            Ground::Rock => [140, 136, 128],
            Ground::Water => [62, 96, 112],
            Ground::Urban => [140, 136, 126],
            Ground::Industrial => [140, 138, 132],
            Ground::Paved => [150, 144, 134],
            Ground::Asphalt => [78, 78, 82],
            Ground::Path => [176, 160, 128],
            Ground::Rail => [110, 100, 92],
            Ground::Wetland => [92, 116, 88],
        };
        srgb.map(linear)
    }

    pub fn of_area(k: AreaKind) -> Option<Ground> {
        use AreaKind::*;
        Some(match k {
            Water => Ground::Water,
            Forest => Ground::Forest,
            Grass | Park | Pitch | Cemetery | Allotments | School => Ground::Grass,
            Meadow => Ground::Meadow,
            Farmland | Orchard | Vineyard => Ground::Farmland,
            Scrub | Heath => Ground::Scrub,
            Wetland => Ground::Wetland,
            Sand => Ground::Sand,
            Rock => Ground::Rock,
            Residential | Commercial => Ground::Urban,
            Industrial | Railway | Construction => Ground::Industrial,
            Parking | Plaza => Ground::Paved,
            Bridge => return None,
        })
    }

    /// Larger wins when areas overlap (water above forest above landuse).
    fn priority(self) -> u8 {
        match self {
            Ground::Urban | Ground::Industrial | Ground::Farmland => 1,
            Ground::Grass | Ground::Meadow | Ground::Scrub | Ground::Wetland => 2,
            Ground::Forest | Ground::Sand | Ground::Rock => 3,
            Ground::Paved => 4,
            Ground::Water => 5,
            Ground::Path | Ground::Rail | Ground::Asphalt => 6,
        }
    }
}

/// Placement of a raster: cell `(ix, iy)` is centred at
/// `origin + ((ix + 0.5) * spacing, (iy + 0.5) * spacing)`; row 0 is south.
#[derive(Debug, Clone, Copy)]
pub struct Spec {
    pub origin: Local,
    pub spacing: f64,
    pub nx: usize,
    pub ny: usize,
}

impl Spec {
    fn center(&self, ix: usize, iy: usize) -> Local {
        Local::new(
            self.origin.x + (ix as f64 + 0.5) * self.spacing,
            self.origin.y + (iy as f64 + 0.5) * self.spacing,
        )
    }
}

/// One ground class per cell.
pub struct GroundGrid {
    pub spec: Spec,
    pub data: Vec<Ground>,
    /// Index + 1 of the surveyed field (`MapData::fields`) per cell, 0 = none.
    pub field: Vec<u32>,
    /// sRGB colour per field index + 1 (entry 0 unused); `None` for a field
    /// without a crop, whose cells keep their class colour times `field_shade`.
    pub field_colour: Vec<Option<[u8; 3]>>,
    /// Per-field brightness and hue factors (entry 0 unused).
    pub field_shade: Vec<[f32; 3]>,
    /// Index + 1 of the area (`MapData::areas`) with a measured colour that set
    /// the cell's class, 0 = none.
    pub area: Vec<u32>,
    /// sRGB colour per area index + 1 (entry 0 unused).
    pub area_colour: Vec<Option<[u8; 3]>>,
}

impl GroundGrid {
    pub fn get(&self, ix: usize, iy: usize) -> Ground {
        self.data[iy * self.spec.nx + ix]
    }
}

/// Fill every sample whose centre is inside `poly` (even-odd, holes respected).
pub(crate) fn fill_polygon(hf: &Spec, poly: &Polygon<f64>, mut put: impl FnMut(usize, usize)) {
    let rings: Vec<&LineString<f64>> = std::iter::once(poly.exterior()).chain(poly.interiors()).collect();
    let (mut ymin, mut ymax) = (f64::MAX, f64::MIN);
    for c in poly.exterior().0.iter() {
        ymin = ymin.min(c.y);
        ymax = ymax.max(c.y);
    }
    let s = hf.spacing;
    let iy0 = (((ymin - hf.origin.y) / s - 0.5).ceil().max(0.0)) as usize;
    let iy1 = (((ymax - hf.origin.y) / s - 0.5).floor()).min(hf.ny as f64 - 1.0);
    if iy1 < 0.0 {
        return;
    }
    let mut xs: Vec<f64> = Vec::new();
    for iy in iy0..=iy1 as usize {
        let y = hf.origin.y + (iy as f64 + 0.5) * s;
        xs.clear();
        for r in &rings {
            for w in r.0.windows(2) {
                let (a, b) = (w[0], w[1]);
                if (a.y <= y) != (b.y <= y) {
                    xs.push(a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x));
                }
            }
        }
        xs.sort_by(f64::total_cmp);
        for pair in xs.chunks(2) {
            if pair.len() < 2 {
                break;
            }
            let x0 = ((pair[0] - hf.origin.x) / s - 0.5).ceil().max(0.0) as usize;
            let x1 = ((pair[1] - hf.origin.x) / s - 0.5).floor();
            if x1 < 0.0 {
                continue;
            }
            for ix in x0..=(x1 as usize).min(hf.nx - 1) {
                put(ix, iy);
            }
        }
    }
}

/// Stamp a band of `half` metres around a polyline.
fn fill_band(hf: &Spec, pts: &[Local], half: f64, mut put: impl FnMut(usize, usize)) {
    let s = hf.spacing;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len2 = (dx * dx + dy * dy).max(1e-12);
        let x0 = ((a.x.min(b.x) - half - hf.origin.x) / s).floor().max(0.0) as usize;
        let x1 = ((a.x.max(b.x) + half - hf.origin.x) / s).ceil();
        let y0 = ((a.y.min(b.y) - half - hf.origin.y) / s).floor().max(0.0) as usize;
        let y1 = ((a.y.max(b.y) + half - hf.origin.y) / s).ceil();
        if x1 < 0.0 || y1 < 0.0 {
            continue;
        }
        for iy in y0..=(y1 as usize).min(hf.ny - 1) {
            for ix in x0..=(x1 as usize).min(hf.nx - 1) {
                let p = hf.center(ix, iy);
                let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0);
                let (qx, qy) = (a.x + t * dx - p.x, a.y + t * dy - p.y);
                if qx * qx + qy * qy <= half * half {
                    put(ix, iy);
                }
            }
        }
    }
}

/// Rasterise areas, then roads and railways on top. `background` gives the
/// ground where OSM maps nothing (land cover from satellites); grass without it.
pub fn classify(
    map: &MapData,
    spec: Spec,
    background: &(dyn Fn(Local) -> Option<Ground> + Sync),
) -> GroundGrid {
    let hf = &spec;
    let mut data: Vec<Ground> = (0..hf.nx * hf.ny)
        .into_par_iter()
        .map(|i| background(hf.center(i % hf.nx, i / hf.nx)).unwrap_or(Ground::Grass))
        .collect();
    let mut prio = vec![0u8; hf.nx * hf.ny];
    let nx = hf.nx;
    let put = |g: Ground| {
        let p = g.priority();
        move |data: &mut Vec<Ground>, prio: &mut Vec<u8>, ix: usize, iy: usize| {
            let i = iy * nx + ix;
            if p >= prio[i] {
                prio[i] = p;
                data[i] = g;
            }
        }
    };
    let mut area = vec![0u32; hf.nx * hf.ny];
    let mut area_colour = vec![None];
    for (k, a) in map.areas.iter().enumerate() {
        area_colour.push(a.colour);
        if a.layer < 0 {
            continue;
        }
        if let Some(g) = Ground::of_area(a.kind) {
            let f = put(g);
            let measured = a.colour.is_some();
            fill_polygon(hf, &a.polygon, |ix, iy| {
                f(&mut data, &mut prio, ix, iy);
                let i = iy * nx + ix;
                if measured && data[i] == g {
                    area[i] = k as u32 + 1;
                }
            });
        }
    }
    // Surveyed fields (ADR 0026) replace landuse and land cover, not forest,
    // water or paving: their borders and crops are measured.
    let mut field = vec![0u32; hf.nx * hf.ny];
    let mut field_colour = vec![None];
    let mut field_shade = vec![[1.0f32; 3]];
    for (k, f) in map.fields.iter().enumerate() {
        let g = if f.crop.is_grass() {
            Ground::Meadow
        } else {
            Ground::Farmland
        };
        if let Some(c) = f.colour {
            // Measured from the orthophoto (ADR 0032): the field's own colour.
            field_shade.push([1.0; 3]);
            field_colour.push(Some(c));
            fill_polygon(hf, &f.polygon, |ix, iy| {
                let i = iy * nx + ix;
                if prio[i] <= 2 {
                    prio[i] = 2;
                    if f.crop != tm_mapdata::fields::Crop::Unknown {
                        data[i] = g;
                    }
                    if matches!(data[i], Ground::Farmland | Ground::Meadow) {
                        field[i] = k as u32 + 1;
                    }
                }
            });
            continue;
        }
        let c = f.crop.colour();
        // Per-field brightness and hue spread (+-7 %), so neighbouring fields of
        // one crop still show their border.
        let h = (f.id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let v = 0.93 + ((h >> 40) & 0xFF) as f32 / 255.0 * 0.14;
        let w = 0.97 + ((h >> 24) & 0xFF) as f32 / 255.0 * 0.06;
        field_shade.push([v * w, v, v / w]);
        if f.crop == tm_mapdata::fields::Crop::Unknown {
            // Predicted boundary, no crop: mark farmland and meadow cells only,
            // the class (from landuse or land cover) stays.
            field_colour.push(None);
            fill_polygon(hf, &f.polygon, |ix, iy| {
                let i = iy * nx + ix;
                if prio[i] <= 2 && matches!(data[i], Ground::Farmland | Ground::Meadow) && field[i] == 0 {
                    field[i] = k as u32 + 1;
                }
            });
            continue;
        }
        field_colour.push(Some([
            (c[0] as f32 * v * w).min(255.0) as u8,
            (c[1] as f32 * v).min(255.0) as u8,
            (c[2] as f32 * v / w).min(255.0) as u8,
        ]));
        fill_polygon(hf, &f.polygon, |ix, iy| {
            let i = iy * nx + ix;
            if prio[i] <= 2 {
                prio[i] = 2;
                data[i] = g;
                field[i] = k as u32 + 1;
            }
        });
    }
    // Ground under buildings: paved, so the base of walls never sits on grass.
    for b in &map.buildings {
        let f = put(Ground::Paved);
        fill_polygon(hf, &b.outline, |ix, iy| f(&mut data, &mut prio, ix, iy));
    }
    for e in &map.roads.edges {
        if e.tunnel || e.bridge || e.layer != 0 {
            continue;
        }
        let g = match e.class {
            RoadClass::Footway
            | RoadClass::Path
            | RoadClass::Track
            | RoadClass::Steps
            | RoadClass::Cycleway => Ground::Path,
            RoadClass::Pedestrian => Ground::Paved,
            _ => Ground::Asphalt,
        };
        let f = put(g);
        fill_band(hf, &e.points, (e.width * 0.5).max(0.75), |ix, iy| {
            f(&mut data, &mut prio, ix, iy)
        });
    }
    for l in &map.lines {
        use tm_mapdata::LineKind::*;
        if l.tunnel || l.bridge {
            continue;
        }
        let (g, half) = match l.kind {
            Rail | Tram | LightRail | NarrowGauge => (Ground::Rail, 1.8),
            River | Canal | Stream | Ditch if l.intermittent => (Ground::Rock, (l.size * 0.5).max(0.75)),
            River | Canal | Stream | Ditch => (Ground::Water, (l.size * 0.5).max(0.75)),
            _ => continue,
        };
        let f = put(g);
        fill_band(hf, &l.points, half, |ix, iy| f(&mut data, &mut prio, ix, iy));
    }
    // An area colour holds only where the area's class survived later layers
    // (fields, buildings, roads).
    for (i, a) in area.iter_mut().enumerate() {
        if *a > 0 {
            let k = *a as usize - 1;
            if field[i] > 0 || Ground::of_area(map.areas[k].kind) != Some(data[i]) {
                *a = 0;
            }
        }
    }
    GroundGrid {
        spec,
        data,
        field,
        field_colour,
        field_shade,
        area,
        area_colour,
    }
}

fn linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb8(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| {
        let s = if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (s.clamp(0.0, 1.0) * 255.0).round() as u8
    })
}

/// Small deterministic brightness variation so flat colours do not look flat.
fn jitter(ix: usize, iy: usize, seed: u64) -> f32 {
    let mut h = (ix as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (iy as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ seed;
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    1.0 + ((h & 0xFFFF) as f32 / 65535.0 - 0.5) * 0.08
}

/// RGB (sRGB, 8 bit) texture for one chunk, `px` pixels per side, row 0 north.
/// The ground grid must start at the south-west corner of chunk `first`.
pub fn chunk_texture(
    g: &GroundGrid,
    grid: &ChunkGrid,
    first: ChunkId,
    id: ChunkId,
    px: usize,
    seed: u64,
) -> Vec<u8> {
    let table = Ground::ALL.map(Ground::color);
    let fcol: Vec<Option<[f32; 3]>> = g.field_colour.iter().map(|c| c.map(|c| c.map(linear))).collect();
    let acol: Vec<Option<[f32; 3]>> = g.area_colour.iter().map(|c| c.map(|c| c.map(linear))).collect();
    // Colour of a cell: its field's colour (measured or crop), else its area's
    // measured colour, else its class colour.
    let cell = |ix: usize, iy: usize, o: Ground| -> [f32; 3] {
        let i = iy * g.spec.nx + ix;
        let a = g.area.get(i).copied().unwrap_or(0) as usize;
        if a > 0
            && Some(o) == g.data.get(i).copied()
            && let Some(c) = acol[a]
        {
            return c;
        }
        let f = g.field[i] as usize;
        if f > 0 && matches!(o, Ground::Farmland | Ground::Meadow) {
            match fcol[f] {
                Some(c) => c,
                None => {
                    let (t, s) = (table[o as usize], g.field_shade[f]);
                    [t[0] * s[0], t[1] * s[1], t[2] * s[2]]
                }
            }
        } else {
            table[o as usize]
        }
    };
    let gx0 = (id.x - first.x) as usize * px;
    let gy0 = (id.y - first.y) as usize * px;
    debug_assert!((grid.size / g.spec.spacing - px as f64).abs() < 1e-9);
    let mut out = vec![0u8; px * px * 3];
    out.par_chunks_mut(px * 3).enumerate().for_each(|(row, line)| {
        let iy = gy0 + (px - 1 - row);
        for x in 0..px {
            let ix = gx0 + x;
            let k = jitter(ix, iy, seed);
            let own = g.get(ix, iy);
            // Soft borders: natural ground blends with natural neighbours over
            // 2 m; hard surfaces (roads, paving, water) keep crisp edges.
            // Only texels near a border need the blend (most do not).
            let border = own.is_natural()
                && [
                    (-2i64, 0i64),
                    (2, 0),
                    (0, -2),
                    (0, 2),
                    (-2, -2),
                    (2, 2),
                    (-2, 2),
                    (2, -2),
                ]
                .iter()
                .any(|&(dx, dy)| {
                    let (xx, yy) = (ix as i64 + dx, iy as i64 + dy);
                    xx >= 0
                        && yy >= 0
                        && xx < g.spec.nx as i64
                        && yy < g.spec.ny as i64
                        && g.get(xx as usize, yy as usize) != own
                });
            let c = if border {
                let mut acc = [0f32; 3];
                let mut n = 0.0;
                for dy in -2i64..=2 {
                    for dx in -2i64..=2 {
                        let (xx, yy) = (ix as i64 + dx, iy as i64 + dy);
                        if xx < 0 || yy < 0 || xx >= g.spec.nx as i64 || yy >= g.spec.ny as i64 {
                            continue;
                        }
                        let o = g.get(xx as usize, yy as usize);
                        if !o.is_natural() {
                            continue;
                        }
                        let w = 3.0 - (dx.abs().max(dy.abs()) as f32);
                        let cc = cell(xx as usize, yy as usize, o);
                        for k in 0..3 {
                            acc[k] += cc[k] * w;
                        }
                        n += w;
                    }
                }
                acc.map(|v| v / n * k)
            } else {
                cell(ix, iy, own).map(|v| v * k)
            };
            line[x * 3..x * 3 + 3].copy_from_slice(&srgb8(c));
        }
    });
    out
}

/// Open ground (grass, meadow, scrub, farmland) steeper than `max_deg`
/// becomes rock. Forests stay: they grow on steep slopes.
pub fn rock_on_slopes(g: &mut GroundGrid, hf: &tm_core::Heightfield, max_deg: f64) {
    let limit = max_deg.to_radians().tan() as f32;
    let spec = g.spec;
    let d = hf.spacing;
    g.data.par_chunks_mut(spec.nx).enumerate().for_each(|(iy, row)| {
        for (ix, v) in row.iter_mut().enumerate() {
            if !matches!(
                *v,
                Ground::Grass | Ground::Meadow | Ground::Scrub | Ground::Farmland
            ) {
                continue;
            }
            let p = spec.center(ix, iy);
            let gx = hf.sample(Local::new(p.x + d, p.y)) - hf.sample(Local::new(p.x - d, p.y));
            let gy = hf.sample(Local::new(p.x, p.y + d)) - hf.sample(Local::new(p.x, p.y - d));
            if (gx * gx + gy * gy).sqrt() / (2.0 * d as f32) > limit {
                *v = Ground::Rock;
            }
        }
    });
}

/// Lower a surface model (GLO-30) to the ground under forests: inside OSM
/// forest the radar sees the canopy, so heights drop by `depth_m`, ramped in
/// over `ramp_m` from the forest edge (the 30 m data blurs the edge itself).
/// Without it forests stand on humps and roads cut trenches through them (ADR 0014).
pub fn remove_canopy(hf: &mut tm_core::Heightfield, g: &GroundGrid, depth_m: f32, ramp_m: f64) {
    let (nx, ny) = (hf.nx, hf.ny);
    let spec = g.spec;
    // Distance (in samples, chamfer 3-4 / 3) from each forest sample to the nearest non-forest one.
    let inf = u32::MAX / 2;
    let mut d: Vec<u32> = (0..nx * ny)
        .into_par_iter()
        .map(|i| {
            let p = hf.pos(i % nx, i / nx);
            let ix = ((p.x - spec.origin.x) / spec.spacing).floor();
            let iy = ((p.y - spec.origin.y) / spec.spacing).floor();
            let forest = ix >= 0.0
                && iy >= 0.0
                && (ix as usize) < spec.nx
                && (iy as usize) < spec.ny
                && g.get(ix as usize, iy as usize) == Ground::Forest;
            if forest { inf } else { 0 }
        })
        .collect();
    if d.iter().all(|&v| v == 0) {
        return;
    }
    for iy in 0..ny {
        for ix in 0..nx {
            let i = iy * nx + ix;
            if d[i] == 0 {
                continue;
            }
            let mut v = d[i];
            if ix > 0 {
                v = v.min(d[i - 1] + 3);
            }
            if iy > 0 {
                v = v.min(d[i - nx] + 3);
                if ix > 0 {
                    v = v.min(d[i - nx - 1] + 4);
                }
                if ix + 1 < nx {
                    v = v.min(d[i - nx + 1] + 4);
                }
            }
            d[i] = v;
        }
    }
    for iy in (0..ny).rev() {
        for ix in (0..nx).rev() {
            let i = iy * nx + ix;
            if d[i] == 0 {
                continue;
            }
            let mut v = d[i];
            if ix + 1 < nx {
                v = v.min(d[i + 1] + 3);
            }
            if iy + 1 < ny {
                v = v.min(d[i + nx] + 3);
                if ix + 1 < nx {
                    v = v.min(d[i + nx + 1] + 4);
                }
                if ix > 0 {
                    v = v.min(d[i + nx - 1] + 4);
                }
            }
            d[i] = v;
        }
    }
    let step = hf.spacing / 3.0;
    hf.data.par_iter_mut().zip(d.par_iter()).for_each(|(h, &k)| {
        if k > 0 && k < inf {
            let t = ((f64::from(k) * step) / ramp_m).min(1.0) as f32;
            // Smoothstep: no kink where the ramp starts or ends.
            *h -= depth_m * t * t * (3.0 - 2.0 * t);
        }
    });
}

/// Splat weights as two RGBA images of `size x size` covering `extent_m` from
/// the grid's south-west corner, row 0 = north.
/// Image 0: grass and meadow, forest, rock, paved (urban, industrial,
/// paved, asphalt, paths, rails); image 1: farmland, sand, water, scrub and
/// wetland. Each pixel is the share of 2 x 2 ground samples around it.
pub fn splatmaps(g: &GroundGrid, size: usize, extent_m: f64) -> [Vec<u8>; 2] {
    let mut a = vec![0u8; size * size * 4];
    let mut b = vec![0u8; size * size * 4];
    let step = extent_m / (size - 1) as f64;
    let s = g.spec;
    a.par_chunks_mut(size * 4)
        .zip(b.par_chunks_mut(size * 4))
        .enumerate()
        .for_each(|(row, (ra, rb))| {
            let y = s.origin.y + extent_m - row as f64 * step;
            for col in 0..size {
                let x = s.origin.x + col as f64 * step;
                let mut w = [0u32; 8];
                for (dx, dy) in [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)] {
                    let fx = ((x + dx * s.spacing - s.origin.x) / s.spacing).floor();
                    let fy = ((y + dy * s.spacing - s.origin.y) / s.spacing).floor();
                    let ix = (fx.max(0.0) as usize).min(s.nx - 1);
                    let iy = (fy.max(0.0) as usize).min(s.ny - 1);
                    let k = match g.get(ix, iy) {
                        Ground::Grass | Ground::Meadow => 0,
                        Ground::Forest => 1,
                        Ground::Rock => 2,
                        Ground::Urban
                        | Ground::Industrial
                        | Ground::Paved
                        | Ground::Asphalt
                        | Ground::Path
                        | Ground::Rail => 3,
                        Ground::Farmland => 4,
                        Ground::Sand => 5,
                        Ground::Water => 6,
                        Ground::Scrub | Ground::Wetland => 7,
                    };
                    w[k] += 1;
                }
                let px = col * 4;
                for c in 0..4 {
                    ra[px + c] = (w[c] * 255 / 4) as u8;
                    rb[px + c] = (w[c + 4] * 255 / 4) as u8;
                }
            }
        });
    [a, b]
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::polygon;

    #[test]
    fn canopy_is_removed_inside_forest_only() {
        // 100 x 100 m of forest in a 200 x 200 m grid, flat 10 m surface.
        let spec = Spec {
            origin: Local::new(0.0, 0.0),
            spacing: 1.0,
            nx: 200,
            ny: 200,
        };
        let mut data = vec![Ground::Grass; 200 * 200];
        for y in 50..150 {
            for x in 50..150 {
                data[y * 200 + x] = Ground::Forest;
            }
        }
        let n = data.len();
        let g = GroundGrid {
            spec,
            data,
            field: vec![0; n],
            field_colour: vec![None],
            field_shade: vec![[1.0; 3]],
            area: Vec::new(),
            area_colour: vec![None],
        };
        let mut hf = tm_core::Heightfield::new(Local::new(0.0, 0.0), 2.0, 101, 101, 10.0);
        remove_canopy(&mut hf, &g, 16.0, 45.0);
        assert_eq!(hf.get(10, 10), 10.0); // grass
        assert!((hf.get(50, 50) - -6.0).abs() < 1e-3); // forest centre, full depth
        let edge = hf.get(26, 50); // 2 m inside the forest
        assert!(edge < 10.0 && edge > 9.0, "{edge}");
    }

    #[test]
    fn fills_polygon_with_hole() {
        let hf = Spec {
            origin: Local::new(-0.5, -0.5),
            spacing: 1.0,
            nx: 11,
            ny: 11,
        };
        let p = polygon!(
            exterior: [(x: 0.5, y: 0.5), (x: 9.5, y: 0.5), (x: 9.5, y: 9.5), (x: 0.5, y: 9.5), (x: 0.5, y: 0.5)],
            interiors: [[(x: 3.5, y: 3.5), (x: 6.5, y: 3.5), (x: 6.5, y: 6.5), (x: 3.5, y: 6.5), (x: 3.5, y: 3.5)]],
        );
        let mut n = 0;
        fill_polygon(&hf, &p, |_, _| n += 1);
        assert_eq!(n, 81 - 9);
        let mut m = 0;
        fill_band(
            &hf,
            &[Local::new(0.0, 5.0), Local::new(10.0, 5.0)],
            1.0,
            |_, _| m += 1,
        );
        assert_eq!(m, 33);
    }
}
