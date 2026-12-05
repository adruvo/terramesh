//! The engine-independent map model between raw OSM and meshes.
//!
//! [`build`] projects OSM data to local metres, repairs geometry, splits the
//! road network into edges between junctions, resolves building heights and
//! roof shapes with the [`Style`] defaults, and classifies areas, lines and
//! point features. Every later stage reads only [`MapData`].

pub mod areas;
pub mod buildings;
pub mod clip;
pub mod geojson;
pub mod parse;
pub mod repair;
pub mod roads;
pub mod style;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use tm_core::{Bbox, Local, Projection};
use tm_osm::OsmData;

pub use areas::{Area, AreaKind, Line, LineKind, Point, PointKind};
pub use buildings::{Building, Mass, Roof, RoofShape};
pub use roads::{RoadClass, RoadEdge, RoadNetwork, RoadNode};
pub use style::Style;

/// Counters of what was skipped or repaired, reported in the run summary.
pub type Stats = BTreeMap<String, u64>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapData {
    /// The requested area (without buffer).
    pub bbox: Bbox,
    pub projection: Projection,
    pub roads: RoadNetwork,
    pub buildings: Vec<Building>,
    pub areas: Vec<Area>,
    pub lines: Vec<Line>,
    pub points: Vec<Point>,
    pub stats: Stats,
}

impl MapData {
    /// Local coordinates of the requested area's corners (south-west, north-east).
    pub fn local_extent(&self) -> (Local, Local) {
        let a = self
            .projection
            .forward(tm_core::LatLon::new(self.bbox.min_lat, self.bbox.min_lon));
        let b = self
            .projection
            .forward(tm_core::LatLon::new(self.bbox.max_lat, self.bbox.max_lon));
        let c = self
            .projection
            .forward(tm_core::LatLon::new(self.bbox.min_lat, self.bbox.max_lon));
        let d = self
            .projection
            .forward(tm_core::LatLon::new(self.bbox.max_lat, self.bbox.min_lon));
        (
            Local::new(a.x.min(d.x), a.y.min(c.y)),
            Local::new(b.x.max(c.x), b.y.max(d.y)),
        )
    }

    pub fn summary(&self) -> String {
        format!(
            "{} road edges, {} junctions, {} buildings ({} masses), {} areas, {} lines, {} points",
            self.roads.edges.len(),
            self.roads.nodes.iter().filter(|n| n.degree > 2).count(),
            self.buildings.len(),
            self.buildings.iter().map(|b| b.masses.len()).sum::<usize>(),
            self.areas.len(),
            self.lines.len(),
            self.points.len()
        )
    }
}

/// Build the map model. `bbox` is the requested area; features are kept up to
/// `buffer_m` metres around it so edges stay whole, and clipped beyond that.
pub fn build(osm: &OsmData, bbox: Bbox, buffer_m: f64, style: &Style) -> MapData {
    let _span = tracing::info_span!("mapdata").entered();
    let projection = Projection::centered(bbox.center());
    let mut stats = Stats::new();
    let work = clip::rect(&projection, &bbox.buffered(buffer_m));
    let polygons = clip::polygons(areas::collect_polygons(osm, &projection, &mut stats), work);
    let roads = clip::roads(roads::build(osm, &projection, style, &mut stats), &work);
    let buildings = buildings::build(&polygons, style, &mut stats);
    let area_list = areas::build_areas(&polygons);
    let lines = areas::build_lines(osm, &projection, style)
        .into_iter()
        .flat_map(|l| {
            clip::line(&l.points, &work)
                .into_iter()
                .map(move |points| Line { points, ..l.clone() })
        })
        .collect();
    let points = areas::build_points(osm, &projection);
    let m = MapData {
        bbox,
        projection,
        roads,
        buildings,
        areas: area_list,
        lines,
        points,
        stats,
    };
    tracing::info!(summary = %m.summary(), "mapdata built");
    m
}
