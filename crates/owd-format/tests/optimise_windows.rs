//! The window optimiser (OPT-5) on the `optimise_pools` example, run as the refine stage after the
//! optimise stage (spec 0034): settings off by default, refused in plain words when wrong, and when
//! run a design line made window by window that holds R_min, does not cross itself, is never dearer
//! than the optimise stage's line it started from, records every window, and keeps the optimise
//! stage's pools, its weirs as seams.
//!
//! Label: property

use std::sync::OnceLock;

use owd_core::geom::Pt;
use owd_core::synthetic::{RiverParams, SyntheticRiver, synthetic_river};
use owd_format::design::refine::WindowSettings;
use owd_format::design::{AlignMethod, Role, Session, Stage, StageStatus};
use owd_format::geotiff::Dem;
use serde_json::{Value, json};

const UTM30: &str = r#","crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:EPSG::32630"}}"#;
const SHIFT: Pt = [500_000.0, 600_000.0];

fn shift(p: &Pt) -> Pt {
    [p[0] + SHIFT[0], p[1] + SHIFT[1]]
}

fn params() -> RiverParams {
    RiverParams {
        length_m: 3000.0,
        wavelength_m: 2400.0,
        amplitude_m: 120.0,
        hill_at: [1500.0, -60.0],
        hill_height_m: 10.0,
        hill_radius_m: 80.0,
        ..RiverParams::default()
    }
}

/// The river of the pull-request run: 1.6 km, one wave, its hill on the inside of the first bend.
fn short_params() -> RiverParams {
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

/// The synthetic river, built once for the file rather than on each call for the terrain.
fn the_river() -> &'static SyntheticRiver {
    static RIVER: OnceLock<SyntheticRiver> = OnceLock::new();
    RIVER.get_or_init(|| synthetic_river(params()).unwrap())
}

fn terrain(xs: &[f64], ys: &[f64]) -> Vec<f64> {
    terrain_of(the_river(), xs, ys)
}

/// The short river's ground, its river made once (the search reads the ground many times).
fn short_terrain(xs: &[f64], ys: &[f64]) -> Vec<f64> {
    static RIVER: OnceLock<SyntheticRiver> = OnceLock::new();
    terrain_of(
        RIVER.get_or_init(|| synthetic_river(short_params()).unwrap()),
        xs,
        ys,
    )
}

fn terrain_of(r: &SyntheticRiver, xs: &[f64], ys: &[f64]) -> Vec<f64> {
    xs.iter()
        .zip(ys)
        .map(|(&x, &y)| r.terrain(x - SHIFT[0], y - SHIFT[1]))
        .collect()
}

fn design() -> Session {
    design_of(params())
}

fn design_of(p: RiverParams) -> Session {
    let r = synthetic_river(p).unwrap();
    let ring: Vec<Pt> = r.polygon.exterior.iter().map(shift).collect();
    let centre: Vec<Pt> = r.centreline.iter().map(shift).collect();
    let mut s = Session::new("Windows", "2026-11-26");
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

/// A coarse window optimiser, so the test runs in seconds in a debug build. No time limit on a
/// window: the expansion cap bounds the search, so a loaded machine cannot change the result (a
/// 600 s limit made a window time out in one of the two runs, and the runs then differed).
fn coarse() -> Value {
    json!({
        "n_heading": 32, "pitch_m": 16.0, "cell_m": 4.0, "n_radii": 6,
        "search_rake_step_m": 4.0, "search_ds_m": 12.0,
        "polish_spacings_m": [150.0, 300.0], "polish_station_m": 30.0,
        "max_expand": 400000, "threads": 2,
        "window_target_m": 1200.0, "window_min_m": 700.0,
    })
}

/// A coarse pool lattice with the length weight the window optimiser shares: the optimise stage the
/// refine stage starts from. `sites` are candidate weir chainages (none: no weirs).
fn lattice(sites: &[f64]) -> Value {
    let mut v = json!({
        "length_weight": 2.0, "lifts_m": [0.5], "terminal_min_level_m": 0.5,
        "n_heading": 16, "pitch_m": 20.0, "cell_m": 5.0, "corridor_half_m": 180.0,
        "rake_half_m": 80.0, "rake_step_m": 5.0, "ds_step_m": 10.0,
    });
    if !sites.is_empty() {
        v["candidate_sites_m"] = json!(sites);
    }
    v
}

/// The optimise stage's line, the one the refine stage starts from.
fn optimised_line(s: &Session) -> Vec<Pt> {
    pts(&s.document()["stages"]["optimise"]["results"]["design_line"]["line"]["coordinates"])
}

fn pts(v: &Value) -> Vec<Pt> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()])
        .collect()
}

/// The pull-request twin of the run below: a 1.6 km river in windows of at most 1 km on a coarser
/// lattice (one pass, one polish spacing), run once. The stage stores a line that holds R_min, has no
/// short straight between opposite curves, does not cross itself and is never dearer. No time limit
/// on a window, as in `coarse`: the expansion cap bounds the search.
fn pr_sized() -> Value {
    json!({
        "n_heading": 32, "pitch_m": 16.0, "cell_m": 4.0, "n_radii": 4,
        "search_rake_step_m": 4.0, "search_ds_m": 12.0, "second_pass": false,
        "polish_spacings_m": [150.0], "polish_station_m": 30.0,
        "max_expand": 200000, "threads": 2,
        "window_target_m": 800.0, "window_min_m": 500.0, "window_max_m": 1000.0,
    })
}

#[test]
fn on_a_short_river_the_window_method_holds_the_four_guarantees() {
    let mut s = design_of(short_params());
    s.run_optimise(&lattice(&[]), Some(&short_terrain)).unwrap();
    let start = optimised_line(&s);
    s.run_refine(&pr_sized(), Some(&short_terrain)).unwrap();
    assert_eq!(s.refine_status(), StageStatus::Fresh);
    let res = &s.document()["stages"]["refine"]["results"];
    let line = &res["design_line"];
    assert_eq!(line["method"], json!("windows"));
    let (c, d) = (&line["checks"], &line["details"]);
    let windows = d["windows"].as_array().unwrap();
    assert!(windows.len() >= 2, "{d}");
    assert_eq!(c["radius_ok"], json!(true), "{c}");
    assert_eq!(c["min_straight"]["short"], json!([]), "{c}");
    assert_eq!(c["no_self_crossing"]["ok"], json!(true), "{c}");
    let t = &d["totals"];
    let (a, b) = (
        t["start"]["cost"].as_f64().unwrap(),
        t["result"]["cost"].as_f64().unwrap(),
    );
    assert!(b <= a * 1.005, "{a} -> {b}");
    let got: Vec<Pt> = line["line"]["coordinates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()])
        .collect();
    assert!(dist(got[0], start[0]) < 1e-6);
    assert!(dist(got[got.len() - 1], start[start.len() - 1]) < 1e-6);
    let opened = Session::open(&s.to_text()).unwrap();
    assert_eq!(opened.validate(), Vec::<String>::new());
}

#[test]
fn the_refine_stage_is_off_by_default_and_its_settings_are_checked() {
    let s = design();
    assert!(!s.refine_enabled());
    let mut t = s.clone();
    t.set_refine_settings(&json!({})).unwrap();
    assert!(!t.refine_enabled());
    // Every window setting is written, and the switch.
    t.set_refine_settings(&json!({"window_target_m": 1200.0}))
        .unwrap();
    let st = &t.document()["stages"]["refine"]["settings"];
    assert_eq!(st["enabled"], json!(false));
    assert_eq!(st["window_target_m"], json!(1200.0));
    assert_eq!(st["n_heading"], json!(64));
    assert_eq!(WindowSettings::default().window_max_m, 2500.0);
    // The optimise stage's settings never hold them.
    assert!(
        t.document()["stages"]["optimise"]["settings"]
            .get("windows")
            .is_none()
    );
    // Refused by name, in plain words, changing nothing.
    for (bad, says) in [
        (json!({"window_size": 3}), "no setting `window_size`"),
        (json!({"n_heading": "many"}), "wrong kind"),
        (json!({"window_target_m": 3000.0}), "window_min_m"),
        (json!({"stay_in_river": "maybe"}), "`stay_in_river`"),
        (json!({"adopt_threshold": 1.5}), "`adopt_threshold`"),
    ] {
        let mut u = s.clone();
        let e = u.set_refine_settings(&bad).unwrap_err().to_string();
        assert!(e.contains(says), "{bad}: {e}");
        assert_eq!(u.to_text(), s.to_text());
    }
}

#[test]
fn the_window_method_makes_a_line_that_holds_r_min_and_is_never_dearer() {
    let mut s = design();
    s.run_optimise(&lattice(&[]), Some(&terrain)).unwrap();
    let start = optimised_line(&s);
    s.run_refine(&coarse(), Some(&terrain)).unwrap();
    assert_eq!(s.refine_status(), StageStatus::Fresh);
    assert_eq!(s.stage_status(Stage::Optimise), StageStatus::Fresh);
    let doc = s.document().clone();
    let res = &doc["stages"]["refine"]["results"];
    let line = &res["design_line"];
    assert_eq!(line["method"], json!("windows"));
    assert_eq!(s.final_line().unwrap().method, "windows");
    let d = &line["details"];
    // Every window recorded with a reason, its seams and its numbers.
    let windows = d["windows"].as_array().unwrap();
    assert!(windows.len() >= 2, "{d}");
    for w in windows {
        assert!(w["reason"].is_string() && w["adopted"].is_string(), "{w}");
        assert!(w["full_start"]["cost"].is_number(), "{w}");
        assert!(w["start_seam"]["kind"].is_string());
    }
    assert!(windows.iter().any(|w| w["pass"] == json!(2)));
    // R_min, no loop, never dearer end to end.
    assert_eq!(
        line["checks"]["radius_ok"],
        json!(true),
        "{}",
        line["checks"]
    );
    assert_eq!(line["checks"]["no_self_crossing"]["ok"], json!(true));
    let t = &d["totals"];
    let (a, b) = (
        t["start"]["cost"].as_f64().unwrap(),
        t["result"]["cost"].as_f64().unwrap(),
    );
    assert!(b <= a * 1.005, "{a} -> {b}");
    // The ends of the line are the starting line's.
    let got: Vec<Pt> = line["line"]["coordinates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()])
        .collect();
    assert!(dist(got[0], start[0]) < 1e-6);
    assert!(dist(got[got.len() - 1], start[start.len() - 1]) < 1e-6);
    // Saved and opened again: the schema takes every value the stage stored.
    let opened = Session::open(&s.to_text()).unwrap();
    assert_eq!(opened.validate(), Vec::<String>::new());
    // The volumes stage reads it.
    s.run_volumes(&Value::Null, Some(&terrain)).unwrap();
    assert_eq!(
        s.document()["stages"]["volumes"]["results"]["id"],
        json!("windows")
    );
    // Run again: the same document.
    let mut again = design();
    again.run_optimise(&lattice(&[]), Some(&terrain)).unwrap();
    again.run_refine(&coarse(), Some(&terrain)).unwrap();
    let strip = |d: &Value| {
        let mut d = d["stages"]["refine"]["results"]["design_line"]["details"].clone();
        d["seconds"] = Value::Null;
        for w in d["windows"].as_array_mut().unwrap() {
            w["seconds"] = Value::Null;
        }
        d
    };
    assert_eq!(strip(again.document()), strip(&doc));
}

#[test]
fn the_window_method_keeps_the_pools_of_a_fresh_lattice_run_and_its_weirs_are_seams() {
    let mut s = design();
    s.run_optimise(&lattice(&[1500.0]), Some(&terrain)).unwrap();
    let before = s.document()["stages"]["optimise"].clone();
    let baseline = pts(&before["results"]["baseline"]["coordinates"]);
    let start = optimised_line(&s);
    // The weirs on the line the refine stage starts from.
    let weirs: Vec<f64> = before["results"]["cascade"]["weirs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["chainage_m"].as_f64().unwrap())
        .map(|c| owd_core::geom::linear::interpolate(&baseline, c).unwrap())
        .map(|p| owd_core::geom::linear::project(&start, p))
        .collect();
    assert!(!weirs.is_empty());
    s.run_refine(&coarse(), Some(&terrain)).unwrap();
    // The optimise stage is as it was; the refine stage holds its pools.
    assert_eq!(s.document()["stages"]["optimise"], before);
    let after = &s.document()["stages"]["refine"]["results"];
    assert_eq!(after["pools"], before["results"]["pools"]);
    let seams = after["design_line"]["details"]["seams"].as_array().unwrap();
    for w in &weirs {
        assert!(
            seams
                .iter()
                .any(|s| s["kind"] == json!("weir")
                    && (s["at_m"].as_f64().unwrap() - w).abs() < 1e-6),
            "weir at {w} not a seam: {seams:?}"
        );
    }
}

fn dist(a: Pt, b: Pt) -> f64 {
    ((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])).sqrt()
}
