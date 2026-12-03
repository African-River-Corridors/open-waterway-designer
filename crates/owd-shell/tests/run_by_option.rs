//! The shell runs by option id (spec 0033 task B4; spec 0028 checks 5 and 10): Run on one option,
//! Run all options over every due one, and a failing option that stops the run and is named. The
//! shell and `owd run --option` leave the same document.
//!
//! The web example is the run. An option is made due by a change to its own volumes settings, so
//! only its volumes stage runs again.
//!
//! Label: property

use owd_format::design::Session;
use owd_shell::state::AppState;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn web(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/web")
        .join(name)
}

/// A fresh folder under the system's temporary folder, removed at the end of the test.
struct Dir(PathBuf);
impl Dir {
    fn new(tag: &str) -> Dir {
        let p =
            std::env::temp_dir().join(format!("owd-run-by-option-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::copy(web("river-dem.tif"), p.join("river-dem.tif")).unwrap();
        Dir(p)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The web example with options "A", "B" and "C"; A is active. Each option in `wider` has its
/// volumes due; each in `broken` has a volumes setting no version knows, so its run fails.
fn text(wider: &[&str], broken: &[&str]) -> String {
    let mut s = Session::open(&std::fs::read_to_string(web("river-example.owd")).unwrap()).unwrap();
    let a = s.active_option().to_string();
    s.rename_option(&a, "A").unwrap();
    s.new_option("B", None).unwrap();
    s.new_option("C", None).unwrap();
    let mut f: Value = serde_json::from_str(&s.to_text()).unwrap();
    for o in f["options"].as_array_mut().unwrap() {
        let n = o["name"].as_str().unwrap().to_string();
        let v = &mut o["stages"]["volumes"]["settings"];
        if wider.contains(&n.as_str()) {
            v["station_m"] = json!(50.0);
        }
        if broken.contains(&n.as_str()) {
            v["no_such_setting"] = json!(1.0);
        }
    }
    f.to_string()
}

fn shell(dir: &Dir, text: &str) -> AppState {
    let dem = std::fs::read(web("river-dem.tif")).unwrap();
    AppState::open(&dir.0.join("d.owd"), text, Some(&dem)).unwrap()
}

fn id_of(s: &Session, name: &str) -> String {
    s.options().into_iter().find(|o| o.name == name).unwrap().id
}

/// `{name: due stages}` of the design the shell would save.
fn due(state: &mut AppState, dir: &Dir) -> Value {
    let s = Session::open(&state.save_text_for(&dir.0.join("d.owd"))).unwrap();
    let mut m = serde_json::Map::new();
    for o in s.options() {
        let d: Vec<&str> = s
            .option_due_stages(&o.id)
            .unwrap()
            .iter()
            .map(|st| st.name())
            .collect();
        m.insert(o.name.clone(), json!(d));
    }
    Value::Object(m)
}

/// Spec 0028, check 10, in the shell: Run on option B, by its id, runs only B, and leaves the
/// document `owd run --option B` leaves.
#[test]
fn run_option_by_id_runs_only_that_option_as_the_command_line_does() {
    let dir = Dir::new("one");
    let t = text(&["A", "B"], &[]);
    let mut state = shell(&dir, &t);
    let b = id_of(&Session::open(&t).unwrap(), "B");
    assert_eq!(state.run_option(&b), Ok(vec!["volumes"]));
    assert!(state.is_dirty());
    assert_eq!(state.snapshot()["active_option"]["name"], "A");
    assert_eq!(
        due(&mut state, &dir),
        json!({"A": ["volumes"], "B": [], "C": []})
    );
    let from_shell = state.save_text_for(&dir.0.join("d.owd"));

    let doc = dir.0.join("d.owd");
    std::fs::write(&doc, &t).unwrap();
    let doc = doc.to_string_lossy().to_string();
    if owd_cli::commands::run(&doc, Some(&b), &None, true).is_err() {
        panic!("`owd run --option` failed");
    }
    let from_cli = std::fs::read_to_string(&doc).unwrap();
    let parse = |t: &str| serde_json::from_str::<Value>(t).unwrap();
    assert_eq!(parse(&from_shell), parse(&from_cli));
}

/// Spec 0028, check 5, in the shell: Run all options runs every due option, one after the other.
#[test]
fn run_all_options_runs_every_due_option_in_file_order() {
    let dir = Dir::new("all");
    let t = text(&["A", "C"], &[]);
    let mut state = shell(&dir, &t);
    let ran = state.run_all_options().unwrap();
    let names: Vec<&str> = ran
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["A", "C"]);
    assert_eq!(ran[0]["ran"], json!(["volumes"]));
    assert_eq!(due(&mut state, &dir), json!({"A": [], "B": [], "C": []}));
    assert_eq!(state.snapshot()["active_option"]["name"], "A");
}

/// A failing option stops Run all and is named; what ran before it is kept.
#[test]
fn a_failing_option_stops_run_all_and_is_named() {
    let dir = Dir::new("fails");
    let t = text(&["A", "C"], &["B"]);
    let mut state = shell(&dir, &t);
    let e = state.run_all_options().unwrap_err();
    assert!(e.contains("option \"B\""), "{e}");
    assert!(state.is_dirty());
    assert_eq!(
        due(&mut state, &dir),
        json!({"A": [], "B": ["volumes"], "C": ["volumes"]})
    );
    let e = state.run_option("B").unwrap_err();
    assert!(e.contains("option \"B\""), "{e}");
}
