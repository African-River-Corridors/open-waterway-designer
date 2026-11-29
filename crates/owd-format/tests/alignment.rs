//! The alignment stage on the synthetic river (given in UTM 30N, shifted into the zone): the design
//! line equals the core called directly, a failed R_min is recorded, an upstream stale stage is
//! refused, and a second method replaces the first: one design line per run (spec 0017).
//!
//! Label: property

use owd_core::alignment::rolling_circle::rolling_circle;
use owd_core::alignment::route::{self, GridParams, RouteParams};
use owd_core::geom::{Geometry, Polygon, Pt};
use owd_core::synthetic::{RiverParams, synthetic_river};
use owd_format::design::{AlignMethod, DesignError, Role, Session, Stage, StageStatus};
use serde_json::{Value, json};

mod common;

const UTM30: &str = r#","crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:EPSG::32630"}}"#;
const SHIFT: Pt = [500_000.0, 600_000.0];

fn shift(p: &Pt) -> Pt {
    [p[0] + SHIFT[0], p[1] + SHIFT[1]]
}

fn line_text(pts: &[Pt]) -> String {
    format!(
        r#"{{"type":"LineString"{UTM30},"coordinates":{}}}"#,
        json!(pts)
    )
}

fn design(centreline: &[Pt], vessel: &str) -> Session {
    let river = synthetic_river(RiverParams::default()).unwrap();
    let ring: Vec<Pt> = river.polygon.exterior.iter().map(shift).collect();
    let polygon = format!(
        r#"{{"type":"Polygon"{UTM30},"coordinates":{}}}"#,
        json!([ring])
    );
    let mut s = Session::new("River", "2026-10-16");
    s.import(&[
        (Role::Centreline, &line_text(centreline)),
        (Role::RiverPolygon, &polygon),
    ])
    .unwrap();
    s.set_rule_sets(&["pianc-wg141"], &[("se_quality", "B")])
        .unwrap();
    s.set_vessel(vessel, Some(2.5)).unwrap();
    s.run_stage(Stage::Sizing).unwrap();
    s
}

fn river_line() -> Vec<Pt> {
    synthetic_river(RiverParams::default())
        .unwrap()
        .centreline
        .iter()
        .map(shift)
        .collect()
}

/// The one design line, made by `method`.
fn option<'a>(s: &'a Session, method: &str) -> &'a Value {
    let line = &s.document()["stages"]["alignment"]["results"];
    assert_eq!(line["method"], method, "the design line's method");
    line
}

fn coords(o: &Value) -> Vec<Pt> {
    o["line"]["coordinates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()])
        .collect()
}

#[test]
fn the_rolling_circle_option_equals_rolling_circle_called_directly() {
    let line = river_line();
    let mut s = design(&line, "CEMT_IV");
    // Without water: today's rolling circle (the water-aware one is in tests/water_aware.rs).
    s.align(
        AlignMethod::RollingCircle,
        &json!({"use_water": false}),
        None,
    )
    .unwrap();
    let r_min = s.document()["stages"]["sizing"]["results"]["min_bend_radius_m"]
        .as_f64()
        .unwrap();
    let direct = rolling_circle(
        &Geometry::LineString(line),
        r_min,
        10.0,
        2,
        &["left".into(), "right".into()],
        None,
        None,
    )
    .unwrap();
    let o = option(&s, "rolling_circle");
    assert_eq!(coords(o), direct.centreline);
    assert_eq!(o["checks"]["radius_ok"], direct.radius_ok);
    assert_eq!(
        o["checks"]["measured_min_radius_m"],
        json!(direct.measured_min_radius_m)
    );
    assert_eq!(
        o["checks"]["radius_check_chord_m"],
        json!(direct.radius_check_chord_m)
    );
    assert_eq!(o["checks"]["r_min_m"], json!(r_min));
    assert_eq!(s.stage_status(Stage::Alignment), StageStatus::Fresh);
    assert!(s.validate().is_empty(), "{:?}", s.validate());
    assert_eq!(Session::open(&s.to_text()).unwrap().to_text(), s.to_text());
}

#[test]
fn an_option_that_fails_r_min_carries_radius_ok_false_in_the_document() {
    // A zigzag the circle cannot straighten. Without water: since #126 the water-aware ladder's
    // fairway fit (a corridor solve) straightens it.
    let zig: Vec<Pt> = (0..=60)
        .map(|i| {
            [
                500_000.0 + 50.0 * f64::from(i),
                600_000.0 + if i % 2 == 0 { 8.0 } else { -8.0 },
            ]
        })
        .collect();
    let mut s = design(&zig, "CEMT_Va");
    s.align(
        AlignMethod::RollingCircle,
        &json!({"use_water": false}),
        None,
    )
    .unwrap();
    let c = &option(&s, "rolling_circle")["checks"];
    assert_eq!(c["radius_ok"], false);
    assert!(c["measured_min_radius_m"].as_f64().unwrap() < 0.98 * c["r_min_m"].as_f64().unwrap());
    assert!(c["radius_check_chord_m"].as_f64().unwrap() > 0.0);
}

#[test]
fn align_with_a_stale_or_missing_sizing_is_refused_and_names_sizing() {
    let mut s = design(&river_line(), "CEMT_IV");
    s.set_rule_sets(&["pianc-wg141"], &[("se_quality", "B")])
        .unwrap();
    s.set_vessel("CEMT_Va", Some(2.5)).unwrap();
    assert_eq!(
        s.align(AlignMethod::RollingCircle, &Value::Null, None)
            .unwrap_err(),
        DesignError::StaleUpstream {
            stage: Stage::Alignment,
            run_first: Stage::Sizing
        }
    );
    let mut empty = Session::new("x", "2026-10-16");
    empty
        .import(&[(Role::Centreline, &line_text(&river_line()))])
        .unwrap();
    let e = empty
        .align(AlignMethod::RollingCircle, &Value::Null, None)
        .unwrap_err()
        .to_string();
    assert!(e.contains("sizing") && e.contains("not been run"), "{e}");
}

#[test]
fn a_second_method_replaces_the_design_line_and_the_reroute_starts_from_the_river() {
    let river = synthetic_river(RiverParams::default()).unwrap();
    let terrain = |xs: &[f64], ys: &[f64]| -> Vec<f64> {
        xs.iter()
            .zip(ys)
            .map(|(&x, &y)| river.terrain(x - SHIFT[0], y - SHIFT[1]))
            .collect()
    };
    let mut s = design(&river_line(), "CEMT_IV");
    s.align(AlignMethod::RollingCircle, &Value::Null, None)
        .unwrap();
    let wl0 = river.water_level(0.0);
    s.set_water_fall(wl0, 0.0).unwrap();
    let reroute = json!({"corridor_sweep_m": [40.0, 80.0]});
    s.align(AlignMethod::Reroute, &reroute, Some(&terrain))
        .unwrap();
    assert!(s.document().get("options").is_none(), "no list of options");
    assert_eq!(
        s.document()["stages"]["alignment"]["settings"]["method"],
        "reroute"
    );

    // The re-route equals optimise_route called directly, from the river centreline.
    let rolled = river_line();
    let shape = &s.document()["stages"]["sizing"]["results"];
    let (r_min, depth) = (
        shape["min_bend_radius_m"].as_f64().unwrap(),
        shape["design_depth_m"].as_f64().unwrap(),
    );
    let ring: Vec<Pt> = river.polygon.exterior.iter().map(shift).collect();
    let poly = [Polygon {
        exterior: ring,
        holes: vec![],
    }];
    let grid = route::build_cost_grid(
        &rolled,
        &terrain,
        &poly,
        &|_| wl0 - depth,
        &GridParams {
            bottom_width: shape["bottom_width_straight_m"].as_f64().unwrap(),
            depth,
            side_slope: 3.0,
            corridor_half: 80.0,
            station_step: 100.0,
            offset_step: 10.0,
            transect_step: 2.0,
            daylight_m: None,
        },
    )
    .unwrap();
    let direct = route::optimise_route(
        &grid,
        &RouteParams {
            r_min,
            wet_weight: 1.0,
            dry_weight: 1.0,
            corridor_sweep: vec![40.0, 80.0],
            check_chord_m: None,
            fairness_weight: 0.0,
        },
    )
    .unwrap();
    let o = option(&s, "reroute");
    assert_eq!(coords(o), direct.line);
    assert_eq!(o["checks"]["radius_ok"], direct.radius_ok);
    assert_eq!(
        o["checks"]["measured_min_radius_m"],
        json!(direct.measured_min_radius_m)
    );
    assert_eq!(
        o["checks"]["radius_check_chord_m"],
        json!(direct.radius_check_chord_m)
    );

    // The rolling circle again, with another step: it replaces the re-route's line, and the
    // re-route's settings stay stored for the next time it is the method.
    s.align(AlignMethod::RollingCircle, &json!({"step_m": 20.0}), None)
        .unwrap();
    assert_eq!(option(&s, "rolling_circle")["settings"]["step_m"], 20.0);
    assert_eq!(
        s.document()["stages"]["alignment"]["settings"]["reroute"]["corridor_sweep_m"],
        json!([40.0, 80.0])
    );
    // A stage run runs the stored method.
    s.run_stage(Stage::Alignment).unwrap();
    assert_eq!(option(&s, "rolling_circle")["settings"]["step_m"], 20.0);
}

#[test]
fn the_reroute_says_what_it_needs() {
    let mut s = design(&river_line(), "CEMT_IV");
    let none = |_: &[f64], _: &[f64]| vec![];
    let e = s
        .align(AlignMethod::Reroute, &Value::Null, None)
        .unwrap_err()
        .to_string();
    assert!(e.contains("terrain"), "{e}");
    let e = s
        .align(AlignMethod::Reroute, &Value::Null, Some(&none))
        .unwrap_err()
        .to_string();
    assert!(e.contains("water level"), "{e}");
}

#[test]
fn a_stage_run_runs_the_rolling_circle_and_a_new_vessel_makes_it_stale_then_run_reruns_both() {
    let mut s = design(&river_line(), "CEMT_IV");
    s.run_stage(Stage::Alignment).unwrap();
    assert_eq!(
        s.document()["stages"]["alignment"]["results"]["method"],
        "rolling_circle"
    );
    // A new vessel makes alignment stale; sizing first, then run reruns it.
    s.set_rule_sets(&["pianc-wg141"], &[("se_quality", "B")])
        .unwrap();
    s.set_vessel("CEMT_Va", Some(2.5)).unwrap();
    assert_eq!(s.stage_status(Stage::Alignment), StageStatus::Stale);
    assert_eq!(
        s.run_stale_with(None).unwrap(),
        vec![Stage::Sizing, Stage::Alignment]
    );
    assert_eq!(s.stage_status(Stage::Alignment), StageStatus::Fresh);
}

#[test]
fn the_reroute_fairness_weight_is_a_stage_setting_and_the_schema_knows_it() {
    // Spec 0005 Q9 (#99). Label: property.
    let river = synthetic_river(RiverParams::default()).unwrap();
    let terrain = |xs: &[f64], ys: &[f64]| -> Vec<f64> {
        xs.iter()
            .zip(ys)
            .map(|(&x, &y)| river.terrain(x - SHIFT[0], y - SHIFT[1]))
            .collect()
    };
    let mut s = design(&river_line(), "CEMT_IV");
    s.align(AlignMethod::RollingCircle, &Value::Null, None)
        .unwrap();
    s.set_water_fall(river.water_level(0.0), 0.0).unwrap();
    // The default is 0 and is recorded with the option's settings.
    s.align(
        AlignMethod::Reroute,
        &json!({"corridor_sweep_m": [40.0]}),
        Some(&terrain),
    )
    .unwrap();
    let plain = option(&s, "reroute").clone();
    assert_eq!(plain["settings"]["fairness_weight"], 0.0);
    // A weight reaches the re-route (the option records it).
    let weighted = json!({"corridor_sweep_m": [40.0], "fairness_weight": 5.0e4});
    s.align(AlignMethod::Reroute, &weighted, Some(&terrain))
        .unwrap();
    assert_eq!(option(&s, "reroute")["settings"]["fairness_weight"], 5.0e4);
    // A negative weight is refused, by the stage and by the schema.
    let bad = json!({"fairness_weight": -1.0});
    let e = s
        .align(AlignMethod::Reroute, &bad, Some(&terrain))
        .unwrap_err();
    assert!(format!("{e}").contains("fairness_weight"), "{e}");
    let mut doc = s.document().clone();
    doc["stages"]["alignment"]["settings"] = json!({"reroute": {"fairness_weight": -1.0}});
    let schema = owd_format::design::schema::schema();
    let errors = owd_format::design::schema::validate(&schema, &common::one_option_file(&doc));
    assert!(
        errors.iter().any(|m| m.contains("fairness_weight")),
        "{errors:?}"
    );
}

/// Every alignment method the code can store is one the published schema accepts, so a design saved
/// by any method opens again. The river-following line (OPT-4) once saved `river_following`, which the
/// schema refused: the next command on that design stopped with "not one of the allowed values".
#[test]
fn every_alignment_method_is_in_the_schema() {
    use AlignMethod::*;
    let all = [RollingCircle, Reroute, Centreline, Given, RiverFollowing];
    // A new method fails to compile here until it is listed above, and then fails below until the
    // schema lists it too.
    for m in &all {
        match m {
            RollingCircle | Reroute | Centreline | Given | RiverFollowing => {}
        }
    }
    let schema = owd_format::design::schema::schema();
    let allowed = schema
        .pointer("/$defs/alignment_stage/properties/settings/properties/method/enum")
        .and_then(Value::as_array)
        .expect("the schema lists the alignment methods");
    for m in all {
        let v = serde_json::to_value(m).unwrap();
        assert!(
            allowed.contains(&v),
            "the schema does not list the method {v}"
        );
    }
}
