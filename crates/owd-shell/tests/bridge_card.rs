//! A bridge on the map: its card gives the deck level and, when the design has pools,
//! the clearance from the pool water to the underside of the deck; a road tagged `bridge=yes` that
//! crosses the river makes a bridge with its deck level from the ground at the road's ends.
//!
//! The design is a straight river 3000 m long and 600 m wide in UTM 30N, heading east, on ground
//! that rises 1 m in 100 m to the north (10 m on the river's middle line). Synthetic data only.
//!
//! Label: property

use owd_format::design::features::FeatureInput;
use owd_format::design::{AlignMethod, Role, Session, Stage};
use owd_format::geotiff::Dem;
use owd_shell::state::AppState;
use serde_json::{Value, json};
use std::path::Path;

const UTM30: &str = r#","crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:EPSG::32630"}}"#;
const X0: f64 = 500_000.0;
const Y0: f64 = 600_000.0;

fn design() -> String {
    let centre: Vec<[f64; 2]> = (0..=30).map(|i| [X0 + 100.0 * i as f64, Y0]).collect();
    let ring = [
        [X0 - 100.0, Y0 - 300.0],
        [X0 + 3100.0, Y0 - 300.0],
        [X0 + 3100.0, Y0 + 300.0],
        [X0 - 100.0, Y0 + 300.0],
        [X0 - 100.0, Y0 - 300.0],
    ];
    let line = format!(
        r#"{{"type":"LineString"{UTM30},"coordinates":{}}}"#,
        json!(centre)
    );
    let poly = format!(
        r#"{{"type":"Polygon"{UTM30},"coordinates":{}}}"#,
        json!([ring])
    );
    let mut s = Session::new("Bridges", "2026-11-27");
    s.import(&[(Role::Centreline, &line), (Role::RiverPolygon, &poly)])
        .unwrap();
    s.set_rule_sets(&["pianc-wg141"], &[("se_quality", "B")])
        .unwrap();
    s.set_vessel("CEMT_IV", Some(2.5)).unwrap();
    s.run_stage(Stage::Sizing).unwrap();
    s.align(AlignMethod::Centreline, &json!({}), None).unwrap();
    s.to_text()
}

/// The ground: a plane, 10 m on the river's middle line, rising 1 m in 100 m to the north.
fn dem() -> Vec<u8> {
    let (cell, left, top, w, h) = (20.0, X0 - 400.0, Y0 + 800.0, 200, 80);
    let data = (0..h)
        .flat_map(|r| {
            (0..w).map(move |_| {
                let y = top - cell * (r as f64 + 0.5);
                10.0 + 0.01 * (y - Y0)
            })
        })
        .collect();
    owd_format::design::dem_source::write_geotiff(&Dem {
        width: w,
        height: h,
        data,
        geotransform: [cell, 0.0, left, 0.0, -cell, top],
        nodata: None,
        epsg: Some(32630),
    })
    .unwrap()
}

const UTM_FILE: &str = r#""crs":{"type":"name","properties":{"name":"EPSG:32630"}}"#;

fn shell(pools: bool) -> AppState {
    let path = Path::new("/nonexistent/bridges/design.owd");
    let mut s = AppState::open(path, &design(), None).unwrap();
    s.load_dem(
        Path::new("/nonexistent/bridges/dem.tif"),
        dem(),
        "2026-11-27",
    )
    .unwrap();
    if pools {
        s.set_water_pools("chainage_m,level_m\n0,8\n1000,10\n2000,12\n")
            .unwrap();
    }
    let places = format!(
        r#"{{"type":"FeatureCollection",{UTM_FILE},"features":[
        {{"type":"Feature","properties":{{"name":"Weir Lane Bridge","kind":"bridge","deck_level_m":12,"length_m":640,"width_m":8,"bearing_deg":0}},"geometry":{{"type":"Point","coordinates":[{},{}]}}}},
        {{"type":"Feature","properties":{{"name":"Pump House","kind":"intake"}},"geometry":{{"type":"Point","coordinates":[{},{}]}}}}]}}"#,
        X0 + 500.0,
        Y0,
        X0 + 600.0,
        Y0 + 350.0
    );
    s.load_features(
        FeatureInput::PointsOfInterest,
        Path::new("/nonexistent/bridges/places.geojson"),
        places.as_bytes(),
    )
    .unwrap();
    let roads = format!(
        r#"{{"type":"FeatureCollection",{UTM_FILE},"features":[
        {{"type":"Feature","properties":{{"highway":"secondary","name":"Mill Road","bridge":"yes"}},"geometry":{{"type":"LineString","coordinates":[[{x},{a}],[{x},{b}]]}}}},
        {{"type":"Feature","properties":{{"highway":"track"}},"geometry":{{"type":"LineString","coordinates":[[{x0},{c}],[{x1},{c}]]}}}}]}}"#,
        x = X0 + 1500.0,
        a = Y0 - 320.0,
        b = Y0 + 320.0,
        x0 = X0,
        x1 = X0 + 900.0,
        c = Y0 + 450.0,
    );
    s.load_features(
        FeatureInput::Roads,
        Path::new("/nonexistent/bridges/roads.geojson"),
        roads.as_bytes(),
    )
    .unwrap();
    s
}

fn close(v: &Value, want: f64) -> bool {
    v.as_f64().is_some_and(|x| (x - want).abs() < 1e-3)
}

#[test]
fn a_bridge_place_card_gives_its_deck_level_and_its_clearance_over_the_pool() {
    let s = shell(true);
    let card = s
        .feature_card(FeatureInput::PointsOfInterest, 0, None)
        .unwrap();
    let b = &card["bridge"];
    assert!(close(&b["deck_level_m"], 12.0), "{b}");
    assert_eq!(b["deck_from"], "the places file");
    // Pool 1 stands at 8 m at 500 m; the underside is 12 - 1.5 = 10.5 m.
    assert_eq!(b["pool"], 1);
    assert!(close(&b["water_level_m"], 8.0), "{b}");
    assert!(close(&b["underside_m"], 10.5), "{b}");
    assert!(close(&b["clearance_m"], 2.5), "{b}");
    // Another kind of place has no bridge block.
    let other = s
        .feature_card(FeatureInput::PointsOfInterest, 1, None)
        .unwrap();
    assert!(other.get("bridge").is_none(), "{other}");
}

#[test]
fn with_no_pools_a_bridge_has_its_deck_level_and_no_clearance() {
    let s = shell(false);
    let card = s
        .feature_card(FeatureInput::PointsOfInterest, 0, None)
        .unwrap();
    let b = &card["bridge"];
    assert!(close(&b["deck_level_m"], 12.0), "{b}");
    assert!(b["clearance_m"].is_null(), "{b}");
    assert!(b["pool"].is_null(), "{b}");
}

#[test]
fn a_bridge_road_across_the_river_is_a_bridge_on_the_map_and_on_its_card() {
    let s = shell(true);
    let list = s.road_bridges();
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1, "{list:?}");
    let b = &list[0];
    assert_eq!(b["fid"], 0);
    assert_eq!(b["name"], "Mill Road");
    // The ends are on 6.8 m and 13.2 m of ground: the deck at their mean.
    assert!(close(&b["deck_level_m"], 10.0), "{b}");
    assert!(close(&b["length_m"], 640.0), "{b}");
    assert_eq!(b["line"].as_array().unwrap().len(), 2);

    let card = s.feature_card(FeatureInput::Roads, 0, None).unwrap();
    let c = &card["bridge"];
    assert_eq!(c["deck_from"], "the ground at the road's two ends");
    assert!(close(&c["deck_level_m"], 10.0), "{c}");
    // At 1500 m the water is pool 2 at 10 m: the underside, 8.5 m, is under it.
    assert_eq!(c["pool"], 2);
    assert!(close(&c["clearance_m"], -1.5), "{c}");
    // A road that is no bridge has no bridge block.
    let track = s.feature_card(FeatureInput::Roads, 1, None).unwrap();
    assert!(track.get("bridge").is_none(), "{track}");
}
