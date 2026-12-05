//! Assembling multipolygon relations (and closed ways) into polygons.
//!
//! Ring building follows the osmium approach: member ways of the same role are
//! joined end to end by shared node ids until each ring closes. A ring that
//! stays open is closed when its ends are within [`CLOSE_GAP_M`], otherwise it
//! is dropped. Inner rings go to the smallest outer ring that contains them.
//! Coordinates in the output are `x = lon`, `y = lat`.

use geo::{Area, Contains, Coord, LineString, Polygon};
use rustc_hash::FxHashMap;
use tm_core::LatLon;

use crate::model::{MemberKind, OsmData, Relation, Way};

/// Largest gap between ring ends that is closed instead of dropping the ring.
pub const CLOSE_GAP_M: f64 = 1.0;

/// Result of assembling one relation.
#[derive(Debug, Default)]
pub struct Assembled {
    pub polygons: Vec<Polygon<f64>>,
    /// Rings that could not be closed or had missing nodes.
    pub dropped_rings: usize,
}

/// Polygon of a closed way, or `None` when it is open or has missing nodes.
pub fn way_polygon(data: &OsmData, way: &Way) -> Option<Polygon<f64>> {
    if !way.is_closed() {
        return None;
    }
    let ring = ring_coords(&way.refs, &data.coords)?;
    Some(Polygon::new(ring, vec![]))
}

/// Assemble a multipolygon relation. `ways` maps way id to way.
pub fn assemble(rel: &Relation, ways: &FxHashMap<i64, &Way>, data: &OsmData) -> Assembled {
    let mut outer: Vec<Vec<i64>> = Vec::new();
    let mut inner: Vec<Vec<i64>> = Vec::new();
    for m in rel.members.iter().filter(|m| m.kind == MemberKind::Way) {
        if let Some(w) = ways.get(&m.id)
            && w.refs.len() >= 2
        {
            if &*m.role == "inner" {
                inner.push(w.refs.clone());
            } else {
                outer.push(w.refs.clone());
            }
        }
    }
    let mut out = Assembled::default();
    let outer_rings = join_rings(outer, &data.coords, &mut out.dropped_rings);
    let inner_rings = join_rings(inner, &data.coords, &mut out.dropped_rings);

    let mut outers: Vec<(Polygon<f64>, f64)> = outer_rings
        .into_iter()
        .map(|r| {
            let p = Polygon::new(r, vec![]);
            let a = p.unsigned_area();
            (p, a)
        })
        .filter(|(_, a)| *a > 0.0)
        .collect();
    // Smallest first, so an inner ring lands in the tightest outer ring.
    outers.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut holes: Vec<Vec<LineString<f64>>> = vec![Vec::new(); outers.len()];
    for r in inner_rings {
        let probe = r.0[0];
        match outers
            .iter()
            .position(|(p, _)| p.contains(&probe) || p.exterior().contains(&probe))
        {
            Some(i) => holes[i].push(r),
            None => out.dropped_rings += 1,
        }
    }
    for ((p, _), h) in outers.into_iter().zip(holes) {
        out.polygons.push(Polygon::new(p.exterior().clone(), h));
    }
    out
}

fn ring_coords(ids: &[i64], coords: &FxHashMap<i64, LatLon>) -> Option<LineString<f64>> {
    let mut v = Vec::with_capacity(ids.len());
    for id in ids {
        let c = coords.get(id)?;
        v.push(Coord { x: c.lon, y: c.lat });
    }
    if v.len() < 4 {
        return None;
    }
    Some(LineString::new(v))
}

fn gap_metres(a: LatLon, b: LatLon) -> f64 {
    let dy = (a.lat - b.lat).to_radians() * 6_371_000.0;
    let dx = (a.lon - b.lon).to_radians() * 6_371_000.0 * a.lat.to_radians().cos();
    dx.hypot(dy)
}

fn join_rings(
    mut pool: Vec<Vec<i64>>,
    coords: &FxHashMap<i64, LatLon>,
    dropped: &mut usize,
) -> Vec<LineString<f64>> {
    let mut rings = Vec::new();
    pool.reverse(); // pop() then takes segments in member order
    while let Some(mut seg) = pool.pop() {
        loop {
            let (first, last) = (seg[0], *seg.last().unwrap_or(&seg[0]));
            if seg.len() >= 4 && first == last {
                break;
            }
            // Find a segment continuing at either end, in member order.
            let next = pool
                .iter()
                .rposition(|s| s[0] == last || *s.last().unwrap() == last);
            if let Some(i) = next {
                let mut s = pool.remove(i);
                if s[0] != last {
                    s.reverse();
                }
                seg.extend_from_slice(&s[1..]);
                continue;
            }
            let prev = pool
                .iter()
                .rposition(|s| s[0] == first || *s.last().unwrap() == first);
            if let Some(i) = prev {
                let mut s = pool.remove(i);
                if *s.last().unwrap() != first {
                    s.reverse();
                }
                s.extend_from_slice(&seg[1..]);
                seg = s;
                continue;
            }
            // Cannot extend: close small gaps, drop the rest.
            match (coords.get(&first), coords.get(&last)) {
                (Some(a), Some(b)) if seg.len() >= 3 && gap_metres(*a, *b) <= CLOSE_GAP_M => {
                    seg.push(first);
                }
                _ => {
                    seg.clear();
                }
            }
            break;
        }
        if seg.is_empty() {
            *dropped += 1;
            continue;
        }
        match ring_coords(&seg, coords) {
            Some(r) => rings.push(r),
            None => *dropped += 1,
        }
    }
    rings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Member;
    use crate::tags::Tags;

    /// Grid of nodes: id = 100 * row + col, 1e-4 degrees apart.
    fn data() -> OsmData {
        let mut d = OsmData::default();
        for r in 0..10 {
            for c in 0..10 {
                d.coords.insert(
                    100 * r + c,
                    LatLon::new(48.0 + r as f64 * 1e-4, 17.0 + c as f64 * 1e-4),
                );
            }
        }
        d
    }

    fn way(id: i64, refs: &[i64]) -> Way {
        Way {
            id,
            refs: refs.to_vec(),
            tags: Tags::default(),
        }
    }

    fn rel(members: &[(i64, &str)]) -> Relation {
        Relation {
            id: 1,
            members: members
                .iter()
                .map(|(id, role)| Member {
                    id: *id,
                    kind: MemberKind::Way,
                    role: (*role).into(),
                })
                .collect(),
            tags: Tags::all([("type", "multipolygon"), ("landuse", "forest")]),
        }
    }

    fn run(ways: &[Way], members: &[(i64, &str)]) -> Assembled {
        let d = data();
        let map: FxHashMap<i64, &Way> = ways.iter().map(|w| (w.id, w)).collect();
        assemble(&rel(members), &map, &d)
    }

    #[test]
    fn square_split_into_reversed_pieces() {
        // Square 0 -> 9 -> 909 -> 900 -> 0 in three ways, one reversed.
        let ws = [way(1, &[0, 5, 9]), way(2, &[909, 509, 9]), way(3, &[909, 900, 0])];
        let a = run(&ws, &[(1, "outer"), (2, "outer"), (3, "outer")]);
        assert_eq!(a.polygons.len(), 1);
        assert_eq!(a.dropped_rings, 0);
        assert_eq!(a.polygons[0].exterior().0.len(), 7);
    }

    #[test]
    fn hole_goes_into_outer() {
        let ws = [way(1, &[0, 9, 909, 900, 0]), way(2, &[202, 207, 707, 702, 202])];
        let a = run(&ws, &[(1, "outer"), (2, "inner")]);
        assert_eq!(a.polygons.len(), 1);
        assert_eq!(a.polygons[0].interiors().len(), 1);
    }

    #[test]
    fn small_gap_closed_big_gap_dropped() {
        // Gap between node 0 and 1 is about 7 m: dropped.
        let a = run(&[way(1, &[1, 9, 909, 900, 0])], &[(1, "outer")]);
        assert_eq!(a.polygons.len(), 0);
        assert_eq!(a.dropped_rings, 1);
        // Same ring ending on a duplicate of the start position within 1 m: closed.
        let mut d = data();
        d.coords.insert(9999, LatLon::new(48.0, 17.000_001));
        let w = way(1, &[9999, 9, 909, 900, 0]);
        let map: FxHashMap<i64, &Way> = [(1, &w)].into_iter().collect();
        let a = assemble(&rel(&[(1, "outer")]), &map, &d);
        assert_eq!(a.polygons.len(), 1);
    }

    #[test]
    fn missing_member_and_orphan_inner() {
        // Outer member way 5 is missing: the ring cannot close.
        let ws = [way(1, &[0, 9]), way(2, &[202, 207, 707, 702, 202])];
        let a = run(&ws, &[(1, "outer"), (5, "outer"), (2, "inner")]);
        assert!(a.polygons.is_empty());
        assert_eq!(a.dropped_rings, 2);
    }

    #[test]
    fn two_outers_each_with_own_hole() {
        let ws = [
            way(1, &[0, 4, 404, 400, 0]),
            way(2, &[505, 509, 909, 905, 505]),
            way(3, &[101, 103, 303, 301, 101]),
            way(4, &[606, 608, 808, 806, 606]),
        ];
        let a = run(&ws, &[(1, "outer"), (2, "outer"), (3, "inner"), (4, "inner")]);
        assert_eq!(a.polygons.len(), 2);
        assert!(a.polygons.iter().all(|p| p.interiors().len() == 1));
    }
}
