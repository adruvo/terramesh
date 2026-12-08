//! The engine-independent map model between raw OSM and meshes.
//!
//! [`build`] projects OSM data to local metres, repairs geometry, splits the
//! road network into edges between junctions, resolves building heights and
//! roof shapes with the [`Style`] defaults, and classifies areas, lines and
//! point features. Every later stage reads only [`MapData`].

pub mod areas;
pub mod buildings;
pub mod clip;
pub mod coast;
pub mod fields;
pub mod geojson;
pub mod parse;
pub mod repair;
pub mod roads;
pub mod style;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use tm_core::{Bbox, Local, Projection};
use tm_osm::OsmData;

/// Where a value came from, best first (plan-fidelity.md: measured beats
/// mapped beats modelled beats default). Counted in the manifest.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    /// Measured by a sensor (canopy height model, surface model).
    Measured,
    /// Given by a tag (`height`, `building:levels`, tree `height`).
    Tagged,
    /// Object is mapped, its size is a default.
    Mapped,
    /// Placed or sized by a model (random fill, allometry).
    Modelled,
    /// Style default by type.
    #[default]
    Default,
}

pub use areas::{Area, AreaKind, Line, LineKind, Point, PointKind};
pub use buildings::{Building, Mass, Roof, RoofShape};
pub use roads::{Markings, RoadClass, RoadEdge, RoadNetwork, RoadNode};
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
    /// Surveyed field parcels with crops (empty without a source), ADR 0026.
    #[serde(default)]
    pub fields: Vec<fields::Field>,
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
    let mut buildings = buildings::build(&polygons, style, &mut stats);
    let mut area_list = areas::build_areas(&polygons);
    let sea = coast::sea(osm, &projection, &work);
    if !sea.is_empty() {
        *stats.entry("sea_polygons".into()).or_default() += sea.len() as u64;
    }
    area_list.extend(sea.into_iter().map(|polygon| Area {
        osm_id: coast::SEA_ID,
        kind: AreaKind::Water,
        polygon,
        layer: 0,
        leaf_type: None,
        colour: None,
    }));
    let lines = areas::build_lines(osm, &projection, style)
        .into_iter()
        .flat_map(|l| {
            clip::line(&l.points, &work)
                .into_iter()
                .map(move |points| Line { points, ..l.clone() })
        })
        .collect();
    let points = areas::build_points(osm, &projection);
    mark_shopfronts(&mut buildings, &points);
    let m = MapData {
        bbox,
        projection,
        roads,
        buildings,
        areas: area_list,
        lines,
        points,
        stats,
        fields: Vec::new(),
    };
    tracing::info!(summary = %m.summary(), "mapdata built");
    m
}

/// Buildings with a mapped shop inside or within 1.5 m of the outline (shops
/// are often tagged on the entrance node) get a shop front on the ground floor.
fn mark_shopfronts(buildings: &mut [Building], points: &[Point]) {
    use geo::{BoundingRect, Contains, Distance, Euclidean};
    let shops: Vec<geo::Point<f64>> = points
        .iter()
        .filter(|p| p.kind == PointKind::Shop)
        .map(|p| geo::Point::new(p.pos.x, p.pos.y))
        .collect();
    if shops.is_empty() {
        return;
    }
    // A coarse grid of shops so each building only tests its neighbours.
    const CELL: f64 = 50.0;
    let mut grid: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, s) in shops.iter().enumerate() {
        grid.entry(((s.x() / CELL).floor() as i64, (s.y() / CELL).floor() as i64))
            .or_default()
            .push(i);
    }
    for b in buildings.iter_mut().filter(|b| !b.shopfront) {
        let Some(r) = b.outline.bounding_rect() else {
            continue;
        };
        let (x0, y0) = (
            ((r.min().x - 2.0) / CELL).floor() as i64,
            ((r.min().y - 2.0) / CELL).floor() as i64,
        );
        let (x1, y1) = (
            ((r.max().x + 2.0) / CELL).floor() as i64,
            ((r.max().y + 2.0) / CELL).floor() as i64,
        );
        'found: for gx in x0..=x1 {
            for gy in y0..=y1 {
                for &i in grid.get(&(gx, gy)).map(Vec::as_slice).unwrap_or(&[]) {
                    let s = shops[i];
                    if b.outline.contains(&s) || Euclidean.distance(b.outline.exterior(), &s) < 1.5 {
                        b.shopfront = true;
                        break 'found;
                    }
                }
            }
        }
    }
}
