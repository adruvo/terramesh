//! Trees, bushes and street furniture: deterministic placement and meshes.
//!
//! Candidates come from a global jittered grid keyed by world position, so a
//! tree does not move when the area or the chunk size changes and every run
//! gives the same result. A candidate is kept only where the ground class at
//! its point (and around it, for trees) allows vegetation: roads, paths,
//! rails, buildings, water and paved areas are painted over forests in the
//! ground classification, so trees never stand on them.
//!
//! Sources: forests (density by area, leaf type from `leaf_type`), scrub
//! (bushes), orchards (rows), parks and grass (sparse), `natural=tree`
//! points, tree rows every 8 m, street lamps, benches and waste baskets.
//! Meshes are low-poly models built here, either merged per chunk or written
//! once per model with `EXT_mesh_gpu_instancing` transforms, with one
//! palette texture; `instances.json` lists every instance for engines that
//! place their own models. See ADR 0007.

use std::collections::BTreeMap;

use rayon::prelude::*;
use serde::Serialize;
use tm_core::{ChunkGrid, ChunkId, Heightfield, Local};
use tm_mapdata::{AreaKind, LineKind, MapData, PointKind};

use crate::ground::{Ground, GroundGrid, Spec, fill_polygon};
use crate::mesh::Mesh;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Broadleaf,
    Conifer,
    Bush,
    StreetLamp,
    Bench,
    WasteBasket,
    TrafficSignals,
    Bollard,
    BusStop,
    Shelter,
    PowerTower,
    PowerPole,
    Chimney,
}

/// A tree measured in a canopy height model.
#[derive(Debug, Clone, Copy)]
pub struct MeasuredTree {
    pub pos: Local,
    /// Height of the crown top, metres.
    pub height: f32,
    /// Crown diameter, metres (0 = not measured).
    pub crown: f32,
    /// Measured leaf type: Some(true) coniferous, Some(false) broadleaf.
    pub conifer: Option<bool>,
}

/// A surveyed tree from a city register.
#[derive(Debug, Clone)]
pub struct RegisterTree {
    pub pos: Local,
    pub genus: Option<String>,
    /// Height and crown diameter classes, metres (from, to).
    pub height: Option<(f32, f32)>,
    pub crown: Option<(f32, f32)>,
}

impl Instance {
    /// Height of the placed model, metres (top of the crown for trees).
    pub fn height(&self) -> f64 {
        model_height(self.kind, self.variant) * self.scale
    }

    /// Crown diameter of the placed model, metres.
    pub fn crown_width(&self) -> f64 {
        2.0 * model_radius(self.kind, self.variant) * self.scale * self.crown
    }
}

impl Kind {
    /// Trees and bushes (not street furniture).
    pub fn is_tree(self) -> bool {
        matches!(self, Kind::Broadleaf | Kind::Conifer | Kind::Bush)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Instance {
    pub kind: Kind,
    /// Position in local metres (x east, y north) and ground height.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Rotation around the vertical axis, radians, and uniform scale.
    pub yaw: f64,
    pub scale: f64,
    /// Extra horizontal scale of the crown (1 = the model's own proportions):
    /// measured crown width against the model's (M23).
    pub crown: f64,
    /// Model variant (0-2): for broadleaf trees round, tall or wide crown.
    pub variant: u8,
    /// Where position and height came from.
    pub source: tm_mapdata::Provenance,
}

/// Height of a model at scale 1, metres (top of the crown).
fn model_height(kind: Kind, variant: u8) -> f64 {
    match (kind, variant % 3) {
        (Kind::Broadleaf, 0) => 8.8,
        (Kind::Broadleaf, 1) => 10.6,
        (Kind::Broadleaf, _) => 7.4,
        (Kind::Conifer, v) => 12.0 * (1.0 + f64::from(v) * 0.08),
        (Kind::Bush, _) => 1.7,
        _ => 1.0,
    }
}

/// Horizontal radius of a model at scale 1, metres (widest part of the crown).
fn model_radius(kind: Kind, variant: u8) -> f64 {
    static RADII: std::sync::OnceLock<BTreeMap<(Kind, u8), f64>> = std::sync::OnceLock::new();
    let radii = RADII.get_or_init(|| {
        [Kind::Broadleaf, Kind::Conifer, Kind::Bush]
            .iter()
            .flat_map(|&k| (0..3u8).map(move |v| (k, v)))
            .map(|(k, v)| {
                let r = model(k, u64::from(v))
                    .0
                    .iter()
                    .flat_map(|(tri, _)| tri.iter())
                    .map(|p| p[0].hypot(p[1]))
                    .fold(0.0, f64::max);
                ((k, v), r)
            })
            .collect()
    });
    radii.get(&(kind, variant % 3)).copied().unwrap_or(1.0)
}

/// Crown factor so the model's crown is as wide as the measured one (0 = not
/// measured: keep the model's proportions), within 0.5-2x.
fn crown_factor(kind: Kind, variant: u8, height: f64, crown: f64) -> f64 {
    if crown <= 0.0 {
        return 1.0;
    }
    let scale = (height / model_height(kind, variant)).clamp(0.25, 4.0);
    (crown / 2.0 / (model_radius(kind, variant) * scale)).clamp(0.5, 2.0)
}

/// Default variant from the position, so neighbours differ.
fn pos_variant(x: f64, y: f64) -> u8 {
    ((x * 7.0 + y * 13.0).abs() as u64 % 3) as u8
}

/// Tree kind and crown variant from `genus` (and `leaf_type`), if it says anything.
fn species(genus: Option<&str>, leaf_type: Option<&str>) -> Option<(Kind, u8)> {
    let g = genus.map(str::to_ascii_lowercase);
    match g.as_deref() {
        Some("pinus" | "picea" | "abies" | "larix" | "pseudotsuga" | "taxus" | "thuja" | "cedrus") => {
            Some((Kind::Conifer, 0))
        }
        Some("betula" | "populus" | "carpinus" | "alnus" | "sorbus" | "prunus") => Some((Kind::Broadleaf, 1)),
        Some("quercus" | "fagus" | "aesculus" | "platanus" | "juglans" | "salix" | "ulmus") => {
            Some((Kind::Broadleaf, 2))
        }
        Some("tilia" | "acer" | "fraxinus" | "robinia" | "malus" | "celtis" | "gleditsia") => {
            Some((Kind::Broadleaf, 0))
        }
        _ => match leaf_type {
            Some("needleleaved") => Some((Kind::Conifer, 0)),
            _ => None,
        },
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Zone {
    None,
    Broadleaf,
    Conifer,
    Mixed,
    Orchard,
    Scrub,
    Park,
}

fn mix(mut h: u64) -> u64 {
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^ (h >> 33)
}

fn hash3(a: i64, b: i64, salt: u64) -> u64 {
    mix((a as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ mix((b as u64) ^ salt.wrapping_mul(0x2545_f491_4f6c_dd1d)))
}

fn unit(h: u64, k: u32) -> f64 {
    ((h >> (k * 16)) & 0xffff) as f64 / 65535.0
}

fn grid_cell(g: &Spec, p: Local) -> Option<(usize, usize)> {
    let fx = (p.x - g.origin.x) / g.spacing;
    let fy = (p.y - g.origin.y) / g.spacing;
    (fx >= 0.0 && fy >= 0.0 && (fx as usize) < g.nx && (fy as usize) < g.ny)
        .then_some((fx as usize, fy as usize))
}

fn ground_at(g: &GroundGrid, p: Local) -> Option<Ground> {
    grid_cell(&g.spec, p).map(|(ix, iy)| g.get(ix, iy))
}

fn green(g: Ground) -> bool {
    matches!(
        g,
        Ground::Forest | Ground::Grass | Ground::Meadow | Ground::Farmland | Ground::Scrub | Ground::Wetland
    )
}

/// Clear of anything hard within `r` metres (checked at 8 points).
fn clear(g: &GroundGrid, p: Local, r: f64) -> bool {
    (0..8).all(|k| {
        let a = k as f64 * std::f64::consts::FRAC_PI_4;
        ground_at(g, Local::new(p.x + r * a.cos(), p.y + r * a.sin())).is_some_and(green)
    })
}

/// Place all vegetation and props. Sorted by position, identical across runs.
///
/// `canopy` holds trees measured from a canopy height model (position and
/// height, ADR 0015). When it is not empty it replaces the random forest,
/// park and scrub fill: trees then stand where they really grow.
pub fn place(
    map: &MapData,
    ground: &GroundGrid,
    hf: &Heightfield,
    canopy: &[MeasuredTree],
    register: &[RegisterTree],
) -> Vec<Instance> {
    // Zones on a 2 m raster over the ground grid's extent.
    let gs = &ground.spec;
    let zspec = Spec {
        origin: gs.origin,
        spacing: 2.0,
        nx: ((gs.nx as f64 * gs.spacing) / 2.0).ceil() as usize,
        ny: ((gs.ny as f64 * gs.spacing) / 2.0).ceil() as usize,
    };
    let mut zone = vec![Zone::None; zspec.nx * zspec.ny];
    for a in &map.areas {
        let z = match a.kind {
            AreaKind::Forest => match a.leaf_type.as_deref() {
                Some("broadleaved") => Zone::Broadleaf,
                Some("needleleaved") => Zone::Conifer,
                _ => Zone::Mixed,
            },
            AreaKind::Orchard => Zone::Orchard,
            AreaKind::Scrub | AreaKind::Heath => Zone::Scrub,
            AreaKind::Park | AreaKind::Cemetery | AreaKind::Grass => Zone::Park,
            _ => continue,
        };
        let nx = zspec.nx;
        fill_polygon(&zspec, &a.polygon, |ix, iy| {
            let k = iy * nx + ix;
            // Forests win over parks and grass drawn on top of them.
            if zone[k] == Zone::None || zone[k] == Zone::Park || z != Zone::Park {
                zone[k] = z;
            }
        });
    }
    let zone_at = |p: Local| {
        grid_cell(&zspec, p)
            .map(|(ix, iy)| zone[iy * zspec.nx + ix])
            .unwrap_or(Zone::None)
    };

    // Jittered global grid of 7 m: forests take most cells, scrub fewer, parks few.
    const CELL: f64 = 7.0;
    let x0 = (gs.origin.x / CELL).floor() as i64;
    let y0 = (gs.origin.y / CELL).floor() as i64;
    let x1 = ((gs.origin.x + gs.nx as f64 * gs.spacing) / CELL).ceil() as i64;
    let y1 = ((gs.origin.y + gs.ny as f64 * gs.spacing) / CELL).ceil() as i64;
    let measured = !canopy.is_empty();
    let mut out: Vec<Instance> = (y0..if measured { y0 } else { y1 })
        .into_par_iter()
        .flat_map_iter(|cy| {
            let zone_at = &zone_at;
            (x0..x1).filter_map(move |cx| {
                let h = hash3(cx, cy, 1);
                let p = Local::new(
                    (cx as f64 + 0.15 + 0.7 * unit(h, 0)) * CELL,
                    (cy as f64 + 0.15 + 0.7 * unit(h, 1)) * CELL,
                );
                let z = zone_at(p);
                let roll = unit(h, 2);
                let kind = match z {
                    Zone::None => return None,
                    Zone::Broadleaf if roll < 0.85 => Kind::Broadleaf,
                    Zone::Conifer if roll < 0.85 => Kind::Conifer,
                    Zone::Mixed if roll < 0.85 => {
                        if unit(h, 3) < 0.45 {
                            Kind::Conifer
                        } else {
                            Kind::Broadleaf
                        }
                    }
                    Zone::Scrub if roll < 0.5 => Kind::Bush,
                    Zone::Park if roll < 0.06 => Kind::Broadleaf,
                    Zone::Orchard => {
                        // Regular rows: one tree per cell at the cell centre.
                        let c = Local::new((cx as f64 + 0.5) * CELL, (cy as f64 + 0.5) * CELL);
                        return (zone_at(c) == Zone::Orchard && clear_ok(ground, c, 2.0)).then(|| Instance {
                            kind: Kind::Broadleaf,
                            x: c.x,
                            y: c.y,
                            z: hf.sample(c) as f64,
                            yaw: unit(h, 3) * std::f64::consts::TAU,
                            scale: 0.55 + 0.15 * roll,
                            crown: 1.0,
                            variant: pos_variant(c.x, c.y),
                            source: tm_mapdata::Provenance::Modelled,
                        });
                    }
                    _ => return None,
                };
                let r = if kind == Kind::Bush { 1.0 } else { 2.5 };
                if !clear_ok(ground, p, r) {
                    return None;
                }
                Some(Instance {
                    kind,
                    x: p.x,
                    y: p.y,
                    z: hf.sample(p) as f64,
                    yaw: unit(h, 3) * std::f64::consts::TAU,
                    scale: 0.8 + 0.45 * unit(mix(h), 0),
                    crown: 1.0,
                    variant: pos_variant(p.x, p.y),
                    source: tm_mapdata::Provenance::Modelled,
                })
            })
        })
        .collect();

    if measured {
        // Footprints on the 2 m raster: a "tree" over a roof is a misread of the model.
        let mut roofs = vec![false; zspec.nx * zspec.ny];
        for b in &map.buildings {
            fill_polygon(&zspec, &b.outline, |ix, iy| roofs[iy * zspec.nx + ix] = true);
        }
        let roof_at = |p: Local| grid_cell(&zspec, p).is_some_and(|(ix, iy)| roofs[iy * zspec.nx + ix]);
        out = canopy
            .par_iter()
            .filter_map(
                |&MeasuredTree {
                     pos: p,
                     height,
                     crown,
                     conifer,
                 }| {
                    if roof_at(p) {
                        return None;
                    }
                    let g = ground_at(ground, p)?;
                    if matches!(g, Ground::Water | Ground::Asphalt | Ground::Rail) {
                        return None;
                    }
                    let h = hash3((p.x * 10.0) as i64, (p.y * 10.0) as i64, 5);
                    let z = zone_at(p);
                    // Measured leaf type (HRL) first, then the mapped forest's leaf_type.
                    let kind = match conifer {
                        Some(true) => Kind::Conifer,
                        Some(false) if height < 4.0 => Kind::Bush,
                        Some(false) => Kind::Broadleaf,
                        None if height < 4.0 && z != Zone::Conifer => Kind::Bush,
                        None => match z {
                            Zone::Conifer => Kind::Conifer,
                            Zone::Mixed if unit(h, 0) < 0.45 => Kind::Conifer,
                            _ => Kind::Broadleaf,
                        },
                    };
                    let variant = pos_variant(p.x, p.y);
                    Some(Instance {
                        kind,
                        x: p.x,
                        y: p.y,
                        z: hf.sample(p) as f64,
                        yaw: unit(h, 1) * std::f64::consts::TAU,
                        scale: (f64::from(height) / model_height(kind, variant)).clamp(0.25, 4.0),
                        crown: crown_factor(kind, variant, f64::from(height), f64::from(crown)),
                        source: tm_mapdata::Provenance::Measured,
                        variant,
                    })
                },
            )
            .collect();
    }
    let canopy_trees = out.len();

    // A register tree replaces a mapped tree within 3 m: the register is surveyed.
    let reg_cells: std::collections::HashSet<(i64, i64)> = register
        .iter()
        .map(|r| ((r.pos.x / 3.0).floor() as i64, (r.pos.y / 3.0).floor() as i64))
        .collect();
    let near_register = |p: Local| {
        let (cx, cy) = ((p.x / 3.0).floor() as i64, (p.y / 3.0).floor() as i64);
        (-1..=1).any(|dx| (-1..=1).any(|dy| reg_cells.contains(&(cx + dx, cy + dy))))
    };

    // Mapped single trees, tree rows, street furniture.
    for pt in &map.points {
        let mut variant = pos_variant(pt.pos.x, pt.pos.y);
        let kind = match &pt.kind {
            PointKind::Tree { .. } if near_register(pt.pos) => continue,
            PointKind::Tree { leaf_type, genus } => match species(genus.as_deref(), leaf_type.as_deref()) {
                Some((k, v)) => {
                    if genus.is_some() {
                        variant = v;
                    }
                    k
                }
                None => Kind::Broadleaf,
            },
            PointKind::StreetLamp => Kind::StreetLamp,
            PointKind::Bench => Kind::Bench,
            PointKind::WasteBasket => Kind::WasteBasket,
            PointKind::TrafficSignals => Kind::TrafficSignals,
            PointKind::Bollard => Kind::Bollard,
            PointKind::BusStop { .. } => Kind::BusStop,
            PointKind::PowerTower => Kind::PowerTower,
            PointKind::PowerPole => Kind::PowerPole,
            PointKind::Chimney => Kind::Chimney,
            _ => continue,
        };
        // Signals and stops mapped on the road centre line stand at the right kerb;
        // a stop mapped beside the road (a platform) stays where it is.
        let on_road =
            matches!(kind, Kind::TrafficSignals | Kind::BusStop) && road_dir(map, pt.pos, 3.0).is_some();
        let pos = if on_road { kerb_side(map, pt.pos) } else { pt.pos };
        // Facing: stops along the nearest road, power supports across their line.
        let facing = match kind {
            Kind::BusStop => road_dir(map, pos, 30.0),
            Kind::PowerTower | Kind::PowerPole => {
                line_dir(map, pt.pos).map(|a| (a + std::f64::consts::FRAC_PI_2, 1.0))
            }
            _ => None,
        };
        if ground_at(ground, pos).is_none() {
            continue;
        }
        let h = hash3(pt.osm_id, 0, 2);
        let scale = match (kind, pt.height) {
            // Tagged height is the real top of the crown: scale the model to it.
            (Kind::Broadleaf | Kind::Conifer, Some(t)) => (t / model_height(kind, variant)).clamp(0.25, 4.0),
            (Kind::Broadleaf | Kind::Conifer, None) => 0.75 + 0.3 * unit(h, 0),
            (Kind::Chimney, Some(t)) => (t / 30.0).clamp(0.2, 10.0),
            _ => 1.0,
        };
        let yaw = facing
            .map(|(a, _)| a)
            .unwrap_or(unit(h, 1) * std::f64::consts::TAU);
        if let (PointKind::BusStop { shelter: true }, Some((a, side))) = (&pt.kind, facing) {
            // Shelter behind the sign (1.6 m from a kerb sign, 1 m from a platform
            // node), its open side (-y) towards the road.
            let (nx, ny) = (-a.sin() * side, a.cos() * side);
            let back = if on_road { 1.6 } else { 1.0 };
            let q = Local::new(pos.x + nx * back, pos.y + ny * back);
            let sy = if side > 0.0 { a } else { a + std::f64::consts::PI };
            out.push(Instance {
                kind: Kind::Shelter,
                x: q.x,
                y: q.y,
                z: hf.sample(q) as f64,
                yaw: sy,
                scale: 1.0,
                crown: 1.0,
                variant: 0,
                source: tm_mapdata::Provenance::Mapped,
            });
        }
        out.push(Instance {
            kind,
            x: pos.x,
            y: pos.y,
            z: hf.sample(pos) as f64,
            yaw,
            scale,
            crown: 1.0,
            variant,
            source: if pt.height.is_some() {
                tm_mapdata::Provenance::Tagged
            } else {
                tm_mapdata::Provenance::Mapped
            },
        });
    }
    for l in map.lines.iter().filter(|l| l.kind == LineKind::TreeRow) {
        let mut carry = 4.0;
        for w in l.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = a.distance(b);
            let mut t = carry;
            while t < len {
                let p = Local::new(a.x + (b.x - a.x) * t / len, a.y + (b.y - a.y) * t / len);
                if ground_at(ground, p).is_some() {
                    let h = hash3((p.x * 10.0) as i64, (p.y * 10.0) as i64, 3);
                    out.push(Instance {
                        kind: Kind::Broadleaf,
                        x: p.x,
                        y: p.y,
                        z: hf.sample(p) as f64,
                        yaw: unit(h, 0) * std::f64::consts::TAU,
                        scale: 0.7 + 0.2 * unit(h, 1),
                        crown: 1.0,
                        variant: pos_variant(p.x, p.y),
                        source: tm_mapdata::Provenance::Mapped,
                    });
                }
                t += 8.0;
            }
            carry = t - len;
        }
    }
    // Register trees: genus from the survey, size from the canopy model when a crown
    // is detected there (clamped to the surveyed classes), else the class middle.
    let mut reg_classes = Vec::new();
    for r in register {
        if ground_at(ground, r.pos).is_none() {
            continue;
        }
        let (kind, variant) =
            species(r.genus.as_deref(), None).unwrap_or((Kind::Broadleaf, pos_variant(r.pos.x, r.pos.y)));
        let h = hash3((r.pos.x * 10.0) as i64, (r.pos.y * 10.0) as i64, 7);
        out.push(Instance {
            kind,
            x: r.pos.x,
            y: r.pos.y,
            z: hf.sample(r.pos) as f64,
            yaw: unit(h, 1) * std::f64::consts::TAU,
            scale: 0.75 + 0.3 * unit(h, 0),
            crown: 1.0,
            source: tm_mapdata::Provenance::Mapped,
            variant,
        });
        reg_classes.push((r.height, r.crown));
    }
    if measured {
        // A mapped tree replaces the measured crown it stands in and takes over
        // its measured crown width, and its height unless the height is tagged.
        let cell = |x: f64, y: f64| ((x / 3.0).floor() as i64, (y / 3.0).floor() as i64);
        let mut index: std::collections::HashMap<(i64, i64), Vec<usize>> = Default::default();
        for (k, i) in out[..canopy_trees].iter().enumerate() {
            index.entry(cell(i.x, i.y)).or_default().push(k);
        }
        let (canopy, mapped) = out.split_at_mut(canopy_trees);
        for m in mapped
            .iter_mut()
            .filter(|i| matches!(i.kind, Kind::Broadleaf | Kind::Conifer))
        {
            let (cx, cy) = cell(m.x, m.y);
            let nearest = (-1..=1)
                .flat_map(|dx| (-1..=1).map(move |dy| (cx + dx, cy + dy)))
                .filter_map(|c| index.get(&c))
                .flatten()
                .map(|&k| (k, (canopy[k].x - m.x).hypot(canopy[k].y - m.y)))
                .filter(|&(_, d)| d <= 3.0)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((k, _)) = nearest {
                let c = &canopy[k];
                // Tagged heights stay: in Vienna they match the city register better than
                // the 1 m canopy model (ADR 0023).
                if m.source != tm_mapdata::Provenance::Tagged {
                    m.scale = (c.height() / model_height(m.kind, m.variant)).clamp(0.25, 4.0);
                    m.source = tm_mapdata::Provenance::Measured;
                }
                m.crown =
                    (c.crown_width() / 2.0 / (model_radius(m.kind, m.variant) * m.scale)).clamp(0.5, 2.0);
            }
        }
        let taken: std::collections::HashSet<(i64, i64)> = out[canopy_trees..]
            .iter()
            .filter(|i| matches!(i.kind, Kind::Broadleaf | Kind::Conifer))
            .map(|i| cell(i.x, i.y))
            .collect();
        let mut k = 0;
        out.retain(|i| {
            k += 1;
            if k > canopy_trees {
                return true;
            }
            let (cx, cy) = cell(i.x, i.y);
            !(-1..=1).any(|dx| (-1..=1).any(|dy| taken.contains(&(cx + dx, cy + dy))))
        });
    }
    // Keep register trees inside their surveyed classes (they are the last
    // instances: the retain above only drops canopy trees, which come first).
    let first_reg = out.len() - reg_classes.len();
    for (i, (hc, cc)) in out[first_reg..].iter_mut().zip(&reg_classes) {
        let mid = |c: (f32, f32)| f64::from(c.0 + c.1) / 2.0;
        let measured_tree = i.source == tm_mapdata::Provenance::Measured;
        let width = i.crown_width();
        if let Some(c) = *hc {
            let target = if measured_tree {
                i.height().clamp(f64::from(c.0).max(1.0), f64::from(c.1))
            } else {
                i.source = tm_mapdata::Provenance::Tagged;
                mid(c).max(1.5)
            };
            i.scale = (target / model_height(i.kind, i.variant)).clamp(0.25, 4.0);
        }
        let r = model_radius(i.kind, i.variant) * i.scale;
        let width = match *cc {
            Some(c) if measured_tree => width.clamp(f64::from(c.0).max(1.0), f64::from(c.1)),
            Some(c) => mid(c).max(1.0),
            None => width,
        };
        i.crown = (width / 2.0 / r).clamp(0.5, 2.0);
    }
    out.sort_by(|a, b| {
        a.y.total_cmp(&b.y)
            .then(a.x.total_cmp(&b.x))
            .then(a.kind.cmp(&b.kind))
    });
    out
}

fn clear_ok(g: &GroundGrid, p: Local, r: f64) -> bool {
    ground_at(g, p).is_some_and(green) && clear(g, p, r)
}

/// Palette texture: 4 x 4 cells of 8 x 8 pixels.
pub const PALETTE_SIZE: usize = 32;
const PALETTE: [[u8; 3]; 16] = [
    [92, 66, 44],    // 0 bark
    [80, 106, 52],   // 1 broadleaf
    [102, 126, 62],  // 2 broadleaf light
    [62, 88, 44],    // 3 broadleaf dark
    [42, 70, 46],    // 4 conifer
    [30, 54, 36],    // 5 conifer dark
    [76, 98, 50],    // 6 bush
    [70, 72, 76],    // 7 metal
    [236, 228, 200], // 8 lamp glass
    [128, 92, 60],   // 9 wood
    [52, 56, 52],    // 10 bin
    [26, 27, 30],    // 11 signal head
    [222, 222, 214], // 12 reflective band
    [36, 84, 160],   // 13 sign blue
    [150, 176, 184], // 14 shelter glass
    [120, 122, 118], // 15 galvanised steel
];

pub fn palette_rgb() -> Vec<u8> {
    let mut img = vec![0u8; PALETTE_SIZE * PALETTE_SIZE * 3];
    for y in 0..PALETTE_SIZE {
        for x in 0..PALETTE_SIZE {
            let c = PALETTE[(y / 8) * 4 + x / 8];
            img[(y * PALETTE_SIZE + x) * 3..][..3].copy_from_slice(&c);
        }
    }
    img
}

fn uv_of(colour: usize) -> [f32; 2] {
    [
        ((colour % 4) as f32 + 0.5) / 4.0,
        ((colour / 4) as f32 + 0.5) / 4.0,
    ]
}

/// A model: triangles in model space (x east, y north, z up), palette colour per triangle.
struct Model(Vec<([[f64; 3]; 3], usize)>);

#[allow(clippy::too_many_arguments)]
fn prism(m: &mut Model, sides: usize, r0: f64, r1: f64, z0: f64, z1: f64, colour: usize, cap: bool) {
    let ring = |r: f64, z: f64, k: usize| {
        let a = k as f64 / sides as f64 * std::f64::consts::TAU;
        [r * a.cos(), r * a.sin(), z]
    };
    for k in 0..sides {
        let (a0, a1) = (ring(r0, z0, k), ring(r0, z0, k + 1));
        let (b0, b1) = (ring(r1, z1, k), ring(r1, z1, k + 1));
        m.0.push(([a0, a1, b1], colour));
        if r1 > 1e-9 {
            m.0.push(([a0, b1, b0], colour));
        }
        if cap && r1 > 1e-9 {
            m.0.push(([[0.0, 0.0, z1], b0, b1], colour));
        }
    }
}

fn model(kind: Kind, variant: u64) -> Model {
    let mut m = Model(Vec::new());
    match kind {
        Kind::Broadleaf => {
            // Crown as two cones meeting at its widest ring, one colour so the ring shares
            // vertices and smooth normals round it off (the light shades the underside). Three silhouettes: round, tall, wide. 18 triangles.
            let (t, r, z0, z1, z2) = match variant % 3 {
                0 => (3.0, 3.0, -0.6, 2.2, 5.8),
                1 => (3.2, 2.3, -0.4, 2.8, 7.4),
                _ => (2.6, 3.5, -0.8, 1.6, 4.8),
            };
            prism(&mut m, 3, 0.3, 0.16, 0.0, t + 1.0, 0, false);
            let c = 1 + (variant % 3) as usize;
            prism(&mut m, 6, 0.0, r, t + z0, t + z1, c, false);
            prism(&mut m, 6, r, 0.0, t + z1, t + z2, c, false);
        }
        Kind::Conifer => {
            // Spruce: three stacked four-sided tiers. 18 triangles.
            let s = 1.0 + (variant % 3) as f64 * 0.08;
            prism(&mut m, 3, 0.25, 0.15, 0.0, 2.0, 0, false);
            let colour = 4 + (variant % 2) as usize;
            for (r, z0, z1) in [(2.7, 1.4, 6.0), (2.1, 4.2, 9.0), (1.4, 7.2, 12.0)] {
                prism(&mut m, 4, r * s, 0.0, z0, z1 * s, colour, false);
            }
        }
        Kind::Bush => {
            prism(&mut m, 5, 0.0, 1.3, 0.0, 0.7, 6, false);
            prism(&mut m, 5, 1.3, 0.0, 0.7, 1.7, 6, false);
        }
        Kind::StreetLamp => {
            prism(&mut m, 4, 0.08, 0.06, 0.0, 5.5, 7, false);
            prism(&mut m, 4, 0.25, 0.15, 5.5, 5.9, 8, true);
        }
        Kind::Bench => {
            let b = |m: &mut Model, x0: f64, x1: f64, y0: f64, y1: f64, z0: f64, z1: f64| {
                let p = [
                    [x0, y0, z0],
                    [x1, y0, z0],
                    [x1, y1, z0],
                    [x0, y1, z0],
                    [x0, y0, z1],
                    [x1, y0, z1],
                    [x1, y1, z1],
                    [x0, y1, z1],
                ];
                for (a, b, c, d) in [
                    (0, 1, 5, 4),
                    (1, 2, 6, 5),
                    (2, 3, 7, 6),
                    (3, 0, 4, 7),
                    (4, 5, 6, 7),
                ] {
                    m.0.push(([p[a], p[b], p[c]], 9));
                    m.0.push(([p[a], p[c], p[d]], 9));
                }
            };
            b(&mut m, -0.9, 0.9, -0.25, 0.25, 0.4, 0.48);
            b(&mut m, -0.9, 0.9, 0.2, 0.28, 0.48, 0.9);
            b(&mut m, -0.85, -0.75, -0.25, 0.25, 0.0, 0.4);
            b(&mut m, 0.75, 0.85, -0.25, 0.25, 0.0, 0.4);
        }
        Kind::WasteBasket => prism(&mut m, 6, 0.22, 0.25, 0.0, 0.9, 10, true),
        Kind::TrafficSignals => {
            // Pole with a signal head (the mapped node is the signal or its stop line).
            prism(&mut m, 4, 0.07, 0.06, 0.0, 3.4, 7, false);
            prism(&mut m, 4, 0.2, 0.2, 2.3, 3.3, 11, true);
        }
        Kind::Bollard => {
            prism(&mut m, 6, 0.1, 0.1, 0.0, 0.75, 10, false);
            prism(&mut m, 6, 0.1, 0.1, 0.75, 0.85, 12, false);
            prism(&mut m, 6, 0.1, 0.06, 0.85, 0.9, 10, true);
        }
        Kind::BusStop => {
            // Pole with a sign plate across the road direction (model x along the road).
            prism(&mut m, 6, 0.04, 0.04, 0.0, 2.9, 7, false);
            cuboid(&mut m, [-0.25, 0.25, -0.03, 0.03, 2.3, 2.85], 13);
        }
        Kind::Shelter => {
            // Glass shelter, 3.2 x 1.5 m, open towards -y (the road side).
            for x in [-1.55, 1.55] {
                for y in [-0.7, 0.7] {
                    cuboid(&mut m, [x - 0.04, x + 0.04, y - 0.04, y + 0.04, 0.0, 2.3], 15);
                }
            }
            cuboid(&mut m, [-1.65, 1.65, -0.8, 0.8, 2.3, 2.42], 15);
            cuboid(&mut m, [-1.55, 1.55, 0.66, 0.7, 0.1, 2.25], 14);
            for x in [-1.55, 1.55] {
                cuboid(&mut m, [x - 0.02, x + 0.02, -0.2, 0.66, 0.1, 2.25], 14);
            }
            cuboid(&mut m, [-1.2, 1.2, 0.3, 0.6, 0.42, 0.48], 9);
        }
        Kind::PowerTower => {
            // Lattice tower as a tapered shaft, cross arm at 20 m with the outer
            // wires at x = +-4.5 m, top wire at 24 m (model x across the line).
            prism(&mut m, 4, 3.0, 0.7, 0.0, 20.0, 15, false);
            prism(&mut m, 4, 0.7, 0.25, 20.0, 24.5, 15, true);
            cuboid(&mut m, [-4.8, 4.8, -0.35, 0.35, 19.8, 20.4], 15);
        }
        Kind::Chimney => {
            // Brick factory chimney, 30 m model (scaled to a tagged height).
            prism(&mut m, 10, 1.6, 0.9, 0.0, 29.2, 9, false);
            prism(&mut m, 10, 1.0, 1.0, 29.2, 30.0, 10, true);
        }
        Kind::PowerPole => {
            prism(&mut m, 6, 0.15, 0.11, 0.0, 9.0, 9, true);
            cuboid(&mut m, [-0.9, 0.9, -0.06, 0.06, 8.6, 8.75], 9);
        }
    }
    m
}

/// An axis-aligned box [x0, x1, y0, y1, z0, z1] without a bottom face.
fn cuboid(m: &mut Model, b: [f64; 6], colour: usize) {
    let [x0, x1, y0, y1, z0, z1] = b;
    let p = [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y1, z0],
        [x0, y1, z0],
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
    ];
    for (a, b, c, d) in [
        (0, 1, 5, 4),
        (1, 2, 6, 5),
        (2, 3, 7, 6),
        (3, 0, 4, 7),
        (4, 5, 6, 7),
    ] {
        m.0.push(([p[a], p[b], p[c]], colour | FLAT));
        m.0.push(([p[a], p[c], p[d]], colour | FLAT));
    }
}

/// Colour flag: the triangle is wound outwards already and gets a flat normal.
const FLAT: usize = 1 << 8;

/// A model with shared vertices and smooth normals, triangles facing outwards.
struct Indexed {
    pos: Vec<[f64; 3]>,
    nrm: Vec<[f64; 3]>,
    uv: Vec<[f32; 2]>,
    idx: Vec<u32>,
}

fn indexed(m: &Model) -> Indexed {
    let mut out = Indexed {
        pos: Vec::new(),
        nrm: Vec::new(),
        uv: Vec::new(),
        idx: Vec::new(),
    };
    let mut seen: BTreeMap<([u64; 3], usize), u32> = BTreeMap::new();
    for (ti, (tri, colour)) in m.0.iter().enumerate() {
        let (flat, colour) = (colour & FLAT != 0, &(colour & !FLAT));
        let [a, b, c] = *tri;
        let (u, v) = (
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
        );
        let mut n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        if n.iter().map(|x| x * x).sum::<f64>() < 1e-18 {
            continue;
        }
        // Outward: away from the vertical axis, or up for caps.
        let cen = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0];
        let away = if cen[0].abs() + cen[1].abs() < 1e-6 {
            [0.0, 0.0, 1.0]
        } else {
            [cen[0], cen[1], 0.3]
        };
        let mut order = [a, b, c];
        if !flat && n[0] * away[0] + n[1] * away[1] + n[2] * away[2] < 0.0 {
            order = [a, c, b];
            n = n.map(|x| -x);
        }
        for p in order {
            // Flat triangles share no vertices (their own normal); others smooth.
            let key = (
                p.map(f64::to_bits),
                *colour + if flat { (ti + 1) << 16 } else { 0 },
            );
            let k = *seen.entry(key).or_insert_with(|| {
                out.pos.push(p);
                out.nrm.push([0.0; 3]);
                out.uv.push(uv_of(*colour));
                (out.pos.len() - 1) as u32
            });
            for d in 0..3 {
                out.nrm[k as usize][d] += n[d];
            }
            out.idx.push(k);
        }
    }
    for n in &mut out.nrm {
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        *n = n.map(|x| x / l);
    }
    out
}

const KINDS: [Kind; 13] = [
    Kind::Broadleaf,
    Kind::Conifer,
    Kind::Bush,
    Kind::StreetLamp,
    Kind::Bench,
    Kind::WasteBasket,
    Kind::TrafficSignals,
    Kind::Bollard,
    Kind::BusStop,
    Kind::Shelter,
    Kind::PowerTower,
    Kind::PowerPole,
    Kind::Chimney,
];

/// Model variant of an instance (three per kind).
fn variant_of(i: &Instance) -> u64 {
    u64::from(i.variant % 3)
}

/// One model with its variant, in glTF axes (x east, y up, z south) around its base point.
pub type ModelKey = (Kind, u64);

/// Every model as a mesh in glTF axes, for instanced export.
pub fn model_meshes() -> BTreeMap<ModelKey, Mesh> {
    KINDS
        .iter()
        .flat_map(|&k| (0..3).map(move |v| (k, v)))
        .map(|key| {
            let md = indexed(&model(key.0, key.1));
            let mut m = Mesh::default();
            for ((p, n), uv) in md.pos.iter().zip(&md.nrm).zip(&md.uv) {
                m.positions.push([p[0] as f32, p[2] as f32, -p[1] as f32]);
                m.normals.push([n[0] as f32, n[2] as f32, -n[1] as f32]);
                m.uvs.push(*uv);
            }
            m.indices = md.idx.clone();
            (key, m)
        })
        .collect()
}

/// Instance transforms of one model in one chunk, relative to the chunk origin,
/// as glTF translation, rotation (quaternion xyzw) and uniform scale.
#[derive(Debug, Default, Clone)]
pub struct Placements {
    pub translation: Vec<[f32; 3]>,
    pub rotation: Vec<[f32; 4]>,
    pub scale: Vec<[f32; 3]>,
}

/// Instances grouped per chunk and model, for `EXT_mesh_gpu_instancing`.
pub fn placements(
    instances: &[Instance],
    grid: &ChunkGrid,
    chunks: &[ChunkId],
) -> BTreeMap<ChunkId, BTreeMap<ModelKey, Placements>> {
    let wanted: std::collections::BTreeSet<ChunkId> = chunks.iter().copied().collect();
    let mut out: BTreeMap<ChunkId, BTreeMap<ModelKey, Placements>> = BTreeMap::new();
    for i in instances {
        let id = grid.chunk_of(Local::new(i.x, i.y));
        if !wanted.contains(&id) {
            continue;
        }
        let o = grid.origin(id);
        let p = out
            .entry(id)
            .or_default()
            .entry((i.kind, variant_of(i)))
            .or_default();
        // Yaw around the model's up axis is a rotation around glTF +Y by the same angle.
        let (s, c) = (i.yaw / 2.0).sin_cos();
        p.translation
            .push([(i.x - o.x) as f32, (i.z - 0.1) as f32, -(i.y - o.y) as f32]);
        p.rotation.push([0.0, s as f32, 0.0, c as f32]);
        let (s, c) = (i.scale as f32, (i.scale * i.crown) as f32);
        p.scale.push([c, s, c]);
    }
    out
}

/// Merged vegetation meshes per chunk, relative to the chunk origin.
pub fn meshes(instances: &[Instance], grid: &ChunkGrid, chunks: &[ChunkId]) -> BTreeMap<ChunkId, Mesh> {
    let wanted: std::collections::BTreeSet<ChunkId> = chunks.iter().copied().collect();
    let models: BTreeMap<ModelKey, Indexed> = KINDS
        .iter()
        .flat_map(|&k| (0..3).map(move |v| ((k, v), indexed(&model(k, v)))))
        .collect();
    let mut by_chunk: BTreeMap<ChunkId, Vec<&Instance>> = BTreeMap::new();
    for i in instances {
        let id = grid.chunk_of(Local::new(i.x, i.y));
        if wanted.contains(&id) {
            by_chunk.entry(id).or_default().push(i);
        }
    }
    by_chunk
        .into_par_iter()
        .map(|(id, list)| {
            let o = grid.origin(id);
            // Exact sizes up front: growing by doubling held up to twice the
            // memory of the largest chunks (ADR 0012, rural peak 538 -> 727 MB).
            let (nv, ni) = list.iter().fold((0, 0), |(v, k), i| {
                let md = &models[&(i.kind, variant_of(i))];
                (v + md.pos.len(), k + md.idx.len())
            });
            let mut m = Mesh {
                positions: Vec::with_capacity(nv),
                normals: Vec::with_capacity(nv),
                uvs: Vec::with_capacity(nv),
                indices: Vec::with_capacity(ni),
                ..Mesh::default()
            };
            for i in list {
                let md = &models[&(i.kind, variant_of(i))];
                let (s, c) = i.yaw.sin_cos();
                let base = m.positions.len() as u32;
                // Model (x east, y north, z up) to glTF (x, z, -y): a proper rotation, winding kept.
                for ((p, n), uv) in md.pos.iter().zip(&md.nrm).zip(&md.uv) {
                    let (x, y) = (p[0] * c - p[1] * s, p[0] * s + p[1] * c);
                    let hs = i.scale * i.crown;
                    let (x, y, z) = (i.x + x * hs, i.y + y * hs, i.z - 0.1 + p[2] * i.scale);
                    m.positions.push([(x - o.x) as f32, z as f32, -(y - o.y) as f32]);
                    let (nx, ny) = (n[0] * c - n[1] * s, n[0] * s + n[1] * c);
                    m.normals.push([nx as f32, n[2] as f32, -ny as f32]);
                    m.uvs.push(*uv);
                }
                m.indices.extend(md.idx.iter().map(|k| base + k));
            }
            (id, m)
        })
        .collect()
}

/// The point moved from the nearest vehicular road's centre line (within 3 m)
/// to just beyond its right edge; unchanged when no road is that close.
/// Direction (radians, x east) of the nearest vehicular road within `max` m,
/// and the side `p` lies on: +1 left of the road's direction, -1 right.
fn road_dir(map: &MapData, p: Local, max: f64) -> Option<(f64, f64)> {
    let mut best: Option<(f64, f64, f64)> = None;
    for e in map.roads.edges.iter().filter(|e| e.class.is_vehicular()) {
        for w in e.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            if a.x.min(b.x) - max > p.x
                || a.x.max(b.x) + max < p.x
                || a.y.min(b.y) - max > p.y
                || a.y.max(b.y) + max < p.y
            {
                continue;
            }
            let (vx, vy) = (b.x - a.x, b.y - a.y);
            let l2 = (vx * vx + vy * vy).max(1e-9);
            let t = (((p.x - a.x) * vx + (p.y - a.y) * vy) / l2).clamp(0.0, 1.0);
            let d = (a.x + vx * t - p.x).hypot(a.y + vy * t - p.y);
            if d < max && best.is_none_or(|(bd, ..)| d < bd) {
                let side = if vx * (p.y - a.y) - vy * (p.x - a.x) >= 0.0 {
                    1.0
                } else {
                    -1.0
                };
                best = Some((d, vy.atan2(vx), side));
            }
        }
    }
    best.map(|(_, a, s)| (a, s))
}

/// Direction of the power line through a tower or pole (mean of its segments).
fn line_dir(map: &MapData, p: Local) -> Option<f64> {
    let (mut sx, mut sy) = (0.0, 0.0);
    for l in map
        .lines
        .iter()
        .filter(|l| matches!(l.kind, LineKind::PowerLine | LineKind::MinorLine))
    {
        for (k, q) in l.points.iter().enumerate() {
            if (q.x - p.x).hypot(q.y - p.y) > 0.5 {
                continue;
            }
            for (a, b) in [(k.wrapping_sub(1), k), (k, k + 1)] {
                if let (Some(a), Some(b)) = (l.points.get(a), l.points.get(b)) {
                    let (dx, dy) = (b.x - a.x, b.y - a.y);
                    let len = dx.hypot(dy).max(1e-9);
                    // Same sense for both segments so they add up.
                    sx += dx / len;
                    sy += dy / len;
                }
            }
        }
    }
    (sx.hypot(sy) > 1e-6).then(|| sy.atan2(sx))
}

fn kerb_side(map: &MapData, p: Local) -> Local {
    let mut best: Option<(f64, Local, (f64, f64), f64)> = None;
    for e in map.roads.edges.iter().filter(|e| e.class.is_vehicular()) {
        for w in e.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            if (a.x.min(b.x) - 3.0 > p.x)
                || (a.x.max(b.x) + 3.0 < p.x)
                || (a.y.min(b.y) - 3.0 > p.y)
                || (a.y.max(b.y) + 3.0 < p.y)
            {
                continue;
            }
            let (vx, vy) = (b.x - a.x, b.y - a.y);
            let l2 = (vx * vx + vy * vy).max(1e-9);
            let t = (((p.x - a.x) * vx + (p.y - a.y) * vy) / l2).clamp(0.0, 1.0);
            let q = Local::new(a.x + vx * t, a.y + vy * t);
            let d = (q.x - p.x).hypot(q.y - p.y);
            if d < 3.0 && best.is_none_or(|(bd, ..)| d < bd) {
                let l = l2.sqrt();
                best = Some((d, q, (vy / l, -vx / l), e.width));
            }
        }
    }
    match best {
        Some((_, q, (rx, ry), w)) => Local::new(q.x + rx * (w / 2.0 + 0.6), q.y + ry * (w / 2.0 + 0.6)),
        None => p,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_cells_are_pure() {
        let img = palette_rgb();
        let [u, v] = uv_of(9);
        let (x, y) = (
            (u * PALETTE_SIZE as f32) as usize,
            (v * PALETTE_SIZE as f32) as usize,
        );
        assert_eq!(&img[(y * PALETTE_SIZE + x) * 3..][..3], &PALETTE[9]);
    }

    #[test]
    fn instances_match_merged_mesh() {
        let grid = ChunkGrid::new(256.0);
        let inst = [Instance {
            kind: Kind::Broadleaf,
            x: 300.0,
            y: 40.0,
            z: 12.0,
            yaw: 0.7,
            scale: 1.3,
            crown: 1.0,
            variant: 1,
            source: tm_mapdata::Provenance::Modelled,
        }];
        let id = grid.chunk_of(Local::new(300.0, 40.0));
        let merged = &meshes(&inst, &grid, &[id])[&id];
        let pl = &placements(&inst, &grid, &[id])[&id];
        let (key, p) = pl.iter().next().unwrap();
        let model = &model_meshes()[key];
        let (t, r, s) = (p.translation[0], p.rotation[0], p.scale[0][0]);
        for (a, b) in model.positions.iter().zip(&merged.positions) {
            // q * v for a rotation around +Y: x' = x cos + z sin, z' = -x sin + z cos.
            let ang = 2.0 * r[1].atan2(r[3]);
            let (sn, cs) = ang.sin_cos();
            let x = a[0] * cs + a[2] * sn;
            let z = -a[0] * sn + a[2] * cs;
            let got = [x * s + t[0], a[1] * s + t[1], z * s + t[2]];
            for k in 0..3 {
                assert!((got[k] - b[k]).abs() < 1e-3, "{got:?} vs {b:?}");
            }
        }
    }

    #[test]
    fn hashing_is_stable() {
        assert_eq!(hash3(10, -3, 1), hash3(10, -3, 1));
        assert_ne!(hash3(10, -3, 1), hash3(-3, 10, 1));
    }
}
