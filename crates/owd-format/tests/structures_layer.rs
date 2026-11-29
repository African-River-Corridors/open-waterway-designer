//! The structures layer and its standard (spec 0030): the OWD Structures Layer standard 1.0 and its
//! schema, the design's reference to the layer (path and hash, in no stage hash), the "structures
//! changed" note, a structure added to the file, and the layer shared by every option. Synthetic
//! data only: the example layer in the repository and layers made here.
//!
//! Label: property

use owd_format::design::options::{INPUTS, Part, part_of, split, view};
use owd_format::design::structures_layer::{
    self, KINDS, NOT_CHECKED, STANDARD_VERSION, add_structure, read_layer, validate_layer,
};
use owd_format::design::{Session, Stage, schema};
use serde_json::{Value, json};
use std::path::Path;

fn repo(rel: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(rel),
    )
    .unwrap()
}

fn example_design() -> Session {
    Session::open(&repo("examples/synthetic-river.owd")).unwrap()
}

fn example_layer() -> String {
    repo("examples/structures-layer/structures/structures.geojson")
}

/// A layer of `n` points in the project CRS, one per kind in turn.
fn layer(n: usize) -> String {
    let feats: Vec<Value> = (0..n)
        .map(|i| {
            let id = format!("s-{i}");
            json!({"type": "Feature", "id": id,
                "geometry": {"type": "Point", "coordinates": [500_500.0 + 400.0 * i as f64, 599_800.0]},
                "properties": {"id": id, "name": format!("Structure {i}"), "kind": KINDS[i % KINDS.len()],
                    "status": "existing", "source": {"name": "made in the test"}, "checked": false}})
        })
        .collect();
    json!({"type": "FeatureCollection", "owd_structures_layer": "1.0",
        "crs": {"type": "name", "properties": {"name": "urn:ogc:def:crs:EPSG::32630"}},
        "features": feats})
    .to_string()
}

#[test]
fn the_standard_and_its_schema_are_in_the_repository_and_name_version_1_0() {
    let doc = repo("docs/standards/structures-layer.md");
    assert!(doc.contains("OWD Structures Layer standard"), "the title");
    assert!(doc.contains("1.0"), "the version");
    for kind in KINDS {
        assert!(
            doc.contains(&format!("`{kind}`")),
            "the document names the kind {kind}"
        );
    }
    let schema: Value =
        serde_json::from_str(&repo("schema/owd-structures-layer.schema.json")).unwrap();
    assert_eq!(
        schema,
        structures_layer::schema(),
        "the engine uses the published schema"
    );
    assert_eq!(STANDARD_VERSION, "1.0");
    assert_eq!(
        KINDS,
        [
            "bridge",
            "quay",
            "control_structure",
            "navigation_aid",
            "transshipment_point",
            "other"
        ]
    );
}

#[test]
fn the_schema_validates_the_example_and_refuses_a_structure_with_no_kind() {
    let example: Value = serde_json::from_str(&example_layer()).unwrap();
    assert_eq!(validate_layer(&example), Vec::<String>::new());
    // One of each kind.
    let kinds: Vec<&str> = example["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["properties"]["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, KINDS);

    let mut no_kind = example.clone();
    no_kind["features"][2]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("kind");
    let errors = validate_layer(&no_kind);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("/features/2/properties") && e.contains("kind")),
        "{errors:?}"
    );
    // A kind the standard does not know, `checked` true, two structures with one id: each refused.
    let mut bad_kind = example.clone();
    bad_kind["features"][0]["properties"]["kind"] = json!("tower");
    assert!(!validate_layer(&bad_kind).is_empty());
    let mut checked = example.clone();
    checked["features"][0]["properties"]["checked"] = json!(true);
    assert!(!validate_layer(&checked).is_empty());
    let mut twice = example.clone();
    twice["features"][1]["properties"]["id"] = json!("bridge-1");
    let errors = validate_layer(&twice);
    assert!(errors.iter().any(|e| e.contains("bridge-1")), "{errors:?}");
    // The reader refuses what the schema refuses, in plain words.
    let e = read_layer(&no_kind.to_string()).unwrap_err();
    assert!(e.contains("kind"), "{e}");
}

#[test]
fn the_reader_gives_each_structure_in_wgs84_with_its_model_and_says_shown_not_checked() {
    let l = read_layer(&example_layer()).unwrap();
    assert_eq!(l.structures.len(), 6);
    assert_eq!(l.crs, "WGS 84 / UTM zone 30N");
    let bridge = &l.structures[0];
    assert_eq!(
        (bridge.id.as_str(), bridge.kind.as_str()),
        ("bridge-1", "bridge")
    );
    assert_eq!(bridge.geometry["type"], "LineString");
    // Near 3° W, 5.4° N: converted from the UTM zone.
    let at = bridge.lon_lat;
    assert!(
        (at[0] + 2.99).abs() < 0.02 && (at[1] - 5.42).abs() < 0.02,
        "{at:?}"
    );
    // A north-south line: its heading is 0 (or 180).
    assert!(bridge.heading_deg.abs() < 0.5 || (bridge.heading_deg - 180.0).abs() < 0.5);
    assert_eq!(bridge.level_m, Some(9.5));
    assert!(bridge.model.is_none());
    let marker = &l.structures[3];
    let m = marker.model.as_ref().unwrap();
    assert_eq!(m.path, "../models/marker.gltf");
    assert_eq!(m.scale, 1.0);
    assert_eq!(
        m.lon_lat, marker.lon_lat,
        "a model with no `at` sits on the point"
    );
    let card = l.app_value();
    let rows = card["structures"].as_array().unwrap();
    assert_eq!(rows.len(), 6);
    for r in rows {
        assert_eq!(r["note"], NOT_CHECKED);
        assert_eq!(r["checked"], false);
    }
    assert_eq!(NOT_CHECKED, "shown, not checked");
    assert_eq!(rows[3]["model"]["path"], "../models/marker.gltf");
    assert_eq!(
        rows[1]["properties"]["owner_ref"], "synthetic-7",
        "an unknown field is passed on"
    );
}

#[test]
fn the_design_holds_the_layers_path_and_hash_not_the_structures_and_opens_again_through_the_schema()
{
    let mut s = example_design();
    let text = example_layer();
    let hashes: Vec<String> = Stage::ALL.iter().map(|&st| s.stage_hash(st)).collect();
    s.set_structures_layer("../structures/structures.geojson", text.as_bytes())
        .unwrap();
    let rec = s.document()["inputs"]["structures_layer"].clone();
    assert_eq!(
        rec,
        json!({
            "path": "../structures/structures.geojson",
            "sha256": owd_format::design::hash::sha256_hex(text.as_bytes()),
            "count": 6,
            "crs": "WGS 84 / UTM zone 30N",
            "standard_version": "1.0"
        })
    );
    // Not one structure in the design text.
    let saved = s.to_text();
    assert!(!saved.contains("Ferry Road bridge") && !saved.contains("owner_ref"));
    // In no stage hash: every stage keeps its hash.
    let after: Vec<String> = Stage::ALL.iter().map(|&st| s.stage_hash(st)).collect();
    assert_eq!(hashes, after);
    // Round trip: the saved text conforms to the published schema and opens again.
    let v: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(
        schema::validate(&schema::schema(), &v),
        Vec::<String>::new()
    );
    let mut back = Session::open(&saved).unwrap();
    assert_eq!(back.document()["inputs"]["structures_layer"], rec);
    assert!(back.validate().is_empty(), "{:?}", back.validate());
    // The layer is missing until the host attaches it, and then it is the same.
    assert!(back.structures_layer().is_none());
    let w = back.structures_layer_warning(None).unwrap();
    assert!(
        w.contains("structures layer") && w.contains("missing"),
        "{w}"
    );
    assert_eq!(back.attach_structures_layer(text.as_bytes()).unwrap(), None);
    assert_eq!(back.structures_layer().unwrap().structures.len(), 6);
    assert_eq!(
        back.to_text(),
        saved,
        "attaching the same file changes nothing"
    );
}

#[test]
fn a_layer_changed_outside_owd_says_the_structures_changed_and_marks_nothing_stale() {
    let mut s = example_design();
    s.set_structures_layer("s.geojson", layer(2).as_bytes())
        .unwrap();
    let saved = s.to_text();
    let mut back = Session::open(&saved).unwrap();
    let hashes: Vec<String> = Stage::ALL.iter().map(|&st| back.stage_hash(st)).collect();
    let edited = layer(3);
    let note = back.attach_structures_layer(edited.as_bytes()).unwrap();
    let note = note.expect("a changed layer gives a note");
    assert!(note.contains("structures changed"), "{note}");
    // The new structures are read, and the record follows the file.
    assert_eq!(back.structures_layer().unwrap().structures.len(), 3);
    let rec = &back.document()["inputs"]["structures_layer"];
    assert_eq!(rec["count"], 3);
    assert_eq!(
        rec["sha256"],
        owd_format::design::hash::sha256_hex(edited.as_bytes())
    );
    let after: Vec<String> = Stage::ALL.iter().map(|&st| back.stage_hash(st)).collect();
    assert_eq!(hashes, after, "a changed layer marks no stage stale");
    // A changed file that breaks the standard is refused, and the record stays.
    let broken = layer(3).replace("\"kind\":\"bridge\",", "");
    assert!(back.attach_structures_layer(broken.as_bytes()).is_err());
    assert_eq!(back.document()["inputs"]["structures_layer"]["count"], 3);
}

#[test]
fn an_added_structure_is_written_to_the_layer_and_an_unknown_field_survives_a_load_and_a_save() {
    let text = example_layer();
    let point = json!({
        "type": "Feature",
        "geometry": {"type": "Point", "coordinates": [-2.95, 5.41]},
        "properties": {"id": "transfer-2", "name": "Barge transfer", "kind": "transshipment_point",
            "status": "proposed", "heading_deg": 30,
            "model": {"path": "../models/barge.glb", "scale": 1},
            "source": {"name": "added in OWD", "date": "2026-11-27"}, "checked": false}
    });
    let out = add_structure(Some(&text), &point).unwrap();
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(validate_layer(&v), Vec::<String>::new());
    assert_eq!(v["features"].as_array().unwrap().len(), 7);
    assert_eq!(v["features"][6]["properties"]["name"], "Barge transfer");
    assert_eq!(
        v["features"][6]["id"], "transfer-2",
        "the feature id follows the structure's"
    );
    // The unknown members, at the top and in a structure, are kept; so is the CRS. A point given
    // in WGS84 is written in the file's CRS.
    assert_eq!(v["producer"], "hand-written example, synthetic data");
    assert_eq!(v["features"][1]["properties"]["owner_ref"], "synthetic-7");
    assert_eq!(
        v["crs"]["properties"]["name"],
        "urn:ogc:def:crs:EPSG::32630"
    );
    let c = &v["features"][6]["geometry"]["coordinates"];
    assert!(
        c[0].as_f64().unwrap() > 400_000.0,
        "in metres of the UTM zone: {c}"
    );
    let l = read_layer(&out).unwrap();
    let added = &l.structures[6];
    assert!((added.lon_lat[0] + 2.95).abs() < 1e-6 && (added.lon_lat[1] - 5.41).abs() < 1e-6);
    // A second id equal to one in the file is refused; so is a structure that breaks the standard.
    assert!(
        add_structure(Some(&out), &point)
            .unwrap_err()
            .contains("transfer-2")
    );
    let mut no_kind = point.clone();
    no_kind["properties"]
        .as_object_mut()
        .unwrap()
        .remove("kind");
    no_kind["properties"]["id"] = json!("x");
    assert!(
        add_structure(Some(&out), &no_kind)
            .unwrap_err()
            .contains("kind")
    );
    // With no file yet, a new layer to the standard, in WGS84.
    let first = add_structure(None, &point).unwrap();
    let f: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(f["owd_structures_layer"], "1.0");
    assert_eq!(validate_layer(&f), Vec::<String>::new());
    assert_eq!(
        f["features"][0]["geometry"]["coordinates"],
        json!([-2.95, 5.41])
    );
}

#[test]
fn the_session_records_the_new_layer_after_an_add_and_its_stages_stay_fresh() {
    let mut s = example_design();
    s.set_structures_layer(
        "../structures/structures.geojson",
        example_layer().as_bytes(),
    )
    .unwrap();
    let hashes: Vec<String> = Stage::ALL.iter().map(|&st| s.stage_hash(st)).collect();
    let point = json!({"type": "Feature", "geometry": {"type": "Point", "coordinates": [-2.95, 5.41]},
        "properties": {"id": "t", "name": "T", "kind": "transshipment_point", "status": "proposed",
            "source": {"name": "added in OWD"}, "checked": false}});
    // The new text alone changes nothing; the add records it.
    let doc = s.document().clone();
    let text = s.layer_text_with(&point).unwrap();
    assert_eq!(s.document(), &doc);
    assert_eq!(s.structures_layer().unwrap().structures.len(), 6);
    let out = s
        .add_structure(&point, "../structures/structures.geojson")
        .unwrap();
    assert_eq!(out, text);
    assert_eq!(s.structures_layer().unwrap().structures.len(), 7);
    assert_eq!(s.document()["inputs"]["structures_layer"]["count"], 7);
    assert_eq!(
        s.document()["inputs"]["structures_layer"]["sha256"],
        owd_format::design::hash::sha256_hex(out.as_bytes())
    );
    let after: Vec<String> = Stage::ALL.iter().map(|&st| s.stage_hash(st)).collect();
    assert_eq!(hashes, after);
    // With no layer named, the first structure starts one where the caller says: the standard
    // place is in the project folder, never a climb from the design's folder.
    assert_eq!(
        structures_layer::DEFAULT_PATH,
        "structures/structures.geojson"
    );
    let mut fresh = example_design();
    let out = fresh
        .add_structure(&point, "structures/structures.geojson")
        .unwrap();
    assert_eq!(
        fresh.document()["inputs"]["structures_layer"]["path"],
        "structures/structures.geojson"
    );
    assert!(out.contains("\"owd_structures_layer\""));
}

#[test]
fn two_options_of_one_design_share_the_same_structures_layer() {
    assert_eq!(part_of("inputs.structures_layer"), Some(Part::Shared));
    assert!(INPUTS.contains(&("structures_layer", Part::Shared)));
    let mut s = example_design();
    s.set_structures_layer(
        "../structures/structures.geojson",
        example_layer().as_bytes(),
    )
    .unwrap();
    let doc = s.document().clone();
    let (shared, a) = split(&doc).unwrap();
    assert!(
        a.inputs.get("structures_layer").is_none(),
        "not held by an option"
    );
    let b = a.clone();
    let (va, vb) = (view(&shared, &a).unwrap(), view(&shared, &b).unwrap());
    assert_eq!(
        va["inputs"]["structures_layer"],
        doc["inputs"]["structures_layer"]
    );
    assert_eq!(
        va["inputs"]["structures_layer"],
        vb["inputs"]["structures_layer"]
    );
    // Each option of one design draws the same structures from the one file.
    s.attach_structures_layer(example_layer().as_bytes())
        .unwrap();
    let first = s.structures_layer().unwrap().app_value();
    let b = s.new_option("Option B", None).unwrap();
    s.activate_option(&b).unwrap();
    assert_eq!(
        s.structures_layer().unwrap().app_value(),
        first,
        "option B sees the same structures layer"
    );
}
