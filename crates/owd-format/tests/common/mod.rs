//! Test help: a design edited by hand.
//!
//! A test that edits a session's run view (`Session::document`) by hand opens it again as the
//! format 0.6 file of a design with that one option, named as `Session::new` names its first one.
//! The tests' fixtures are converted here; the session reads 0.6 only (spec 0033, answer 1).

#![allow(dead_code)]

use owd_format::design::options::{COLOURS, DesignOption, file, split};
use serde_json::Value;

/// The format 0.6 file of a one-option design whose run view is `view`.
pub fn one_option_file(view: &Value) -> Value {
    let (shared, data) = split(view).expect("the view splits");
    let o = DesignOption::new("opt-1", "Option 1", COLOURS[0], data).expect("a good option");
    file(&shared, &[o], "opt-1", None).expect("the file is written")
}

/// The same, as text.
pub fn one_option_text(view: &Value) -> String {
    one_option_file(view).to_string()
}

/// The run view of the active option of a format 0.6 file's text, for a test to edit by hand and
/// open again with [`one_option_text`].
pub fn view_of(text: &str) -> Value {
    let f: Value = serde_json::from_str(text).expect("JSON");
    let parts = owd_format::design::options::read_file(&f).expect("a good 0.6 file");
    let o = parts
        .options
        .iter()
        .find(|o| o.id == parts.active)
        .expect("the active option");
    owd_format::design::options::view(&parts.shared, &o.data).expect("the view")
}
