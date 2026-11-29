//! The structures layer in the shell (spec 0030): in a project folder (paths from the folder, as the
//! browser gives them), the first structure added starts the layer at `structures/structures.geojson`
//! with its model copied into `models/`; the design records the layer by reference; a layer edited
//! outside OWD gives the note "the structures changed" when the design opens again. Synthetic data.
//!
//! Label: property

use owd_shell::state::AppState;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn design_text() -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/synthetic-river.owd"),
    )
    .unwrap()
}

fn transfer(id: &str) -> Value {
    json!({"type": "Feature", "geometry": {"type": "Point", "coordinates": [-2.95, 5.41]},
        "properties": {"id": id, "name": "Barge transfer", "kind": "transshipment_point",
            "status": "proposed", "heading_deg": 30, "source": {"name": "added in OWD"},
            "checked": false}})
}

#[test]
fn the_first_structure_starts_the_layer_in_the_project_and_copies_its_model_into_models() {
    let mut s = AppState::open(Path::new("design/reach.owd"), &design_text(), None).unwrap();
    assert_eq!(
        s.structures_layer_file(),
        Some(PathBuf::from("structures/structures.geojson"))
    );
    let model = b"glTF-bytes-made-in-the-test";
    let w = s
        .add_structure(&transfer("t-1"), Some(("barge.glb", model)))
        .unwrap();
    assert_eq!(w.layer_file, PathBuf::from("structures/structures.geojson"));
    let (model_file, bytes) = w.model.clone().unwrap();
    assert_eq!(model_file, PathBuf::from("models/barge.glb"));
    assert_eq!(bytes, model);
    // The design records the layer only once the host says it wrote it.
    s.structure_written(&w).unwrap();
    let layer: Value = serde_json::from_str(&w.layer_text).unwrap();
    assert_eq!(
        layer["features"][0]["properties"]["model"]["path"],
        "../models/barge.glb"
    );
    let snap = s.snapshot();
    let rec = &snap["structures_layer"];
    assert_eq!(rec["path"], "../structures/structures.geojson");
    assert_eq!(rec["count"], 1);
    assert_eq!(rec["structures"][0]["note"], "shown, not checked");
    assert_eq!(
        s.structures_model_files(),
        vec![(
            "../models/barge.glb".to_string(),
            PathBuf::from("models/barge.glb")
        )]
    );
    // A model that is not glTF is refused, and nothing changes.
    let e = s
        .add_structure(&transfer("t-2"), Some(("barge.obj", model)))
        .unwrap_err();
    assert!(e.contains("glTF"), "{e}");
    assert_eq!(s.snapshot()["structures_layer"]["count"], 1);

    // Saved and opened again with the layer edited outside OWD: the note, and the new structures.
    let saved = s.save_text_for(Path::new("design/reach.owd"));
    let mut back = AppState::open(Path::new("design/reach.owd"), &saved, None).unwrap();
    let warnings = back.snapshot()["warnings"].clone();
    assert!(
        warnings.to_string().contains("structures layer"),
        "missing until attached: {warnings}"
    );
    let mut edited: Value = layer.clone();
    let mut second = transfer("t-2");
    second["properties"]["name"] = json!("Second transfer");
    edited["features"].as_array_mut().unwrap().push(second);
    let edited = edited.to_string();
    back.attach_structures_layer(
        Some(Path::new("structures/structures.geojson")),
        edited.as_bytes(),
    )
    .unwrap();
    let snap = back.snapshot();
    assert_eq!(snap["warnings"], json!([]));
    let notes = snap["open_notes"].to_string();
    assert!(notes.contains("The structures changed"), "{notes}");
    assert_eq!(snap["structures_layer"]["count"], 2);
    assert_eq!(
        snap["structures_layer"]["structures"][1]["name"],
        "Second transfer"
    );
}

#[test]
fn a_design_at_the_top_of_the_project_writes_its_layer_inside_the_project() {
    // The top level holds the design when design/ has none: the layer still goes in structures/.
    let mut s = AppState::open(Path::new("reach.owd"), &design_text(), None).unwrap();
    assert_eq!(
        s.structures_layer_file(),
        Some(PathBuf::from("structures/structures.geojson"))
    );
    let model = b"glTF-bytes-made-in-the-test";
    let w = s
        .add_structure(&transfer("t-1"), Some(("barge.glb", model)))
        .unwrap();
    assert_eq!(w.layer_file, PathBuf::from("structures/structures.geojson"));
    assert_eq!(
        w.model.as_ref().unwrap().0,
        PathBuf::from("models/barge.glb")
    );
    let layer: Value = serde_json::from_str(&w.layer_text).unwrap();
    assert_eq!(
        layer["features"][0]["properties"]["model"]["path"],
        "../models/barge.glb"
    );
    s.structure_written(&w).unwrap();
    assert_eq!(
        s.snapshot()["structures_layer"]["path"],
        "structures/structures.geojson"
    );
}

#[test]
fn a_design_at_the_top_of_a_project_on_disk_writes_its_layer_inside_the_project() {
    let project = std::env::temp_dir().join(format!("owd-structures-top-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let design = project.join("reach.owd");
    std::fs::write(&design, design_text()).unwrap();
    let mut s = AppState::open(&design, &design_text(), None).unwrap();
    let w = s
        .add_structure(&transfer("t-1"), Some(("barge.glb", b"glb")))
        .unwrap();
    assert_eq!(w.layer_file, project.join("structures/structures.geojson"));
    assert_eq!(
        w.model.as_ref().unwrap().0,
        project.join("models/barge.glb")
    );
    // The host writes, then says so.
    for (f, b) in [
        (&w.layer_file, w.layer_text.as_bytes()),
        (&w.model.as_ref().unwrap().0, &b"glb"[..]),
    ] {
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, b).unwrap();
    }
    s.structure_written(&w).unwrap();
    assert_eq!(
        s.snapshot()["structures_layer"]["path"],
        "structures/structures.geojson"
    );
    std::fs::remove_dir_all(&project).unwrap();
}

#[test]
fn a_structure_the_host_did_not_write_leaves_the_design_unchanged() {
    let mut s = AppState::open(Path::new("design/reach.owd"), &design_text(), None).unwrap();
    let before = s.snapshot()["document"].clone();
    let w = s
        .add_structure(&transfer("t-1"), Some(("barge.glb", b"glb")))
        .unwrap();
    // The write failed: the host never says it was written.
    assert_eq!(s.snapshot()["document"], before);
    assert_eq!(s.snapshot()["structures_layer"], Value::Null);
    assert!(!s.is_dirty());
    // Once written, the design records it.
    s.structure_written(&w).unwrap();
    assert_eq!(s.snapshot()["structures_layer"]["count"], 1);
    assert!(s.is_dirty());
}

#[test]
fn a_layer_path_that_leaves_the_project_is_refused_and_the_design_still_opens() {
    let mut doc: Value = serde_json::from_str(&design_text()).unwrap();
    doc["inputs"]["structures_layer"] = json!({"path": "../../elsewhere/structures.geojson",
        "sha256": "0".repeat(64), "count": 1, "crs": "WGS 84", "standard_version": "1.0"});
    let s = AppState::open(Path::new("design/reach.owd"), &doc.to_string(), None).unwrap();
    assert_eq!(s.structures_layer_file(), None, "never read from outside");
    let warnings = s.snapshot()["warnings"].to_string();
    assert!(
        warnings.contains("outside the project folder"),
        "{warnings}"
    );
    let e = s.add_structure(&transfer("t-1"), None).unwrap_err();
    assert!(e.contains("outside the project folder"), "{e}");
}

#[test]
fn a_layer_whose_model_path_climbs_out_of_the_project_is_refused() {
    let mut layer = json!({"type": "FeatureCollection", "owd_structures_layer": "1.0",
        "features": [transfer("t-1")]});
    layer["features"][0]["properties"]["model"] = json!({"path": "../../outside/barge.glb"});
    let bytes = layer.to_string();
    let mut s = AppState::open(Path::new("design/reach.owd"), &design_text(), None).unwrap();
    let e = s
        .load_structures_layer(Path::new("structures/structures.geojson"), bytes.as_bytes())
        .unwrap_err();
    assert!(e.contains("outside the project folder"), "{e}");
    assert_eq!(s.snapshot()["structures_layer"], Value::Null);
    // The same layer named by a design: refused on attach, and no model is read from outside.
    let mut doc: Value = serde_json::from_str(&design_text()).unwrap();
    doc["inputs"]["structures_layer"] = json!({"path": "../structures/structures.geojson",
        "sha256": owd_format::design::hash::sha256_hex(bytes.as_bytes()), "count": 1,
        "crs": "WGS 84", "standard_version": "1.0"});
    let mut s = AppState::open(Path::new("design/reach.owd"), &doc.to_string(), None).unwrap();
    let e = s
        .attach_structures_layer(
            Some(Path::new("structures/structures.geojson")),
            bytes.as_bytes(),
        )
        .unwrap_err();
    assert!(e.contains("outside the project folder"), "{e}");
    assert_eq!(s.structures_model_files(), vec![]);
}

#[test]
fn a_model_with_the_name_of_another_structures_model_gets_a_free_name_and_never_overwrites_it() {
    let mut s = AppState::open(Path::new("design/reach.owd"), &design_text(), None).unwrap();
    let first = b"glTF-first-model";
    let w = s
        .add_structure(&transfer("t-1"), Some(("barge.glb", first)))
        .unwrap();
    s.structure_written(&w).unwrap();
    // Other bytes under the same name: a free name, so the first structure's hash still holds.
    let second = b"glTF-second-model";
    let w = s
        .add_structure(&transfer("t-2"), Some(("barge.glb", second)))
        .unwrap();
    assert_eq!(
        w.model.as_ref().unwrap().0,
        PathBuf::from("models/barge-2.glb")
    );
    let layer: Value = serde_json::from_str(&w.layer_text).unwrap();
    assert_eq!(
        layer["features"][0]["properties"]["model"]["path"],
        "../models/barge.glb"
    );
    assert_eq!(
        layer["features"][1]["properties"]["model"]["path"],
        "../models/barge-2.glb"
    );
    s.structure_written(&w).unwrap();
    // A third under the same name takes the next free name.
    let w = s
        .add_structure(&transfer("t-3"), Some(("barge.glb", b"glTF-third")))
        .unwrap();
    assert_eq!(
        w.model.as_ref().unwrap().0,
        PathBuf::from("models/barge-3.glb")
    );
    // The same bytes under the same name: the same file.
    let w = s
        .add_structure(&transfer("t-4"), Some(("barge.glb", first)))
        .unwrap();
    assert_eq!(
        w.model.as_ref().unwrap().0,
        PathBuf::from("models/barge.glb")
    );
    let w = s
        .add_structure(&transfer("t-4"), Some(("barge.glb", second)))
        .unwrap();
    assert_eq!(
        w.model.as_ref().unwrap().0,
        PathBuf::from("models/barge-2.glb")
    );
}

#[test]
fn a_written_layer_outside_the_project_is_refused_and_the_design_is_unchanged() {
    let mut s = AppState::open(Path::new("design/reach.owd"), &design_text(), None).unwrap();
    let w = s
        .add_structure(&transfer("t-1"), Some(("barge.glb", b"glb")))
        .unwrap();
    let before = s.snapshot()["document"].clone();
    for outside in [
        "../elsewhere/structures.geojson",
        "/elsewhere/structures.geojson",
    ] {
        let bad = owd_shell::state::StructureWrite {
            layer_file: PathBuf::from(outside),
            ..w.clone()
        };
        let e = s.structure_written(&bad).unwrap_err();
        assert!(e.contains("outside the project folder"), "{outside}: {e}");
        assert_eq!(s.snapshot()["document"], before);
        assert_eq!(
            s.structures_layer_file(),
            Some(PathBuf::from("structures/structures.geojson"))
        );
    }
    // A layer inside the project that names a model outside it is refused too.
    let mut layer: Value = serde_json::from_str(&w.layer_text).unwrap();
    layer["features"][0]["properties"]["model"]["path"] = json!("../../outside/barge.glb");
    let bad = owd_shell::state::StructureWrite {
        layer_text: layer.to_string(),
        ..w.clone()
    };
    let e = s.structure_written(&bad).unwrap_err();
    assert!(e.contains("outside the project folder"), "{e}");
    assert_eq!(s.snapshot()["document"], before);
    // The layer add_structure gave is recorded.
    s.structure_written(&w).unwrap();
    assert_eq!(s.snapshot()["structures_layer"]["count"], 1);
}

#[test]
fn a_written_layer_with_no_model_outside_the_project_is_refused() {
    let mut s = AppState::open(Path::new("design/reach.owd"), &design_text(), None).unwrap();
    // No model: only the layer's own place can refuse it.
    let w = s.add_structure(&transfer("t-1"), None).unwrap();
    let before = s.snapshot()["document"].clone();
    for outside in [
        "../elsewhere/structures.geojson",
        "/elsewhere/structures.geojson",
    ] {
        let bad = owd_shell::state::StructureWrite {
            layer_file: PathBuf::from(outside),
            ..w.clone()
        };
        let e = s.structure_written(&bad).unwrap_err();
        assert!(e.contains("outside the project folder"), "{outside}: {e}");
        assert_eq!(s.snapshot()["document"], before);
    }
}
