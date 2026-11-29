//! Design options as data (spec 0033 section 2 and 3, task B2): the partition table, the run view
//! and the merge, on the synthetic river.
//!
//! Label: property

use owd_core::geom::Geometry;
use owd_core::synthetic::{RiverParams, synthetic_river};
use owd_format::design::cost::RatesTable;
use owd_format::design::options::{
    self, COLOURS, DesignOption, INPUTS, Part, STAGES, TOP, file, merge, part_of, split, view,
};
use owd_format::design::{Role, Session, Stage, schema};
use serde_json::{Value, json};

const UTM30: &str = r#","crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:EPSG::32630"}}"#;

fn line_json(pts: &[[f64; 2]]) -> String {
    format!(
        r#"{{"type":"LineString"{UTM30},"coordinates":{}}}"#,
        json!(pts)
    )
}

fn rates(dredge: f64) -> Value {
    json!({
        "dredge_per_m3": {"amount": dredge, "currency": "USD"},
        "dry_cut_per_m3": {"amount": 5.0, "currency": "USD"},
        "haul_km": 3.0
    })
}

/// The synthetic river imported in UTM zone 30N, sized, its rolling circle line run, with rates.
fn design() -> Session {
    let river = synthetic_river(RiverParams::default()).unwrap();
    let shift = |p: &[f64; 2]| [p[0] + 500_000.0, p[1] + 600_000.0];
    let pts = |g: &Geometry| match g {
        Geometry::LineString(l) => l.iter().map(shift).collect::<Vec<[f64; 2]>>(),
        other => panic!("a bank is a line, found {other:?}"),
    };
    let ring: Vec<[f64; 2]> = river.polygon.exterior.iter().map(shift).collect();
    let polygon = format!(
        r#"{{"type":"Polygon"{UTM30},"coordinates":{}}}"#,
        json!([ring])
    );
    let mut s = Session::new("Synthetic river", "2026-11-27");
    s.import(&[
        (Role::LeftBank, &line_json(&pts(&river.left_bank))),
        (Role::RightBank, &line_json(&pts(&river.right_bank))),
        (Role::RiverPolygon, &polygon),
    ])
    .unwrap();
    s.set_rule_sets(&["pianc-wg141"], &[("se_quality", "B")])
        .unwrap();
    s.set_vessel("CEMT_IV", Some(2.5)).unwrap();
    let table: RatesTable = serde_json::from_value(rates(10.0)).unwrap();
    s.set_rates(Some(table)).unwrap();
    s.run_stage(Stage::Sizing).unwrap();
    s.run_stage(Stage::Alignment).unwrap();
    s
}

fn option_of(doc: &Value) -> (Value, DesignOption) {
    let (shared, data) = split(doc).unwrap();
    let opt = DesignOption::new("opt-1", "Rolling circle, class IV", "#1b6ca8", data).unwrap();
    (shared, opt)
}

// --- the partition -------------------------------------------------------------------------

/// Every key the 0.6 schema allows lands in exactly one place, and in the part the schema puts it
/// in: the shared keys at the top, the option's keys in `$defs/option`. The table names no key the
/// schema does not have.
#[test]
fn the_partition_is_total() {
    let s = schema::schema();
    let props = |v: &Value| -> Vec<String> {
        v["properties"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect()
    };
    let mut want: Vec<(String, Part)> = Vec::new();
    for k in props(&s) {
        match k.as_str() {
            "options" | "active_option" | "preferred_option" => {}
            "inputs" | "stages" => want.extend(
                props(&s["properties"][&k])
                    .iter()
                    .map(|i| (format!("{k}.{i}"), Part::Shared)),
            ),
            _ => want.push((k, Part::Shared)),
        }
    }
    let option = &s["$defs"]["option"];
    for k in props(option) {
        match k.as_str() {
            "id" | "name" | "colour" => {}
            "inputs" | "stages" => want.extend(
                props(&option["properties"][&k])
                    .iter()
                    .map(|i| (format!("{k}.{i}"), Part::Option)),
            ),
            _ => want.push((k, Part::Option)),
        }
    }
    for (key, part) in &want {
        assert_eq!(part_of(key), Some(*part), "{key}");
    }
    let mut table: Vec<String> = TOP.iter().map(|(k, _)| k.to_string()).collect();
    table.extend(INPUTS.iter().map(|(k, _)| format!("inputs.{k}")));
    table.extend(STAGES.iter().map(|(k, _)| format!("stages.{k}")));
    let mut sorted = table.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), table.len(), "a key is in the table twice");
    let mut want_sorted: Vec<String> = want.into_iter().map(|(k, _)| k).collect();
    want_sorted.sort();
    assert_eq!(sorted, want_sorted, "the table and the schema differ");
}

/// Spec 0033 section 2, with round 5 answers 3 and 4.
#[test]
fn each_key_goes_where_the_plan_says() {
    for k in [
        "format_version",
        "engine_version",
        "project",
        "reach",
        "low_confidence_width",
        "provenance",
        "inputs.left_bank",
        "inputs.right_bank",
        "inputs.centreline",
        "inputs.river_polygon",
        "inputs.dem",
        "inputs.bed_model",
        "inputs.water_level",
        "inputs.mouth",
        "inputs.banks",
        "inputs.buildings",
        "inputs.points_of_interest",
        "inputs.settlements",
        "inputs.roads",
        "stages.reference_line",
    ] {
        assert_eq!(part_of(k), Some(Part::Shared), "{k}");
    }
    for k in [
        "fits",
        "inputs.run",
        "inputs.seed_legs",
        "inputs.fixed",
        "inputs.rates",
        "inputs.constraints",
        "inputs.waterway_reaches",
        "inputs.weir_sites",
        "stages.sizing",
        "stages.alignment",
        "stages.optimise",
        "stages.volumes",
        "stages.water",
        "stages.plan_cut",
        "stages.envelope",
    ] {
        assert_eq!(part_of(k), Some(Part::Option), "{k}");
    }
    assert_eq!(part_of("inputs"), None);
    assert_eq!(part_of("stages.nothing"), None);
}

// --- view and merge ------------------------------------------------------------------------

#[test]
fn view_then_merge_round_trips_a_design_unchanged() {
    let doc = design().document().clone();
    let (shared, opt) = option_of(&doc);
    assert!(shared["inputs"].get("rates").is_none());
    assert!(opt.data.inputs.contains_key("rates"));
    let v = view(&shared, &opt.data).unwrap();
    assert_eq!(v, doc);
    let (shared2, opt2) = merge(&v, &opt).unwrap();
    assert_eq!(shared2, shared);
    assert_eq!(opt2, opt);
    // And through the option record's JSON.
    let back: DesignOption = serde_json::from_value(serde_json::to_value(&opt).unwrap()).unwrap();
    assert_eq!(back, opt);
}

#[test]
fn a_shared_stage_stays_shared_and_an_empty_one_is_left_out() {
    let mut doc = design().document().clone();
    let (shared, _) = split(&doc).unwrap();
    assert!(shared.get("stages").is_none());
    doc["stages"]["reference_line"] = json!({"settings": null, "results": null});
    let (shared, data) = split(&doc).unwrap();
    assert!(shared["stages"].get("reference_line").is_some());
    assert!(!data.stages.contains_key("reference_line"));
    assert_eq!(view(&shared, &data).unwrap(), doc);
}

#[test]
fn the_fits_go_with_the_option() {
    let mut doc = design().document().clone();
    doc["fits"] = json!({"synthetic": true});
    let (shared, data) = split(&doc).unwrap();
    assert!(shared.get("fits").is_none());
    assert_eq!(data.fits, Some(json!({"synthetic": true})));
    assert_eq!(view(&shared, &data).unwrap(), doc);
}

#[test]
fn merge_writes_a_run_back_into_its_option() {
    let doc = design().document().clone();
    let (shared, opt) = option_of(&doc);
    let mut v = view(&shared, &opt.data).unwrap();
    v["stages"]["volumes"]["results"] = json!({"synthetic": true});
    let (shared2, opt2) = merge(&v, &opt).unwrap();
    assert_eq!(shared2, shared);
    assert_eq!(opt2.data.stages["volumes"]["results"]["synthetic"], true);
    assert_eq!(
        (opt2.id.as_str(), opt2.name.as_str(), opt2.colour.as_str()),
        ("opt-1", "Rolling circle, class IV", "#1b6ca8")
    );
}

#[test]
fn two_options_with_different_rates_give_different_views_and_leave_shared_data_alone() {
    let doc = design().document().clone();
    let (shared, a) = option_of(&doc);
    let mut b = a.copy_as("opt-2", "Dearer dredge", "#d95f02").unwrap();
    b.data.inputs.insert("rates".into(), rates(25.0));
    let va = view(&shared, &a.data).unwrap();
    let vb = view(&shared, &b.data).unwrap();
    assert_ne!(va, vb);
    assert_eq!(va["inputs"]["rates"]["dredge_per_m3"]["amount"], 10.0);
    assert_eq!(vb["inputs"]["rates"]["dredge_per_m3"]["amount"], 25.0);
    for v in [&va, &vb] {
        for (k, val) in shared["inputs"].as_object().unwrap() {
            assert_eq!(&v["inputs"][k], val, "{k}");
        }
    }
    let (sa, _) = merge(&va, &a).unwrap();
    let (sb, b2) = merge(&vb, &b).unwrap();
    assert_eq!(sa, shared);
    assert_eq!(sb, shared);
    assert_eq!(b2, b);
}

#[test]
fn a_copied_option_has_the_same_view() {
    let doc = design().document().clone();
    let (shared, a) = option_of(&doc);
    let b = a.copy_as("opt-2", "Copy", "#d95f02").unwrap();
    assert_eq!(b.data, a.data);
    assert_eq!(
        view(&shared, &b.data).unwrap(),
        view(&shared, &a.data).unwrap()
    );
}

#[test]
fn a_stage_hash_from_a_view_equals_todays_hash() {
    let s = design();
    let (shared, opt) = option_of(s.document());
    let v = view(&shared, &opt.data).unwrap();
    // Saved as the file of a design with that one option.
    let (shared, data) = split(&v).unwrap();
    let o = DesignOption::new("opt-1", "Option 1", COLOURS[0], data).unwrap();
    let text = file(&shared, &[o], "opt-1", None).unwrap().to_string();
    let from_view = Session::open(&text).unwrap();
    for stage in Stage::ALL {
        assert_eq!(
            from_view.stage_hash(stage),
            s.stage_hash(stage),
            "{stage:?}"
        );
        assert_eq!(from_view.stage_status(stage), s.stage_status(stage));
    }
}

// --- refusals ------------------------------------------------------------------------------

#[test]
fn overlapping_keys_are_refused() {
    let doc = design().document().clone();
    let (shared, opt) = option_of(&doc);
    let mut bad_shared = shared.clone();
    bad_shared["inputs"]["rates"] = rates(1.0);
    let e = view(&bad_shared, &opt.data).unwrap_err().to_string();
    assert!(e.contains("inputs.rates"), "{e}");
    let mut bad_opt = opt.data.clone();
    bad_opt.inputs.insert("dem".into(), json!(null));
    let e = view(&shared, &bad_opt).unwrap_err().to_string();
    assert!(e.contains("inputs.dem"), "{e}");
    let mut bad_shared = shared.clone();
    bad_shared["fits"] = json!({});
    let e = view(&bad_shared, &opt.data).unwrap_err().to_string();
    assert!(e.contains("fits"), "{e}");
}

#[test]
fn an_unknown_key_is_refused_by_name() {
    let mut doc = design().document().clone();
    doc["inputs"]["mystery"] = json!(1);
    let e = split(&doc).unwrap_err().to_string();
    assert!(e.contains("inputs.mystery"), "{e}");
    let mut doc = design().document().clone();
    doc["options"] = json!([]);
    let e = split(&doc).unwrap_err().to_string();
    assert!(e.contains("options"), "{e}");
}

#[test]
fn an_option_id_and_colour_are_checked() {
    let (_, data) = split(design().document()).unwrap();
    for id in ["", "Opt-1", "opt 1", "opt_1"] {
        assert!(
            DesignOption::new(id, "A", "#1b6ca8", data.clone()).is_err(),
            "{id}"
        );
    }
    for c in ["", "1b6ca8", "#1b6ca", "#1B6CA8", "#1b6cag", "red"] {
        assert!(DesignOption::new("a", "A", c, data.clone()).is_err(), "{c}");
    }
    assert!(DesignOption::new("a", " ", "#1b6ca8", data.clone()).is_err());
    assert!(DesignOption::new("opt-2b", "A", "#00ff7f", data).is_ok());
    assert!(options::is_colour("#1b6ca8"));
}
