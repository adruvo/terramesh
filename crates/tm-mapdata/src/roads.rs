//! Road network: OSM highway ways split into edges between junctions.

use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use tm_core::{LatLon, Local, Projection};
use tm_osm::{OsmData, Tags, Way};

use crate::Stats;
use crate::parse;
use crate::style::Style;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RoadClass {
    Motorway,
    Trunk,
    Primary,
    Secondary,
    Tertiary,
    Unclassified,
    Residential,
    LivingStreet,
    Service,
    Pedestrian,
    Track,
    Footway,
    Path,
    Cycleway,
    Steps,
    Bus,
    Other,
}

impl RoadClass {
    /// Class and whether it is a link (`*_link`) road.
    pub fn from_tag(v: &str) -> Option<(RoadClass, bool)> {
        let (base, link) = match v.strip_suffix("_link") {
            Some(b) => (b, true),
            None => (v, false),
        };
        let c = match base {
            "motorway" => Self::Motorway,
            "trunk" => Self::Trunk,
            "primary" => Self::Primary,
            "secondary" => Self::Secondary,
            "tertiary" => Self::Tertiary,
            "unclassified" | "road" => Self::Unclassified,
            "residential" => Self::Residential,
            "living_street" => Self::LivingStreet,
            "service" => Self::Service,
            "pedestrian" => Self::Pedestrian,
            "track" => Self::Track,
            "footway" | "bridleway" => Self::Footway,
            "path" => Self::Path,
            "cycleway" => Self::Cycleway,
            "steps" => Self::Steps,
            "busway" | "bus_guideway" => Self::Bus,
            // Not real ways in the ground.
            "proposed" | "construction" | "corridor" | "platform" | "raceway" | "abandoned" | "razed"
            | "elevator" | "via_ferrata" => return None,
            _ => Self::Other,
        };
        Some((c, link))
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Motorway => "motorway",
            Self::Trunk => "trunk",
            Self::Primary => "primary",
            Self::Secondary => "secondary",
            Self::Tertiary => "tertiary",
            Self::Unclassified => "unclassified",
            Self::Residential => "residential",
            Self::LivingStreet => "living_street",
            Self::Service => "service",
            Self::Pedestrian => "pedestrian",
            Self::Track => "track",
            Self::Footway => "footway",
            Self::Path => "path",
            Self::Cycleway => "cycleway",
            Self::Steps => "steps",
            Self::Bus => "bus",
            Self::Other => "other",
        }
    }

    /// Roads for vehicles (as opposed to paths for people).
    pub fn is_vehicular(self) -> bool {
        !matches!(
            self,
            Self::Pedestrian | Self::Footway | Self::Path | Self::Cycleway | Self::Steps | Self::Track
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoadNode {
    pub osm_id: i64,
    pub pos: Local,
    /// Number of edge ends meeting here; above 2 means a junction.
    pub degree: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoadEdge {
    pub way_id: i64,
    pub from: u32,
    pub to: u32,
    /// Centre line from `from` to `to`, in local metres.
    pub points: Vec<Local>,
    pub class: RoadClass,
    pub link: bool,
    /// Carriageway width without sidewalks, metres.
    pub width: f64,
    pub lanes: u32,
    pub oneway: bool,
    pub roundabout: bool,
    pub layer: i32,
    pub bridge: bool,
    pub tunnel: bool,
    pub sidewalk_left: bool,
    pub sidewalk_right: bool,
    pub surface: Option<String>,
    #[serde(default)]
    pub markings: Markings,
}

/// Road markings from tags (ADR 0025). Lanes left to right in travel direction.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Markings {
    /// Lane lines are drawn: `lanes` is tagged or the road is tertiary or above,
    /// and `lane_markings` is not `no`.
    pub drawn: bool,
    /// Lanes against the way direction on a two-way road (`lanes:backward`).
    pub backward: Option<u32>,
    /// `turn:lanes` per lane, with the way direction and against it.
    pub turn_forward: Vec<String>,
    pub turn_backward: Vec<String>,
    /// `overtaking=no`: a solid centre line.
    pub solid_centre: bool,
    /// Kerb height on the left and right of the way, metres, when tagged
    /// (`sidewalk:<side>:kerb`, `kerb:<side>`, `kerb`): raised 0.15, rolled 0.08,
    /// lowered 0.03, flush or no 0.
    #[serde(default)]
    pub kerb_left: Option<f64>,
    #[serde(default)]
    pub kerb_right: Option<f64>,
}

fn kerb_height(v: &str) -> Option<f64> {
    match v {
        "raised" | "regular" | "yes" => Some(0.15),
        "rolled" | "semi_raised" => Some(0.08),
        "lowered" => Some(0.03),
        "flush" | "no" | "none" => Some(0.0),
        _ => None,
    }
}

fn kerb_side(t: &Tags, side: &str) -> Option<f64> {
    for k in [
        format!("sidewalk:{side}:kerb"),
        "sidewalk:both:kerb".to_string(),
        format!("kerb:{side}"),
        "kerb:both".to_string(),
        "kerb".to_string(),
    ] {
        if let Some(h) = t.get(&k).and_then(kerb_height) {
            return Some(h);
        }
    }
    None
}

fn markings(t: &Tags, class: RoadClass, lanes: u32, oneway: bool) -> Markings {
    let major = matches!(
        class,
        RoadClass::Motorway
            | RoadClass::Trunk
            | RoadClass::Primary
            | RoadClass::Secondary
            | RoadClass::Tertiary
    );
    let count = |k: &str| {
        t.get(k)
            .and_then(parse::number)
            .map(|v| v.round().max(0.0) as u32)
    };
    let split = |k: &str| {
        t.get(k)
            .map(|v| v.split('|').map(str::to_string).collect())
            .unwrap_or_default()
    };
    let backward = if oneway {
        None
    } else {
        count("lanes:backward").or_else(|| count("lanes:forward").map(|f| lanes.saturating_sub(f)))
    };
    Markings {
        drawn: (t.has("lanes") || major) && !t.is("lane_markings", "no"),
        backward,
        turn_forward: if oneway {
            split("turn:lanes")
        } else {
            split("turn:lanes:forward")
        },
        turn_backward: if oneway {
            Vec::new()
        } else {
            split("turn:lanes:backward")
        },
        solid_centre: t.is("overtaking", "no"),
        kerb_left: kerb_side(t, "left"),
        kerb_right: kerb_side(t, "right"),
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RoadNetwork {
    pub nodes: Vec<RoadNode>,
    pub edges: Vec<RoadEdge>,
}

struct Attrs {
    class: RoadClass,
    link: bool,
    width: f64,
    lanes: u32,
    oneway: bool,
    reverse: bool,
    roundabout: bool,
    layer: i32,
    bridge: bool,
    tunnel: bool,
    sidewalk_left: bool,
    sidewalk_right: bool,
    surface: Option<String>,
    markings: Markings,
}

fn attrs(t: &Tags, style: &Style) -> Option<Attrs> {
    let (class, link) = RoadClass::from_tag(t.get("highway")?)?;
    if t.is("area", "yes") || t.is("indoor", "yes") || t.has("level") && !t.is("level", "0") {
        return None; // squares are areas; indoor and upper-level ways are inside buildings
    }
    let rs = style.road(class.as_str());
    let roundabout = matches!(t.get("junction"), Some("roundabout") | Some("circular"));
    let oneway_tag = t.get("oneway");
    let reverse = oneway_tag == Some("-1");
    let oneway = reverse
        || matches!(oneway_tag, Some("yes") | Some("true") | Some("1"))
        || (oneway_tag.is_none() && (roundabout || class == RoadClass::Motorway));
    let mut lanes = t
        .get("lanes")
        .and_then(parse::number)
        .map(|v| v.round().max(1.0) as u32)
        .unwrap_or(if oneway && rs.lanes > 1 {
            rs.lanes / 2
        } else {
            rs.lanes
        });
    if link && t.get("lanes").is_none() {
        lanes = 1;
    }
    let width = t
        .get("width")
        .or_else(|| t.get("est_width"))
        .and_then(parse::length)
        .filter(|w| *w >= 0.5)
        .unwrap_or(lanes as f64 * rs.lane_width + 2.0 * rs.shoulder);
    let (left, right) = sidewalks(t, rs.sidewalk);
    Some(Attrs {
        class,
        link,
        width,
        lanes,
        oneway,
        reverse,
        roundabout,
        layer: t.get("layer").and_then(parse::int).unwrap_or(0),
        bridge: parse::truthy(t.get("bridge")),
        tunnel: matches!(t.get("tunnel"), Some(v) if v != "no" && v != "building_passage"),
        sidewalk_left: left,
        sidewalk_right: right,
        surface: t.get("surface").map(str::to_string),
        markings: markings(t, class, lanes, oneway),
    })
}

fn sidewalks(t: &Tags, default: bool) -> (bool, bool) {
    let yes = |v: Option<&str>| matches!(v, Some("yes") | Some("both"));
    if let Some(v) = t.get("sidewalk").or_else(|| t.get("sidewalk:both")) {
        return match v {
            "both" | "yes" => (true, true),
            "left" => (true, false),
            "right" => (false, true),
            _ => (false, false), // no, none, separate
        };
    }
    let l = t.get("sidewalk:left");
    let r = t.get("sidewalk:right");
    if l.is_some() || r.is_some() {
        return (yes(l), yes(r));
    }
    (default, default)
}

/// Split highway ways at shared nodes and build the edge list.
pub fn build(osm: &OsmData, proj: &Projection, style: &Style, stats: &mut Stats) -> RoadNetwork {
    let roads: Vec<(&Way, Attrs)> = osm
        .ways
        .iter()
        .filter_map(|w| attrs(&w.tags, style).map(|a| (w, a)))
        .filter(|(w, _)| w.refs.len() >= 2)
        .collect();

    // Count how many road ways use each node: shared nodes become edge breaks.
    let mut uses: FxHashMap<i64, u32> = FxHashMap::default();
    for (w, _) in &roads {
        for (i, id) in w.refs.iter().enumerate() {
            // A closed way visits its start twice; count it once.
            if i + 1 == w.refs.len() && w.is_closed() {
                continue;
            }
            *uses.entry(*id).or_default() += 1;
        }
    }

    let mut net = RoadNetwork::default();
    let mut node_index: FxHashMap<i64, u32> = FxHashMap::default();
    let mut node_for = |id: i64, pos: LatLon, net: &mut RoadNetwork| -> u32 {
        *node_index.entry(id).or_insert_with(|| {
            net.nodes.push(RoadNode {
                osm_id: id,
                pos: proj.forward(pos),
                degree: 0,
            });
            (net.nodes.len() - 1) as u32
        })
    };

    for (w, a) in roads {
        let mut refs = w.refs.clone();
        if a.reverse {
            refs.reverse();
        }
        // Skip nodes without coordinates (outside the read area).
        let pts: Vec<(i64, LatLon)> = refs
            .iter()
            .filter_map(|id| osm.coords.get(id).map(|p| (*id, *p)))
            .collect();
        if pts.len() < 2 {
            *stats.entry("roads_without_geometry".into()).or_default() += 1;
            continue;
        }
        let mut start = 0;
        for i in 1..pts.len() {
            let is_break = i == pts.len() - 1 || uses.get(&pts[i].0).copied().unwrap_or(0) > 1;
            if !is_break {
                continue;
            }
            let from = node_for(pts[start].0, pts[start].1, &mut net);
            let to = node_for(pts[i].0, pts[i].1, &mut net);
            let points: Vec<Local> = pts[start..=i].iter().map(|(_, p)| proj.forward(*p)).collect();
            net.nodes[from as usize].degree += 1;
            net.nodes[to as usize].degree += 1;
            net.edges.push(RoadEdge {
                way_id: w.id,
                from,
                to,
                points,
                class: a.class,
                link: a.link,
                width: a.width,
                lanes: a.lanes,
                oneway: a.oneway,
                roundabout: a.roundabout,
                layer: a.layer,
                bridge: a.bridge,
                tunnel: a.tunnel,
                sidewalk_left: a.sidewalk_left,
                sidewalk_right: a.sidewalk_right,
                surface: a.surface.clone(),
                markings: a.markings.clone(),
            });
            start = i;
        }
    }
    net
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> Tags {
        Tags::all(pairs.iter().copied())
    }

    #[test]
    fn width_lanes_sidewalks() {
        let s = Style::default();
        let a = attrs(&tags(&[("highway", "residential")]), &s).unwrap();
        assert_eq!(a.lanes, 2);
        assert!((a.width - 5.5).abs() < 1e-9);
        assert!(a.sidewalk_left && a.sidewalk_right);
        let b = attrs(
            &tags(&[("highway", "primary"), ("lanes", "4"), ("sidewalk", "right")]),
            &s,
        )
        .unwrap();
        assert!((b.width - 14.0).abs() < 1e-9);
        assert!(!b.sidewalk_left && b.sidewalk_right);
        let c = attrs(&tags(&[("highway", "service"), ("width", "4.5 m")]), &s).unwrap();
        assert_eq!(c.width, 4.5);
        let d = attrs(&tags(&[("highway", "primary"), ("junction", "roundabout")]), &s).unwrap();
        assert!(d.oneway && d.roundabout && d.lanes == 1);
        assert!(attrs(&tags(&[("highway", "pedestrian"), ("area", "yes")]), &s).is_none());
        assert!(attrs(&tags(&[("highway", "proposed")]), &s).is_none());
        let e = attrs(&tags(&[("highway", "motorway_link")]), &s).unwrap();
        assert!(e.link && e.lanes == 1 && e.oneway);
    }

    #[test]
    fn splits_at_shared_nodes() {
        let mut osm = OsmData::default();
        for i in 0..5 {
            osm.coords.insert(i, LatLon::new(48.0, 17.0 + i as f64 * 1e-4));
        }
        osm.coords.insert(10, LatLon::new(48.001, 17.0002));
        osm.ways.push(Way {
            id: 1,
            refs: vec![0, 1, 2, 3, 4],
            tags: tags(&[("highway", "residential")]),
        });
        osm.ways.push(Way {
            id: 2,
            refs: vec![2, 10],
            tags: tags(&[("highway", "service")]),
        });
        let proj = Projection::centered(LatLon::new(48.0, 17.0));
        let mut st = Stats::new();
        let net = build(&osm, &proj, &Style::default(), &mut st);
        assert_eq!(net.edges.len(), 3);
        let junction = net.nodes.iter().find(|n| n.osm_id == 2).unwrap();
        assert_eq!(junction.degree, 3);
        assert_eq!(net.edges[0].points.len(), 3);
    }
}
