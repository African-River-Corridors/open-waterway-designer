//! `--option` on `owd draw`, `owd report` and `owd trace` picks the option (spec 0033 section 6,
//! task B5; spec 0028). With no `--option`, the drawings and the report show the preferred option,
//! else the active one; the trace reads the active one. An unknown name is refused, with the
//! option names listed.
//!
//! The web example is the design. Option B is a copy of option A with its own volumes station
//! spacing, run, so its long section and its quantities differ from A's and both stay fresh. The
//! reference for "B's drawings" is the same design with B made active.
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
    assert_eq!(code(o), 0, "{}", err(o));
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", out(o)))
}

fn web() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/web")
}

fn ok(o: Output) {
    assert_eq!(code(&o), 0, "{}", err(&o));
}

/// The web example in its own folder, with options "A" (active) and "B". `edit` changes B's part
/// of the file. Returns the folder and the design's path.
fn two_options(name: &str, edit: impl Fn(&mut Value)) -> (PathBuf, String) {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("owd-option-outputs-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(web().join("river-dem.tif"), d.join("river-dem.tif")).unwrap();
    let mut s =
        Session::open(&std::fs::read_to_string(web().join("river-example.owd")).unwrap()).unwrap();
    let a = s.active_option().to_string();
    s.rename_option(&a, "A").unwrap();
    s.new_option("B", None).unwrap();
    let mut f: Value = serde_json::from_str(&s.to_text()).unwrap();
    let b = f["options"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|o| o["name"] == "B")
        .unwrap();
    edit(b);
    let doc = d.join("design.owd");
    std::fs::write(&doc, f.to_string()).unwrap();
    (d, doc.to_str().unwrap().to_string())
}

/// Two options, both fresh, B preferred: B's volumes walk every 50 m, so its long section and its
/// quantities are its own. Also returns the same design with B active, for B's own outputs.
fn b_preferred(name: &str) -> (String, String) {
    let (d, doc) = two_options(name, |b| {
        b["stages"]["volumes"]["settings"]["station_m"] = json!(50.0);
    });
    ok(run(&["run", &doc, "--option", "B"]));
    ok(run(&["option", "prefer", &doc, "B"]));
    let b_active = d.join("b-active.owd");
    let b_active = b_active.to_str().unwrap().to_string();
    ok(run(&["option", "activate", &doc, "B", "-o", &b_active]));
    (doc, b_active)
}

/// The long section's drawing documents of `doc`, with `extra` flags.
fn long_section(doc: &str, extra: &[&str]) -> Value {
    let mut args = vec!["draw", doc, "--document", "--sheets", "ls"];
    args.extend_from_slice(extra);
    json_of(&run(&args))
}

#[test]
fn draw_shows_the_preferred_option() {
    let (doc, b_active) = b_preferred("draw");
    let b = long_section(&b_active, &[]);
    assert_eq!(
        long_section(&doc, &[]),
        b,
        "no --option draws the preferred option, B"
    );
    assert_eq!(long_section(&doc, &["--option", "B"]), b);
    let a = long_section(&doc, &["--option", "A"]);
    assert_ne!(a, b, "A's long section is its own");
    // with none preferred, the active one
    ok(run(&["option", "prefer", &doc, "--none"]));
    assert_eq!(long_section(&doc, &[]), a);
}

/// The quantity schedule of `doc` as HTML, with `extra` flags.
fn quantities(doc: &str, name: &str, extra: &[&str]) -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("owd-option-outputs-q-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    let dir = dir.to_str().unwrap();
    let mut args = vec![
        "report",
        doc,
        "--kind",
        "quantities",
        "--format",
        "html",
        "--date",
        "2026-01-01",
        "-o",
        dir,
    ];
    args.extend_from_slice(extra);
    ok(run(&args));
    let file = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|x| x == "html"))
        .expect("the report is written");
    std::fs::read_to_string(file).unwrap()
}

#[test]
fn report_shows_the_preferred_option() {
    let (doc, b_active) = b_preferred("report");
    let b = quantities(&b_active, "b", &[]);
    assert_eq!(
        quantities(&doc, "default", &[]),
        b,
        "no --option reports on the preferred option, B"
    );
    assert_eq!(quantities(&doc, "named", &["--option", "B"]), b);
    let a = quantities(&doc, "a", &["--option", "A"]);
    assert_ne!(a, b, "A's quantities are its own");
    ok(run(&["option", "prefer", &doc, "--none"]));
    assert_eq!(quantities(&doc, "none", &[]), a);
}

#[test]
fn trace_reads_the_active_option_even_when_another_is_preferred() {
    let (_, doc) = two_options("trace", |b| {
        b["stages"]["sizing"]["settings"]["vessel_standard_id"] = json!("CEMT-Va");
    });
    ok(run(&["option", "prefer", &doc, "B"]));
    let t = json_of(&run(&["trace", &doc, "--json"]));
    assert_eq!(t["vessel"], "CEMT-IV", "the active option, A");
    let t = json_of(&run(&["trace", &doc, "--option", "B", "--json"]));
    assert_eq!(t["vessel"], "CEMT-Va", "--option B reads B");
    let t = json_of(&run(&["trace", &doc, "--option", "A", "--json"]));
    assert_eq!(t["vessel"], "CEMT-IV");
}

#[test]
fn an_unknown_option_is_refused_with_the_names_listed() {
    let (d, doc) = two_options("unknown", |_| {});
    let out_dir = d.join("out");
    let out_dir = out_dir.to_str().unwrap();
    for args in [
        vec!["draw", &doc, "--document", "--option", "D"],
        vec!["report", &doc, "--option", "D", "-o", out_dir],
        vec!["trace", &doc, "--option", "D"],
    ] {
        let o = run(&args);
        assert_eq!(code(&o), 2, "{args:?}: {}", err(&o));
        let e = err(&o);
        assert!(
            e.contains("\"D\"") && e.contains("A, B"),
            "{args:?} names the options: {e}"
        );
    }
}
