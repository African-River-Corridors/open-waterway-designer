//! Older files are refused on the command line (spec 0033 section 5, design round 5 answer 1; spec
//! 0028 check 1): `owd status` on a format 0.4 file fails in one plain line that names its format,
//! says there is no upgrade, and leaves the file as it was.
//!
//! The fixtures are `owd-format`'s `tests/data/format-0.4-*.owd`. Task B10 removes them.
//!
//! Label: property

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn an_older_file_is_refused_in_one_plain_line_and_left_as_it_was() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("owd-old-files-refused");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let text = std::fs::read_to_string(
        root().join("crates/owd-format/tests/data/format-0.4-rolling-circle.owd"),
    )
    .unwrap();
    let file = dir.join("old.owd");
    std::fs::write(&file, &text).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_owd"))
        .args(["status", file.to_str().unwrap()])
        .output()
        .expect("owd runs");
    assert_ne!(o.status.code(), Some(0));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains("format 0.4") && err.contains("0.6") && err.contains("no upgrade"),
        "{err}"
    );
    assert_eq!(err.trim().lines().count(), 1, "{err}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
}
