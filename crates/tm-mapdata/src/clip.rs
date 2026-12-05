//! Trimming features to the working area (requested area plus buffer).
//!
//! The OSM reader keeps whole objects, so a forest relation or a river can
//! reach tens of kilometres past the area. Everything later works on the
//! clipped shapes only.

use geo::{BooleanOps, BoundingRect, Contains, Coord, Intersects, Rect};
use tm_core::Local;

use crate::areas::PolyFeature;
use crate::roads::RoadNetwork;

/// Clip polygons to `rect`; features fully outside are dropped.
pub fn polygons(feats: Vec<PolyFeature>, rect: Rect<f64>) -> Vec<PolyFeature> {
    let clip = rect.to_polygon();
    let mut out = Vec::with_capacity(feats.len());
    for f in feats {
        let Some(b) = f.polygon.bounding_rect() else {
            continue;
        };
        if rect.contains(&b) {
            out.push(f);
        } else if rect.intersects(&b) {
            for p in f.polygon.intersection(&clip) {
                if geo::Area::unsigned_area(&p) >= crate::repair::MIN_AREA {
                    out.push(PolyFeature {
                        osm_id: f.osm_id,
                        tags: f.tags.clone(),
                        polygon: p,
                    });
                }
            }
        }
    }
    out
}

fn inside(rect: &Rect<f64>, p: Local) -> bool {
    let (a, b) = (rect.min(), rect.max());
    p.x >= a.x && p.x <= b.x && p.y >= a.y && p.y <= b.y
}

/// Split a polyline into the runs that are inside `rect`, keeping one vertex
/// past each crossing so the line still reaches the edge.
pub fn line(points: &[Local], rect: &Rect<f64>) -> Vec<Vec<Local>> {
    let mut runs = Vec::new();
    let mut cur: Vec<Local> = Vec::new();
    for (i, &p) in points.iter().enumerate() {
        let near = inside(rect, p)
            || (i > 0 && inside(rect, points[i - 1]))
            || (i + 1 < points.len() && inside(rect, points[i + 1]));
        if near {
            cur.push(p);
        } else if !cur.is_empty() {
            runs.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        runs.push(cur);
    }
    runs.retain(|r| r.len() >= 2);
    runs
}

/// Trim road edges to `rect`. Edges fully outside are dropped; a trimmed end
/// gets a new dead-end node (`osm_id` 0) at the last kept point.
pub fn roads(net: RoadNetwork, rect: &Rect<f64>) -> RoadNetwork {
    let mut map = vec![u32::MAX; net.nodes.len()];
    let mut nodes: Vec<crate::roads::RoadNode> = Vec::new();
    let mut edges = Vec::new();
    let mut old_node = |old: u32, nodes: &mut Vec<crate::roads::RoadNode>| -> u32 {
        let o = old as usize;
        if map[o] == u32::MAX {
            map[o] = nodes.len() as u32;
            nodes.push(net.nodes[o].clone());
        }
        map[o]
    };
    for e in net.edges {
        let runs = line(&e.points, rect);
        let n = e.points.len();
        for run in runs {
            let starts_at_from = run[0] == e.points[0];
            let ends_at_to = *run.last().expect("run has points") == e.points[n - 1];
            let from = if starts_at_from {
                old_node(e.from, &mut nodes)
            } else {
                nodes.push(crate::roads::RoadNode {
                    osm_id: 0,
                    pos: run[0],
                    degree: 0,
                });
                (nodes.len() - 1) as u32
            };
            let to = if ends_at_to {
                old_node(e.to, &mut nodes)
            } else {
                nodes.push(crate::roads::RoadNode {
                    osm_id: 0,
                    pos: *run.last().expect("run"),
                    degree: 0,
                });
                (nodes.len() - 1) as u32
            };
            let mut ne = e.clone();
            ne.from = from;
            ne.to = to;
            ne.points = run;
            edges.push(ne);
        }
    }
    for n in nodes.iter_mut() {
        n.degree = 0;
    }
    for e in &edges {
        nodes[e.from as usize].degree += 1;
        nodes[e.to as usize].degree += 1;
    }
    RoadNetwork { nodes, edges }
}

/// Local rectangle around the corners of a lon/lat box.
pub fn rect(proj: &tm_core::Projection, b: &tm_core::Bbox) -> Rect<f64> {
    let cs = [
        (b.min_lat, b.min_lon),
        (b.min_lat, b.max_lon),
        (b.max_lat, b.min_lon),
        (b.max_lat, b.max_lon),
    ]
    .map(|(la, lo)| proj.forward(tm_core::LatLon::new(la, lo)));
    let min = Coord {
        x: cs.iter().map(|c| c.x).fold(f64::MAX, f64::min),
        y: cs.iter().map(|c| c.y).fold(f64::MAX, f64::min),
    };
    let max = Coord {
        x: cs.iter().map(|c| c.x).fold(f64::MIN, f64::max),
        y: cs.iter().map(|c| c.y).fold(f64::MIN, f64::max),
    };
    Rect::new(min, max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{Polygon, polygon};
    use tm_osm::Tags;

    #[test]
    fn clips() {
        let r = Rect::new(Coord { x: 0.0, y: 0.0 }, Coord { x: 10.0, y: 10.0 });
        let f = |p: Polygon<f64>| PolyFeature {
            osm_id: 1,
            tags: Tags::default(),
            polygon: p,
        };
        let big = polygon![(x: -5.0, y: -5.0), (x: 50.0, y: -5.0), (x: 50.0, y: 5.0), (x: -5.0, y: 5.0), (x: -5.0, y: -5.0)];
        let far = polygon![(x: 90.0, y: 90.0), (x: 95.0, y: 90.0), (x: 95.0, y: 95.0), (x: 90.0, y: 90.0)];
        let out = polygons(vec![f(big), f(far)], r);
        assert_eq!(out.len(), 1);
        assert!((geo::Area::unsigned_area(&out[0].polygon) - 50.0).abs() < 1e-6);
        let pts: Vec<Local> = [(-20.0, 5.0), (-10.0, 5.0), (5.0, 5.0), (20.0, 5.0), (30.0, 5.0)]
            .iter()
            .map(|&(x, y)| Local::new(x, y))
            .collect();
        let runs = line(&pts, &r);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].len(), 3);
    }
}
