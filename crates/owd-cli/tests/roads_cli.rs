//! `owd import --roads`: the roads file is recorded by reference, like the buildings,
//! and a missing file is said as for the DEM. Synthetic data only.
//!
//! Label: property

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_owd"))
        .args(args)
        .output()
        .expect("owd runs")
}

fn work_dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("owd-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("inputs")).unwrap();
    d
}

const ROADS: &str = r#"{"type":"FeatureCollection","crs":{"type":"name","properties":{"name":"EPSG:32630"}},"features":[
 {"type":"Feature","properties":{"highway":"secondary","name":"Mill Road","bridge":"yes"},"geometry":{"type":"LineString","coordinates":[[500500,599700],[500500,600300]]}},
 {"type":"Feature","properties":{"highway":"track"},"geometry":{"type":"LineString","coordinates":[[500100,600400],[500900,600400]]}}]}"#;

#[test]
fn import_records_the_roads_and_open_checks_them() {
    let dir = work_dir("roads-cli");
    let doc = dir.join("design.owd");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/synthetic-river.owd"),
        &doc,
    )
    .unwrap();
    let file = dir.join("inputs/roads.geojson");
    std::fs::write(&file, ROADS).unwrap();
    let (d, f) = (doc.to_str().unwrap(), file.to_str().unwrap());
    let o = run(&["import", d, "--roads", f]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let said = String::from_utf8_lossy(&o.stdout);
    assert!(
        said.contains("roads: 2 features, from WGS 84 / UTM zone 30N"),
        "{said}"
    );
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&doc).unwrap()).unwrap();
    assert_eq!(v["inputs"]["roads"]["path"], "inputs/roads.geojson");
    assert_eq!(v["inputs"]["roads"]["count"], 2);

    let o = run(&["status", d]);
    assert!(!String::from_utf8_lossy(&o.stderr).contains("roads"));
    std::fs::remove_file(&file).unwrap();
    let o = run(&["status", d]);
    assert!(
        String::from_utf8_lossy(&o.stderr)
            .contains("the roads file `inputs/roads.geojson` is missing"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}
