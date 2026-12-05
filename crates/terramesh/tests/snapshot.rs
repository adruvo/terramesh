//! Golden snapshot of the old-town fixture: chunk count and triangle sums per
//! category from the manifest. Any change in geometry shows up here; when it is
//! intended, regenerate with `UPDATE_SNAPSHOTS=1 cargo test -p terramesh --test snapshot`.

use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn old_town_manifest_stats() {
    let out = std::env::temp_dir().join(format!("terramesh-snapshot-{}", std::process::id()));
    let r = root();
    let status = Command::new(env!("CARGO_BIN_EXE_terramesh"))
        .args(["generate", "--bbox", "17.100,48.138,17.118,48.150", "--osm"])
        .arg(r.join("fixtures/old-town.osm.pbf"))
        .arg("--dem")
        .arg(r.join("fixtures/old-town.dem.tif"))
        .arg("--out")
        .arg(&out)
        .status()
        .expect("run terramesh");
    assert!(status.success());
    let m: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out.join("manifest.json")).unwrap()).unwrap();
    let chunks = m["chunks"].as_array().unwrap();
    let sum = |k: &str| chunks.iter().map(|c| c[k].as_u64().unwrap_or(0)).sum::<u64>();
    let stats = serde_json::json!({
        "chunks": chunks.len(),
        "terrain_triangles": sum("terrain_triangles"),
        "building_triangles": sum("building_triangles"),
        "road_triangles": sum("road_triangles"),
        "vegetation_triangles": sum("vegetation_triangles"),
        "height_default": m["provenance"]["building_height"]["default"],
        "height_tagged": m["provenance"]["building_height"]["tagged"],
        "trees_mapped": m["provenance"]["trees"]["mapped"],
    });
    let _ = std::fs::remove_dir_all(&out);
    let path = root().join("crates/terramesh/tests/snapshots/old-town.json");
    let text = serde_json::to_string_pretty(&stats).unwrap() + "\n";
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() || !path.exists() {
        std::fs::write(&path, &text).unwrap();
        return;
    }
    // Exact on one machine; 0.5 % slack so float differences between platforms
    // and compilers do not fail CI.
    let want: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for (k, v) in want.as_object().unwrap() {
        let (a, b) = (v.as_f64().unwrap(), stats[k].as_f64().unwrap());
        assert!(
            (a - b).abs() <= a.abs() * 0.005,
            "{k}: snapshot {a}, now {b}; if the change is intended, rerun with UPDATE_SNAPSHOTS=1"
        );
    }
}
