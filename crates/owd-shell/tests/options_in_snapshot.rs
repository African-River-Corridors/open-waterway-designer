//! The snapshot the app reads names the active option and the preferred one (format 0.6), each by
//! its id and name, so step 7's heading can name the option its drawings come from.
//!
//! Label: example

mod common;

use owd_format::design::options::{COLOURS, DesignOption, file, split};
use owd_shell::state::AppState;
use serde_json::json;
use std::path::Path;

/// A two-option design's text: "Wide cut" active, "Narrow cut" preferred when `preferred`.
fn two_options(preferred: bool) -> String {
    let view = AppState::new_design("Two options", "2026-11-28").snapshot()["document"].clone();
    let (shared, data) = split(&view).expect("the view splits");
    let wide = DesignOption::new("wide", "Wide cut", COLOURS[0], data.clone()).unwrap();
    let narrow = DesignOption::new("narrow", "Narrow cut", COLOURS[1], data).unwrap();
    let pref = preferred.then_some("narrow");
    file(&shared, &[wide, narrow], "wide", pref)
        .expect("the file is written")
        .to_string()
}

#[test]
fn the_snapshot_names_the_active_option_and_the_preferred_one() {
    let state = AppState::open(Path::new("two.owd"), &two_options(true), None).unwrap();
    let snap = state.snapshot();
    assert_eq!(
        snap["active_option"],
        json!({ "id": "wide", "name": "Wide cut" })
    );
    assert_eq!(
        snap["preferred_option"],
        json!({ "id": "narrow", "name": "Narrow cut" })
    );
}

#[test]
fn with_no_option_preferred_the_preferred_option_is_null() {
    let state = AppState::open(Path::new("two.owd"), &two_options(false), None).unwrap();
    let snap = state.snapshot();
    assert_eq!(snap["active_option"]["name"], "Wide cut");
    assert!(snap["preferred_option"].is_null());
}

#[test]
fn a_new_design_names_its_first_option() {
    let snap = AppState::new_design("New", "2026-11-28").snapshot();
    let text = common::one_option_text(&snap["document"]);
    let opened = AppState::open(Path::new("one.owd"), &text, None).unwrap();
    assert_eq!(opened.snapshot()["active_option"]["name"], "Option 1");
    assert!(snap["active_option"]["name"].is_string());
}
