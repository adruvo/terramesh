//! Cleaning polygons: project, drop repeated points, fix invalid rings,
//! orient (exterior counter-clockwise, holes clockwise), drop slivers.

use geo::orient::Direction;
use geo::{
    Area, Coord, LineString, MakeValid, MultiPolygon, Orient, Polygon, RemoveRepeatedPoints, Validation,
};
use tm_core::{LatLon, Projection};

/// Polygons smaller than this (m²) are dropped.
pub const MIN_AREA: f64 = 1.0;

/// Project a lon/lat polygon to local metres.
pub fn project(p: &Polygon<f64>, proj: &Projection) -> Polygon<f64> {
    let ring = |ls: &LineString<f64>| {
        LineString::new(
            ls.0.iter()
                .map(|c| {
                    let l = proj.forward(LatLon::new(c.y, c.x));
                    Coord { x: l.x, y: l.y }
                })
                .collect(),
        )
    };
    Polygon::new(ring(p.exterior()), p.interiors().iter().map(ring).collect())
}

/// Make a projected polygon usable. Returns zero or more clean polygons.
pub fn clean(p: Polygon<f64>) -> Vec<Polygon<f64>> {
    let p = p.remove_repeated_points();
    if p.exterior().0.len() < 4 {
        return Vec::new();
    }
    let polys: Vec<Polygon<f64>> = if p.is_valid() {
        vec![p]
    } else {
        match p.make_valid() {
            Ok(mp) => mp.0,
            Err(_) => return Vec::new(),
        }
    };
    let mp = MultiPolygon::new(polys).orient(Direction::Default);
    mp.0.into_iter()
        .filter(|q| q.unsigned_area() >= MIN_AREA)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::polygon;

    #[test]
    fn fixes_bowtie_and_orients() {
        // Self-intersecting bow tie becomes two valid triangles.
        let bow = polygon![(x: 0.0, y: 0.0), (x: 10.0, y: 10.0), (x: 10.0, y: 0.0), (x: 0.0, y: 10.0), (x: 0.0, y: 0.0)];
        let out = clean(bow);
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|p| p.is_valid()));
        // Clockwise square becomes counter-clockwise.
        let cw = polygon![(x: 0.0, y: 0.0), (x: 0.0, y: 5.0), (x: 5.0, y: 5.0), (x: 5.0, y: 0.0), (x: 0.0, y: 0.0)];
        let out = clean(cw);
        assert!(out[0].signed_area() > 0.0);
        // Sliver dropped.
        let tiny = polygon![(x: 0.0, y: 0.0), (x: 0.5, y: 0.0), (x: 0.5, y: 0.5), (x: 0.0, y: 0.0)];
        assert!(clean(tiny).is_empty());
    }
}
