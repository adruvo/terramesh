//! Polygons (areas and building outlines), line features and point features.

use geo::Polygon;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use tm_core::{Local, Projection};
use tm_osm::multipolygon::{assemble, way_polygon};
use tm_osm::{OsmData, Tags, Way};

use crate::repair;
use crate::style::Style;
use crate::{Stats, parse};

/// A cleaned polygon in local metres with the tags of the OSM object it came from.
#[derive(Debug, Clone)]
pub struct PolyFeature {
    /// Way id, or relation id negated, for stable ordering and debugging.
    pub osm_id: i64,
    pub tags: Tags,
    pub polygon: Polygon<f64>,
}

fn is_area_tags(t: &Tags) -> bool {
    if t.has("building") && !t.is("building", "no") || t.has("building:part") {
        return true;
    }
    if t.has("highway") || t.has("barrier") || t.has("railway") {
        return t.is("area", "yes");
    }
    if matches!(
        t.get("natural"),
        Some("tree_row") | Some("coastline") | Some("cliff") | Some("ridge")
    ) {
        return false;
    }
    if t.has("waterway") {
        return matches!(
            t.get("waterway"),
            Some("riverbank") | Some("dock") | Some("boatyard")
        );
    }
    t.has("landuse")
        || t.has("natural")
        || t.has("leisure")
        || t.has("water")
        || t.is("area", "yes")
        || t.is("place", "square")
        || matches!(
            t.get("amenity"),
            Some("parking") | Some("grave_yard") | Some("school") | Some("university")
        )
        || t.is("man_made", "bridge")
}

/// Every area-like polygon in the data, cleaned and projected, sorted by id.
pub fn collect_polygons(osm: &OsmData, proj: &Projection, stats: &mut Stats) -> Vec<PolyFeature> {
    let mut out = Vec::new();
    let add =
        |osm_id: i64, tags: &Tags, poly: Polygon<f64>, out: &mut Vec<PolyFeature>, stats: &mut Stats| {
            let cleaned = repair::clean(repair::project(&poly, proj));
            if cleaned.is_empty() {
                *stats.entry("polygons_dropped".into()).or_default() += 1;
            }
            for p in cleaned {
                out.push(PolyFeature {
                    osm_id,
                    tags: tags.clone(),
                    polygon: p,
                });
            }
        };
    for w in &osm.ways {
        if w.is_closed() && is_area_tags(&w.tags) {
            match way_polygon(osm, w) {
                Some(p) => add(w.id, &w.tags, p, &mut out, stats),
                None => *stats.entry("polygons_missing_nodes".into()).or_default() += 1,
            }
        }
    }
    let ways: FxHashMap<i64, &Way> = osm.ways.iter().map(|w| (w.id, w)).collect();
    for r in &osm.relations {
        if !r.tags.is("type", "multipolygon") || !is_area_tags(&r.tags) {
            continue;
        }
        let a = assemble(r, &ways, osm);
        if a.dropped_rings > 0 {
            *stats.entry("multipolygon_rings_dropped".into()).or_default() += a.dropped_rings as u64;
        }
        for p in a.polygons {
            add(-r.id, &r.tags, p, &mut out, stats);
        }
    }
    out.sort_by_key(|f| f.osm_id);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AreaKind {
    Water,
    Forest,
    Grass,
    Park,
    Meadow,
    Farmland,
    Orchard,
    Vineyard,
    Allotments,
    Scrub,
    Heath,
    Wetland,
    Sand,
    Rock,
    Residential,
    Commercial,
    Industrial,
    Railway,
    Construction,
    Parking,
    Pitch,
    Cemetery,
    Plaza,
    School,
    Bridge,
}

impl AreaKind {
    pub fn from_tags(t: &Tags) -> Option<AreaKind> {
        use AreaKind::*;
        if t.is("natural", "water") || t.is("waterway", "riverbank") || t.has("water") {
            return Some(Water);
        }
        if let Some(v) = t.get("landuse") {
            let k = match v {
                "forest" => Forest,
                "grass" | "village_green" | "recreation_ground" | "greenfield" | "flowerbed" => Grass,
                "meadow" => Meadow,
                "farmland" | "farmyard" | "greenhouse_horticulture" | "plant_nursery" => Farmland,
                "orchard" => Orchard,
                "vineyard" => Vineyard,
                "allotments" => Allotments,
                "reservoir" | "basin" => Water,
                "residential" => Residential,
                "commercial" | "retail" => Commercial,
                "industrial" | "garages" | "depot" | "port" | "quarry" | "landfill" => Industrial,
                "railway" => Railway,
                "construction" | "brownfield" => Construction,
                "cemetery" => Cemetery,
                "education" => School,
                _ => return None,
            };
            return Some(k);
        }
        if let Some(v) = t.get("natural") {
            let k = match v {
                "wood" => Forest,
                "grassland" | "fell" => Meadow,
                "scrub" => Scrub,
                "heath" => Heath,
                "wetland" => Wetland,
                "sand" | "beach" | "shingle" => Sand,
                "bare_rock" | "scree" | "rock" | "stone" | "glacier" => Rock,
                _ => return None,
            };
            return Some(k);
        }
        if let Some(v) = t.get("leisure") {
            let k = match v {
                "park" | "garden" | "playground" | "dog_park" => Park,
                "pitch" | "sports_centre" | "stadium" | "track" | "golf_course" => Pitch,
                _ => return None,
            };
            return Some(k);
        }
        match t.get("amenity") {
            Some("parking") => return Some(Parking),
            Some("grave_yard") => return Some(Cemetery),
            Some("school") | Some("university") => return Some(School),
            _ => {}
        }
        if t.is("highway", "pedestrian") || t.is("place", "square") || t.is("area:highway", "pedestrian") {
            return Some(Plaza);
        }
        if t.is("man_made", "bridge") {
            return Some(Bridge);
        }
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Area {
    pub osm_id: i64,
    pub kind: AreaKind,
    pub polygon: Polygon<f64>,
    pub layer: i32,
    /// `leaf_type` of forests and tree areas (`broadleaved`, `needleleaved`, `mixed`).
    pub leaf_type: Option<String>,
    /// Median sRGB colour measured from an orthophoto (ADR 0032).
    #[serde(skip)]
    pub colour: Option<[u8; 3]>,
}

pub fn build_areas(polys: &[PolyFeature]) -> Vec<Area> {
    polys
        .iter()
        .filter(|f| !f.tags.has("building") && !f.tags.has("building:part"))
        .filter_map(|f| {
            Some(Area {
                osm_id: f.osm_id,
                kind: AreaKind::from_tags(&f.tags)?,
                polygon: f.polygon.clone(),
                layer: f.tags.get("layer").and_then(parse::int).unwrap_or(0),
                leaf_type: f.tags.get("leaf_type").map(str::to_string),
                colour: None,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LineKind {
    River,
    Stream,
    Canal,
    Ditch,
    Rail,
    Tram,
    LightRail,
    Subway,
    NarrowGauge,
    Wall,
    Fence,
    Hedge,
    RetainingWall,
    CityWall,
    GuardRail,
    TreeRow,
    /// Overhead power lines (`power=line`, `power=minor_line`); size = wire height.
    PowerLine,
    MinorLine,
}

/// A linear feature: waterway, railway, barrier or tree row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Line {
    pub osm_id: i64,
    pub kind: LineKind,
    pub points: Vec<Local>,
    /// Width (waterways) or height (barriers) in metres, from tags or style.
    pub size: f64,
    pub layer: i32,
    pub bridge: bool,
    pub tunnel: bool,
    /// `intermittent=yes` waterways: usually dry, drawn as a bed without water.
    #[serde(default)]
    pub intermittent: bool,
}

fn line_kind(t: &Tags, style: &Style) -> Option<(LineKind, f64)> {
    if let Some(v) = t.get("waterway") {
        let k = match v {
            "river" => LineKind::River,
            "stream" => LineKind::Stream,
            "canal" => LineKind::Canal,
            "ditch" | "drain" => LineKind::Ditch,
            _ => return None,
        };
        let w = t
            .get("width")
            .and_then(parse::length)
            .unwrap_or(style.waterway_width(v));
        return Some((k, w));
    }
    if let Some(v) = t.get("railway") {
        let k = match v {
            "rail" | "preserved" => LineKind::Rail,
            "tram" => LineKind::Tram,
            "light_rail" | "monorail" | "funicular" => LineKind::LightRail,
            "subway" => LineKind::Subway,
            "narrow_gauge" | "miniature" => LineKind::NarrowGauge,
            _ => return None,
        };
        return Some((k, 1.435));
    }
    if let Some(v) = t.get("barrier") {
        let (k, h) = match v {
            "wall" => (LineKind::Wall, 2.0),
            "fence" => (LineKind::Fence, 1.5),
            "hedge" => (LineKind::Hedge, 1.5),
            "retaining_wall" => (LineKind::RetainingWall, 1.5),
            "city_wall" => (LineKind::CityWall, 6.0),
            "guard_rail" => (LineKind::GuardRail, 0.8),
            _ => return None,
        };
        return Some((k, t.get("height").and_then(parse::length).unwrap_or(h)));
    }
    if t.is("natural", "tree_row") {
        return Some((LineKind::TreeRow, 8.0));
    }
    match t.get("power") {
        // Wire heights at the tower and pole cross arms (vegetation models).
        Some("line") => return Some((LineKind::PowerLine, 20.0)),
        Some("minor_line") => return Some((LineKind::MinorLine, 8.7)),
        _ => {}
    }
    None
}

pub fn build_lines(osm: &OsmData, proj: &Projection, style: &Style) -> Vec<Line> {
    osm.ways
        .iter()
        .filter_map(|w| {
            let (kind, size) = line_kind(&w.tags, style)?;
            let points: Vec<Local> = osm.way_coords(w).into_iter().map(|p| proj.forward(p)).collect();
            (points.len() >= 2).then(|| Line {
                osm_id: w.id,
                kind,
                points,
                size,
                layer: w.tags.get("layer").and_then(parse::int).unwrap_or(0),
                bridge: parse::truthy(w.tags.get("bridge")),
                tunnel: parse::truthy(w.tags.get("tunnel")),
                intermittent: parse::truthy(w.tags.get("intermittent")),
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointKind {
    Tree {
        leaf_type: Option<String>,
        /// `genus` (Latin, e.g. "Tilia"); picks the crown shape.
        genus: Option<String>,
    },
    StreetLamp,
    Bench,
    WasteBasket,
    TrafficSignals,
    /// A pedestrian crossing; `marked` when it has road markings (zebra or lines).
    Crossing {
        marked: bool,
    },
    Bollard,
    Fountain,
    Peak,
    /// A shop, restaurant, bank... on a node: its building gets a shop front.
    Shop,
    /// A bus or tram stop; `shelter` when tagged with one.
    BusStop {
        shelter: bool,
    },
    /// A transmission tower (`power=tower`) or a distribution pole (`power=pole`).
    PowerTower,
    PowerPole,
    /// A free-standing chimney mapped as a node (`man_made=chimney`).
    Chimney,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Point {
    pub osm_id: i64,
    pub kind: PointKind,
    pub pos: Local,
    /// Height in metres when tagged (trees, lamps).
    pub height: Option<f64>,
}

fn point_kind(t: &Tags) -> Option<PointKind> {
    if t.is("natural", "tree") {
        return Some(PointKind::Tree {
            leaf_type: t.get("leaf_type").map(str::to_string),
            genus: t
                .get("genus")
                .or_else(|| t.get("species").and_then(|s| s.split_whitespace().next()))
                .map(str::to_string),
        });
    }
    if t.is("natural", "peak") {
        return Some(PointKind::Peak);
    }
    if t.is("man_made", "chimney") && !t.has("building") {
        return Some(PointKind::Chimney);
    }
    match t.get("power") {
        Some("tower") => return Some(PointKind::PowerTower),
        Some("pole") => return Some(PointKind::PowerPole),
        _ => {}
    }
    if t.is("highway", "bus_stop") || (t.is("public_transport", "platform") && t.is("bus", "yes")) {
        return Some(PointKind::BusStop {
            shelter: t.is("shelter", "yes"),
        });
    }
    match t.get("highway") {
        Some("street_lamp") => return Some(PointKind::StreetLamp),
        Some("traffic_signals") => return Some(PointKind::TrafficSignals),
        Some("crossing") => {
            let marked = match t.get("crossing:markings") {
                Some("no") => false,
                Some(_) => true,
                None => matches!(
                    t.get("crossing"),
                    Some("marked" | "zebra" | "uncontrolled" | "traffic_signals")
                ),
            };
            return Some(PointKind::Crossing { marked });
        }
        _ => {}
    }
    match t.get("amenity") {
        Some("bench") => return Some(PointKind::Bench),
        Some("waste_basket") => return Some(PointKind::WasteBasket),
        Some("fountain") => return Some(PointKind::Fountain),
        _ => {}
    }
    if t.is("barrier", "bollard") {
        return Some(PointKind::Bollard);
    }
    if is_shop(t) {
        return Some(PointKind::Shop);
    }
    None
}

/// Tags of a business with a street front (shop window on the ground floor).
pub fn is_shop(t: &Tags) -> bool {
    if t.get("shop").is_some_and(|v| v != "no" && v != "vacant") {
        return true;
    }
    matches!(
        t.get("amenity"),
        Some(
            "restaurant"
                | "cafe"
                | "bar"
                | "pub"
                | "fast_food"
                | "bank"
                | "pharmacy"
                | "ice_cream"
                | "post_office"
                | "bureau_de_change"
                | "travel_agency"
        )
    )
}

pub fn build_points(osm: &OsmData, proj: &Projection) -> Vec<Point> {
    osm.nodes
        .iter()
        .filter_map(|n| {
            Some(Point {
                osm_id: n.id,
                kind: point_kind(&n.tags)?,
                pos: proj.forward(n.pos),
                height: n.tags.get("height").and_then(parse::length),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies() {
        let t = |p: &[(&str, &str)]| Tags::all(p.iter().copied());
        assert_eq!(
            AreaKind::from_tags(&t(&[("landuse", "forest")])),
            Some(AreaKind::Forest)
        );
        assert_eq!(
            AreaKind::from_tags(&t(&[("natural", "water")])),
            Some(AreaKind::Water)
        );
        assert_eq!(
            AreaKind::from_tags(&t(&[("leisure", "park")])),
            Some(AreaKind::Park)
        );
        assert_eq!(AreaKind::from_tags(&t(&[("shop", "bakery")])), None);
        assert!(is_area_tags(&t(&[("building", "yes")])));
        assert!(!is_area_tags(&t(&[("highway", "residential")])));
        assert!(is_area_tags(&t(&[("highway", "pedestrian"), ("area", "yes")])));
        assert!(!is_area_tags(&t(&[("natural", "tree_row")])));
        let s = Style::default();
        assert_eq!(line_kind(&t(&[("waterway", "river")]), &s).unwrap().1, 15.0);
        assert_eq!(
            line_kind(&t(&[("barrier", "wall"), ("height", "3")]), &s)
                .unwrap()
                .1,
            3.0
        );
        assert_eq!(
            point_kind(&t(&[("highway", "street_lamp")])),
            Some(PointKind::StreetLamp)
        );
    }
}
