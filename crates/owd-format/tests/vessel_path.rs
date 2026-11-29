//! Label: property
//! The design vessel along the design line (spec 0024): the stations the map moves the vessel along.
//! On a synthetic given line, a straight, an arc of known radius and a straight, in UTM 30N: the
//! vessel is the sized one, the local radius is the arc's on the arc and none on the straights, and
//! the rule's width is the straight width plus the bend widening at that radius, with no floor at
//! R_min.
use owd_format::design::channel::ChannelStation;
use owd_format::design::vessel_path::VesselPath;
use owd_format::design::{Role, Session, Stage};
use serde_json::json;

const UTM30: &str = r#","crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:EPSG::32630"}}"#;
const X0: f64 = 500_000.0;
const Y0: f64 = 600_000.0;

type Pt = [f64; 2];

fn utm(kind: &str, coordinates: serde_json::Value) -> String {
    format!(r#"{{"type":"{kind}"{UTM30},"coordinates":{coordinates}}}"#)
}

/// 600 m east, an arc of `radius_m` turning 90 degrees left, then 600 m north; a point every 5 m.
fn bend(radius_m: f64) -> Vec<Pt> {
    let mut pts: Vec<Pt> = (0..120).map(|i| [X0 + 5.0 * f64::from(i), Y0]).collect();
    let (cx, cy) = (X0 + 600.0, Y0 + radius_m);
    let sweep = std::f64::consts::FRAC_PI_2;
    let n = (radius_m * sweep / 5.0).ceil() as u32;
    for i in 0..=n {
        let a = sweep * f64::from(i) / f64::from(n);
        pts.push([cx + radius_m * libm::sin(a), cy - radius_m * libm::cos(a)]);
    }
    let end = *pts.last().unwrap();
    pts.extend((1..=120).map(|i| [end[0], end[1] + 5.0 * f64::from(i)]));
    pts
}

/// A river on the bend, sized for a CEMT IV vessel, with the bend as its given design line.
fn design(radius_m: f64) -> Session {
    let line = bend(radius_m);
    let ring = [
        [X0 - 400.0, Y0 - 400.0],
        [X0 + 2000.0, Y0 - 400.0],
        [X0 + 2000.0, Y0 + 2000.0],
        [X0 - 400.0, Y0 + 2000.0],
        [X0 - 400.0, Y0 - 400.0],
    ];
    let mut s = Session::new("The vessel in the bends", "2026-11-27");
    s.import(&[
        (Role::Centreline, &utm("LineString", json!(line))),
        (Role::RiverPolygon, &utm("Polygon", json!([ring]))),
    ])
    .unwrap();
    s.set_rule_sets(&["pianc-wg141"], &[("se_quality", "B")])
        .unwrap();
    s.set_vessel("CEMT_IV", Some(2.5)).unwrap();
    s.run_stage(Stage::Sizing).unwrap();
    s.import_design_line(&utm("LineString", json!(line)), "Bend")
        .unwrap();
    s.set_water_pools(&[[0.0, 10.0]]).unwrap();
    s
}

fn path(s: &Session) -> VesselPath {
    let channel = s.channel(None).unwrap();
    s.vessel_path(&channel).unwrap()
}

fn sized(s: &Session, key: &str) -> f64 {
    s.document()["stages"]["sizing"]["results"][key]
        .as_f64()
        .unwrap()
}

/// The station nearest `chainage`.
fn at(p: &VesselPath, chainage: f64) -> &owd_format::design::vessel_path::VesselStation {
    p.stations
        .iter()
        .min_by(|a, b| {
            (a.chainage_m - chainage)
                .abs()
                .total_cmp(&(b.chainage_m - chainage).abs())
        })
        .unwrap()
}

#[test]
fn the_vessel_is_the_sized_one() {
    let s = design(300.0);
    let p = path(&s);
    assert_eq!(p.length_m, sized(&s, "loa_m"));
    assert_eq!(p.beam_m, sized(&s, "beam_m"));
    assert_eq!(p.draught_m, sized(&s, "draught_m"));
    assert_eq!(p.min_bend_radius_m, sized(&s, "min_bend_radius_m"));
    assert!(p.rule_sets.contains("pianc-wg141"), "{}", p.rule_sets);
}

#[test]
fn the_stations_are_the_channels_with_the_local_radius_and_the_rules_width() {
    let r = 300.0;
    let s = design(r);
    let channel = s.channel(None).unwrap();
    let p = s.vessel_path(&channel).unwrap();
    assert_eq!(p.stations.len(), channel.stations.len());
    for (v, c) in p.stations.iter().zip(&channel.stations) {
        let c: &ChannelStation = c;
        assert_eq!(v.chainage_m, c.chainage_m);
        assert_eq!(v.half_width_m, c.half_width_m);
        assert_eq!(v.water_level_m, c.water_level_m);
    }
    let straight = sized(&s, "bottom_width_straight_m");
    // On the first straight, well before the arc: no radius, the straight width.
    let s0 = at(&p, 200.0);
    assert_eq!(s0.radius_m, None);
    assert_eq!(s0.rule_width_m, straight);
    // In the middle of the arc: its radius, and the straight width plus WG 141's c L^2 / R.
    let mid = at(&p, 600.0 + r * std::f64::consts::FRAC_PI_4);
    let radius = mid.radius_m.expect("a radius on the arc");
    assert!((radius - r).abs() / r < 0.02, "the arc's radius: {radius}");
    let (l, rmin) = (sized(&s, "loa_m"), sized(&s, "min_bend_radius_m"));
    let c = sized(&s, "bend_widening_at_rmin_m") * rmin / (l * l);
    let want = straight + (c * l * l / radius).min(l);
    assert!(
        (mid.rule_width_m - want).abs() < 1e-6,
        "{} vs {want}",
        mid.rule_width_m
    );
}

#[test]
fn on_a_bend_tighter_than_r_min_the_rules_width_is_read_at_the_bends_own_radius() {
    let s = design(120.0);
    let p = path(&s);
    assert!(
        120.0 < p.min_bend_radius_m,
        "the bend is tighter than R_min"
    );
    let mid = at(&p, 600.0 + 120.0 * std::f64::consts::FRAC_PI_4);
    let radius = mid.radius_m.expect("a radius on the arc");
    // The channel is widened at R_min (its floor); the rule's width at the bend's radius is wider.
    assert!(radius < p.min_bend_radius_m, "{radius}");
    assert!(
        mid.rule_width_m > 2.0 * mid.half_width_m + 1.0,
        "{} vs the channel's {}",
        mid.rule_width_m,
        2.0 * mid.half_width_m
    );
}

#[test]
fn the_channel_geometry_carries_the_vessel() {
    let s = design(300.0);
    let channel = s.channel(None).unwrap();
    let g = s.channel_geometry(&channel).unwrap();
    assert_eq!(g.vessel, Some(path(&s)));
    let v = serde_json::to_value(&g).unwrap();
    assert!(v["vessel"]["stations"][0]["position"].is_array());
}
