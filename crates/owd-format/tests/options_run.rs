//! Running options (spec 0033 task B4; spec 0028 checks 5 and 10): the status of each option, one
//! option run by its id or name, every due option run in file order, and a failing option that
//! stops the run and is named.
//!
//! The web example is the run. An option is made due by a change to its own volumes settings, so
//! only its volumes stage runs again.
//!
//! Label: property

use owd_format::design::terrain::dem_sampler;
use owd_format::design::{Session, Stage, StageStatus};
use owd_format::geotiff;
use owd_format::types::TerrainSampler;
use serde_json::{Value, json};
use std::path::PathBuf;

fn web() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/web")
}

fn dem() -> geotiff::Dem {
    geotiff::read_bytes(&std::fs::read(web().join("river-dem.tif")).unwrap()).unwrap()
}

/// The example with options "A" (the first, renamed), "B" and "C", all fresh; A is active.
fn three_options() -> Session {
    let mut s =
        Session::open(&std::fs::read_to_string(web().join("river-example.owd")).unwrap()).unwrap();
    let a = s.active_option().to_string();
    s.rename_option(&a, "A").unwrap();
    s.new_option("B", None).unwrap();
    s.new_option("C", None).unwrap();
    s
}

/// The design with each named option's stored volumes settings changed by `edit`, as a hand edit
/// of the file would: that option's volumes go out of date, and no other option's.
fn edit_volumes(s: &Session, names: &[&str], edit: impl Fn(&mut Value)) -> Session {
    let mut f: Value = serde_json::from_str(&s.to_text()).unwrap();
    for o in f["options"].as_array_mut().unwrap() {
        if names.contains(&o["name"].as_str().unwrap()) {
            edit(&mut o["stages"]["volumes"]["settings"]);
        }
    }
    Session::open(&f.to_string()).unwrap()
}

/// A wider station spacing: the volumes run again, quickly.
fn wider(v: &mut Value) {
    v["station_m"] = json!(50.0);
}

fn id_of(s: &Session, name: &str) -> String {
    s.options().into_iter().find(|o| o.name == name).unwrap().id
}

fn volumes_of(s: &Session, name: &str) -> StageStatus {
    let st = s.option_status(name).unwrap();
    st.stages
        .into_iter()
        .find(|(stage, _)| *stage == Stage::Volumes)
        .unwrap()
        .1
}

#[test]
fn each_options_status_is_read_without_making_it_active() {
    let s = edit_volumes(&three_options(), &["B"], wider);
    let active = s.active_option().to_string();
    assert_eq!(volumes_of(&s, "A"), StageStatus::Fresh);
    assert_eq!(volumes_of(&s, "B"), StageStatus::Stale);
    // By id as well as by name.
    assert_eq!(volumes_of(&s, &id_of(&s, "B")), StageStatus::Stale);
    assert_eq!(volumes_of(&s, "C"), StageStatus::Fresh);
    assert_eq!(s.active_option(), active);
    assert_eq!(s.due_options(), [id_of(&s, "B")]);
    assert_eq!(s.option_due_stages("B").unwrap(), [Stage::Volumes]);
    assert!(s.option_due_stages("A").unwrap().is_empty());
    assert!(s.option_status("nowhere").is_err());
}

/// Spec 0028, check 5: run all options: both run, one after the other. An option that is not due
/// does not run.
#[test]
fn run_all_runs_every_due_option_one_after_the_other_in_file_order() {
    let grid = dem();
    let t = dem_sampler(&grid, Some(32630)).unwrap();
    let mut s = edit_volumes(&three_options(), &["A", "C"], wider);
    let active = s.active_option().to_string();
    let run = s.run_options_with(Some(&t as TerrainSampler));
    assert!(run.failed.is_none(), "{:?}", run.failed);
    let names: Vec<&str> = run.ran.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["A", "C"]);
    for r in &run.ran {
        assert_eq!(r.ran, [Stage::Volumes], "{}", r.name);
    }
    for o in ["A", "B", "C"] {
        assert_eq!(volumes_of(&s, o), StageStatus::Fresh, "{o}");
    }
    assert!(s.due_options().is_empty());
    // Running moves no choice: the active option is the one it was.
    assert_eq!(s.active_option(), active);
    // And a second run has nothing to do.
    assert!(
        s.run_options_with(Some(&t as TerrainSampler))
            .ran
            .is_empty()
    );
}

/// Spec 0028, check 10, in the session: running option B runs only B.
#[test]
fn running_one_option_runs_only_that_option() {
    let grid = dem();
    let t = dem_sampler(&grid, Some(32630)).unwrap();
    let mut s = edit_volumes(&three_options(), &["A", "B"], wider);
    let active = s.active_option().to_string();
    let r = s.run_option_with("B", Some(&t as TerrainSampler)).unwrap();
    assert_eq!(
        (r.name.as_str(), r.ran.as_slice()),
        ("B", &[Stage::Volumes][..])
    );
    assert_eq!(r.id, id_of(&s, "B"));
    assert_eq!(volumes_of(&s, "B"), StageStatus::Fresh);
    assert_eq!(volumes_of(&s, "A"), StageStatus::Stale);
    assert_eq!(s.active_option(), active);
    // The active option runs by its id too, and the saved file keeps both runs.
    s.run_option_with(&active, Some(&t as TerrainSampler))
        .unwrap();
    let back = Session::open(&s.to_text()).unwrap();
    assert!(back.due_options().is_empty());
    assert_eq!(back.active_option(), active);
}

#[test]
fn an_unknown_option_is_refused_with_the_names_listed() {
    let mut s = three_options();
    let e = s.run_option_with("D", None).unwrap_err();
    let m = e.to_string();
    assert!(m.contains("\"D\"") && m.contains("A, B, C"), "{m}");
}

/// A failing option stops the run and is named. What ran before it is kept; the failing option
/// is left as it was; the options after it do not run.
#[test]
fn a_failing_option_stops_the_run_and_is_named() {
    let grid = dem();
    let t = dem_sampler(&grid, Some(32630)).unwrap();
    let s = edit_volumes(&three_options(), &["A", "C"], wider);
    let mut s = edit_volumes(&s, &["B"], |v| v["no_such_setting"] = json!(1.0));
    let b_before = s.option_status("B").unwrap();
    let run = s.run_options_with(Some(&t as TerrainSampler));
    let names: Vec<&str> = run.ran.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["A"]);
    let failed = run.failed.expect("option B fails");
    assert_eq!(
        (failed.name.as_str(), failed.id.clone()),
        ("B", id_of(&s, "B"))
    );
    let m = failed.to_string();
    assert!(m.starts_with("option \"B\""), "{m}");
    assert!(m.contains("no_such_setting"), "{m}");
    assert_eq!(volumes_of(&s, "A"), StageStatus::Fresh);
    assert_eq!(s.option_status("B").unwrap(), b_before);
    assert_eq!(volumes_of(&s, "C"), StageStatus::Stale);
    // One option run alone names it the same way.
    let e = s
        .run_option_with("B", Some(&t as TerrainSampler))
        .unwrap_err();
    assert!(e.to_string().starts_with("option \"B\""), "{e}");
}

/// A failing option is left as it was, even when a stage ran before the one that failed: its
/// alignment runs, its volumes fail, and the alignment it made is not kept.
#[test]
fn a_failing_option_keeps_no_stage_that_ran_before_the_failure() {
    let grid = dem();
    let t = dem_sampler(&grid, Some(32630)).unwrap();
    let mut f: Value = serde_json::from_str(&three_options().to_text()).unwrap();
    for o in f["options"].as_array_mut().unwrap() {
        if o["name"] == "B" {
            o["stages"]["alignment"]["settings"]["rolling_circle"]["step_m"] = json!(20.0);
            o["stages"]["volumes"]["settings"]["no_such_setting"] = json!(1.0);
        }
    }
    let mut s = Session::open(&f.to_string()).unwrap();
    let b_before = s.option_status("B").unwrap();
    assert!(
        s.option_due_stages("B")
            .unwrap()
            .contains(&Stage::Alignment)
    );
    let text_before: Value = serde_json::from_str(&s.to_text()).unwrap();
    let e = s
        .run_option_with("B", Some(&t as TerrainSampler))
        .unwrap_err();
    assert!(e.to_string().contains("no_such_setting"), "{e}");
    assert_eq!(s.option_status("B").unwrap(), b_before);
    let text_after: Value = serde_json::from_str(&s.to_text()).unwrap();
    assert_eq!(
        text_after, text_before,
        "the failing option is left as it was"
    );
}
