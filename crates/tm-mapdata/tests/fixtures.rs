//! End-to-end check on the fixture areas: read, build, and compare two runs.

use std::path::Path;

use tm_core::Bbox;
use tm_mapdata::{Style, build, geojson::to_geojson};

fn run(name: &str, bbox: &str) -> tm_mapdata::MapData {
    let bbox: Bbox = bbox.parse().unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(format!("{name}.osm.pbf"));
    let osm = tm_osm::read::extract_bbox(&path, bbox.buffered(200.0)).unwrap();
    build(&osm, bbox, 200.0, &Style::default())
}

#[test]
fn fixtures_build_and_are_deterministic() {
    for (name, bbox, min_buildings) in [
        ("old-town", "17.100,48.138,17.118,48.150", 1500),
        ("hilly-town", "18.885,48.440,18.920,48.465", 2000),
        ("rural-river", "18.840,49.160,18.890,49.190", 500),
    ] {
        let a = run(name, bbox);
        assert!(a.buildings.len() >= min_buildings, "{name}: {}", a.summary());
        assert!(a.roads.nodes.iter().any(|n| n.degree > 2), "{name}: no junctions");
        assert!(
            a.buildings
                .iter()
                .flat_map(|b| &b.masses)
                .all(|m| m.wall_top > m.base)
        );
        let b = run(name, bbox);
        assert_eq!(to_geojson(&a), to_geojson(&b), "{name} differs between runs");
    }
}
