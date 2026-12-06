//! Sea polygons from `natural=coastline` (ADR 0018).
//!
//! OSM coastlines run with the land on the left and the water on the right.
//! The ways are joined by node into chains and cut where nodes are missing
//! (outside the read area); every open piece is extended to the nearest point
//! of the work rectangle. Walking clockwise round the rectangle from the end
//! of one piece to the start of the next encloses the sea. Closed
//! counter-clockwise rings are islands and are cut out.

use geo::{Area as _, BooleanOps, Coord, LineString, MultiPolygon, Polygon, Rect};
use rustc_hash::FxHashMap;
use tm_core::Projection;
use tm_osm::OsmData;

/// `Area::osm_id` of the sea polygons (no OSM element of its own).
pub const SEA_ID: i64 = 0;

/// Sea polygons inside `rect`, empty when there is no coastline.
pub fn sea(osm: &OsmData, proj: &Projection, rect: &Rect<f64>) -> Vec<Polygon<f64>> {
    let ways: Vec<&tm_osm::Way> = osm
        .ways
        .iter()
        .filter(|w| w.tags.is("natural", "coastline") && w.refs.len() >= 2)
        .collect();
    if ways.is_empty() {
        return Vec::new();
    }
    let (runs, rings) = pieces(&chains(&ways), osm, proj, rect);
    let mut sea: Vec<Polygon<f64>> = Vec::new();
    let mut islands: Vec<Polygon<f64>> = Vec::new();
    for r in rings {
        let p = Polygon::new(LineString::from(r), vec![]);
        if p.signed_area() > 0.0 {
            islands.push(p);
        } else {
            // A clockwise closed coastline encloses water.
            sea.push(p);
        }
    }
    if runs.is_empty() {
        if islands.is_empty() {
            return sea;
        }
        sea.push(rect.to_polygon());
    } else {
        sea.extend(walk(&runs, rect));
    }
    let mut mp = MultiPolygon::new(Vec::new());
    for p in sea {
        mp = mp.union(&MultiPolygon::new(vec![p]));
    }
    if !islands.is_empty() {
        mp = mp.difference(&MultiPolygon::new(islands));
    }
    mp.0.into_iter().filter(|p| p.unsigned_area() > 1.0).collect()
}

/// Node id lists of joined ways, in way direction.
fn chains(ways: &[&tm_osm::Way]) -> Vec<Vec<i64>> {
    let mut by_start: FxHashMap<i64, usize> = FxHashMap::default();
    let mut ends: FxHashMap<i64, usize> = FxHashMap::default();
    for (i, w) in ways.iter().enumerate() {
        by_start.insert(w.refs[0], i);
        ends.insert(*w.refs.last().unwrap(), i);
    }
    let mut used = vec![false; ways.len()];
    let mut out = Vec::new();
    // Heads first (no way ends where they start), then the remaining cycles.
    let heads: Vec<usize> = (0..ways.len())
        .filter(|&i| !ends.contains_key(&ways[i].refs[0]))
        .collect();
    for start in heads.into_iter().chain(0..ways.len()) {
        if used[start] {
            continue;
        }
        let mut chain: Vec<i64> = Vec::new();
        let mut i = start;
        loop {
            used[i] = true;
            let r = &ways[i].refs;
            if chain.is_empty() {
                chain.extend_from_slice(r);
            } else {
                chain.extend_from_slice(&r[1..]);
            }
            match by_start.get(r.last().unwrap()) {
                Some(&n) if !used[n] => i = n,
                _ => break,
            }
        }
        out.push(chain);
    }
    out
}

fn on_boundary(rect: &Rect<f64>, p: Coord<f64>) -> Coord<f64> {
    let (a, b) = (rect.min(), rect.max());
    let c = Coord {
        x: p.x.clamp(a.x, b.x),
        y: p.y.clamp(a.y, b.y),
    };
    let d = [c.x - a.x, b.x - c.x, c.y - a.y, b.y - c.y];
    let k = (0..4).min_by(|&i, &j| d[i].total_cmp(&d[j])).unwrap();
    match k {
        0 => Coord { x: a.x, y: c.y },
        1 => Coord { x: b.x, y: c.y },
        2 => Coord { x: c.x, y: a.y },
        _ => Coord { x: c.x, y: b.y },
    }
}

/// Open runs (ends on the rectangle) and closed rings.
type Runs = (Vec<Vec<Coord<f64>>>, Vec<Vec<Coord<f64>>>);

fn pieces(chains: &[Vec<i64>], osm: &OsmData, proj: &Projection, rect: &Rect<f64>) -> Runs {
    let (mut open, mut rings) = (Vec::new(), Vec::new());
    for c in chains {
        let closed = c.len() >= 4 && c.first() == c.last();
        let mut cur: Vec<Coord<f64>> = Vec::new();
        let mut parts: Vec<Vec<Coord<f64>>> = Vec::new();
        let mut complete = true;
        for id in c {
            match osm.coords.get(id) {
                Some(ll) => {
                    let p = proj.forward(*ll);
                    let q = Coord { x: p.x, y: p.y };
                    if rect.min().x <= q.x
                        && q.x <= rect.max().x
                        && rect.min().y <= q.y
                        && q.y <= rect.max().y
                    {
                        cur.push(q);
                    } else {
                        complete = false;
                        if cur.len() >= 2 {
                            parts.push(std::mem::take(&mut cur));
                        }
                        cur.clear();
                    }
                }
                None => {
                    complete = false;
                    if cur.len() >= 2 {
                        parts.push(std::mem::take(&mut cur));
                    }
                    cur.clear();
                }
            }
        }
        if cur.len() >= 2 {
            parts.push(cur);
        }
        if closed && complete && parts.len() == 1 {
            rings.push(parts.pop().unwrap());
            continue;
        }
        // A closed chain cut by the rectangle: join the piece that wraps round its start.
        if closed && parts.len() >= 2 && c.first().and_then(|id| osm.coords.get(id)).is_some() {
            let first = parts.remove(0);
            parts.last_mut().unwrap().extend(first.into_iter().skip(1));
        }
        open.extend(parts);
    }
    let (open, closed) = bridge_gaps(open, rect);
    rings.extend(closed);
    let mut runs = Vec::new();
    for mut p in open {
        let (s, e) = (on_boundary(rect, p[0]), on_boundary(rect, *p.last().unwrap()));
        if s != p[0] {
            p.insert(0, s);
        }
        if e != *p.last().unwrap() {
            p.push(e);
        }
        runs.push(p);
    }
    (runs, rings)
}

/// Longest gap inside the area that is bridged between two coastline pieces.
const GAP_M: f64 = 1000.0;

fn interior(rect: &Rect<f64>, p: Coord<f64>) -> bool {
    let (a, b) = (rect.min(), rect.max());
    [p.x - a.x, b.x - p.x, p.y - a.y, b.y - p.y]
        .iter()
        .all(|d| *d > 1.0)
}

/// Join pieces that end inside the area (a missing or broken coastline way) to
/// the nearest piece starting inside it within [`GAP_M`], keeping the direction
/// (land left). A piece that comes back to its own start is a closed ring.
/// Without this an inner end would be pulled to the area's edge and flood land.
fn bridge_gaps(mut parts: Vec<Vec<Coord<f64>>>, rect: &Rect<f64>) -> Runs {
    let mut rings = Vec::new();
    loop {
        // The globally closest (end, start) pair of interior ends, so the result
        // does not depend on the piece order.
        let mut best: Option<(f64, usize, usize)> = None;
        for (i, a) in parts.iter().enumerate() {
            let e = *a.last().unwrap();
            if !interior(rect, e) {
                continue;
            }
            for (j, b) in parts.iter().enumerate() {
                let s = b[0];
                if !interior(rect, s) {
                    continue;
                }
                let d = (s.x - e.x).hypot(s.y - e.y);
                if d <= GAP_M && best.is_none_or(|(bd, ..)| d < bd) {
                    best = Some((d, i, j));
                }
            }
        }
        let Some((_, i, j)) = best else { break };
        if i == j {
            let mut r = parts.swap_remove(i);
            r.push(r[0]);
            if r.len() >= 4 {
                rings.push(r);
            }
            continue;
        }
        let b = parts[j].clone();
        parts[i].extend(b);
        parts.swap_remove(j);
    }
    (parts, rings)
}

/// Clockwise position along the rectangle's boundary, from the top-left corner.
fn perimeter_t(rect: &Rect<f64>, p: Coord<f64>) -> f64 {
    let (a, b) = (rect.min(), rect.max());
    let (w, h) = (b.x - a.x, b.y - a.y);
    let d = [p.y - a.y, b.x - p.x, b.y - p.y, p.x - a.x].map(f64::abs);
    let k = (0..4).min_by(|&i, &j| d[i].total_cmp(&d[j])).unwrap();
    match k {
        2 => p.x - a.x,                 // top, west to east
        1 => w + (b.y - p.y),           // right, north to south
        0 => w + h + (b.x - p.x),       // bottom, east to west
        _ => 2.0 * w + h + (p.y - a.y), // left, south to north
    }
}

fn walk(runs: &[Vec<Coord<f64>>], rect: &Rect<f64>) -> Vec<Polygon<f64>> {
    let (a, b) = (rect.min(), rect.max());
    let per = 2.0 * ((b.x - a.x) + (b.y - a.y));
    let corners = [
        (b.x - a.x, Coord { x: b.x, y: b.y }),
        ((b.x - a.x) + (b.y - a.y), Coord { x: b.x, y: a.y }),
        (2.0 * (b.x - a.x) + (b.y - a.y), Coord { x: a.x, y: a.y }),
        (per, Coord { x: a.x, y: b.y }),
    ];
    let starts: Vec<f64> = runs.iter().map(|r| perimeter_t(rect, r[0])).collect();
    let mut used = vec![false; runs.len()];
    let mut out = Vec::new();
    for first in 0..runs.len() {
        if used[first] {
            continue;
        }
        let mut ring: Vec<Coord<f64>> = Vec::new();
        let mut i = first;
        for _ in 0..=runs.len() {
            used[i] = true;
            ring.extend_from_slice(&runs[i]);
            let te = perimeter_t(rect, *runs[i].last().unwrap());
            // Next run start clockwise from this end.
            let next = (0..runs.len())
                .min_by(|&x, &y| {
                    let dx = (starts[x] - te).rem_euclid(per);
                    let dy = (starts[y] - te).rem_euclid(per);
                    dx.total_cmp(&dy)
                })
                .unwrap();
            let ts = starts[next];
            let span = (ts - te).rem_euclid(per);
            // Corners passed on the way, in order.
            let mut cs: Vec<(f64, Coord<f64>)> = corners
                .iter()
                .map(|&(t, c)| ((t - te).rem_euclid(per), c))
                .filter(|&(d, _)| d > 1e-9 && d < span)
                .collect();
            cs.sort_by(|x, y| x.0.total_cmp(&y.0));
            ring.extend(cs.into_iter().map(|(_, c)| c));
            if next == first || used[next] {
                break;
            }
            i = next;
        }
        if ring.len() >= 3 {
            out.push(Polygon::new(LineString::from(ring), vec![]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rect<f64> {
        Rect::new(Coord { x: 0.0, y: 0.0 }, Coord { x: 100.0, y: 100.0 })
    }

    #[test]
    fn straight_coast_sea_to_the_south() {
        // West to east: land on the left (north), sea on the right (south).
        let run = vec![Coord { x: 0.0, y: 40.0 }, Coord { x: 100.0, y: 60.0 }];
        let sea = walk(&[run], &rect());
        assert_eq!(sea.len(), 1);
        let a = sea[0].unsigned_area();
        assert!((a - 5000.0).abs() < 1.0, "{a}");
        // The south-west corner is sea, the north-west one is not.
        use geo::Contains;
        assert!(sea[0].contains(&geo::Point::new(1.0, 1.0)));
        assert!(!sea[0].contains(&geo::Point::new(1.0, 99.0)));
    }

    #[test]
    fn gap_inside_the_area_is_bridged() {
        // A straight coast west to east (sea south) with 30 m missing in the
        // middle: the sea is still the southern half, not land flooded from the gap.
        let parts = vec![
            vec![Coord { x: 0.0, y: 50.0 }, Coord { x: 35.0, y: 50.0 }],
            vec![Coord { x: 65.0, y: 50.0 }, Coord { x: 100.0, y: 50.0 }],
        ];
        let (open, rings) = bridge_gaps(parts, &rect());
        assert!(rings.is_empty());
        assert_eq!(open.len(), 1);
        let sea = walk(&open, &rect());
        let total: f64 = sea.iter().map(|p| p.unsigned_area()).sum();
        assert!((total - 5000.0).abs() < 1.0, "{total}");
    }

    #[test]
    fn broken_island_ring_closes() {
        // A counter-clockwise island with one way missing becomes a ring again.
        let parts = vec![vec![
            Coord { x: 40.0, y: 40.0 },
            Coord { x: 60.0, y: 40.0 },
            Coord { x: 60.0, y: 60.0 },
            Coord { x: 40.0, y: 60.0 },
        ]];
        let (open, rings) = bridge_gaps(parts, &rect());
        assert!(open.is_empty());
        assert_eq!(rings.len(), 1);
    }

    #[test]
    fn bay_with_two_runs() {
        // Coast enters from the north, leaves to the east; then a second piece
        // enters from the south and leaves to the west: sea between them.
        let r1 = vec![Coord { x: 30.0, y: 100.0 }, Coord { x: 100.0, y: 70.0 }];
        let r2 = vec![Coord { x: 70.0, y: 0.0 }, Coord { x: 0.0, y: 30.0 }];
        let sea = walk(&[r1, r2], &rect());
        let total: f64 = sea.iter().map(|p| p.unsigned_area()).sum();
        assert!(total > 3000.0 && total < 9000.0, "{total}");
    }
}
