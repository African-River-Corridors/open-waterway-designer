//! The app lists a design's options and switches the active one (format 0.6): the snapshot names
//! every option in file order, and switching makes another option's part the run view, its own
//! stages and all. Nothing runs, and no hash moves.
//!
//! Label: property

use owd_format::design::Session;
use owd_shell::state::AppState;
use serde_json::Value;
use std::path::{Path, PathBuf};

fn web(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/web")
        .join(name)
}

/// The web example with options "A" and "B"; A is active.
fn two_options() -> String {
    let mut s = Session::open(&std::fs::read_to_string(web("river-example.owd")).unwrap()).unwrap();
    let a = s.active_option().to_string();
    s.rename_option(&a, "A").unwrap();
    s.new_option("B", None).unwrap();
    s.to_text()
}

fn names(snap: &Value) -> Vec<String> {
    snap["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_snapshot_lists_every_option_and_a_switch_changes_only_the_active_one() {
    let dem = std::fs::read(web("river-dem.tif")).unwrap();
    let mut state = AppState::open(Path::new("d.owd"), &two_options(), Some(&dem)).unwrap();
    let snap = state.snapshot();
    assert_eq!(names(&snap), ["A", "B"]);
    assert_eq!(snap["active_option"]["name"], "A");
    let b = snap["options"][1]["id"].as_str().unwrap().to_string();

    state.activate_option(&b).unwrap();
    let after = state.snapshot();
    assert_eq!(after["active_option"]["name"], "B");
    assert_eq!(names(&after), ["A", "B"], "the list stays in file order");
    assert!(after["running"].is_null(), "a switch runs nothing");

    // By name as well as by id; an unknown one is refused with the names listed.
    state.activate_option("A").unwrap();
    assert_eq!(state.snapshot()["active_option"]["name"], "A");
    let no = state.activate_option("Z").unwrap_err();
    assert!(no.contains("the options are A, B"), "{no}");
}
