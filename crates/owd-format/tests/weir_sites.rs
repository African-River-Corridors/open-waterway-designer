//! Spec 0029, weir sites from the engineer: its acceptance checks, on the optimise stage.
//!
//! A synthetic straight river 20 km long, its water rising 1 m per km from the mouth, given in
//! UTM 30N. No real place or result. The search settings are coarse, so the run is quick; the
//! checks are about which sites hold weirs, not about the line.
//!
//! Label: property.

use owd_format::design::weir_sites::{SiteUse, WeirSiteInput};
use owd_format::design::{AlignMethod, Role, Session, Stage, StageStatus};
use owd_format::geotiff::Dem;
use serde_json::{Value, json};

const UTM30: &str = r#","crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:EPSG::32630"}}"#;
const X0: f64 = 500_000.0;
const Y0: f64 = 600_000.0;
const LENGTH: f64 = 20_000.0;
/// Half the river's width, metres.
const HALF: f64 = 40.0;

/// The ground: the river bed 6 m below the water, the banks 2 m above it. The water rises 1 m a km.
fn terrain(xs: &[f64], ys: &[f64]) -> Vec<f64> {
    xs.iter()
        .zip(ys)
        .map(|(&x, &y)| {
            let water = (x - X0).clamp(0.0, LENGTH) / 1000.0;
            if (y - Y0).abs() < HALF {
                water - 6.0
            } else {
                water + 2.0
            }
        })
        .collect()
}

fn dem() -> Dem {
    Dem {
        width: 2,
        height: 2,
        data: vec![0.0; 4],
        geotransform: [1.0, 0.0, 0.0, 0.0, -1.0, 2.0],
        nodata: None,
        epsg: Some(32630),
    }
}

fn design() -> Session {
    let line = [[X0, Y0], [X0 + LENGTH, Y0]];
    let ring = [
        [X0 - 10.0, Y0 - HALF],
        [X0 + LENGTH + 10.0, Y0 - HALF],
        [X0 + LENGTH + 10.0, Y0 + HALF],
        [X0 - 10.0, Y0 + HALF],
        [X0 - 10.0, Y0 - HALF],
    ];
    let mut s = Session::new("Weir sites", "2026-11-27");
    s.import(&[
        (
            Role::Centreline,
            &format!(
                r#"{{"type":"LineString"{UTM30},"coordinates":{}}}"#,
                json!(line)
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
    s.set_dem("dem.tif", b"dem", &dem());
    // A fall: the water rises 1 m per km from the mouth.
    s.set_water_profile(&[[0.0, 0.0], [LENGTH, 20.0]]).unwrap();
    s
}

/// Coarse search settings: lifts 1 to 10 m, the top floor the river level at the end.
fn settings() -> Value {
    json!({
        "lifts_m": [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0],
        "terminal_min_level_m": 20.0,
        "station_m": 250.0,
        "maxw_m": 120.0,
        "rake_half_m": 20.0,
        "rake_step_m": 10.0,
        "ds_step_m": 50.0,
        "pitch_m": 100.0,
        "n_heading": 8,
        "radius_multiples": [1.0],
        "corridor_half_m": 60.0,
        "cell_m": 20.0,
    })
}

fn with(extra: Value) -> Value {
    let mut v = settings();
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

fn site(id: &str, km: f64, site_use: SiteUse) -> WeirSiteInput {
    WeirSiteInput {
        id: id.into(),
        chainage_m: km * 1000.0,
        site_use,
    }
}

fn weirs(s: &Session) -> Vec<Value> {
    s.document()["stages"]["optimise"]["results"]["cascade"]["weirs"]
        .as_array()
        .unwrap()
        .clone()
}

fn ids(s: &Session) -> Vec<String> {
    weirs(s)
        .iter()
        .map(|w| w["site_id"].as_str().unwrap().to_string())
        .collect()
}

fn abc() -> Vec<WeirSiteInput> {
    vec![
        site("A", 5.0, SiteUse::Fixed),
        site("B", 10.0, SiteUse::Candidate),
        site("C", 15.0, SiteUse::Fixed),
    ]
}

// 1. Fixed sites are used.
#[test]
fn check_1_the_fixed_sites_hold_weirs_with_no_flood_cost_and_with_a_high_one() {
    for flood in [0.0, 1.0e9] {
        let mut s = design();
        s.set_weir_sites(&abc()).unwrap();
        let extra = if flood > 0.0 {
            json!({"flood_cost_per_ha": flood, "flood_distance_m": 300.0, "flood_cell_m": 50.0})
        } else {
            json!({})
        };
        s.run_optimise(&with(extra), Some(&terrain)).unwrap();
        let got = ids(&s);
        assert!(got.contains(&"A".to_string()), "flood {flood}: {got:?}");
        assert!(got.contains(&"C".to_string()), "flood {flood}: {got:?}");
        // Each weir keeps its site's use and river chainage beside its chainage and lift.
        for w in weirs(&s) {
            let want = abc().into_iter().find(|x| x.id == w["site_id"]).unwrap();
            assert_eq!(w["use"], want.site_use.name());
            assert_eq!(w["river_chainage_m"], json!(want.chainage_m));
        }
        let sites = &s.document()["stages"]["optimise"]["results"]["cascade"]["sites"];
        assert_eq!(sites["given"], 3);
        assert_eq!(sites["fixed"], 2);
        assert_eq!(sites["candidate"], 1);
        assert_eq!(sites["used"], json!(got.len()));
    }
}

// 2. No site is invented.
#[test]
fn check_2_every_weir_stands_on_one_of_the_sites_given() {
    let mut s = design();
    let given = vec![
        site("P", 4.0, SiteUse::Candidate),
        site("Q", 9.0, SiteUse::Candidate),
        site("R", 14.0, SiteUse::Candidate),
    ];
    s.set_weir_sites(&given).unwrap();
    s.run_optimise(&settings(), Some(&terrain)).unwrap();
    let ws = weirs(&s);
    assert!(!ws.is_empty());
    for w in ws {
        let g = given
            .iter()
            .find(|g| g.id == w["site_id"])
            .unwrap_or_else(|| panic!("an invented site: {w}"));
        // The design line is the river centreline here, so the chainages agree.
        assert!((w["chainage_m"].as_f64().unwrap() - g.chainage_m).abs() < 1e-6);
    }
}

// 3. No sites, no weirs.
#[test]
fn check_3_with_no_sites_there_are_no_weirs_and_the_water_is_the_inputs() {
    let mut s = design();
    s.run_optimise(&settings(), Some(&terrain)).unwrap();
    let r = &s.document()["stages"]["optimise"]["results"];
    assert_eq!(r["cascade"]["weirs"], json!([]));
    assert!(
        r["cascade"]["note"]
            .as_str()
            .unwrap()
            .contains("no weir sites given"),
        "{}",
        r["cascade"]
    );
    assert_eq!(r["pools"], json!([]));
    // The water level at every station is the input's: 1 m per km of river.
    s.run_water().unwrap();
    let water = s.design_water().unwrap();
    assert!(water.points.len() > 10);
    for p in &water.points {
        let want = p.river_chainage.0.clamp(0.0, LENGTH) / 1000.0;
        assert!(
            (p.level_m - want).abs() < 1e-6,
            "at {}: {} not {want}",
            p.river_chainage.0,
            p.level_m
        );
    }
    assert!(s.map_structures().unwrap().weirs.is_empty());
}

#[test]
fn check_3_site_step_m_in_the_settings_is_refused_by_name() {
    let mut s = design();
    let e = s
        .run_optimise(&with(json!({"site_step_m": 500.0})), Some(&terrain))
        .unwrap_err()
        .to_string();
    assert!(e.contains("site_step_m"), "{e}");
    let e = s
        .set_optimise_settings(&json!({"site_step_m": 500.0}))
        .unwrap_err()
        .to_string();
    assert!(e.contains("site_step_m"), "{e}");
}

// 4. Largest lift.
#[test]
fn check_4_a_lift_above_the_largest_is_refused_before_the_search() {
    let mut s = design();
    s.set_weir_sites(&abc()).unwrap();
    let e = s
        .run_optimise(
            &with(json!({"lifts_m": [2.0, 5.0, 12.0], "max_lift_m": 10.0})),
            Some(&terrain),
        )
        .unwrap_err()
        .to_string();
    assert!(e.contains("12") && e.contains("10"), "{e}");
    // Refused before the search: nothing ran.
    assert_eq!(s.stage_status(Stage::Optimise), StageStatus::NotRun);
    // The default largest lift is 10 m, and a menu up to 10 m runs.
    let mut ok = design();
    ok.set_weir_sites(&abc()).unwrap();
    ok.run_optimise(&settings(), Some(&terrain)).unwrap();
    assert_eq!(ok.stage_status(Stage::Optimise), StageStatus::Fresh);
    let stored = &ok.document()["stages"]["optimise"]["settings"];
    assert!(
        stored.get("max_lift_m").is_none(),
        "the default is not written"
    );
    let e = ok
        .run_optimise(&with(json!({"lifts_m": [10.5]})), Some(&terrain))
        .unwrap_err()
        .to_string();
    assert!(e.contains("10.5") && e.contains("10"), "{e}");
}

// 5. Top floor holds.
#[test]
fn check_5_the_top_pool_is_never_below_the_floor_and_may_go_above_it() {
    let mut s = design();
    s.set_weir_sites(&abc()).unwrap();
    // No sum of three lifts of 3 and 7 m is 20 m: the search must go above the floor.
    s.run_optimise(
        &with(json!({"lifts_m": [3.0, 7.0], "terminal_min_level_m": 20.0})),
        Some(&terrain),
    )
    .unwrap();
    let pools = s.document()["stages"]["optimise"]["results"]["pools"]
        .as_array()
        .unwrap()
        .clone();
    let top = pools.last().unwrap()[2].as_f64().unwrap();
    assert!(top >= 20.0 - 1e-9, "{top}");
    assert!(top > 20.0, "{top}");
}

// 6. Spacing.
#[test]
fn check_6_fixed_sites_too_close_are_refused_and_close_candidates_never_both_used() {
    let mut s = design();
    s.set_weir_sites(&[
        site("F1", 5.0, SiteUse::Fixed),
        site("F2", 5.1, SiteUse::Fixed),
    ])
    .unwrap();
    let e = s
        .run_optimise(&with(json!({"min_spacing_m": 500.0})), Some(&terrain))
        .unwrap_err()
        .to_string();
    assert!(e.contains("F1") && e.contains("F2"), "{e}");
    assert_eq!(s.stage_status(Stage::Optimise), StageStatus::NotRun);

    let mut s = design();
    s.set_weir_sites(&[
        site("A", 5.0, SiteUse::Fixed),
        site("K1", 10.0, SiteUse::Candidate),
        site("K2", 10.1, SiteUse::Candidate),
        site("C", 15.0, SiteUse::Fixed),
    ])
    .unwrap();
    // Each weir pays the search (a negative cost), so it uses every weir the spacing allows:
    // without the spacing, both candidates would hold one.
    s.run_optimise(
        &with(
            json!({"min_spacing_m": 500.0, "structure_fixed": -1.0e6, "structure_per_lift": 0.0}),
        ),
        Some(&terrain),
    )
    .unwrap();
    let got = ids(&s);
    assert!(
        !(got.contains(&"K1".to_string()) && got.contains(&"K2".to_string())),
        "{got:?}"
    );
}

// 7. Import.
#[test]
fn check_7_a_point_off_the_river_is_refused_by_id_and_a_csv_imports() {
    let mut s = design();
    let pt = |id: &str, x: f64, y: f64, u: Option<&str>| {
        let mut props = json!({"id": id});
        if let Some(u) = u {
            props["use"] = json!(u);
        }
        json!({"type": "Feature", "properties": props,
               "geometry": {"type": "Point", "coordinates": [X0 + x, Y0 + y]}})
    };
    let fc = |feats: Vec<Value>| {
        format!(
            r#"{{"type":"FeatureCollection"{UTM30},"features":{}}}"#,
            json!(feats)
        )
    };
    let far = fc(vec![
        pt("G1", 3000.0, 10.0, Some("fixed")),
        pt("G2", 8000.0, 300.0, None),
        pt("G3", 12_000.0, -20.0, Some("candidate")),
    ]);
    let e = s.import_weir_sites(&far, None).unwrap_err().to_string();
    assert!(e.contains("G2"), "{e}");
    assert!(!e.contains("G1") && !e.contains("G3"), "{e}");
    assert!(s.weir_sites().is_empty(), "nothing is imported");

    // Near the river, the points go on the centreline.
    let near = fc(vec![
        pt("G1", 3000.0, 10.0, Some("fixed")),
        pt("G3", 12_000.0, -20.0, None),
    ]);
    assert_eq!(s.import_weir_sites(&near, None).unwrap(), 2);
    let got = s.weir_sites();
    assert_eq!(got[0], site("G1", 3.0, SiteUse::Fixed));
    assert_eq!(got[1], site("G3", 12.0, SiteUse::Candidate));

    let csv = "id,river_km,use\nW01,2.5,fixed\nW02,7.25,\nW03,11,candidate\n";
    assert_eq!(s.import_weir_sites(csv, None).unwrap(), 3);
    assert_eq!(
        s.weir_sites(),
        vec![
            site("W01", 2.5, SiteUse::Fixed),
            site("W02", 7.25, SiteUse::Candidate),
            site("W03", 11.0, SiteUse::Candidate),
        ]
    );
    // A row with no use column at all is a candidate too.
    s.import_weir_sites("W09,4\n", None).unwrap();
    assert_eq!(s.weir_sites(), vec![site("W09", 4.0, SiteUse::Candidate)]);
}

// 8. Round trip.
#[test]
fn check_8_the_sites_and_the_chosen_weirs_ids_survive_save_and_load() {
    let mut s = design();
    s.set_weir_sites(&abc()).unwrap();
    s.run_optimise(&settings(), Some(&terrain)).unwrap();
    let before = ids(&s);
    let text = s.to_text();
    // `open` checks the document against `schema/owd.schema.json`.
    let back = Session::open(&text).unwrap();
    assert_eq!(back.weir_sites(), abc());
    assert_eq!(ids(&back), before);
    assert_eq!(back.stage_status(Stage::Optimise), StageStatus::Fresh);
    assert_eq!(back.to_text(), text);
}

#[test]
fn new_sites_make_the_optimise_stage_stale_and_leave_the_alignment_fresh() {
    let mut s = design();
    s.set_weir_sites(&abc()).unwrap();
    s.run_optimise(&settings(), Some(&terrain)).unwrap();
    s.set_weir_sites(&[site("A", 6.0, SiteUse::Fixed)]).unwrap();
    assert_eq!(s.stage_status(Stage::Optimise), StageStatus::Stale);
    assert_eq!(s.stage_status(Stage::Alignment), StageStatus::Fresh);
}

#[test]
fn sites_and_the_setting_candidate_sites_m_together_are_refused() {
    let mut s = design();
    s.set_weir_sites(&abc()).unwrap();
    let e = s
        .run_optimise(
            &with(json!({"candidate_sites_m": [4000.0]})),
            Some(&terrain),
        )
        .unwrap_err()
        .to_string();
    assert!(e.contains("candidate_sites_m"), "{e}");
}

#[test]
fn a_site_id_given_twice_or_off_the_river_is_refused() {
    let mut s = design();
    let e = s
        .set_weir_sites(&[
            site("A", 5.0, SiteUse::Fixed),
            site("A", 6.0, SiteUse::Candidate),
        ])
        .unwrap_err()
        .to_string();
    assert!(e.contains('A'), "{e}");
    let e = s
        .set_weir_sites(&[site("Z", 25.0, SiteUse::Candidate)])
        .unwrap_err()
        .to_string();
    assert!(e.contains('Z'), "{e}");
}

// 9. Numbering.
#[test]
fn check_9_pools_count_from_0_at_the_mouth_and_a_weirs_label_has_its_site_and_river_km() {
    let mut s = design();
    s.set_weir_sites(&[
        site("W03", 5.0, SiteUse::Fixed),
        site("W07", 10.0, SiteUse::Fixed),
        site("W09", 15.0, SiteUse::Fixed),
    ])
    .unwrap();
    s.run_optimise(&settings(), Some(&terrain)).unwrap();
    assert_eq!(ids(&s), ["W03", "W07", "W09"]);
    let m = s.map_structures().unwrap();
    let pools: Vec<usize> = m.pools.iter().map(|p| p.number).collect();
    assert_eq!(pools, [0, 1, 2, 3]);
    assert_eq!(m.weirs.len(), 3);
    let w2 = &m.weirs[1];
    assert_eq!(w2.number, 2);
    assert_eq!(w2.downstream_pool, Some(1));
    assert_eq!(w2.upstream_pool, Some(2));
    assert_eq!(w2.site_id.as_deref(), Some("W07"));
    assert!((w2.river_km - 10.0).abs() < 1e-3, "{}", w2.river_km);
    assert!(
        w2.label.starts_with("Weir 2 · W07 · km 10.0 · lift "),
        "{}",
        w2.label
    );
    // The engineer's sites are on the map, each with its id, use and whether it holds a weir.
    assert_eq!(m.sites.len(), 3);
    assert!(m.sites.iter().all(|x| x.used));
}

#[test]
fn unused_candidate_sites_are_on_the_map_with_their_ids() {
    let mut s = design();
    s.set_weir_sites(&[
        site("A", 5.0, SiteUse::Fixed),
        site("U1", 5.2, SiteUse::Candidate),
        site("C", 15.0, SiteUse::Fixed),
    ])
    .unwrap();
    s.run_optimise(&with(json!({"min_spacing_m": 1000.0})), Some(&terrain))
        .unwrap();
    let m = s.map_structures().unwrap();
    let u1 = m.sites.iter().find(|x| x.id == "U1").unwrap();
    assert!(!u1.used);
    assert_eq!(u1.site_use, "candidate");
    assert!((u1.river_km - 5.2).abs() < 1e-9);
    // Its mark is on the map, as longitude and latitude.
    assert!(u1.position[0].is_finite() && u1.position[1].is_finite());
}

#[test]
fn a_flood_cost_with_no_sites_is_refused_never_dropped() {
    let mut s = design();
    let e = s
        .run_optimise(&with(json!({"flood_cost_per_ha": 1.0e5})), Some(&terrain))
        .unwrap_err()
        .to_string();
    assert!(e.contains("no weir sites"), "{e}");
    assert_eq!(s.stage_status(Stage::Optimise), StageStatus::NotRun);
}
