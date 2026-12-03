//! Running options from the command line (spec 0033 section 6, task B4; spec 0028 checks 5 and
//! 10): `owd run --option`, `owd run` over every due option, `owd status` per option, and the
//! `owd option` commands. A failing option stops the run and is named.
//!
//! The web example is the run. An option is made due by a change to its own volumes settings, so
//! only its volumes stage runs again.
//!
//! Label: example

use owd_format::design::Session;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_owd"))
        .args(args)
        .output()
        .expect("owd runs")
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn code(o: &Output) -> i32 {
    o.status.code().expect("exited normally")
}

fn json_of(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", out(o)))
}

fn web() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/web")
}

/// The web example in its own folder with options "A", "B" and "C", all fresh; A is active. Each
/// option named in `wider` has its volumes station spacing widened, so its volumes are due; each
/// named in `broken` has a volumes setting no version knows, so its run fails.
fn design(name: &str, wider: &[&str], broken: &[&str]) -> String {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("owd-run-options-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(web().join("river-dem.tif"), d.join("river-dem.tif")).unwrap();
    let mut s =
        Session::open(&std::fs::read_to_string(web().join("river-example.owd")).unwrap()).unwrap();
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
    let doc = d.join("design.owd");
    std::fs::write(&doc, f.to_string()).unwrap();
    doc.to_str().unwrap().to_string()
}

/// `owd status --json`'s options, as `{name: volumes status}`.
fn volumes_by_option(doc: &str) -> Value {
    let st = json_of(&run(&["status", doc, "--json"]));
    let mut m = serde_json::Map::new();
    for o in st["options"].as_array().expect("status lists the options") {
        m.insert(
            o["name"].as_str().unwrap().into(),
            o["stages"]["volumes"].clone(),
        );
    }
    Value::Object(m)
}

/// Spec 0028, check 10: `owd run --option B` runs only B, by name or by id.
#[test]
fn run_option_b_runs_only_b() {
    let doc = design("only-b", &["A", "B", "C"], &[]);
    let o = run(&["run", &doc, "--option", "B", "--json"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let r = json_of(&o);
    assert_eq!(r["ok"], true);
    assert_eq!(r["ran"], json!(["volumes"]));
    assert_eq!(r["options"].as_array().unwrap().len(), 1);
    assert_eq!(r["options"][0]["name"], "B");
    assert_eq!(
        volumes_by_option(&doc),
        json!({"A": "stale", "B": "fresh", "C": "stale"})
    );
    // By id, and the active option is still A.
    let c_id = json_of(&run(&["option", "list", &doc, "--json"]))["options"][2]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let o = run(&["run", &doc, "--option", &c_id]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert_eq!(
        volumes_by_option(&doc),
        json!({"A": "stale", "B": "fresh", "C": "fresh"})
    );
    let saved = Session::open(&std::fs::read_to_string(&doc).unwrap()).unwrap();
    assert_eq!(saved.option_name(saved.active_option()), Some("A"));
}

/// Spec 0028, check 5: with no `--option`, every due option runs, one after the other, in file
/// order. An option that is not due does not run.
#[test]
fn run_with_no_option_runs_every_due_option_in_file_order() {
    let doc = design("all", &["A", "C"], &[]);
    let o = run(&["run", &doc]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let text = out(&o);
    let a = text.find("A: ran: volumes").expect(&text);
    let c = text.find("C: ran: volumes").expect(&text);
    assert!(a < c, "{text}");
    assert!(!text.contains("B: ran"), "{text}");
    assert_eq!(
        volumes_by_option(&doc),
        json!({"A": "fresh", "B": "fresh", "C": "fresh"})
    );
    let again = json_of(&run(&["run", &doc, "--json"]));
    assert_eq!(again["options"], json!([]));
}

/// A failing option stops the run and is named. The option before it keeps what ran; the one
/// after it does not run.
#[test]
fn a_failing_option_stops_the_run_and_is_named() {
    let doc = design("fails", &["A", "C"], &["B"]);
    let o = run(&["run", &doc]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    let e = err(&o);
    assert!(e.contains("option \"B\""), "{e}");
    assert!(e.contains("no_such_setting"), "{e}");
    assert!(out(&o).contains("A: ran: volumes"), "{}", out(&o));
    assert_eq!(
        volumes_by_option(&doc),
        json!({"A": "fresh", "B": "stale", "C": "stale"})
    );
    // Run alone, B is named the same way.
    let o = run(&["run", &doc, "--option", "B"]);
    assert_eq!(code(&o), 2);
    assert!(err(&o).contains("option \"B\""), "{}", err(&o));
}

#[test]
fn run_refuses_an_unknown_option_with_the_names_listed() {
    let doc = design("unknown", &[], &[]);
    let o = run(&["run", &doc, "--option", "D"]);
    assert_eq!(code(&o), 2);
    assert!(err(&o).contains("A, B, C"), "{}", err(&o));
}

/// `owd status` shows each option's stages, and `--option` narrows it to one.
#[test]
fn status_shows_each_option() {
    let doc = design("status", &["B"], &[]);
    let o = run(&["status", &doc]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let text = out(&o);
    for line in [
        "option A (active)",
        "option B",
        "option C",
        "volumes: stale",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    let st = json_of(&run(&["status", &doc, "--json"]));
    let names: Vec<&str> = st["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["A", "B", "C"]);
    assert_eq!(st["options"][0]["active"], true);
    assert_eq!(st["options"][1]["stale"], json!(["volumes"]));
    // The top-level stages stay the active option's.
    assert_eq!(st["stages"]["volumes"], "fresh");
    let b = json_of(&run(&["status", &doc, "--option", "B", "--json"]));
    assert_eq!(b["stages"]["volumes"], "stale");
    assert_eq!(b["options"].as_array().unwrap().len(), 1);
    let o = run(&["status", &doc, "--option", "D"]);
    assert_eq!(code(&o), 2);
}

/// `owd option`: list, new, copy, rename, activate, prefer and delete, but never the last one.
#[test]
fn the_option_commands_manage_the_options() {
    let doc = design("commands", &[], &[]);
    let names = |doc: &str| -> Vec<String> {
        json_of(&run(&["option", "list", doc, "--json"]))["options"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["name"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(names(&doc), ["A", "B", "C"]);
    let list = out(&run(&["option", "list", &doc]));
    assert!(list.contains("A") && list.contains("active"), "{list}");

    let o = run(&["option", "new", &doc, "D"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let o = run(&["option", "copy", &doc, "B", "E"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let o = run(&["option", "rename", &doc, "E", "Copy of B"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert_eq!(names(&doc), ["A", "B", "C", "D", "Copy of B"]);
    let o = run(&["option", "new", &doc, "A"]);
    assert_eq!(code(&o), 2, "a second option named A");

    assert_eq!(code(&run(&["option", "activate", &doc, "B"])), 0);
    assert_eq!(code(&run(&["option", "prefer", &doc, "C"])), 0);
    let l = json_of(&run(&["option", "list", &doc, "--json"]));
    assert_eq!(l["options"][1]["active"], true);
    assert_eq!(l["options"][2]["preferred"], true);
    assert_eq!(code(&run(&["option", "prefer", &doc, "--none"])), 0);
    let l = json_of(&run(&["option", "list", &doc, "--json"]));
    assert!(
        l["options"]
            .as_array()
            .unwrap()
            .iter()
            .all(|o| o["preferred"] == false)
    );

    for n in ["A", "B", "C", "D"] {
        let o = run(&["option", "delete", &doc, n]);
        assert_eq!(code(&o), 0, "{n}: {}", err(&o));
    }
    let o = run(&["option", "delete", &doc, "Copy of B"]);
    assert_eq!(code(&o), 2);
    assert!(err(&o).contains("last option"), "{}", err(&o));
    assert_eq!(names(&doc), ["Copy of B"]);
}
