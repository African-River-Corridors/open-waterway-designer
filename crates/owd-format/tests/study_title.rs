//! The study can be renamed (spec 0019, the menu bar: "Click the name to rename the study").
//!
//! The title is the only thing a rename changes: no stage goes stale, and the saved design opens
//! again with the new title and passes the schema. An empty title is refused and changes nothing.
//!
//! Label: property

use owd_format::design::Session;
use std::path::PathBuf;

/// The example design: sizing and the rolling circle fresh.
fn example() -> String {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/web/river-example.owd");
    std::fs::read_to_string(path).unwrap()
}

fn statuses(s: &Session) -> Vec<String> {
    s.status()
        .stages
        .iter()
        .map(|(stage, state)| format!("{stage:?}:{state:?}"))
        .collect()
}

#[test]
fn a_new_title_is_stored_and_opens_again_with_no_stage_stale() {
    let mut s = Session::open(&example()).unwrap();
    let before = statuses(&s);
    s.set_title("  Reach B screening ").unwrap();
    assert_eq!(s.document()["project"]["title"], "Reach B screening");
    assert_eq!(statuses(&s), before, "a title is not an input to any stage");
    let again = Session::open(&s.to_text()).unwrap();
    assert_eq!(again.document()["project"]["title"], "Reach B screening");
    assert_eq!(again.validate(), Vec::<String>::new());
    assert_eq!(statuses(&again), before);
}

#[test]
fn an_empty_title_is_refused_and_changes_nothing() {
    let mut s = Session::open(&example()).unwrap();
    let before = s.to_text();
    let err = s.set_title("   ").unwrap_err().to_string();
    assert!(err.contains("title"), "{err}");
    assert_eq!(s.to_text(), before);
}
