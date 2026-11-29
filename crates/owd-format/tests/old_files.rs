//! Older files are refused (spec 0033 section 5, design round 5 answer 1; spec 0028 check 1).
//!
//! Format 0.6 opens no older file, and there is no upgrade: an older design is rebuilt by hand in
//! 0.6. Each file in `tests/data` was written by an older OWD (0.3 as the number 3, 0.4, and one
//! from before spec 0005). Each is refused in one plain line that names its format, and opening it
//! changes nothing. Task B10 removes these files with the old reader.
//!
//! Label: property

use owd_format::design::{DesignError, Session};
use serde_json::Value;
use std::path::PathBuf;

const OLD: &[&str] = &[
    "format-0.3-example.owd",
    "format-0.3-two-lines.owd",
    "format-0.4-lattice-only.owd",
    "format-0.4-reversed.owd",
    "format-0.4-rolling-circle.owd",
    "format-0.4-stale-volumes.owd",
    "pre-0005.owd",
];

#[test]
fn every_older_file_is_refused_in_one_plain_line_that_names_its_format() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    for name in OLD {
        let text = std::fs::read_to_string(dir.join(name)).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        let format = match &v["format_version"] {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let Err(DesignError::Input(m)) = Session::open(&text) else {
            panic!("{name} opened")
        };
        assert!(m.contains(&format!("format {format}")), "{name}: {m}");
        assert!(m.contains("0.6") && m.contains("no upgrade"), "{name}: {m}");
        assert!(!m.contains('\n'), "{name}: {m}");
    }
}

/// The web example as a format 0.5 file, as the last 0.5 engine wrote it: refused the same way.
#[test]
fn a_format_0_5_file_is_refused() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/web/river-example.owd");
    let f: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let parts = owd_format::design::options::read_file(&f).unwrap();
    let mut old = owd_format::design::options::view(&parts.shared, &parts.options[0].data).unwrap();
    old["format_version"] = "0.5".into();
    let Err(DesignError::Input(m)) = Session::open(&old.to_string()) else {
        panic!("a 0.5 file opened")
    };
    assert!(m.contains("format 0.5") && m.contains("no upgrade"), "{m}");
}
