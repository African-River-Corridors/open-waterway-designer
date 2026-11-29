//! Refine the line in the app (spec 0034, the app part): the refine stage through the shell, which
//! the desktop app and the web app both call. It is off by default and never due then; switched on,
//! it is due before the volumes and runs as a stage of its own; it leaves the weir search alone; the
//! switch moves the volumes between the two lines and keeps the refined one.
//!
//! Label: property

use owd_shell::state::AppState;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn web(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/web")
        .join(name)
}

/// The web app's example with its DEM in memory, as "Open the example" gives it.
fn example() -> AppState {
    let path = web("river-example.owd");
    let text = std::fs::read_to_string(&path).unwrap();
    let dem = std::fs::read(web("river-dem.tif")).unwrap();
    AppState::open(&path, &text, Some(&dem)).unwrap()
}

/// Run one stage as the app does: a job on a copy of the design, then its end taken.
fn run(state: &mut AppState, stage: &str) {
    let (job, _control) = state.begin_run(stage, None).unwrap();
    let outcome = job.execute(&|_| {});
    state.finish_run(outcome).unwrap();
}

fn due(state: &AppState) -> Vec<String> {
    state.snapshot()["due"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

fn status(state: &AppState, stage: &str) -> String {
    let snap = state.snapshot();
    if stage == "refine" {
        return snap["refine_status"].as_str().unwrap().to_string();
    }
    snap["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == stage)
        .unwrap()["status"]
        .as_str()
        .unwrap()
        .to_string()
}

/// A coarse weir search with a flood cost on the example's six weir sites: quick in a test.
fn weir_search() -> Value {
    json!({
        "flood_cost_per_ha": 3000.0,
        "n_heading": 16, "pitch_m": 20.0, "cell_m": 5.0, "corridor_half_m": 180.0,
        "rake_half_m": 80.0, "rake_step_m": 5.0, "ds_step_m": 10.0,
    })
}

/// A coarse window optimiser: short windows, one pass, one polish spacing.
fn windows() -> Value {
    json!({
        "n_heading": 16, "pitch_m": 20.0, "cell_m": 5.0, "n_radii": 3,
        "search_rake_step_m": 5.0, "search_ds_m": 15.0, "second_pass": false,
        "polish_spacings_m": [150.0], "polish_station_m": 30.0,
        "max_expand": 50000, "max_states": 200000,
        "window_target_m": 1000.0, "window_min_m": 600.0, "window_max_m": 1500.0,
    })
}

#[test]
fn refine_is_off_by_default_and_never_due() {
    let state = example();
    let snap = state.snapshot();
    assert_eq!(snap["refine_status"], "not_run");
    assert!(!due(&state).contains(&"refine".to_string()));
    assert_eq!(state.map_geometry().unwrap()["weir_step_line"], Value::Null);
}

#[test]
fn a_bad_refine_setting_is_refused_by_name_and_changes_nothing() {
    let mut state = example();
    let before = state.snapshot()["document"].clone();
    let e = state
        .set_refine_settings(&json!({"window_size": 3}))
        .unwrap_err();
    assert!(e.contains("no setting `window_size`"), "{e}");
    assert_eq!(state.snapshot()["document"], before);
    // `refine` is a stage the app may run; a made-up name is not.
    assert!(state.begin_run("polish", None).is_err());
}

#[test]
fn switched_on_it_runs_as_its_own_stage_and_the_switch_moves_the_volumes() {
    let mut state = example();
    state.set_optimise_settings(&weir_search()).unwrap();
    run(&mut state, "optimise");
    run(&mut state, "volumes");
    assert_eq!(status(&state, "optimise"), "fresh");
    let weir_search_doc = state.snapshot()["document"]["stages"]["optimise"].clone();
    let lattice_volumes = state.snapshot()["document"]["stages"]["volumes"]["results"].clone();
    assert!(due(&state).is_empty(), "{:?}", due(&state));

    // Switch it on: not run yet, due before the volumes; the volumes wait for it.
    let mut on = windows();
    on["enabled"] = json!(true);
    state.set_refine_settings(&on).unwrap();
    assert_eq!(status(&state, "refine"), "not_run");
    assert_eq!(due(&state), ["refine", "volumes"]);

    // Run it alone (spec 0034, check 1): no refusal, and the weir search is as it was and fresh.
    run(&mut state, "refine");
    assert_eq!(status(&state, "refine"), "fresh");
    assert_eq!(status(&state, "optimise"), "fresh");
    assert_eq!(
        state.snapshot()["document"]["stages"]["optimise"],
        weir_search_doc
    );
    assert_eq!(due(&state), ["volumes"]);
    run(&mut state, "volumes");
    assert!(due(&state).is_empty());
    // The map draws the refined line, and step 4's line beside it for the "Weir step line" tick.
    let map = state.map_geometry().unwrap();
    assert_eq!(map["options"][0]["method"], "windows");
    assert_eq!(map["weir_step_line"]["type"], "LineString");

    // Off (check 2): the volumes go out of date and measure step 4's line again; the result is kept.
    state
        .set_refine_settings(&json!({"enabled": false}))
        .unwrap();
    assert_eq!(status(&state, "refine"), "fresh");
    assert_eq!(due(&state), ["volumes"]);
    run(&mut state, "volumes");
    assert_eq!(
        state.snapshot()["document"]["stages"]["volumes"]["results"],
        lattice_volumes
    );
    assert_eq!(state.map_geometry().unwrap()["weir_step_line"], Value::Null);

    // On again with nothing else changed (check 3): up to date at once, never due.
    state
        .set_refine_settings(&json!({"enabled": true}))
        .unwrap();
    assert_eq!(status(&state, "refine"), "fresh");
    assert_eq!(due(&state), ["volumes"]);

    // A new vessel (check 4): the line, the weirs, the refine stage and the volumes go out of date.
    let vessel = state.snapshot()["document"]["stages"]["sizing"]["settings"]["vessel_standard_id"]
        .as_str()
        .unwrap()
        .to_string();
    state.set_vessel(&vessel, Some(2.6)).unwrap();
    for stage in ["alignment", "optimise", "refine", "volumes"] {
        assert_eq!(status(&state, stage), "stale", "{stage}");
    }
}
