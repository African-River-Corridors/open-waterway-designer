//! The format 0.6 design file with options (spec 0033 task B3; spec 0028 checks 1, 4, 7, 8, 9
//! and 11).
//!
//! The web example is the run: it holds a DEM, and its sizing, alignment and volumes are stored.
//!
//! Label: property

use owd_format::design::cost::{RatesTable, cost};
use owd_format::design::options::COLOURS;
use owd_format::design::terrain::dem_sampler;
use owd_format::design::{DesignError, Session, Stage, StageStatus};
use owd_format::geotiff;
use owd_format::types::TerrainSampler;
use serde_json::{Value, json};
use std::path::PathBuf;

fn web() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/web")
}

fn example() -> Session {
    Session::open(&std::fs::read_to_string(web().join("river-example.owd")).unwrap()).unwrap()
}

fn dem() -> geotiff::Dem {
    geotiff::read_bytes(&std::fs::read(web().join("river-dem.tif")).unwrap()).unwrap()
}

fn statuses(s: &Session) -> Vec<StageStatus> {
    s.status().stages.into_iter().map(|(_, st)| st).collect()
}

fn file(s: &Session) -> Value {
    serde_json::from_str(&s.to_text()).unwrap()
}

fn rates(dredge: f64) -> RatesTable {
    serde_json::from_value(json!({
        "dredge_per_m3": {"amount": dredge, "currency": "USD"},
        "dry_cut_per_m3": {"amount": 5.0, "currency": "USD"},
        "disposal_per_m3": {"amount": 2.0, "currency": "USD"},
        "haul_per_m3_km": {"amount": 1.0, "currency": "USD"},
        "haul_km": 3.0
    }))
    .unwrap()
}

/// The example with a second option, "B", copied from the first and made active.
fn two_options() -> Session {
    let mut s = example();
    let b = s.new_option("B", None).unwrap();
    s.activate_option(&b).unwrap();
    s
}

#[test]
fn a_new_design_has_one_option_which_is_active_and_none_preferred() {
    let s = Session::new("Two ways", "2026-11-27");
    let f = file(&s);
    assert_eq!(f["format_version"], "0.6");
    let opts = f["options"].as_array().unwrap();
    assert_eq!(opts.len(), 1);
    assert_eq!(f["active_option"], opts[0]["id"]);
    assert_eq!(f["preferred_option"], Value::Null);
    assert_eq!(opts[0]["colour"], COLOURS[0]);
    assert!(s.validate().is_empty(), "{:?}", s.validate());
    // The session's document is still the run view: the stages read it as before.
    assert!(s.document()["stages"]["sizing"].is_object());
    assert!(s.document().get("options").is_none());
}

#[test]
fn shared_data_is_held_once_and_each_option_holds_its_own_part() {
    let s = two_options();
    let f = file(&s);
    assert!(f["inputs"].get("left_bank").is_some());
    assert!(f["inputs"]["water_level"].is_object());
    assert!(f.get("stages").is_none_or(|st| st.get("sizing").is_none()));
    for o in f["options"].as_array().unwrap() {
        assert!(o["stages"]["sizing"]["results"].is_object(), "{}", o["id"]);
        assert!(o["inputs"].get("left_bank").is_none());
    }
}

/// Spec 0028, check 8.
#[test]
fn save_and_reopen_keeps_the_options_names_colours_the_active_and_the_preferred() {
    let mut s = two_options();
    let ids: Vec<String> = s.options().iter().map(|o| o.id.clone()).collect();
    s.rename_option(&ids[0], "River-following, class IV")
        .unwrap();
    s.prefer_option(Some(&ids[0])).unwrap();
    let text = s.to_text();
    let back = Session::open(&text).unwrap();
    assert!(back.validate().is_empty(), "{:?}", back.validate());
    assert_eq!(back.to_text(), text);
    assert_eq!(back, s);
    let names: Vec<String> = back.options().iter().map(|o| o.name.clone()).collect();
    assert_eq!(names, ["River-following, class IV", "B"]);
    let colours: Vec<String> = back.options().iter().map(|o| o.colour.clone()).collect();
    assert_eq!(colours, [COLOURS[0], COLOURS[1]]);
    assert!(text.contains(&format!("\"colour\": \"{}\"", COLOURS[1])));
    assert_eq!(back.active_option(), ids[1]);
    assert_eq!(back.preferred_option(), Some(ids[0].as_str()));
    assert_eq!(back.document(), s.document());
}

#[test]
fn a_new_option_copies_the_active_one_and_is_fresh_at_once() {
    let mut s = example();
    let before = statuses(&s);
    let view = s.document().clone();
    let b = s.new_option("B", None).unwrap();
    // Making an option leaves the active one where it was.
    assert_ne!(s.active_option(), b);
    s.activate_option(&b).unwrap();
    assert_eq!(s.active_option(), b);
    assert_eq!(s.document(), &view);
    assert_eq!(statuses(&s), before);
}

#[test]
fn a_new_option_can_copy_a_named_option_and_names_are_unique() {
    let mut s = example();
    let a = s.active_option().to_string();
    let b = s.new_option("B", None).unwrap();
    s.activate_option(&b).unwrap();
    s.set_vessel("CEMT_Va", Some(2.5)).unwrap();
    let c = s.new_option("C", Some(&a)).unwrap();
    s.activate_option(&c).unwrap();
    assert_eq!(
        s.document()["stages"]["sizing"]["settings"]["vessel_standard_id"],
        "CEMT-IV"
    );
    let Err(DesignError::Input(m)) = s.new_option("B", None) else {
        panic!("a second option named B")
    };
    assert!(m.contains("B"), "{m}");
    let Err(DesignError::Input(m)) = s.new_option("D", Some("nowhere")) else {
        panic!("a copy of no option")
    };
    // An unknown option is refused with the names listed.
    assert!(
        m.contains("nowhere") && m.contains("B") && m.contains("C"),
        "{m}"
    );
}

#[test]
fn rename_changes_the_name_only_and_refuses_a_name_in_use() {
    let mut s = two_options();
    let ids: Vec<String> = s.options().iter().map(|o| o.id.clone()).collect();
    s.rename_option("B", "Class Va").unwrap();
    let after: Vec<String> = s.options().iter().map(|o| o.id.clone()).collect();
    assert_eq!(after, ids);
    // `--option` takes the name or the id.
    s.activate_option("Class Va").unwrap();
    assert_eq!(s.active_option(), ids[1]);
    let first = s.options()[0].name.clone();
    assert!(s.rename_option("Class Va", &first).is_err());
    assert!(s.rename_option("Class Va", "  ").is_err());
}

/// Spec 0028, check 7: the last option cannot be deleted.
#[test]
fn delete_removes_an_option_but_never_the_last() {
    let mut s = two_options();
    let a = s.options()[0].id.clone();
    let b = s.active_option().to_string();
    s.prefer_option(Some(&b)).unwrap();
    s.delete_option(&b).unwrap();
    assert_eq!(s.options().len(), 1);
    // Deleting the active option makes another one active; the preferred one is gone with it.
    assert_eq!(s.active_option(), a);
    assert_eq!(s.preferred_option(), None);
    let Err(DesignError::Input(m)) = s.delete_option(&a) else {
        panic!("the last option was deleted")
    };
    assert!(m.contains("last"), "{m}");
    assert_eq!(s.options().len(), 1);
    assert!(s.validate().is_empty(), "{:?}", s.validate());
}

#[test]
fn activate_and_prefer_move_no_hash() {
    let mut s = two_options();
    let a = s.options()[0].id.clone();
    let hashes = |s: &Session| -> Vec<String> { Stage::ALL.map(|st| s.stage_hash(st)).to_vec() };
    let before = hashes(&s);
    s.prefer_option(Some(&a)).unwrap();
    s.activate_option(&a).unwrap();
    assert_eq!(hashes(&s), before);
    s.prefer_option(None).unwrap();
    assert_eq!(s.preferred_option(), None);
    assert!(s.prefer_option(Some("nowhere")).is_err());
    assert!(s.activate_option("nowhere").is_err());
}

/// Spec 0028, check 4: a change inside option B makes only B out of date; a change to the shared
/// data makes both.
#[test]
fn a_vessel_change_in_b_stales_only_b_and_a_water_level_change_stales_both() {
    let mut s = two_options();
    let a = s.options()[0].id.clone();
    let b = s.active_option().to_string();
    let fresh = statuses(&s);
    assert_eq!(fresh[Stage::ALL.len() - 1], StageStatus::Fresh);

    s.set_vessel("CEMT_Va", Some(2.5)).unwrap();
    assert_eq!(s.stage_status(Stage::Sizing), StageStatus::Stale);
    s.activate_option(&a).unwrap();
    assert_eq!(statuses(&s), fresh, "option A went out of date");

    // The water level is shared: both options' volumes go out of date.
    s.set_water_fall(1.0, 0.0001).unwrap();
    assert_eq!(s.stage_status(Stage::Volumes), StageStatus::Stale);
    s.activate_option(&b).unwrap();
    assert_eq!(s.stage_status(Stage::Volumes), StageStatus::Stale);
    // And the change is held once, in the shared part.
    let f = file(&s);
    assert!(f["inputs"]["water_level"].is_object());
    assert_eq!(
        s.document()["inputs"]["water_level"],
        f["inputs"]["water_level"]
    );
}

/// Spec 0028, check 9: each option's stages give the same numbers as the same run in its own
/// one-option file.
#[test]
fn each_options_stages_give_the_same_numbers_as_the_same_run_alone() {
    let grid = dem();
    let t = dem_sampler(&grid, Some(32630)).unwrap();
    let run = |s: &mut Session| {
        s.set_vessel("CEMT_Va", Some(2.5)).unwrap();
        for st in [Stage::Sizing, Stage::Alignment, Stage::Volumes] {
            s.run_stage_with(st, Some(&t as TerrainSampler)).unwrap();
        }
    };
    let mut s = two_options();
    let a = s.options()[0].id.clone();
    run(&mut s);
    let mut alone = example();
    run(&mut alone);
    assert_eq!(s.document()["stages"], alone.document()["stages"]);
    // Option A still holds the example's own numbers.
    s.activate_option(&a).unwrap();
    assert_eq!(s.document()["stages"], example().document()["stages"]);
    // And so does its saved file.
    let back = Session::open(&s.to_text()).unwrap();
    assert_eq!(back.document()["stages"], example().document()["stages"]);
}

/// Spec 0028, check 11, as built: a rate change in option B changes only B's cost, and A is
/// untouched. No stage hash reads the rates (only the cost does, and the cost is not stored), so a
/// rate change makes no stage out of date in either option.
#[test]
fn a_rate_change_in_b_changes_only_bs_cost_and_option_a_is_untouched() {
    let grid = dem();
    let t = dem_sampler(&grid, Some(32630)).unwrap();
    let mut s = example();
    s.run_stage_with(Stage::Volumes, Some(&t as TerrainSampler))
        .unwrap();
    s.set_rates(Some(rates(10.0))).unwrap();
    let a = s.active_option().to_string();
    let b = s.new_option("B", None).unwrap();
    let cost_a = cost(&s.cost_input().unwrap()).unwrap();
    let a_file = file(&s)["options"][0].clone();

    s.activate_option(&b).unwrap();
    assert_eq!(cost(&s.cost_input().unwrap()).unwrap(), cost_a);
    let b_status = statuses(&s);
    s.set_rates(Some(rates(20.0))).unwrap();
    let cost_b = cost(&s.cost_input().unwrap()).unwrap();
    assert_ne!(cost_b, cost_a);
    assert_eq!(statuses(&s), b_status, "no stage hash reads the rates");

    s.activate_option(&a).unwrap();
    assert_eq!(cost(&s.cost_input().unwrap()).unwrap(), cost_a);
    assert_eq!(file(&s)["options"][0], a_file);
    // The rates are the option's own, saved with it.
    let f = file(&s);
    assert_eq!(
        f["options"][0]["inputs"]["rates"]["dredge_per_m3"]["amount"],
        json!(10.0)
    );
    assert_eq!(
        f["options"][1]["inputs"]["rates"]["dredge_per_m3"]["amount"],
        json!(20.0)
    );
    assert!(f["inputs"].get("rates").is_none());
}

/// Spec 0028, check 1: an older file is refused in one plain line that names its format.
#[test]
fn a_format_0_5_file_is_refused_in_one_plain_line_that_names_it() {
    let mut old = example().document().clone();
    old["format_version"] = json!("0.5");
    for (v, name) in [
        (json!("0.5"), "0.5"),
        (json!("0.4"), "0.4"),
        (json!(3), "3"),
    ] {
        old["format_version"] = v;
        let Err(DesignError::Input(m)) = Session::open(&old.to_string()) else {
            panic!("format {name} opened")
        };
        assert!(m.contains(name) && m.contains("0.6"), "{m}");
        assert!(!m.contains('\n'), "{m}");
        assert!(m.contains("no upgrade"), "{m}");
    }
}

#[test]
fn a_newer_format_is_refused_with_a_word_to_update() {
    let mut f = file(&example());
    f["format_version"] = json!("0.7");
    let Err(DesignError::Input(m)) = Session::open(&f.to_string()) else {
        panic!("format 0.7 opened")
    };
    assert!(m.contains("0.7") && m.contains("newer"), "{m}");
}

/// The checks the schema cannot state (spec 0033 section 7): ids unique and well formed, names
/// unique, the active and preferred options exist, shared and option keys do not overlap.
#[test]
fn a_file_breaking_the_option_rules_is_refused_by_name() {
    let good = file(&two_options());
    let refused = |edit: &dyn Fn(&mut Value), want: &str| {
        let mut f = good.clone();
        edit(&mut f);
        let Err(DesignError::Document(errs)) = Session::open(&f.to_string()) else {
            panic!("{want}: opened")
        };
        assert!(errs.iter().any(|e| e.contains(want)), "{want}: {errs:?}");
    };
    refused(
        &|f| f["options"][1]["id"] = f["options"][0]["id"].clone(),
        "id",
    );
    refused(&|f| f["options"][1]["id"] = json!("Opt 2"), "Opt 2");
    refused(
        &|f| f["options"][1]["name"] = f["options"][0]["name"].clone(),
        "name",
    );
    refused(&|f| f["options"][1]["colour"] = json!("#1B6CA8"), "#1B6CA8");
    refused(&|f| f["active_option"] = json!("nowhere"), "nowhere");
    refused(&|f| f["preferred_option"] = json!("nowhere"), "nowhere");
    refused(&|f| f["options"] = json!([]), "options");
    refused(
        &|f| f["options"][0]["inputs"]["water_level"] = f["inputs"]["water_level"].clone(),
        "water_level",
    );
}

#[test]
fn the_schema_is_format_0_6_with_the_option_shape() {
    let schema: Value = serde_json::from_str(Session::schema_text()).unwrap();
    assert_eq!(schema["properties"]["format_version"]["const"], "0.6");
    let required: Vec<&str> = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    for k in ["options", "active_option"] {
        assert!(required.contains(&k), "{k}");
    }
    assert!(
        schema["properties"]["inputs"]["properties"]
            .get("run")
            .is_none()
    );
    assert!(schema["properties"].get("fits").is_none());
    let option = &schema["$defs"]["option"];
    assert!(option["properties"]["inputs"]["properties"]["rates"].is_object());
    assert!(option["properties"]["stages"]["properties"]["sizing"].is_object());
}

/// The engineer's weir sites (spec 0029) belong to each option, as its weirs do (spec 0028): the
/// file holds them in the option, never in the shared inputs, and two options keep two lists. The
/// web example's six sites open with it.
#[test]
fn weir_sites_are_held_by_each_option() {
    use owd_format::design::weir_sites::{SiteUse, WeirSiteInput};
    let mut s = two_options();
    assert_eq!(s.weir_sites().len(), 6, "the example's sites");
    let one = WeirSiteInput {
        id: "B1".into(),
        chainage_m: 1200.0,
        site_use: SiteUse::Fixed,
    };
    s.set_weir_sites(std::slice::from_ref(&one)).unwrap();
    let f = file(&s);
    assert!(f["inputs"].get("weir_sites").is_none(), "{}", f["inputs"]);
    let sites = |o: &Value| o["inputs"]["weir_sites"].as_array().map_or(0, Vec::len);
    let opts = f["options"].as_array().unwrap();
    assert_eq!(opts.iter().map(sites).collect::<Vec<_>>(), [6, 1]);
    let mut back = Session::open(&s.to_text()).unwrap();
    assert!(back.validate().is_empty(), "{:?}", back.validate());
    assert_eq!(back.weir_sites(), [one]);
    let a = opts[0]["id"].as_str().unwrap();
    back.activate_option(a).unwrap();
    assert_eq!(back.weir_sites().len(), 6);

    let schema: Value = serde_json::from_str(Session::schema_text()).unwrap();
    let option = &schema["$defs"]["option"]["properties"]["inputs"]["properties"];
    assert!(option["weir_sites"].is_object());
    assert!(
        schema["properties"]["inputs"]["properties"]
            .get("weir_sites")
            .is_none()
    );
}
