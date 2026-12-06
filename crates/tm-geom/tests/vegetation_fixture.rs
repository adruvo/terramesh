//! M6 check on the rural fixture: no tree on a road, path, rail, in water or
//! in a building, checked against the map geometry (not the ground raster
//! the placement itself uses), and the placement is identical across runs.

use std::collections::HashMap;
use std::path::Path;

use geo::{Contains, Point};
use tm_core::{Bbox, ChunkGrid, Heightfield, Local};
use tm_geom::ground::{Spec, classify};
use tm_geom::vegetation::{Kind, place};
use tm_mapdata::{AreaKind, MapData, Style, build};

fn map() -> MapData {
    let bbox: Bbox = "18.840,49.160,18.890,49.190".parse().unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rural-river.osm.pbf");
    let osm = tm_osm::read::extract_bbox(&path, bbox.buffered(200.0)).unwrap();
    build(&osm, bbox, 200.0, &Style::default())
}

fn seg_dist(p: Local, a: Local, b: Local) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
    (a.x + t * dx - p.x).hypot(a.y + t * dy - p.y)
}

#[test]
fn trees_avoid_roads_buildings_and_water() {
    let m = map();
    let grid = ChunkGrid::default();
    let (lo, hi) = m.local_extent();
    let ids = grid.covering(lo, hi);
    let (first, last) = (ids[0], *ids.last().unwrap());
    let origin = grid.origin(first);
    let px = grid.size as usize;
    let spec = Spec {
        origin,
        spacing: 1.0,
        nx: (last.x - first.x + 1) as usize * px,
        ny: (last.y - first.y + 1) as usize * px,
    };
    let g = classify(&m, spec, &|_| None);
    let hf = Heightfield::new(origin, 2.0, spec.nx / 2 + 1, spec.ny / 2 + 1, 0.0);
    let a = place(&m, &g, &hf, &[], &[]);
    let b = place(&m, &g, &hf, &[], &[]);
    assert_eq!(a, b, "placement differs between runs");
    let trees: Vec<_> = a
        .iter()
        .filter(|i| matches!(i.kind, Kind::Broadleaf | Kind::Conifer | Kind::Bush))
        .collect();
    assert!(trees.len() > 10_000, "only {} trees", trees.len());

    // Buckets of 32 m for road segments and building footprints.
    let key = |x: f64, y: f64| ((x / 32.0).floor() as i64, (y / 32.0).floor() as i64);
    type Segs = HashMap<(i64, i64), Vec<(Local, Local, f64)>>;
    let mut segs: Segs = HashMap::new();
    // Tunnels run underground: trees above them are fine.
    for e in m.roads.edges.iter().filter(|e| !e.tunnel) {
        for w in e.points.windows(2) {
            let (x0, x1) = (w[0].x.min(w[1].x) - 16.0, w[0].x.max(w[1].x) + 16.0);
            let (y0, y1) = (w[0].y.min(w[1].y) - 16.0, w[0].y.max(w[1].y) + 16.0);
            for kx in key(x0, y0).0..=key(x1, y1).0 {
                for ky in key(x0, y0).1..=key(x1, y1).1 {
                    segs.entry((kx, ky))
                        .or_default()
                        .push((w[0], w[1], e.width / 2.0));
                }
            }
        }
    }
    let mut polys: HashMap<(i64, i64), Vec<&geo::Polygon<f64>>> = HashMap::new();
    let blocked = m.buildings.iter().map(|b| &b.outline).chain(
        m.areas
            .iter()
            .filter(|a| a.kind == AreaKind::Water)
            .map(|a| &a.polygon),
    );
    for p in blocked {
        use geo::BoundingRect;
        let Some(r) = p.bounding_rect() else { continue };
        for kx in key(r.min().x, r.min().y).0..=key(r.max().x, r.max().y).0 {
            for ky in key(r.min().x, r.min().y).1..=key(r.max().x, r.max().y).1 {
                polys.entry((kx, ky)).or_default().push(p);
            }
        }
    }
    let mut bad = Vec::new();
    for t in &trees {
        let p = Local::new(t.x, t.y);
        let k = key(p.x, p.y);
        let on_road = segs
            .get(&k)
            .is_some_and(|v| v.iter().any(|(a, b, hw)| seg_dist(p, *a, *b) < *hw));
        let in_poly = polys
            .get(&k)
            .is_some_and(|v| v.iter().any(|q| q.contains(&Point::new(p.x, p.y))));
        if on_road || in_poly {
            bad.push((t.x, t.y, on_road));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} trees on roads or in buildings/water, e.g. {:?}",
        bad.len(),
        trees.len(),
        &bad[..bad.len().min(5)]
    );
}
