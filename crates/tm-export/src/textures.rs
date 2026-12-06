//! Procedural PBR textures written by Terramesh itself (no third-party assets).
//!
//! Every texture is built from per-pixel layers (albedo, height in metres,
//! roughness, metallic) and turned into three images: base colour, a tangent
//! space normal map derived from the height field and a glTF metallic-roughness
//! map. Facades are one window bay by one storey; walls are near white so the
//! material colour tints them. Roof textures are one tile of 4 x 4 m.
//! All outputs are 8-bit RGB, row 0 at the top, and tile seamlessly.
//!
//! Output is deterministic: integer hash noise and serial per-texture code;
//! only whole textures run in parallel, so the thread count never changes a byte.

use std::sync::OnceLock;

use rayon::prelude::*;

pub const SIZE: usize = 256;

/// The bundled CC0 photo set (ambientCG, ADR 0019) for a kind, as JPEG bytes
/// (albedo, OpenGL normal, glTF metallic-roughness); `None` keeps the
/// procedural texture. Built by `tools/assets/build_cc0.py`.
pub fn cc0(kind: Kind) -> Option<[&'static [u8]; 3]> {
    macro_rules! set {
        ($n:literal) => {
            Some([
                include_bytes!(concat!("../assets/cc0/", $n, "_albedo.jpg")).as_slice(),
                include_bytes!(concat!("../assets/cc0/", $n, "_normal.jpg")).as_slice(),
                include_bytes!(concat!("../assets/cc0/", $n, "_mr.jpg")).as_slice(),
            ])
        };
    }
    match kind {
        Kind::Asphalt => set!("asphalt"),
        Kind::Lanes => set!("lanes"),
        Kind::Paving => set!("paving"),
        Kind::Sidewalk => set!("sidewalk"),
        Kind::Gravel => set!("gravel"),
        Kind::Concrete => set!("concrete"),
        Kind::RoofTiles => set!("roof_tiles"),
        Kind::RoofSlate => set!("roof_slate"),
        _ => None,
    }
}

/// Mean linear albedo of the neutral (grey) CC0 albedo of `kind`; measured on the
/// bundled files (`tools/assets/build_cc0.py` normalises them to 0.85 sRGB).
pub fn cc0_mean_linear(kind: Kind) -> f32 {
    match kind {
        Kind::RoofTiles => 0.696,
        Kind::RoofSlate => 0.653,
        _ => 1.0,
    }
}

/// One procedural material texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    FacadeResidential,
    FacadeCommercial,
    FacadeIndustrial,
    FacadeStone,
    FacadeShop,
    FacadePanel,
    /// Glass curtain wall (`building:material=glass`).
    FacadeGlass,
    RoofTiles,
    RoofFlat,
    RoofMetal,
    RoofSlate,
    Asphalt,
    Lanes,
    Paving,
    Sidewalk,
    Gravel,
    Concrete,
    Rail,
    Zebra,
    Water,
}

impl Kind {
    pub const ALL: [Kind; 20] = [
        Kind::FacadeResidential,
        Kind::FacadeCommercial,
        Kind::FacadeIndustrial,
        Kind::FacadeStone,
        Kind::FacadeShop,
        Kind::FacadePanel,
        Kind::FacadeGlass,
        Kind::RoofTiles,
        Kind::RoofFlat,
        Kind::RoofMetal,
        Kind::RoofSlate,
        Kind::Asphalt,
        Kind::Lanes,
        Kind::Paving,
        Kind::Sidewalk,
        Kind::Gravel,
        Kind::Concrete,
        Kind::Rail,
        Kind::Zebra,
        Kind::Water,
    ];
}

/// The three images of one material, each `SIZE * SIZE * 3` bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PbrSet {
    /// sRGB base colour.
    pub albedo: Vec<u8>,
    /// Linear tangent-space normal, +X right, +Y up in the image (OpenGL style).
    pub normal: Vec<u8>,
    /// Linear glTF metallic-roughness: R unused (255), G roughness, B metallic.
    pub metallic_roughness: Vec<u8>,
}

/// A [`PbrSet`] with its images encoded as PNG (albedo, normal, metallic-roughness).
#[derive(Debug)]
pub struct Cached {
    pub set: PbrSet,
    pub png: [Vec<u8>; 3],
}

fn cache(kind: Kind) -> &'static OnceLock<Cached> {
    static CACHE: [OnceLock<Cached>; Kind::ALL.len()] = [const { OnceLock::new() }; Kind::ALL.len()];
    &CACHE[Kind::ALL.iter().position(|k| *k == kind).expect("kind is listed")]
}

/// The texture set of `kind` with encoded PNGs, generated once per process
/// and then shared by every export.
pub fn pbr(kind: Kind) -> &'static Cached {
    cache(kind).get_or_init(|| {
        let set = generate(kind);
        let enc = |img: &[u8]| crate::glb::encode_png_rgb(img, SIZE as u32, SIZE as u32);
        let png = [enc(&set.albedo), enc(&set.normal), enc(&set.metallic_roughness)];
        Cached { set, png }
    })
}

/// Generate and encode every texture set in parallel (one task per kind).
/// Call early, for example on a background thread, so exports find them ready.
pub fn prepare_all() {
    Kind::ALL.par_iter().for_each(|k| {
        pbr(*k);
    });
}

/// Generate the texture set of `kind` without the cache.
pub fn generate(kind: Kind) -> PbrSet {
    match kind {
        Kind::FacadeResidential => facade(&Facade {
            wall_kind: Wall::Plaster,
            win: (0.3, 0.7, 0.26, 0.76),
            glass: [0.24, 0.3, 0.36],
            wall: 0.92,
            frame: 0.95,
            surround: 7.0,
            sash: 4.0,
            mullion: 3.0,
            cols: 2,
            transom: Some(0.3),
            sill: true,
            seed: 1,
        }),
        Kind::FacadeCommercial => facade(&Facade {
            wall_kind: Wall::Plaster,
            win: (0.05, 0.95, 0.1, 0.86),
            glass: [0.28, 0.37, 0.44],
            wall: 0.9,
            frame: 0.55,
            surround: 3.0,
            sash: 3.0,
            mullion: 5.0,
            cols: 2,
            transom: Some(0.22),
            sill: false,
            seed: 2,
        }),
        Kind::FacadeIndustrial => facade(&Facade {
            wall_kind: Wall::Panels,
            win: (0.36, 0.64, 0.16, 0.36),
            glass: [0.27, 0.32, 0.36],
            wall: 0.86,
            frame: 0.8,
            surround: 3.0,
            sash: 3.0,
            mullion: 3.0,
            cols: 2,
            transom: None,
            sill: false,
            seed: 3,
        }),
        Kind::FacadeStone => facade(&Facade {
            wall_kind: Wall::Stone,
            win: (0.36, 0.64, 0.22, 0.78),
            glass: [0.22, 0.26, 0.3],
            wall: 0.9,
            frame: 0.82,
            surround: 9.0,
            sash: 4.0,
            mullion: 3.0,
            cols: 2,
            transom: Some(0.3),
            sill: true,
            seed: 4,
        }),
        Kind::FacadeShop => shopfront(),
        Kind::FacadePanel => facade(&Facade {
            // Prefabricated concrete panels (1960-1990 estates): a joint grid at the
            // bay and storey borders, a wide window with a single transom.
            wall_kind: Wall::Prefab,
            win: (0.2, 0.8, 0.3, 0.72),
            glass: [0.25, 0.3, 0.35],
            wall: 0.9,
            frame: 0.93,
            surround: 2.0,
            sash: 4.0,
            mullion: 3.0,
            cols: 3,
            transom: Some(0.35),
            sill: true,
            seed: 5,
        }),
        Kind::FacadeGlass => facade(&Facade {
            // Curtain wall: full-height glazing between thin metal mullions and
            // a spandrel band at each floor.
            wall_kind: Wall::Plaster,
            win: (0.02, 0.98, 0.08, 0.97),
            glass: [0.3, 0.4, 0.47],
            wall: 0.45,
            frame: 0.4,
            surround: 1.0,
            sash: 2.0,
            mullion: 3.0,
            cols: 2,
            transom: None,
            sill: false,
            seed: 6,
        }),
        Kind::RoofTiles => roof_tiles(),
        Kind::RoofFlat => roof_flat(),
        Kind::RoofMetal => roof_metal(),
        Kind::RoofSlate => roof_slate(),
        Kind::Asphalt => asphalt(false),
        Kind::Lanes => asphalt(true),
        Kind::Paving => paving(),
        Kind::Sidewalk => sidewalk(),
        Kind::Gravel => gravel(),
        Kind::Concrete => concrete(),
        Kind::Rail => rail(),
        Kind::Zebra => zebra(),
        Kind::Water => water(),
    }
}

fn hash(x: u64, y: u64, seed: u64) -> f32 {
    let mut h = x.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ y.wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ seed;
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    (h & 0xFFFF) as f32 / 65535.0
}

/// Per-pixel white noise in 0..1.
fn noise(x: usize, y: usize, seed: u64) -> f32 {
    hash(x as u64, y as u64, seed)
}

/// Smooth value noise in 0..1 with lattice cells of `cell` pixels, tiling over
/// SIZE (`cell` must divide SIZE).
fn vnoise(x: usize, y: usize, cell: usize, seed: u64) -> f32 {
    let period = (SIZE / cell) as u64;
    let (gx, gy) = (x / cell, y / cell);
    let fx = ((x % cell) as f32 + 0.5) / cell as f32;
    let fy = ((y % cell) as f32 + 0.5) / cell as f32;
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let at = |i: usize, j: usize| hash(i as u64 % period, j as u64 % period, seed);
    let a = at(gx, gy) + (at(gx + 1, gy) - at(gx, gy)) * sx;
    let b = at(gx, gy + 1) + (at(gx + 1, gy + 1) - at(gx, gy + 1)) * sx;
    a + (b - a) * sy
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

/// Anti-aliased rectangle mask in pixels (x0, x1, y0, y1), 1 inside, with a
/// linear ramp of `soft` pixels across the edge.
fn rect(px: f32, py: f32, r: (f32, f32, f32, f32), soft: f32) -> f32 {
    let d = (px - r.0).min(r.1 - px).min(py - r.2).min(r.3 - py);
    (d / soft + 0.5).clamp(0.0, 1.0)
}

/// Mask of a joint line: 1 at distance 0 from the line, fading out at `half` + 0.5 px.
fn line(dist: f32, half: f32) -> f32 {
    (half + 0.5 - dist).clamp(0.0, 1.0)
}

/// One pixel of every layer.
#[derive(Clone, Copy)]
struct Px {
    /// sRGB-ish albedo in 0..1.
    c: [f32; 3],
    /// Height in metres.
    h: f32,
    /// Roughness in 0..1.
    r: f32,
    /// Metallic in 0..1.
    m: f32,
}

impl Px {
    fn new(c: [f32; 3], h: f32, r: f32) -> Self {
        Px { c, h, r, m: 0.0 }
    }

    fn blend(self, o: Px, t: f32) -> Px {
        if t <= 0.0 {
            return self;
        }
        Px {
            c: lerp3(self.c, o.c, t),
            h: lerp(self.h, o.h, t),
            r: lerp(self.r, o.r, t),
            m: lerp(self.m, o.m, t),
        }
    }
}

/// Texture scale and finishing parameters.
struct Finish {
    /// Metres per pixel across (u) and along (v).
    mx: f32,
    my: f32,
    /// Ambient occlusion per metre of cavity depth (relative to the local mean height).
    ao: f32,
}

impl Finish {
    fn square(metres: f32, ao: f32) -> Self {
        Finish::rect(metres, metres, ao)
    }

    fn rect(u_metres: f32, v_metres: f32, ao: f32) -> Self {
        Finish {
            mx: u_metres / SIZE as f32,
            my: v_metres / SIZE as f32,
            ao,
        }
    }
}

/// Evaluate `f` for every pixel. Serial: [`prepare_all`] runs the kinds in parallel.
fn layers(f: impl Fn(usize, usize) -> Px) -> Vec<Px> {
    (0..SIZE * SIZE).map(|i| f(i % SIZE, i / SIZE)).collect()
}

fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Tangent-space normal map of a tiling `SIZE` x `SIZE` height field in
/// metres (`mx`, `my` metres per pixel), wrapping at the edges. Green points
/// up in the image (glTF / OpenGL convention). A flat field gives (128, 128, 255).
pub fn normal_map(height: &[f32], mx: f32, my: f32) -> Vec<u8> {
    let s = SIZE;
    let mut out = vec![0u8; s * s * 3];
    out.chunks_mut(s * 3).enumerate().for_each(|(y, row)| {
        let (up, down) = ((y + s - 1) % s, (y + 1) % s);
        for x in 0..s {
            let (l, r) = ((x + s - 1) % s, (x + 1) % s);
            let dx = (height[y * s + r] - height[y * s + l]) / (2.0 * mx);
            // Slope towards the top of the image (row 0).
            let dy = (height[up * s + x] - height[down * s + x]) / (2.0 * my);
            let len = (dx * dx + dy * dy + 1.0).sqrt();
            let n = [-dx / len, -dy / len, 1.0 / len];
            for k in 0..3 {
                row[x * 3 + k] = to_u8(n[k] * 0.5 + 0.5);
            }
        }
    });
    out
}

/// Box blur with wrap, separable, radius `r`.
fn blur(src: &[f32], r: usize) -> Vec<f32> {
    let s = SIZE;
    let k = (2 * r + 1) as f32;
    let pass = |src: &[f32], horizontal: bool| {
        let mut out = vec![0.0f32; s * s];
        out.chunks_mut(s).enumerate().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                let mut a = 0.0;
                for d in 0..=2 * r {
                    a += if horizontal {
                        src[y * s + (x + s + d - r) % s]
                    } else {
                        src[((y + s + d - r) % s) * s + x]
                    };
                }
                *o = a / k;
            }
        });
        out
    };
    pass(&pass(src, true), false)
}

fn finish(px: &[Px], f: &Finish) -> PbrSet {
    let height: Vec<f32> = px.iter().map(|p| p.h).collect();
    let normal = normal_map(&height, f.mx, f.my);
    let mean = blur(&height, 3);
    let mut albedo = vec![0u8; SIZE * SIZE * 3];
    let mut mr = vec![0u8; SIZE * SIZE * 3];
    for (i, p) in px.iter().enumerate() {
        // A touch of ambient occlusion in joints and recesses.
        let occ = 1.0 - ((mean[i] - p.h) * f.ao).clamp(0.0, 0.3);
        for k in 0..3 {
            albedo[i * 3 + k] = to_u8(p.c[k] * occ);
        }
        mr[i * 3] = 255;
        mr[i * 3 + 1] = to_u8(p.r);
        mr[i * 3 + 2] = to_u8(p.m);
    }
    PbrSet {
        albedo,
        normal,
        metallic_roughness: mr,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Wall {
    Plaster,
    Stone,
    Panels,
    Prefab,
}

/// One window bay by one storey: wall, raised surround, recessed window with
/// sash frame, mullions and glass, optional sill.
struct Facade {
    wall_kind: Wall,
    /// Window opening (x0, x1, y0, y1) in 0..1, y from the top.
    win: (f32, f32, f32, f32),
    glass: [f32; 3],
    wall: f32,
    frame: f32,
    /// Surround width, sash frame width and mullion width in pixels.
    surround: f32,
    sash: f32,
    mullion: f32,
    /// Panes across.
    cols: u32,
    /// Transom position as a fraction of the window height from the top.
    transom: Option<f32>,
    sill: bool,
    seed: u64,
}

fn wall_px(fd: &Facade, x: usize, y: usize, grain: f32) -> Px {
    let fine = vnoise(x, y, 2, fd.seed * 10 + 1) - 0.5;
    let blotch = vnoise(x, y, 32, fd.seed * 10 + 2) - 0.5;
    match fd.wall_kind {
        Wall::Plaster => Px::new(
            [fd.wall + grain * 0.03 + blotch * 0.04; 3],
            grain * 0.0015 + fine * 0.0006,
            0.9 + grain * 0.08,
        ),
        Wall::Stone => {
            // Blocks of 32 px rows and 64 px length, staggered, bevelled.
            let row = y / 32;
            let sx = x + (row % 2) * 32;
            let (bx, by) = (sx % 64, y % 32);
            let d = (bx.min(63 - bx).min(by).min(31 - by)) as f32 + 0.5;
            let col = (sx / 64) % 4;
            let tone = (hash(col as u64, row as u64, 40) - 0.5) * 0.08;
            Px::new(
                [fd.wall + tone + grain * 0.03 + blotch * 0.03; 3],
                -0.01 + (d / 4.0).min(1.0) * 0.01 + grain * 0.002,
                0.86 + grain * 0.08,
            )
            .blend(Px::new([0.74; 3], -0.012, 0.95), line(d - 0.5, 1.0))
        }
        Wall::Prefab => {
            // Panel joints on the texture border (bay and storey), slightly darker.
            let d = x.min(SIZE - 1 - x).min(y).min(SIZE - 1 - y) as f32 + 0.5;
            let tone = blotch * 0.05;
            Px::new([fd.wall + grain * 0.025 + tone; 3], grain * 0.001, 0.92)
                .blend(Px::new([0.62; 3], -0.012, 0.95), line(d - 0.5, 1.5))
        }
        Wall::Panels => {
            // Corrugation every 16 px (20 cm) and a panel seam every 64 px.
            let wave = ((x % 16) as f32 / 16.0 * std::f32::consts::TAU).sin();
            let tone = (hash((x / 64) as u64, 0, 30) - 0.5) * 0.04;
            let d = (x % 64).min(64 - x % 64) as f32;
            Px::new(
                [fd.wall + tone + wave * 0.02 + grain * 0.02; 3],
                wave * 0.01 + grain * 0.0004,
                0.55 + grain * 0.1,
            )
            .blend(Px::new([0.7; 3], -0.004, 0.6), line(d, 0.5))
        }
    }
}

fn facade(fd: &Facade) -> PbrSet {
    let s = SIZE as f32;
    let (x0, x1, y0, y1) = (fd.win.0 * s, fd.win.1 * s, fd.win.2 * s, fd.win.3 * s);
    let px = layers(|x, y| {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let grain = vnoise(x, y, 4, fd.seed * 10) - 0.5;
        let wall = wall_px(fd, x, y, grain);
        let g = fd.surround;
        let surround = rect(fx, fy, (x0 - g, x1 + g, y0 - g, y1 + g), 1.5);
        let mut p = wall.blend(Px::new([fd.frame + grain * 0.02; 3], 0.018, 0.6), surround);
        if fd.sill {
            let sill = rect(fx, fy, (x0 - g - 5.0, x1 + g + 5.0, y1, y1 + 8.0), 1.5);
            p = p.blend(Px::new([fd.frame * 0.97 + grain * 0.02; 3], 0.045, 0.7), sill);
        }
        // Opening: sash frame recessed, glass deeper.
        let open = rect(fx, fy, (x0, x1, y0, y1), 1.5);
        if open > 0.0 {
            p = p.blend(Px::new([fd.frame * 0.96; 3], -0.07, 0.5), open);
            let (ix0, ix1, iy0, iy1) = (x0 + fd.sash, x1 - fd.sash, y0 + fd.sash, y1 - fd.sash);
            let half = fd.mullion * 0.5;
            let mut pane = rect(fx, fy, (ix0, ix1, iy0, iy1), 1.5);
            for c in 1..fd.cols {
                let mx = ix0 + (ix1 - ix0) * c as f32 / fd.cols as f32;
                pane = pane.min(1.0 - line((fx - mx).abs(), half));
            }
            if let Some(t) = fd.transom {
                let my = iy0 + (iy1 - iy0) * t;
                pane = pane.min(1.0 - line((fy - my).abs(), half));
            }
            // Sky reflection: lighter towards the top, a faint diagonal sheen.
            let t = ((fy - iy0) / (iy1 - iy0)).clamp(0.0, 1.0);
            let sheen = (((fx - ix0) + (fy - iy0) * 0.6) / 40.0).sin() * 0.03;
            let k = 1.35 - t * 0.5 + sheen;
            p = p.blend(Px::new(fd.glass.map(|c| c * k), -0.1, 0.08), pane);
        }
        p
    });
    finish(&px, &Finish::rect(3.2, 3.0, 4.0))
}

fn roof_tiles() -> PbrSet {
    // 16 rows per 4 m (25 cm), tiles 16 px wide, staggered by half a tile.
    // Image up is up the slope, so each row's lower edge lies on the next row.
    let px = layers(|x, y| {
        let row = y / 16;
        let in_row = ((y % 16) as f32 + 0.5) / 16.0;
        let sx = x + (row % 2) * 8;
        let col = (sx / 16) % 16;
        let fx = ((sx % 16) as f32 + 0.5) / 16.0;
        let tone = (hash(col as u64, row as u64, 9) - 0.5) * 0.14;
        let grain = vnoise(x, y, 2, 91) - 0.5;
        let lift = in_row.powf(1.5) * 0.02;
        // Gentle curved profile across the tile and a narrow gap between tiles.
        let curve = (fx * std::f32::consts::PI).sin() * 0.006;
        let gap = line(fx.min(1.0 - fx) * 16.0, 0.0) * 0.6;
        let c = 0.83 + tone + grain * 0.03 + in_row * 0.04;
        Px::new([c; 3], lift + curve + grain * 0.0006, 0.68 + grain * 0.08)
            .blend(Px::new([0.66; 3], -0.002, 0.85), gap)
    });
    finish(&px, &Finish::square(4.0, 8.0))
}

/// Standing-seam sheet metal, seams every 50 cm (32 px) along the slope.
/// Near white and partly metallic: the material colour (grey, green copper) tints it.
fn roof_metal() -> PbrSet {
    let px = layers(|x, y| {
        let g = vnoise(x, y, 4, 61) - 0.5;
        let streak = vnoise(x, y / 16, 2, 62) - 0.5;
        let d = (x % 32).min(32 - x % 32) as f32;
        let mut p = Px::new([0.86 + g * 0.04 + streak * 0.05; 3], g * 0.0004, 0.42 + g * 0.1);
        p.m = 0.55;
        p.blend(Px::new([0.9; 3], 0.03, 0.35), line(d, 1.0))
    });
    finish(&px, &Finish::square(4.0, 4.0))
}

/// Natural slate: small overlapping plates 20 cm wide, 16 cm exposed, dark.
fn roof_slate() -> PbrSet {
    let px = layers(|x, y| {
        let row = y / 10;
        let in_row = ((y % 10) as f32 + 0.5) / 10.0;
        let sx = x + (row % 2) * 6;
        let col = (sx / 13) % 20;
        let fx = ((sx % 13) as f32 + 0.5) / 13.0;
        let tone = (hash(col as u64, row as u64, 71) - 0.5) * 0.12;
        let grain = vnoise(x, y, 2, 72) - 0.5;
        let gap = line(fx.min(1.0 - fx) * 13.0, 0.0) * 0.5;
        Px::new(
            [0.8 + tone + grain * 0.04; 3],
            in_row * 0.008 + grain * 0.0005,
            0.62 + grain * 0.1,
        )
        .blend(Px::new([0.6; 3], -0.002, 0.8), gap)
    });
    finish(&px, &Finish::square(4.0, 8.0))
}

/// Ground-floor shop bay (one bay by one storey): a fascia band for the sign,
/// a large shop window over a low plinth, frames in dark metal.
fn shopfront() -> PbrSet {
    let s = SIZE as f32;
    let px = layers(|x, y| {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let grain = vnoise(x, y, 4, 81) - 0.5;
        // Wall (tinted by the building colour) at the pillars and the fascia.
        let mut p = Px::new([0.92 + grain * 0.03; 3], grain * 0.0015, 0.9);
        let fascia = rect(fx, fy, (0.0, s, 0.1 * s, 0.24 * s), 1.0);
        p = p.blend(Px::new([0.3 + grain * 0.02; 3], 0.02, 0.5), fascia);
        let (x0, x1, y0, y1) = (0.07 * s, 0.93 * s, 0.28 * s, 0.9 * s);
        let frame = rect(fx, fy, (x0, x1, y0, y1), 1.0);
        p = p.blend(Px::new([0.22; 3], -0.03, 0.45), frame);
        let glass = rect(fx, fy, (x0 + 5.0, x1 - 5.0, y0 + 5.0, y1 - 5.0), 1.0)
            .min(1.0 - line((fx - s * 0.5).abs(), 2.0));
        let t = ((fy - y0) / (y1 - y0)).clamp(0.0, 1.0);
        // Shop interiors are lit: a little lighter and warmer than upper windows.
        let k = 1.25 - t * 0.35;
        p = p.blend(Px::new([0.3 * k, 0.33 * k, 0.36 * k], -0.08, 0.06), glass);
        let plinth = rect(fx, fy, (0.0, s, 0.9 * s, s), 1.0);
        p.blend(Px::new([0.55 + grain * 0.03; 3], 0.01, 0.85), plinth)
    });
    finish(&px, &Finish::rect(3.2, 3.0, 4.0))
}

/// Zebra crossing paint on asphalt: v runs across the road, 1 m per tile, a
/// 50 cm bar then a 50 cm gap; u along the road (4 m), worn at the bar ends.
fn zebra() -> PbrSet {
    let px = layers(|x, y| {
        let fine = vnoise(x, y, 2, 21) - 0.5;
        let mid = vnoise(x, y, 8, 22) - 0.5;
        let road = Px::new(
            [0.3 + fine * 0.08 + mid * 0.04; 3],
            fine * 0.002,
            0.88 + fine * 0.08,
        );
        let d = (y as f32 + 0.5 - SIZE as f32 * 0.25).abs();
        let bar = 1.0 - ((d - SIZE as f32 * 0.25 + 2.0) / 3.0).clamp(0.0, 1.0);
        let wear = (vnoise(x, y, 16, 23) - 0.5).max(0.0) * 0.6;
        road.blend(Px::new([0.86 + fine * 0.04; 3], 0.0008, 0.6), bar * (1.0 - wear))
    });
    finish(&px, &Finish::rect(4.0, 1.0, 6.0))
}

/// Small wind waves, 8 m per tile: a few crossing wave trains with whole-number
/// periods per tile so it repeats seamlessly. Albedo is white (the material
/// colour is the water), roughness low.
fn water() -> PbrSet {
    use std::f32::consts::TAU;
    let waves: [(f32, f32, f32, f32); 6] = [
        (3.0, 1.0, 0.035, 0.0),
        (-2.0, 3.0, 0.03, 1.3),
        (5.0, -2.0, 0.018, 2.1),
        (1.0, 6.0, 0.014, 0.4),
        (-7.0, -4.0, 0.008, 3.0),
        (9.0, 5.0, 0.006, 5.2),
    ];
    let px = layers(|x, y| {
        let (u, v) = (x as f32 / SIZE as f32, y as f32 / SIZE as f32);
        let h: f32 = waves
            .iter()
            .map(|&(kx, ky, a, ph)| 0.6 * a * (TAU * (kx * u + ky * v) + ph).sin())
            .sum();
        Px::new([0.96 + h * 0.5; 3], h, 0.06)
    });
    finish(&px, &Finish::square(8.0, 0.0))
}

fn roof_flat() -> PbrSet {
    // Bitumen membrane with fine gravel and welded seams every 1 m.
    let px = layers(|x, y| {
        let g = vnoise(x, y, 2, 11) - 0.5;
        let m = vnoise(x, y, 8, 12) - 0.5;
        let b = vnoise(x, y, 64, 13) - 0.5;
        let yy = (y % 64) as f32 + 0.5;
        let seam = line(yy.min(64.0 - yy), 1.0);
        Px::new(
            [0.86 + g * 0.1 + m * 0.04 + b * 0.04; 3],
            g * 0.002 + m * 0.002,
            0.9 + g * 0.08,
        )
        .blend(Px::new([0.8; 3], 0.003, 0.8), seam)
    });
    finish(&px, &Finish::square(4.0, 6.0))
}

/// Asphalt, 8 m along v. With `lanes`, u spans one lane and a dashed line
/// (3 m dash, 5 m gap) is drawn on both lane borders.
fn asphalt(lanes: bool) -> PbrSet {
    let px = layers(|x, y| {
        let fine = vnoise(x, y, 2, 21) - 0.5;
        let mid = vnoise(x, y, 8, 22) - 0.5;
        let wear = vnoise(x, y, 32, 23) - 0.5;
        let speck = noise(x, y, 24);
        let stone = if speck > 0.93 { 0.08 } else { 0.0 };
        let pit = if speck < 0.05 { -0.001 } else { 0.0 };
        let mut p = Px::new(
            [0.36 + fine * 0.06 + mid * 0.04 + wear * 0.05 + stone; 3],
            fine * 0.0012 + mid * 0.0008 + pit,
            0.9 + fine * 0.06 - wear * 0.04,
        );
        if lanes {
            // Darker wheel tracks at 1/4 and 3/4 of the lane (lines are geometry, ADR 0025).
            let fx = (x as f32 + 0.5) / SIZE as f32;
            let track = (1.0 - ((fx - 0.25).abs().min((fx - 0.75).abs()) / 0.08)).clamp(0.0, 1.0);
            p = p.blend(Px::new([0.31 + fine * 0.05; 3], fine * 0.001, 0.8), track * 0.5);
        }
        p
    });
    // Lane textures span one lane (3.5 m) by 8 m; plain asphalt is a 4 m square tile.
    if lanes {
        finish(&px, &Finish::rect(3.5, 8.0, 10.0))
    } else {
        finish(&px, &Finish::square(4.0, 10.0))
    }
}

/// Setts / paving stones, 4 m per texture (25 cm stones): rounded stones with deep joints.
fn paving() -> PbrSet {
    let px = layers(|x, y| {
        let row = y / 16;
        let sx = x + (row % 2) * 8;
        let col = (sx / 16) % 16;
        let (fx, fy) = (((sx % 16) as f32 + 0.5) / 16.0, ((y % 16) as f32 + 0.5) / 16.0);
        let (dx, dy) = ((fx - 0.5) * 2.0, (fy - 0.5) * 2.0);
        // Superellipse distance: squarish stones with rounded tops.
        let r = (dx.powi(4) + dy.powi(4)).powf(0.25);
        let tone = (hash(col as u64, row as u64, 31) - 0.5) * 0.14;
        let grain = vnoise(x, y, 2, 32) - 0.5;
        let dome = (1.0 - r * r).max(0.0) * 0.01;
        let joint = ((r - 0.78) / 0.12).clamp(0.0, 1.0);
        Px::new(
            [0.5 + tone + grain * 0.05; 3],
            dome + grain * 0.0006,
            0.75 + grain * 0.1,
        )
        .blend(Px::new([0.34; 3], -0.01, 0.95), joint)
    });
    finish(&px, &Finish::square(4.0, 8.0))
}

/// Sidewalk slabs (64 px) with narrow joints.
fn sidewalk() -> PbrSet {
    let px = layers(|x, y| {
        let (ex, ey) = ((x % 64).min(63 - x % 64), (y % 64).min(63 - y % 64));
        let d = ex.min(ey) as f32 + 0.5;
        let slab = (x / 64 + 4 * (y / 64)) as u64;
        let tone = (hash(slab, 0, 41) - 0.5) * 0.05;
        let grain = vnoise(x, y, 2, 42) - 0.5;
        let mid = vnoise(x, y, 16, 43) - 0.5;
        Px::new(
            [0.7 + tone + grain * 0.04 + mid * 0.03; 3],
            (d / 3.0).min(1.0) * 0.002 + grain * 0.0006,
            0.85 + grain * 0.08,
        )
        .blend(Px::new([0.54; 3], -0.004, 0.95), line(d - 0.5, 0.5))
    });
    finish(&px, &Finish::square(2.0, 10.0))
}

fn gravel() -> PbrSet {
    let px = layers(|x, y| {
        let a = vnoise(x, y, 4, 51) - 0.5;
        let b = vnoise(x, y, 2, 52) - 0.5;
        let n = (noise(x, y, 53) - 0.5) * 0.12 + a * 0.12 + b * 0.06;
        Px::new([0.62 + n, 0.55 + n, 0.43 + n], a * 0.012 + b * 0.004, 0.95)
    });
    finish(&px, &Finish::square(4.0, 6.0))
}

/// Concrete with cast slab joints every half texture along v and at u = 0.
fn concrete() -> PbrSet {
    let px = layers(|x, y| {
        let fine = vnoise(x, y, 2, 61) - 0.5;
        let mid = vnoise(x, y, 8, 62) - 0.5;
        let big = vnoise(x, y, 64, 63) - 0.5;
        let (ex, ey) = (x.min(SIZE - 1 - x), (y % 128).min(127 - y % 128));
        Px::new(
            [0.66 + fine * 0.05 + mid * 0.04 + big * 0.05; 3],
            fine * 0.0006 + mid * 0.0006,
            0.85 + fine * 0.06,
        )
        .blend(Px::new([0.5; 3], -0.006, 0.95), line(ex.min(ey) as f32, 0.5))
    });
    finish(&px, &Finish::square(4.0, 10.0))
}

/// Railway track across u (3.2 m), 3 m along v: ballast, sleepers, two rails.
fn rail() -> PbrSet {
    let s = SIZE as f32;
    let px = layers(|x, y| {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let a = vnoise(x, y, 4, 71) - 0.5;
        let b = vnoise(x, y, 2, 72) - 0.5;
        let n = (noise(x, y, 73) - 0.5) * 0.12 + a * 0.15;
        let mut p = Px::new([0.46 + n, 0.43 + n, 0.4 + n], a * 0.025 + b * 0.008, 0.95);
        // Five sleepers per texture (0.6 m spacing), 22 cm wide.
        let sv = (fy / s * 5.0).fract() * s / 5.0;
        let sleeper = rect(fx, sv, (0.12 * s, 0.88 * s, 2.0, 21.0), 1.5);
        let g = vnoise(x, y, 4, 74) - 0.5;
        p = p.blend(
            Px::new([0.36 + g * 0.06, 0.3 + g * 0.06, 0.24 + g * 0.06], 0.06, 0.85),
            sleeper,
        );
        for c in [0.28, 0.72] {
            let foot = line((fx - c * s).abs(), 3.5);
            let head = line((fx - c * s).abs(), 1.5);
            p = p.blend(Px::new([0.5; 3], 0.15, 0.6), foot);
            p = p.blend(
                Px {
                    c: [0.66, 0.65, 0.63],
                    h: 0.16,
                    r: 0.35,
                    m: 0.8,
                },
                head,
            );
        }
        p
    });
    finish(&px, &Finish::rect(3.2, 3.0, 3.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        for k in Kind::ALL {
            let t = &pbr(k).set;
            assert_eq!(t.albedo.len(), SIZE * SIZE * 3, "{k:?}");
            assert_eq!(t.normal.len(), SIZE * SIZE * 3, "{k:?}");
            assert_eq!(t.metallic_roughness.len(), SIZE * SIZE * 3, "{k:?}");
            assert!(t.metallic_roughness.chunks(3).all(|p| p[0] == 255), "{k:?}");
        }
    }

    #[test]
    fn flat_height_gives_up_normal() {
        let n = normal_map(&vec![0.25; SIZE * SIZE], 0.01, 0.01);
        assert!(n.chunks(3).all(|p| p == [128, 128, 255]));
    }

    #[test]
    fn normal_leans_away_from_the_rise() {
        // Height rising to the right: the normal leans left (red below 128).
        let h: Vec<f32> = (0..SIZE * SIZE)
            .map(|i| ((i % SIZE) as f32 / SIZE as f32 * std::f32::consts::TAU).sin() * 0.01)
            .collect();
        assert!(normal_map(&h, 0.01, 0.01)[3] < 128);
        // Height rising towards the top of the image: the normal leans down
        // (green below 128), as on the lower face of a bump.
        let h: Vec<f32> = (0..SIZE * SIZE).map(|i| -((i / SIZE) as f32) * 0.0001).collect();
        let n = normal_map(&h, 0.01, 0.01);
        let mid = (SIZE / 2 * SIZE) * 3;
        assert!(n[mid + 1] < 128 && n[mid] == 128);
    }

    #[test]
    fn deterministic() {
        for k in [Kind::FacadeStone, Kind::RoofTiles, Kind::Rail] {
            assert_eq!(generate(k), generate(k));
            assert_eq!(pbr(k).set, generate(k));
        }
        prepare_all();
        assert_eq!(pbr(Kind::Lanes).set, generate(Kind::Lanes));
    }

    #[test]
    fn albedo_brightness_kept() {
        let mean =
            |k| pbr(k).set.albedo.iter().map(|v| *v as f32).sum::<f32>() / (SIZE * SIZE * 3) as f32 / 255.0;
        assert!((0.7..0.92).contains(&mean(Kind::FacadeResidential)));
        assert!((0.78..0.92).contains(&mean(Kind::RoofTiles)));
        assert!((0.3..0.42).contains(&mean(Kind::Asphalt)));
    }
}
