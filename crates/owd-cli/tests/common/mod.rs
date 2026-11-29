//! Test help: a design file read and edited by hand.
//!
//! A format 0.6 file holds the shared data once and its options (spec 0033). A test that reads a
//! stage or an option's input reads the active option's run view, shaped as before; a test that
//! edits a design by hand writes the view back as the file of a one-option design, named as `owd
//! new` names its first option.

#![allow(dead_code)]

use owd_format::design::options::{COLOURS, DesignOption, file, read_file, split, view};
use serde_json::Value;
use std::path::Path;

/// The run view of the active option of the design file text `text`.
pub fn view_of(text: &str) -> Value {
    let f: Value = serde_json::from_str(text).expect("JSON");
    let parts = read_file(&f).expect("a good 0.6 file");
    let o = parts
        .options
        .iter()
        .find(|o| o.id == parts.active)
        .expect("the active option");
    view(&parts.shared, &o.data).expect("the view")
}

/// The run view of the active option of the design file at `path`.
pub fn read_view(path: impl AsRef<Path>) -> Value {
    view_of(&std::fs::read_to_string(path).expect("the design file reads"))
}

/// The format 0.6 text of a one-option design whose run view is `view`.
pub fn one_option_text(view: &Value) -> String {
    let (shared, data) = split(view).expect("the view splits");
    let o = DesignOption::new("opt-1", "Option 1", COLOURS[0], data).expect("a good option");
    file(&shared, &[o], "opt-1", None)
        .expect("the file is written")
        .to_string()
}

/// Write `view` to `path` as a one-option design file.
pub fn write_view(path: impl AsRef<Path>, view: &Value) {
    std::fs::write(path, one_option_text(view)).expect("the design file writes");
}
