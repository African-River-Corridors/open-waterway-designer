//! Roads as an input, and the bridges they make: a roads file recorded by reference like
//! the buildings; a road tagged `bridge=yes` that crosses the river polygon makes a bridge, its deck
//! level read from the ground at the road's two ends; the clearance from the pool water to the
//! underside of a deck. Synthetic data only.
//!
//! The design is a straight river 3000 m long and 600 m wide in UTM 30N, heading east, with three
//! pools: 8 m from 0 m, 10 m from 1000 m and 12 m from 2000 m.
//!
//! Label: property

use owd_format::design::bridges::{
    DECK_THICKNESS_M, PIER_SPACING_M, deck_level_from_ends, is_bridge, road_bridges,
};
use owd_format::design::crs::Utm;
use owd_format::design::features::FeatureInput;
use owd_format::design::{AlignMethod, Role, Session, Stage};
use serde_json::{Value, json};

const UTM30: &str = r#","crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:EPSG::32630"}}"#;
const UTM30N: Utm = Utm {
    zone: 30,
    south: false,
};
const X0: f64 = 500_000.0;
const Y0: f64 = 600_000.0;
const POOLS: [[f64; 2]; 3] = [[0.0, 8.0], [1000.0, 10.0], [2000.0, 12.0]];

/// The straight river, sized and aligned, with its river polygon; with the pools when `pools`.
fn design(pools: bool) -> Session {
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
    let mut s = Session::new("Roads", "2026-11-27");
    s.import(&[(Role::Centreline, &line), (Role::RiverPolygon, &poly)])
        .unwrap();
    s.set_rule_sets(&["pianc-wg141"], &[("se_quality", "B")])
        .unwrap();
    s.set_vessel("CEMT_IV", Some(2.5)).unwrap();
    s.run_stage(Stage::Sizing).unwrap();
    s.align(AlignMethod::Centreline, &json!({}), None).unwrap();
    if pools {
        s.set_water_pools(&POOLS).unwrap();
    }
    s
}

/// A line in WGS84 from points in the project CRS.
fn wgs(pts: &[[f64; 2]]) -> Value {
    let inv = UTM30N.inverse_fn().unwrap();
    pts.iter()
        .map(|p| {
            let q = inv(*p).unwrap();
            json!([q[0], q[1]])
        })
        .collect()
}

/// Four roads: a bridge across the river at 500 m, a main road along the north bank, a track
/// tagged as a bridge over a dry gully north of the river, and a road across the river with no
/// bridge tag (a ford).
fn roads() -> String {
    json!({"type": "FeatureCollection", "features": [
        {"type": "Feature", "properties": {"highway": "secondary", "name": "Mill Road", "ref": "R1", "bridge": "yes"},
         "geometry": {"type": "LineString", "coordinates": wgs(&[[X0 + 500.0, Y0 - 320.0], [X0 + 500.0, Y0 + 320.0]])}},
        {"type": "Feature", "properties": {"highway": "primary", "ref": "N9"},
         "geometry": {"type": "LineString", "coordinates": wgs(&[[X0, Y0 + 400.0], [X0 + 1500.0, Y0 + 400.0], [X0 + 3000.0, Y0 + 420.0]])}},
        {"type": "Feature", "properties": {"highway": "track", "bridge": "yes"},
         "geometry": {"type": "LineString", "coordinates": wgs(&[[X0 + 800.0, Y0 + 500.0], [X0 + 800.0, Y0 + 540.0]])}},
        {"type": "Feature", "properties": {"highway": "track", "name": "Ford lane"},
         "geometry": {"type": "MultiLineString", "coordinates": [
             wgs(&[[X0 + 2500.0, Y0 - 400.0], [X0 + 2500.0, Y0]]),
             wgs(&[[X0 + 2500.0, Y0], [X0 + 2500.0, Y0 + 400.0]])]}}
    ]})
    .to_string()
}

#[test]
fn roads_are_recorded_by_reference_keep_their_lines_and_tags_and_round_trip() {
    let mut s = design(false);
    let text = roads();
    let set = s
        .set_features(
            FeatureInput::Roads,
            "../inputs/roads.geojson",
            text.as_bytes(),
        )
        .unwrap();
    assert_eq!(set.features.len(), 4);
    let r = &set.features[0];
    assert_eq!(r.name, "Mill Road");
    assert_eq!(r.props["highway"], "secondary");
    assert_eq!(r.props["ref"], "R1");
    assert_eq!(r.props["bridge"], "yes");
    // The road's line in the project CRS, every part of a MultiLineString kept.
    assert_eq!(r.lines.len(), 1);
    assert!(
        (r.lines[0][0][0] - (X0 + 500.0)).abs() < 1e-3,
        "{:?}",
        r.lines
    );
    assert!(
        (r.lines[0][1][1] - (Y0 + 320.0)).abs() < 1e-3,
        "{:?}",
        r.lines
    );
    assert_eq!(set.features[3].lines.len(), 2);

    let rec = s.document()["inputs"]["roads"].clone();
    assert_eq!(rec["path"], "../inputs/roads.geojson");
    assert_eq!(rec["count"], 4);
    assert_eq!(rec["crs"], "WGS 84");
    assert_eq!(s.feature_inputs()["roads"]["label"], "Roads");

    // Saved and opened again: the record stays, the roads are not copied in, and the file
    // validates against the schema. Attached again from the same bytes, they are back.
    let saved = s.to_text();
    assert!(
        !saved.contains("Mill Road"),
        "no road is copied into the design"
    );
    let mut back = Session::open(&saved).unwrap();
    assert!(back.validate().is_empty(), "{:?}", back.validate());
    assert_eq!(back.document()["inputs"]["roads"], rec);
    assert!(back.features(FeatureInput::Roads).is_none());
    back.attach_features(FeatureInput::Roads, text.as_bytes())
        .unwrap();
    assert_eq!(
        back.features(FeatureInput::Roads).unwrap().features.len(),
        4
    );
}

#[test]
fn a_road_must_be_a_line() {
    let mut s = design(false);
    let point = json!({"type": "Feature", "properties": {"highway": "track"},
        "geometry": {"type": "Point", "coordinates": [-3.0, 5.43]}});
    let e = s
        .set_features(
            FeatureInput::Roads,
            "r.geojson",
            point.to_string().as_bytes(),
        )
        .unwrap_err()
        .to_string();
    assert_eq!(
        e,
        "the roads file: feature 1 is not a line: a road must be a LineString or a MultiLineString"
    );
}

#[test]
fn the_bridge_tag_reads_as_osm_writes_it() {
    let tag = |v: Value| {
        let mut m = serde_json::Map::new();
        m.insert("bridge".into(), v);
        is_bridge(&m)
    };
    assert!(tag(json!("yes")));
    assert!(tag(json!("viaduct")));
    assert!(tag(json!(true)));
    assert!(!tag(json!("no")));
    assert!(!tag(json!("")));
    assert!(!tag(json!(false)));
    assert!(!is_bridge(&serde_json::Map::new()));
}

#[test]
fn a_bridge_road_across_the_river_makes_a_bridge_with_its_deck_at_the_mean_of_its_ends() {
    let mut s = design(false);
    let set = s
        .set_features(FeatureInput::Roads, "r.geojson", roads().as_bytes())
        .unwrap()
        .clone();
    // The ground rises 1 m in 100 m to the north: 6.8 m at the south end, 13.2 m at the north.
    let ground =
        |pts: &[[f64; 2]]| -> Vec<f64> { pts.iter().map(|p| 10.0 + 0.01 * (p[1] - Y0)).collect() };
    let river = s.river_polygon_list();
    let bridges = road_bridges(&set, &river, &ground);
    // Only the tagged road that crosses the river: not the gully track, not the ford.
    assert_eq!(bridges.len(), 1, "{bridges:?}");
    let b = &bridges[0];
    assert_eq!(b.fid, 0);
    assert_eq!(b.name, "Mill Road");
    assert!((b.ends_ground_m[0] - 6.8).abs() < 1e-6, "{b:?}");
    assert!((b.ends_ground_m[1] - 13.2).abs() < 1e-6, "{b:?}");
    assert!((b.deck_level_m - 10.0).abs() < 1e-6, "{b:?}");
    assert!((b.length_m - 640.0).abs() < 1e-6, "{b:?}");
    assert_eq!(b.lon_lat.len(), 2);

    // With no terrain the deck level is unknown, and the bridge is still found.
    let none = |pts: &[[f64; 2]]| vec![f64::NAN; pts.len()];
    let b = &road_bridges(&set, &river, &none)[0];
    assert!(b.deck_level_m.is_nan());
    // One end on the terrain is enough.
    assert_eq!(deck_level_from_ends([f64::NAN, 12.0]), 12.0);
    assert!(deck_level_from_ends([f64::NAN, f64::NAN]).is_nan());
}

#[test]
fn the_clearance_is_from_the_pool_water_to_the_underside_of_the_deck() {
    assert_eq!(PIER_SPACING_M, 30.0);
    assert_eq!(DECK_THICKNESS_M, 1.5);
    // At 500 m the water is pool 1 at 8 m; a deck at 12 m has its underside at 10.5 m.
    let s = design(true);
    let at = [X0 + 500.0, Y0];
    let c = s.bridge_clearance(12.0, at).unwrap();
    assert_eq!(c.pool, 1);
    assert_eq!(c.water_level_m, 8.0);
    assert_eq!(c.underside_m, 10.5);
    assert!((c.clearance_m - 2.5).abs() < 1e-9, "{c:?}");
    // At 2500 m it is pool 3 at 12 m: the underside is 1.5 m under the water.
    let c = s.bridge_clearance(12.0, [X0 + 2500.0, Y0 + 50.0]).unwrap();
    assert_eq!(c.pool, 3);
    assert!((c.clearance_m + 1.5).abs() < 1e-9, "{c:?}");
    // A design with no pools gives no clearance; nor does an unknown deck level.
    assert!(design(false).bridge_clearance(12.0, at).is_none());
    assert!(s.bridge_clearance(f64::NAN, at).is_none());
}

#[test]
fn loading_roads_leaves_every_stage_as_it_was() {
    let s0 = design(true);
    let mut s = s0.clone();
    s.set_features(FeatureInput::Roads, "r.geojson", roads().as_bytes())
        .unwrap();
    assert_eq!(s.status(), s0.status());
    for st in Stage::ALL {
        assert_eq!(s.stage_hash(st), s0.stage_hash(st), "{st:?}");
    }
}
