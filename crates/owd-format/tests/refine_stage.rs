//! The refine stage (spec 0034, part 2): the window optimiser as a stage of its own, after the
//! optimise stage. It starts from the optimise stage's line, weirs and pools, keeps its own result,
//! and leaves the optimise stage as it was. The volumes measure its line while it is switched on.
//!
//! Label: property

use std::sync::OnceLock;

use owd_core::geom::{Pt, linear};
use owd_core::synthetic::{RiverParams, SyntheticRiver, synthetic_river};
use owd_format::design::{AlignMethod, Role, Session, Stage, StageStatus};
use owd_format::geotiff::Dem;
use serde_json::{Value, json};

const UTM30: &str = r#","crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:EPSG::32630"}}"#;
const SHIFT: Pt = [500_000.0, 600_000.0];

fn shift(p: &Pt) -> Pt {
    [p[0] + SHIFT[0], p[1] + SHIFT[1]]
}

/// A 1.6 km river, one wave, its hill on the inside of the first bend.
fn params() -> RiverParams {
    RiverParams {
        length_m: 1600.0,
        wavelength_m: 1600.0,
        amplitude_m: 80.0,
        hill_at: [400.0, -40.0],
        hill_height_m: 10.0,
        hill_radius_m: 80.0,
        ..RiverParams::default()
    }
}

fn the_river() -> &'static SyntheticRiver {
    static RIVER: OnceLock<SyntheticRiver> = OnceLock::new();
    RIVER.get_or_init(|| synthetic_river(params()).unwrap())
}

fn terrain(xs: &[f64], ys: &[f64]) -> Vec<f64> {
    let r = the_river();
    xs.iter()
        .zip(ys)
        .map(|(&x, &y)| r.terrain(x - SHIFT[0], y - SHIFT[1]))
        .collect()
}

fn sized() -> Session {
    let r = the_river();
    let ring: Vec<Pt> = r.polygon.exterior.iter().map(shift).collect();
    let centre: Vec<Pt> = r.centreline.iter().map(shift).collect();
    let mut s = Session::new("Refine", "2026-11-28");
    s.import(&[
        (
            Role::Centreline,
            &format!(
                r#"{{"type":"LineString"{UTM30},"coordinates":{}}}"#,
                json!(centre)
            ),
        ),
        (
            Role::RiverPolygon,
            &format!(
                r#"{{"type":"Polygon"{UTM30},"coordinates":{}}}"#,
                json!([ring])
            ),
        ),
    ])
    .unwrap();
    s.set_rule_sets(&["pianc-wg141"], &[("se_quality", "B")])
        .unwrap();
    s.set_vessel("CEMT_IV", Some(2.5)).unwrap();
    s.run_stage(Stage::Sizing).unwrap();
    s.align(AlignMethod::RollingCircle, &Value::Null, None)
        .unwrap();
    s.set_dem(
        "dem.tif",
        b"dem",
        &Dem {
            width: 2,
            height: 2,
            data: vec![0.0; 4],
            geotransform: [1.0, 0.0, 0.0, 0.0, -1.0, 2.0],
            nodata: None,
            epsg: Some(32630),
        },
    );
    s.set_water_profile(&[[0.0, 0.0]]).unwrap();
    s
}

/// The weir search with a flood cost on one candidate site, then a coarse pool lattice.
fn weir_search() -> Value {
    json!({
        "candidate_sites_m": [800.0], "lifts_m": [0.5], "terminal_min_level_m": 0.5,
        "flood_cost_per_ha": 100.0, "length_weight": 2.0,
        "n_heading": 16, "pitch_m": 20.0, "cell_m": 5.0, "corridor_half_m": 180.0,
        "rake_half_m": 80.0, "rake_step_m": 5.0, "ds_step_m": 10.0,
    })
}

/// A coarse window optimiser: windows of at most 1 km, one pass, one polish spacing.
fn windows() -> Value {
    json!({
        "n_heading": 32, "pitch_m": 16.0, "cell_m": 4.0, "n_radii": 4,
        "search_rake_step_m": 4.0, "search_ds_m": 12.0, "second_pass": false,
        "polish_spacings_m": [150.0], "polish_station_m": 30.0,
        "max_expand": 200000, "threads": 2,
        "window_target_m": 800.0, "window_min_m": 500.0, "window_max_m": 1000.0,
    })
}

/// The design after the weir search: run once for the file.
fn optimised() -> Session {
    static S: OnceLock<Session> = OnceLock::new();
    S.get_or_init(|| {
        let mut s = sized();
        s.run_optimise(&weir_search(), Some(&terrain)).unwrap();
        s
    })
    .clone()
}

/// The design after the weir search and the refine stage: run once for the file.
fn refined() -> Session {
    static S: OnceLock<Session> = OnceLock::new();
    S.get_or_init(|| {
        let mut s = optimised();
        s.run_refine(&windows(), Some(&terrain)).unwrap();
        s
    })
    .clone()
}

fn pts(v: &Value) -> Vec<Pt> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()])
        .collect()
}

/// Check 1: after a weir search with a flood cost, the refine stage runs with no refusal, and the
/// optimise stage keeps its weirs, pools, settings and line, and stays fresh.
#[test]
fn refine_runs_after_a_weir_search_with_a_flood_cost_and_leaves_it_alone() {
    let before = optimised();
    let after = refined();
    assert_eq!(
        after.document()["stages"]["optimise"],
        before.document()["stages"]["optimise"]
    );
    assert_eq!(after.stage_status(Stage::Optimise), StageStatus::Fresh);
    assert_eq!(after.refine_status(), StageStatus::Fresh);
    assert!(after.refine_enabled());
    let opt = &after.document()["stages"]["optimise"];
    assert_eq!(opt["settings"]["flood_cost_per_ha"], json!(100.0));
    assert!(opt["results"]["cascade"]["flood"].is_object());
    assert_eq!(opt["results"]["design_line"]["method"], json!("lattice"));
    let r = &after.document()["stages"]["refine"];
    assert_eq!(r["settings"]["enabled"], json!(true));
    assert_eq!(r["settings"]["window_target_m"], json!(800.0));
    assert_eq!(r["results"]["design_line"]["method"], json!("windows"));
    assert!(r["results"]["design_line"]["details"]["windows"].is_array());
    assert_eq!(after.final_line().unwrap().method, "windows");
    // Saved and opened again, the record is valid and still fresh.
    let opened = Session::open(&after.to_text()).unwrap();
    assert_eq!(opened.validate(), Vec::<String>::new());
    assert_eq!(opened.refine_status(), StageStatus::Fresh);
}

/// Check 5: the weirs of the refined line stand where the optimise stage put them, to 0.1 m, and
/// its pools are the optimise stage's.
#[test]
fn the_weirs_stay_where_the_weir_search_put_them_and_the_pools_are_equal() {
    let s = refined();
    let opt = &s.document()["stages"]["optimise"]["results"];
    let baseline = pts(&opt["baseline"]["coordinates"]);
    let weirs: Vec<f64> = opt["cascade"]["weirs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["chainage_m"].as_f64().unwrap())
        .collect();
    assert!(!weirs.is_empty(), "the weir search chose a weir: {opt}");
    let r = &s.document()["stages"]["refine"]["results"];
    let line = pts(&r["design_line"]["line"]["coordinates"]);
    for w in &weirs {
        let p = linear::interpolate(&baseline, *w).unwrap();
        let on = linear::interpolate(&line, linear::project(&line, p)).unwrap();
        let (dx, dy) = (p[0] - on[0], p[1] - on[1]);
        let d = (dx * dx + dy * dy).sqrt();
        assert!(d < 0.1, "the weir at {w} m moved {d} m");
    }
    assert_eq!(r["pools"], opt["pools"]);
    let seams = r["design_line"]["details"]["seams"].as_array().unwrap();
    assert_eq!(
        seams.iter().filter(|x| x["kind"] == json!("weir")).count(),
        weirs.len(),
        "{seams:?}"
    );
}

/// Checks 2 and 3: the volumes measure the refined line; switched off, they go stale and measure
/// the optimise stage's line; switched on again with nothing else changed, the refine stage is
/// fresh at once and is not due.
#[test]
fn the_switch_moves_the_volumes_between_the_two_lines_and_keeps_the_refined_one() {
    let mut s = refined();
    s.run_volumes(&Value::Null, Some(&terrain)).unwrap();
    let vol = |s: &Session| s.document()["stages"]["volumes"]["results"]["id"].clone();
    assert_eq!(vol(&s), json!("windows"));
    assert_eq!(s.stage_status(Stage::Volumes), StageStatus::Fresh);

    s.set_refine_enabled(false).unwrap();
    assert!(!s.refine_enabled());
    assert_eq!(s.stage_status(Stage::Volumes), StageStatus::Stale);
    assert_eq!(s.refine_status(), StageStatus::Fresh);
    assert!(!s.refine_due());
    assert_eq!(s.final_line().unwrap().method, "lattice");
    s.run_volumes(&Value::Null, Some(&terrain)).unwrap();
    assert_eq!(vol(&s), json!("lattice"));
    // Off, the volumes hash as they did before the refine stage existed: the same as a design
    // that never had it.
    let mut never = optimised();
    never.run_volumes(&Value::Null, Some(&terrain)).unwrap();
    assert_eq!(
        s.document()["stages"]["volumes"]["depends_on"],
        never.document()["stages"]["volumes"]["depends_on"]
    );

    let kept = s.document()["stages"]["refine"]["results"].clone();
    s.set_refine_enabled(true).unwrap();
    assert_eq!(s.refine_status(), StageStatus::Fresh);
    assert!(!s.refine_due());
    assert_eq!(s.document()["stages"]["refine"]["results"], kept);
    assert_eq!(s.stage_status(Stage::Volumes), StageStatus::Stale);
    // `run` measures the refined line again, without running the refine stage.
    let ran = s.run_stale_with(Some(&terrain)).unwrap();
    assert_eq!(ran, vec![Stage::Volumes]);
    assert_eq!(s.document()["stages"]["refine"]["results"], kept);
    assert_eq!(vol(&s), json!("windows"));
}

/// Check 4: a new vessel makes the optimise stage, the refine stage and the volumes stale; the
/// volumes refuse to run on a refine stage that is switched on and stale.
#[test]
fn a_new_vessel_makes_refine_stale_with_the_stages_around_it() {
    let mut s = refined();
    s.run_volumes(&Value::Null, Some(&terrain)).unwrap();
    s.set_vessel("CEMT_Va", Some(2.5)).unwrap();
    assert_eq!(s.stage_status(Stage::Optimise), StageStatus::Stale);
    assert_eq!(s.refine_status(), StageStatus::Stale);
    assert_eq!(s.stage_status(Stage::Volumes), StageStatus::Stale);
    assert!(s.refine_due());
    // A stale refined line is never read.
    assert_ne!(s.final_line().unwrap().method, "windows");
}

/// A change of the refine stage's own settings makes it stale; the optimise stage stays fresh.
#[test]
fn its_own_settings_make_it_stale_and_leave_optimise_fresh() {
    let mut s = refined();
    s.set_refine_settings(&json!({"window_target_m": 900.0}))
        .unwrap();
    assert_eq!(s.refine_status(), StageStatus::Stale);
    assert_eq!(s.stage_status(Stage::Optimise), StageStatus::Fresh);
    // Refused by name, changing nothing.
    for (bad, says) in [
        (json!({"window_size": 3}), "no setting `window_size`"),
        (json!({"enabled": "yes"}), "`enabled`"),
        (json!({"adopt_threshold": 1.5}), "`adopt_threshold`"),
    ] {
        let mut u = s.clone();
        let e = u.set_refine_settings(&bad).unwrap_err().to_string();
        assert!(e.contains(says), "{bad}: {e}");
        assert_eq!(u.to_text(), s.to_text());
    }
}

/// The refine stage needs the optimise stage's result, fresh.
#[test]
fn refine_waits_for_the_optimise_stage() {
    let mut s = sized();
    let e = s
        .run_refine(&windows(), Some(&terrain))
        .unwrap_err()
        .to_string();
    assert!(e.contains("optimise"), "{e}");
    assert!(s.document()["stages"]["refine"].is_null() || !s.refine_enabled());
}

/// The optimise stage has no method any more: the window method is refused with the way to the
/// refine stage, and its settings never hold `method` or `windows`.
#[test]
fn the_optimise_stage_refuses_the_window_method_and_names_refine() {
    let s = sized();
    for bad in [
        json!({"method": "windows"}),
        json!({"windows": {"window_target_m": 1200.0}}),
    ] {
        let mut u = s.clone();
        let e = u.set_optimise_settings(&bad).unwrap_err().to_string();
        assert!(e.contains("use `owd refine`"), "{bad}: {e}");
        assert_eq!(u.to_text(), s.to_text());
    }
    let mut t = s.clone();
    t.set_optimise_settings(&json!({})).unwrap();
    let st = &t.document()["stages"]["optimise"]["settings"];
    assert!(st.get("method").is_none());
    assert!(st.get("windows").is_none());
}

/// With refine on, the locks stand on the refined line (spec 0050 on the line of spec 0034): the
/// line-up is made on it, with the same rules, `lock_on_straight` is measured on it, the water
/// steps at its locks and the map draws them there. Off, the optimise stage's line-up is read as
/// before.
#[test]
fn with_refine_on_the_locks_stand_on_the_refined_line() {
    let s = refined();
    let line = s.final_line().unwrap();
    assert_eq!(line.method, "windows");
    let len = line.line.length_m();
    let opt = &s.document()["stages"]["optimise"]["results"];
    let opt_len = linear::length(&pts(&opt["design_line"]["line"]["coordinates"]));
    assert!(
        (len - opt_len).abs() > 1e-3,
        "the case needs a refined line of its own length: {len} m against {opt_len} m"
    );
    let n_weirs = opt["cascade"]["weirs"].as_array().unwrap().len();
    assert!(n_weirs > 0, "the weir search chose a weir: {opt}");

    let l = s
        .stored_lineup(len)
        .expect("a line-up made on the refined line");
    assert!((l.line_length_m - len).abs() < 1e-6);
    assert_eq!(l.weirs.len(), n_weirs);
    for p in &l.weirs {
        // Each lock stands on the refined line, at its own chainage of it.
        let on = linear::interpolate(&line.line.0, p.lock.line_m).unwrap();
        let (dx, dy) = (on[0] - p.lock.at[0], on[1] - p.lock.at[1]);
        let d = (dx * dx + dy * dy).sqrt();
        assert!(
            d < 1e-6,
            "lock {} stands {d} m off the refined line",
            p.number
        );
    }
    // The checks are measured on the refined line, and each site that does not fit is named.
    let checks = l.checks();
    assert_eq!(line.checks["lock_on_straight"], checks["lock_on_straight"]);
    assert_eq!(line.checks["weir_in_river"], checks["weir_in_river"]);
    let warnings: Vec<&str> = line.sanity["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    for p in &l.weirs {
        if let Some(why) = p.warning() {
            assert!(
                warnings.iter().any(|w| w.ends_with(&why)),
                "{why}: {warnings:?}"
            );
        }
    }
    // The water stage steps the level at each lock of the refined line, and the map draws it there.
    assert_eq!(s.water_input().unwrap().locks, l.lock_steps());
    let m = s.map_structures().unwrap();
    assert_eq!(m.weirs.len(), n_weirs);
    for (w, p) in m.weirs.iter().zip(&l.weirs) {
        assert!((w.lock_chainage_m - p.lock.line_m).abs() < 1e-9);
    }
    // Saved and opened again, the record is valid and still fresh.
    let opened = Session::open(&s.to_text()).unwrap();
    assert_eq!(opened.validate(), Vec::<String>::new());
    assert_eq!(opened.stored_lineup(len), Some(l.clone()));

    // Off, the optimise stage's line-up is read, on its own line.
    let mut off = s.clone();
    off.set_refine_enabled(false).unwrap();
    let back = off.final_line().unwrap();
    assert_eq!(back.method, "lattice");
    let ol = off.stored_lineup(back.line.length_m()).unwrap();
    assert_eq!(ol, serde_json::from_value(opt["lineup"].clone()).unwrap());
    assert_eq!(off.water_input().unwrap().locks, ol.lock_steps());
    assert_eq!(
        back.checks["lock_on_straight"],
        ol.checks()["lock_on_straight"]
    );
}

/// The refine stage's errors on the design file `file` when it is opened, or why it cannot be
/// opened.
fn refine_errors(file: &Value) -> Vec<String> {
    match Session::open(&serde_json::to_string(file).unwrap()) {
        Ok(s) => s
            .validate()
            .into_iter()
            .filter(|e| e.starts_with("/stages/refine/results"))
            .collect(),
        Err(e) => vec![e.to_string()],
    }
}

/// The refine stage's line-up in the design file `file`, in its one option.
fn file_lineup(file: &mut Value) -> &mut Value {
    let options = file["options"].as_array_mut().unwrap();
    assert_eq!(options.len(), 1, "the case has one option");
    &mut options[0]["stages"]["refine"]["results"]["lineup"]
}

/// The refine stage's contract describes its lock line-up (`results.lineup`), as the engine
/// writes it: a refined design with a line-up is valid, and a line-up of the wrong shape is
/// refused.
#[test]
fn the_refine_schema_describes_the_lineup_and_refuses_a_malformed_one() {
    let schema: Value = serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../schema/stages/refine.1.schema.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let defs = &schema["$defs"];
    let lineup = &defs["RefineResult"]["properties"]["lineup"];
    assert!(
        lineup.to_string().contains("#/$defs/Lineup"),
        "RefineResult describes `lineup`: {lineup}"
    );
    for field in [
        "settings",
        "line_length_m",
        "river_checked",
        "cuts",
        "weirs",
    ] {
        assert!(
            defs["Lineup"]["required"]
                .as_array()
                .is_some_and(|r| r.contains(&json!(field))),
            "Lineup requires `{field}`: {}",
            defs["Lineup"]
        );
    }

    let mut file: Value = serde_json::from_str(&refined().to_text()).unwrap();
    let at = file_lineup(&mut file);
    assert!(at.is_object(), "the refined design has a line-up: {at}");
    assert_eq!(refine_errors(&file), Vec::<String>::new());

    let mut wrong_type = file.clone();
    file_lineup(&mut wrong_type)["weirs"] = json!("none");
    let mut missing = file.clone();
    file_lineup(&mut missing)
        .as_object_mut()
        .unwrap()
        .remove("line_length_m");
    let mut not_an_object = file.clone();
    *file_lineup(&mut not_an_object) = json!(42);
    for (case, bad) in [
        ("wrong type", wrong_type),
        ("missing field", missing),
        ("not an object", not_an_object),
    ] {
        assert!(
            !refine_errors(&bad).is_empty(),
            "a line-up with a {case} is refused"
        );
    }
}
