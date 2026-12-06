//! Buildings: outlines, building parts, and resolved heights and roofs.
//!
//! Heights follow the Simple 3D Buildings scheme
//! (<https://wiki.openstreetmap.org/wiki/Simple_3D_Buildings>):
//! `height` is the total height including the roof, `min_height` lifts the
//! bottom, and `roof:height` is the part of the height taken by the roof. When
//! tags are missing, [`Style`] supplies defaults by building type.

use geo::{Area, BoundingRect, Contains, InteriorPoint, MinimumRotatedRect, Polygon};
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use tm_osm::Tags;

use crate::areas::PolyFeature;
use crate::style::Style;
use crate::{Stats, parse};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RoofShape {
    Flat,
    Skillion,
    Gabled,
    HalfHipped,
    Hipped,
    Pyramidal,
    Gambrel,
    Mansard,
    Saltbox,
    Dome,
    Onion,
    Round,
}

impl RoofShape {
    pub fn from_tag(v: &str) -> Option<RoofShape> {
        Some(match v {
            "flat" => Self::Flat,
            "skillion" | "lean_to" => Self::Skillion,
            "gabled" | "double_saltbox" => Self::Gabled,
            "half-hipped" | "half_hipped" => Self::HalfHipped,
            "hipped" | "side_hipped" | "crosspitched" => Self::Hipped,
            "pyramidal" | "cone" => Self::Pyramidal,
            "gambrel" => Self::Gambrel,
            "mansard" => Self::Mansard,
            "saltbox" => Self::Saltbox,
            "dome" => Self::Dome,
            "onion" => Self::Onion,
            "round" => Self::Round,
            _ => return None,
        })
    }

    pub fn is_pitched(self) -> bool {
        self != Self::Flat
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Roof {
    pub shape: RoofShape,
    /// Vertical size of the roof, metres (0 for flat).
    pub height: f64,
    /// Direction the roof slope faces (degrees from north), if tagged.
    pub direction: Option<f64>,
    /// `along` or `across` the longest side, if tagged.
    pub across: Option<bool>,
    pub colour: Option<String>,
    pub material: Option<String>,
    /// True when shape or height came from tags, false when from style defaults.
    pub tagged: bool,
    /// Where `colour` came from (tag, orthophoto, or none: style palette).
    #[serde(default)]
    pub colour_source: crate::Provenance,
}

/// One extruded volume: a whole building, or one `building:part`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mass {
    pub osm_id: i64,
    pub footprint: Polygon<f64>,
    /// Bottom of the walls above ground, metres.
    pub base: f64,
    /// Top of the walls (where the roof starts) above ground, metres.
    pub wall_top: f64,
    pub roof: Roof,
    pub colour: Option<String>,
    pub material: Option<String>,
    pub levels: Option<f64>,
    /// Where `wall_top` came from.
    #[serde(default)]
    pub height_source: crate::Provenance,
    /// Surveyed LoD2 shape (walls and roof) that replaces the extrusion, ADR 0024.
    #[serde(default)]
    pub lod2: Option<Box<Lod2>>,
}

/// LoD2 surfaces of a building: triangles in local metres, z above the
/// building's ground (the lowest terrain along its outline).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Lod2 {
    pub roof: Vec<[[f64; 3]; 3]>,
    pub walls: Vec<[[f64; 3]; 3]>,
}

impl Mass {
    pub fn total_height(&self) -> f64 {
        self.wall_top + self.roof.height
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Building {
    pub osm_id: i64,
    /// Value of the `building` tag (`yes`, `house`, `church`...).
    pub kind: String,
    pub outline: Polygon<f64>,
    /// What gets rendered: the parts if there are any, otherwise the outline.
    pub masses: Vec<Mass>,
    /// A shop or similar business is mapped in or on it: ground floor shop front.
    #[serde(default)]
    pub shopfront: bool,
    /// Year of construction from `start_date` (first four digits), if tagged.
    #[serde(default)]
    pub year: Option<i32>,
}

fn year_of(t: &Tags) -> Option<i32> {
    let s = t.get("start_date")?;
    let d: String = s.chars().skip_while(|c| !c.is_ascii_digit()).take(4).collect();
    (d.len() == 4).then(|| d.parse().ok()).flatten()
}

/// Defaults a part inherits from its building when it has no own tags.
#[derive(Clone, Default)]
struct Inherit<'a> {
    kind: Option<&'a str>,
    colour: Option<&'a str>,
    roof_colour: Option<&'a str>,
    material: Option<&'a str>,
}

fn resolve(
    osm_id: i64,
    t: &Tags,
    footprint: Polygon<f64>,
    kind: &str,
    inherit: &Inherit,
    style: &Style,
) -> Mass {
    let bs = &style.building;
    let lh = bs.level_height;
    let tag_len = |k: &str| t.get(k).and_then(parse::length);
    let tag_num = |k: &str| t.get(k).and_then(parse::number);

    let levels = tag_num("building:levels");
    let roof_levels = tag_num("roof:levels").unwrap_or(0.0);
    let base = tag_len("min_height")
        .or_else(|| tag_num("building:min_level").map(|l| l * lh))
        .unwrap_or(0.0);

    // Roof shape: tag, or style default by type and size.
    let tagged_shape = t.get("roof:shape").and_then(RoofShape::from_tag);
    let area = footprint.unsigned_area();
    // Short side and rectangularity of the minimum rotated rectangle.
    let (short, rect_fill) = footprint
        .exterior()
        .minimum_rotated_rect()
        .map(|r| {
            let c = &r.exterior().0;
            let a = (c[1].x - c[0].x).hypot(c[1].y - c[0].y);
            let b = (c[2].x - c[1].x).hypot(c[2].y - c[1].y);
            (a.min(b), area / (a * b).max(1e-9))
        })
        .unwrap_or((0.0, 0.0));
    // Wing depth: the short side for plain blocks, about 2 * area / perimeter
    // for L, U and courtyard blocks.
    let perimeter: f64 = std::iter::once(footprint.exterior())
        .chain(footprint.interiors())
        .map(|r| r.lines().map(|l| l.dx().hypot(l.dy())).sum::<f64>())
        .sum();
    let depth = if rect_fill >= style.roof.pitched_min_rectangularity || perimeter <= 0.0 {
        short
    } else {
        short.min(2.0 * area / perimeter * 1.15)
    };
    let shape = tagged_shape.unwrap_or_else(|| {
        let rs = &style.roof;
        let typed = rs.pitched_types.iter().any(|k| k == kind);
        let levels_ok = levels.is_none_or(|l| l <= rs.pitched_max_levels);
        if typed && levels_ok && area <= rs.pitched_max_area {
            RoofShape::from_tag(&rs.pitched_shape).unwrap_or(RoofShape::Gabled)
        } else if typed
            && levels_ok
            && depth <= rs.pitched_max_short_side
            && (rect_fill >= rs.pitched_min_rectangularity || area <= rs.pitched_max_block_area)
        {
            // Larger blocks (town houses, wings, courtyard blocks): hipped on
            // the straight skeleton, which follows any outline.
            RoofShape::Hipped
        } else {
            RoofShape::Flat
        }
    });
    let angle = tag_num("roof:angle").filter(|a| (5.0..=85.0).contains(a));
    let slope = angle.unwrap_or(style.roof.default_angle).to_radians().tan();
    let mut roof_height = tag_len("roof:height").unwrap_or(if roof_levels > 0.0 {
        roof_levels * style.roof.roof_level_height
    } else if let (true, Some(_)) = (shape.is_pitched(), angle) {
        // Skillion rises over the whole depth, the others over half of it.
        let run = if shape == RoofShape::Skillion {
            depth
        } else {
            depth * 0.5
        };
        (run * slope).clamp(0.5, 30.0)
    } else if shape.is_pitched() {
        if tagged_shape.is_none() && depth > 0.0 {
            (depth * 0.5 * slope).clamp(1.5, 8.0)
        } else {
            style.roof.default_pitched_height
        }
    } else {
        0.0
    });
    if !shape.is_pitched() {
        roof_height = 0.0;
    }

    let total = tag_len("height");
    let height_source = if total.is_some() || levels.is_some() {
        crate::Provenance::Tagged
    } else {
        crate::Provenance::Default
    };
    let wall_top = match total {
        Some(h) => {
            // Tagged total height includes the roof.
            if h - roof_height < base + 1.0 {
                roof_height = ((h - base) * 0.4).max(0.0);
            }
            (h - roof_height).max(base + 1.0)
        }
        None => {
            let walls = levels
                .map(|l| l * lh + bs.ground_extra)
                .or_else(|| bs.heights.get(kind).map(|h| (h - roof_height).max(bs.min_height)))
                .unwrap_or_else(|| {
                    let l = bs.levels.get(kind).copied().unwrap_or(bs.default_levels) as f64;
                    l * lh + bs.ground_extra
                });
            base + walls.max(bs.min_height)
        }
    };

    Mass {
        osm_id,
        footprint,
        base,
        wall_top,
        roof: Roof {
            shape,
            height: roof_height,
            direction: t.get("roof:direction").and_then(parse::direction),
            across: t.get("roof:orientation").map(|v| v == "across"),
            colour: t.get("roof:colour").or(inherit.roof_colour).map(str::to_string),
            material: t.get("roof:material").map(str::to_string),
            tagged: tagged_shape.is_some() || t.has("roof:height") || angle.is_some(),
            colour_source: if t.get("roof:colour").or(inherit.roof_colour).is_some() {
                crate::Provenance::Tagged
            } else {
                crate::Provenance::Default
            },
        },
        colour: t
            .get("building:colour")
            .or(t.get("colour"))
            .or(inherit.colour)
            .map(str::to_string),
        material: t
            .get("building:material")
            .or(inherit.material)
            .map(str::to_string),
        levels,
        height_source,
        lod2: None,
    }
}

const CELL: f64 = 64.0;

fn cells(p: &Polygon<f64>) -> impl Iterator<Item = (i32, i32)> {
    let r = p.bounding_rect().expect("cleaned polygon has points");
    let (x0, y0) = (
        (r.min().x / CELL).floor() as i32,
        (r.min().y / CELL).floor() as i32,
    );
    let (x1, y1) = (
        (r.max().x / CELL).floor() as i32,
        (r.max().y / CELL).floor() as i32,
    );
    (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (x, y)))
}

pub fn build(polys: &[PolyFeature], style: &Style, stats: &mut Stats) -> Vec<Building> {
    let outlines: Vec<&PolyFeature> = polys
        .iter()
        .filter(|f| f.tags.has("building") && !f.tags.is("building", "no") && !f.tags.has("building:part"))
        .collect();
    let parts: Vec<&PolyFeature> = polys.iter().filter(|f| f.tags.has("building:part")).collect();

    // Grid index over outlines for the part lookup.
    let mut grid: FxHashMap<(i32, i32), Vec<usize>> = FxHashMap::default();
    for (i, f) in outlines.iter().enumerate() {
        for c in cells(&f.polygon) {
            grid.entry(c).or_default().push(i);
        }
    }
    // Assign each part to the smallest outline containing its interior point.
    let mut parts_of: Vec<Vec<&PolyFeature>> = vec![Vec::new(); outlines.len()];
    let mut orphan_parts = Vec::new();
    for p in &parts {
        let Some(ip) = p.polygon.interior_point() else {
            continue;
        };
        let c = ((ip.x() / CELL).floor() as i32, (ip.y() / CELL).floor() as i32);
        let owner = grid
            .get(&c)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&i| outlines[i].polygon.contains(&ip))
            .min_by(|&a, &b| {
                outlines[a]
                    .polygon
                    .unsigned_area()
                    .total_cmp(&outlines[b].polygon.unsigned_area())
            });
        match owner {
            Some(i) => parts_of[i].push(p),
            None => orphan_parts.push(*p),
        }
    }
    *stats.entry("building_parts_without_outline".into()).or_default() += orphan_parts.len() as u64;

    let mut out: Vec<Building> = outlines
        .par_iter()
        .zip(parts_of.par_iter())
        .map(|(f, ps)| {
            let kind = f.tags.get("building").unwrap_or("yes");
            let outline_mass = resolve(
                f.osm_id,
                &f.tags,
                f.polygon.clone(),
                kind,
                &Inherit::default(),
                style,
            );
            let masses = if ps.is_empty() {
                vec![outline_mass]
            } else {
                let inherit = Inherit {
                    kind: Some(kind),
                    colour: f.tags.get("building:colour").or(f.tags.get("colour")),
                    roof_colour: f.tags.get("roof:colour"),
                    material: f.tags.get("building:material"),
                };
                ps.iter()
                    .map(|p| {
                        let pk = match p.tags.get("building:part") {
                            Some("yes") | None => inherit.kind.unwrap_or("yes"),
                            Some(v) => v,
                        };
                        resolve(p.osm_id, &p.tags, p.polygon.clone(), pk, &inherit, style)
                    })
                    .collect()
            };
            Building {
                osm_id: f.osm_id,
                kind: kind.to_string(),
                outline: f.polygon.clone(),
                masses,
                shopfront: crate::areas::is_shop(&f.tags),
                year: year_of(&f.tags),
            }
        })
        .collect();
    // Parts without an outline still get built, as their own building.
    for p in orphan_parts {
        let kind = match p.tags.get("building:part") {
            Some("yes") | None => "yes",
            Some(v) => v,
        };
        out.push(Building {
            osm_id: p.osm_id,
            kind: kind.to_string(),
            shopfront: false,
            year: year_of(&p.tags),
            outline: p.polygon.clone(),
            masses: vec![resolve(
                p.osm_id,
                &p.tags,
                p.polygon.clone(),
                kind,
                &Inherit::default(),
                style,
            )],
        });
    }
    out.sort_by_key(|b| b.osm_id);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::polygon;

    fn sq(size: f64) -> Polygon<f64> {
        polygon![(x: 0.0, y: 0.0), (x: size, y: 0.0), (x: size, y: size), (x: 0.0, y: size), (x: 0.0, y: 0.0)]
    }

    fn mass(pairs: &[(&str, &str)], size: f64) -> Mass {
        let t = Tags::all(pairs.iter().copied());
        let kind = t.get("building").unwrap_or("yes").to_string();
        resolve(1, &t, sq(size), &kind, &Inherit::default(), &Style::default())
    }

    #[test]
    fn heights_from_tags_and_defaults() {
        // Tagged height includes the roof.
        let m = mass(
            &[
                ("building", "yes"),
                ("height", "20"),
                ("roof:shape", "gabled"),
                ("roof:height", "5"),
            ],
            20.0,
        );
        assert_eq!(m.wall_top, 15.0);
        assert_eq!(m.total_height(), 20.0);
        // Levels.
        let m = mass(&[("building", "apartments"), ("building:levels", "6")], 30.0);
        assert!((m.wall_top - (6.0 * 3.2 + 1.5)).abs() < 1e-9);
        assert_eq!(m.roof.shape, RoofShape::Flat);
        // Small house gets a default gabled roof.
        let m = mass(&[("building", "house")], 10.0);
        assert_eq!(m.roof.shape, RoofShape::Gabled);
        assert!(!m.roof.tagged);
        assert!(m.total_height() > m.wall_top);
        // Big house footprint gets a flat roof.
        assert_eq!(mass(&[("building", "house")], 30.0).roof.shape, RoofShape::Flat);
        // Type height table.
        assert_eq!(mass(&[("building", "garage")], 6.0).roof.shape, RoofShape::Gabled);
        assert!(mass(&[("building", "industrial")], 50.0).wall_top >= 8.0);
        // min_height lifts the base.
        let m = mass(
            &[("building", "yes"), ("min_height", "4"), ("height", "10")],
            40.0,
        );
        assert_eq!(m.base, 4.0);
        assert_eq!(m.wall_top, 10.0);
        // Absurd values do not break the walls.
        let m = mass(
            &[
                ("building", "yes"),
                ("height", "2"),
                ("roof:height", "5"),
                ("roof:shape", "gabled"),
            ],
            10.0,
        );
        assert!(m.wall_top > m.base && m.roof.height >= 0.0);
        // roof:angle sets the height from the depth: 45° over half of 10 m.
        let m = mass(
            &[
                ("building", "house"),
                ("roof:shape", "gabled"),
                ("roof:angle", "45"),
            ],
            10.0,
        );
        assert!((m.roof.height - 5.0).abs() < 1e-9, "{}", m.roof.height);
        assert!(m.roof.tagged);
    }
}
