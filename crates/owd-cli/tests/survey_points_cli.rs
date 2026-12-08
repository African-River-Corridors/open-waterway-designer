//! The survey points layer (spec 0035, issue 583) through the `owd` binary: reading LAS, LAZ and
//! text, the kind rules, the CRS, the reference in the design, the section band and the comparison
//! with the DEM (the spec's acceptance checks 1 to 8).
//!
//! Written before the build: every test is ignored until #583 lands; the builder removes each
//! `ignore` in the piece that makes it pass (the spec's build plan).
//!
//! The fixtures are `examples/survey-points/`, written by `tools/make_survey_point_fixtures.py`
//! with laspy and lazrs, a writer separate from the reader under test. `expected.json` holds what
//! laspy reads back, and the known answers: measured levels are the example DEM, interpolated levels
//! the DEM plus 0.50 m.
//!
//! Label: property

mod common;

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const EPSG: &str = "EPSG:32630";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> String {
    root()
        .join("examples/survey-points")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn expected() -> Value {
    let text = std::fs::read_to_string(fixture("expected.json")).expect("expected.json reads");
    serde_json::from_str(&text).expect("expected.json is JSON")
}

fn owd(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_owd"))
        .args(args)
        .output()
        .expect("owd runs")
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// Run and parse `--json` output; the command must succeed.
fn json(args: &[&str]) -> Value {
    let o = owd(args);
    assert!(o.status.success(), "owd {args:?} failed: {}", stderr(&o));
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("owd {args:?}: not JSON: {e}"))
}

/// Run a command that must be refused; returns its stderr.
fn refused(args: &[&str]) -> String {
    let o = owd(args);
    assert!(!o.status.success(), "owd {args:?} should be refused");
    stderr(&o)
}

/// The web example's design and DEM copied to a folder of their own, the survey files in `survey/`.
fn work(tag: &str) -> (PathBuf, String) {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("owd-survey-points-{tag}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("survey")).unwrap();
    let web = root().join("examples/web");
    std::fs::copy(web.join("river-example.owd"), d.join("reach.owd")).unwrap();
    std::fs::copy(web.join("river-dem.tif"), d.join("river-dem.tif")).unwrap();
    for f in [
        "soundings.laz",
        "soundings-source-id.laz",
        "soundings.csv",
        "soundings-measured.txt",
        "soundings-interpolated.txt",
    ] {
        std::fs::copy(fixture(f), d.join("survey").join(f)).unwrap();
    }
    let doc = d.join("reach.owd").to_string_lossy().into_owned();
    (d, doc)
}

fn survey(dir: &Path, name: &str) -> String {
    dir.join("survey").join(name).to_string_lossy().into_owned()
}

fn n(v: &Value) -> u64 {
    v.as_u64().unwrap_or_else(|| panic!("not a count: {v}"))
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!(
        (a - b).abs() <= tol,
        "{what}: {a} is not within {tol} of {b}"
    );
}

/// Check 1: `info` reads each LAS and LAZ fixture as laspy does.
#[test]
#[ignore = "until #583: owd survey-points info (spec 0035, P2)"]
fn info_reads_each_las_and_laz_fixture_as_laspy_does() {
    let exp = expected();
    for name in [
        "soundings.laz",
        "soundings-geokeys.las",
        "soundings-source-id.laz",
    ] {
        let want = &exp["files"][name];
        let got = json(&["survey-points", "info", &fixture(name), "--json"]);
        let file = &got["files"][0];
        assert_eq!(n(&got["points"]), n(&want["point_count"]), "{name}: points");
        assert_eq!(n(&file["points"]), n(&want["point_count"]), "{name}");
        assert_eq!(file["version"], want["version"], "{name}: LAS version");
        let format = if name.ends_with(".laz") { "laz" } else { "las" };
        assert_eq!(file["format"], format, "{name}: format");
        assert_eq!(n(&file["synthetic"]), n(&want["synthetic_count"]), "{name}");
        assert_eq!(
            file["point_source_ids"], want["point_source_ids"],
            "{name}: point source ids and their counts"
        );
        assert_eq!(
            file["classes"],
            serde_json::json!({"2": n(&want["point_count"])})
        );
        let b = &want["bounds"];
        for (k, i) in [(0, 0), (1, 1), (2, 3), (3, 4)] {
            near(
                f(&file["bounds"][k]),
                f(&b[i]),
                0.0005,
                &format!("{name}: bounds {k}"),
            );
        }
        near(f(&file["level_range"][0]), f(&b[2]), 0.0005, name);
        near(f(&file["level_range"][1]), f(&b[5]), 0.0005, name);
    }
}

/// Check 2: the automatic kind rule, and a rule the user states.
#[test]
#[ignore = "until #583: the kind rules (spec 0035, section 2, P2)"]
fn the_automatic_rule_reads_the_synthetic_flag_and_never_guesses_from_source_ids() {
    let exp = expected();
    let (measured, interpolated) = (n(&exp["measured"]), n(&exp["interpolated"]));
    for name in ["soundings.laz", "soundings-geokeys.las"] {
        let got = json(&["survey-points", "info", &fixture(name), "--json"]);
        let file = &got["files"][0];
        assert_eq!(file["kind_rule"], "synthetic", "{name}");
        assert_eq!(file["kind_from"], "auto", "{name}");
        assert_eq!(
            (
                n(&file["measured"]),
                n(&file["interpolated"]),
                n(&file["not_stated"])
            ),
            (measured, interpolated, 0),
            "{name}"
        );
    }
    // Point source ids 1 and 2 but no Synthetic flag: the file does not say.
    let src = fixture("soundings-source-id.laz");
    let got = json(&["survey-points", "info", &src, "--json"]);
    let file = &got["files"][0];
    assert_eq!(file["kind_rule"], "not-stated");
    assert_eq!(
        (
            n(&got["measured"]),
            n(&got["interpolated"]),
            n(&got["not_stated"])
        ),
        (0, 0, measured + interpolated)
    );
    assert_eq!(
        file["point_source_ids"],
        serde_json::json!({"1": measured, "2": interpolated}),
        "the ids are shown with their counts, so the user can choose"
    );
    // The user states it.
    let got = json(&[
        "survey-points",
        "info",
        &src,
        "--kind",
        "source-id:2",
        "--json",
    ]);
    let file = &got["files"][0];
    assert_eq!(file["kind_rule"], "source-id:2");
    assert_eq!(file["kind_from"], "stated");
    assert_eq!(
        (n(&file["measured"]), n(&file["interpolated"])),
        (measured, interpolated)
    );
    // A class rule: every fixture point is class 2.
    let got = json(&[
        "survey-points",
        "info",
        &fixture("soundings.laz"),
        "--kind",
        "class:2",
        "--json",
    ]);
    assert_eq!(n(&got["interpolated"]), measured + interpolated);
    // A whole-file rule.
    let got = json(&[
        "survey-points",
        "info",
        &src,
        "--kind",
        "measured",
        "--json",
    ]);
    assert_eq!(n(&got["measured"]), measured + interpolated);
    // An unknown rule.
    let err = refused(&["survey-points", "info", &src, "--kind", "guess"]);
    assert!(err.contains("guess"), "names the rule: {err}");
}

/// Check 3: the CRS, from WKT, from GeoTIFF keys, stated, missing, in conflict, not read.
#[test]
#[ignore = "until #583: the CRS of survey points (spec 0035, section 1.3, P2)"]
fn the_crs_is_read_from_wkt_or_geotiff_keys_and_a_missing_or_wrong_one_is_refused() {
    for name in ["soundings.laz", "soundings-geokeys.las"] {
        let got = json(&["survey-points", "info", &fixture(name), "--json"]);
        assert_eq!(got["files"][0]["crs"], EPSG, "{name}");
        assert_eq!(got["files"][0]["crs_from"], "file", "{name}");
    }
    let src = fixture("soundings-source-id.laz");
    let got = json(&["survey-points", "info", &src, "--json"]);
    assert_eq!(got["files"][0]["crs"], Value::Null);
    assert_eq!(got["files"][0]["crs_from"], "none");
    let got = json(&["survey-points", "info", &src, "--crs", EPSG, "--json"]);
    assert_eq!(
        (&got["files"][0]["crs"], &got["files"][0]["crs_from"]),
        (&Value::from(EPSG), &Value::from("stated"))
    );

    // `add` needs a CRS; the design is not written when it is refused.
    let (dir, doc) = work("crs");
    let before = std::fs::read(&doc).unwrap();
    let err = refused(&[
        "survey-points",
        "add",
        &doc,
        &survey(&dir, "soundings-source-id.laz"),
    ]);
    assert!(err.contains("CRS"), "asks for the CRS: {err}");
    assert_eq!(
        std::fs::read(&doc).unwrap(),
        before,
        "the design is unchanged"
    );

    // A stated CRS that differs from the file's names both.
    let err = refused(&[
        "survey-points",
        "info",
        &fixture("soundings.laz"),
        "--crs",
        "EPSG:32631",
    ]);
    assert!(err.contains("EPSG:32631") && err.contains(EPSG), "{err}");
    // A CRS outside ADR 0003.
    let err = refused(&[
        "survey-points",
        "info",
        &fixture("soundings.csv"),
        "--crs",
        "EPSG:27700",
    ]);
    assert!(err.contains("EPSG:27700"), "{err}");
}

/// Check 4: text files, with a kind column or a whole-file kind each, and their refusals.
#[test]
#[ignore = "until #583: text survey points (spec 0035, section 1.2, P3)"]
fn text_files_give_the_same_points_and_bad_rows_are_refused_with_their_line() {
    let exp = expected();
    let (measured, interpolated) = (n(&exp["measured"]), n(&exp["interpolated"]));
    let got = json(&[
        "survey-points",
        "info",
        &fixture("soundings.csv"),
        "--crs",
        EPSG,
        "--json",
    ]);
    let file = &got["files"][0];
    assert_eq!(
        (&file["format"], &file["version"]),
        (&Value::from("text"), &Value::Null)
    );
    assert_eq!(file["kind_rule"], "column");
    assert_eq!(file["kind_from"], "auto");
    assert_eq!(
        (n(&file["measured"]), n(&file["interpolated"])),
        (measured, interpolated)
    );
    let laz = json(&["survey-points", "info", &fixture("soundings.laz"), "--json"]);
    for k in 0..4 {
        near(
            f(&file["bounds"][k]),
            f(&laz["files"][0]["bounds"][k]),
            0.0005,
            "the CSV and the LAZ hold the same points",
        );
    }

    // Two files, one kind each, given in the order of the files.
    let got = json(&[
        "survey-points",
        "info",
        &fixture("soundings-measured.txt"),
        &fixture("soundings-interpolated.txt"),
        "--crs",
        EPSG,
        "--kind",
        "measured",
        "--kind",
        "interpolated",
        "--json",
    ]);
    assert_eq!(
        (
            n(&got["measured"]),
            n(&got["interpolated"]),
            n(&got["not_stated"])
        ),
        (measured, interpolated, 0)
    );
    // Two `--kind` for three files.
    refused(&[
        "survey-points",
        "info",
        &fixture("soundings-measured.txt"),
        &fixture("soundings-interpolated.txt"),
        &fixture("soundings.csv"),
        "--crs",
        EPSG,
        "--kind",
        "measured",
        "--kind",
        "interpolated",
    ]);
    // With no kind column and no rule, the text file's points are not stated.
    let got = json(&[
        "survey-points",
        "info",
        &fixture("soundings-measured.txt"),
        "--crs",
        EPSG,
        "--json",
    ]);
    assert_eq!(n(&got["not_stated"]), measured);

    // Refusals, each with the line it found.
    let (dir, _) = work("text");
    let bad = |name: &str, text: &str| {
        let p = survey(&dir, name);
        std::fs::write(&p, text).unwrap();
        refused(&["survey-points", "info", &p, "--crs", EPSG])
    };
    let err = bad(
        "depth.csv",
        "easting,northing,depth\n500100.0,600100.0,2.5\n",
    );
    assert!(err.contains("depth"), "{err}");
    let err = bad("comma.txt", "500100;600100;-1,25\n500102;600100;-1,30\n");
    assert!(
        err.contains("line 1") && err.contains("decimal comma"),
        "{err}"
    );
    let err = bad(
        "kind.csv",
        "easting,northing,level,kind\n500100,600100,-1.2,measured\n500102,600100,-1.3,maybe\n",
    );
    assert!(err.contains("line 3") && err.contains("maybe"), "{err}");
    let err = bad("short.txt", "500100 600100 -1.2\n500102 600100\n");
    assert!(err.contains("line 2"), "{err}");
}

/// Check 5: `add` writes a reference, not the points, and no stage changes state.
#[test]
#[ignore = "until #583: owd survey-points add (spec 0035, section 3, P4)"]
fn add_writes_a_reference_and_no_stage_changes_state() {
    let exp = expected();
    let (dir, doc) = work("add");
    let status_before = json(&["status", &doc, "--json"]);
    let size_before = std::fs::metadata(&doc).unwrap().len();
    json(&[
        "survey-points",
        "add",
        &doc,
        &survey(&dir, "soundings.laz"),
        "--json",
    ]);
    let view = common::read_view(&doc);
    let rec = &view["inputs"]["survey_points"]["files"][0];
    assert_eq!(
        rec["path"], "survey/soundings.laz",
        "relative to the design"
    );
    assert_eq!(rec["sha256"], exp["sha256"]["soundings.laz"]);
    assert_eq!(rec["format"], "laz");
    assert_eq!(rec["crs"], EPSG);
    assert_eq!(rec["crs_from"], "file");
    assert_eq!(rec["kind_rule"], "synthetic");
    assert_eq!(rec["kind_from"], "auto");
    assert_eq!(f(&rec["level_shift_m"]), 0.0);
    assert_eq!(
        (
            n(&rec["points"]),
            n(&rec["measured"]),
            n(&rec["interpolated"]),
            n(&rec["not_stated"])
        ),
        (
            n(&exp["measured"]) + n(&exp["interpolated"]),
            n(&exp["measured"]),
            n(&exp["interpolated"]),
            0
        )
    );
    // The points are not in the design.
    let text = std::fs::read_to_string(&doc).unwrap();
    let probe = format!("{}", f(&exp["probes"][0]["northing"]));
    assert!(!text.contains(&probe), "the design holds no point");
    assert!(
        std::fs::metadata(&doc).unwrap().len() < size_before + 2048,
        "the design grew by a reference only"
    );
    // No stage changed state.
    assert_eq!(json(&["status", &doc, "--json"]), status_before);

    // A second option sees the same reference.
    let o = owd(&["option", "new", &doc, "Second"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let o = owd(&["option", "activate", &doc, "Second"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(
        common::read_view(&doc)["inputs"]["survey_points"],
        view["inputs"]["survey_points"]
    );

    // `remove` takes it away, and still nothing changes state.
    json(&["survey-points", "remove", &doc, "--json"]);
    assert!(common::read_view(&doc)["inputs"]["survey_points"].is_null());

    // A level shift is recorded.
    json(&[
        "survey-points",
        "add",
        &doc,
        &survey(&dir, "soundings.csv"),
        "--crs",
        EPSG,
        "--level-shift",
        "0.3",
        "--json",
    ]);
    let rec = &common::read_view(&doc)["inputs"]["survey_points"]["files"][0];
    assert_eq!(rec["crs_from"], "stated");
    near(f(&rec["level_shift_m"]), 0.3, 1e-12, "the level shift");
}

/// Check 6: on open, a changed file gives a note and a missing one a warning; the design opens.
#[test]
#[ignore = "until #583: the reference on open (spec 0035, section 3, P4)"]
fn a_changed_file_says_so_and_a_missing_one_does_not_stop_the_design() {
    let (dir, doc) = work("open");
    json(&[
        "survey-points",
        "add",
        &doc,
        &survey(&dir, "soundings.laz"),
        "--json",
    ]);
    let o = owd(&["status", &doc]);
    assert!(o.status.success());
    assert!(
        !stderr(&o).contains("survey points"),
        "no note when nothing changed: {}",
        stderr(&o)
    );

    std::fs::copy(
        survey(&dir, "soundings-source-id.laz"),
        survey(&dir, "soundings.laz"),
    )
    .unwrap();
    let o = owd(&["status", &doc]);
    assert!(o.status.success());
    assert!(
        stderr(&o).contains("the survey points changed"),
        "{}",
        stderr(&o)
    );

    std::fs::remove_file(survey(&dir, "soundings.laz")).unwrap();
    let o = owd(&["status", &doc]);
    assert!(o.status.success(), "the design still opens");
    assert!(
        stderr(&o).contains("survey points file not found: survey/soundings.laz"),
        "{}",
        stderr(&o)
    );
}

/// Check 7: the points in a band of a cross-section and of the long section.
#[test]
#[ignore = "until #583: owd survey-points section (spec 0035, section 6, P5)"]
fn section_gives_the_points_within_the_band_with_their_kind_and_the_fit() {
    let (dir, doc) = work("section");
    json(&[
        "survey-points",
        "add",
        &doc,
        &survey(&dir, "soundings.laz"),
        "--json",
    ]);
    let cut = |args: &[&str]| {
        let mut all = vec!["survey-points", "section", doc.as_str()];
        all.extend_from_slice(args);
        all.push("--json");
        json(&all)
    };
    // Rows of points are 6.25 m apart along the river, so a band of ±4 m always holds some.
    let narrow = cut(&["--chainage", "1000", "--band", "4"]);
    let wide = cut(&["--chainage", "1000", "--band", "10"]);
    near(f(&narrow["band_m"]), 4.0, 1e-12, "the band");
    let pts = narrow["points"].as_array().expect("points");
    assert!(!pts.is_empty(), "points in the band");
    for p in pts {
        assert!(f(&p["distance_m"]).abs() <= 4.0 + 1e-9, "{p}");
        assert!(
            p["kind"] == "measured" || p["kind"] == "interpolated",
            "{p}"
        );
    }
    assert!(
        wide["points"].as_array().unwrap().len() > pts.len(),
        "a wider band holds more points"
    );

    // The long section: sorted by chainage, within the band of the design line, and the fit is the
    // fixtures' known answer.
    let long = cut(&["--long", "--band", "3"]);
    let pts = long["points"].as_array().expect("points");
    assert!(pts.len() > 100, "points along the design line");
    let ch: Vec<f64> = pts.iter().map(|p| f(&p["chainage_m"])).collect();
    assert!(ch.windows(2).all(|w| w[0] <= w[1]), "sorted by chainage");
    assert!(pts.iter().all(|p| f(&p["offset_m"]).abs() <= 3.0 + 1e-9));
    assert!(n(&long["fit"]["measured"]["n"]) > 0);
    near(
        f(&long["fit"]["measured"]["mean_m"]),
        0.0,
        0.01,
        "DEM minus measured",
    );
    near(
        f(&long["fit"]["interpolated"]["mean_m"]),
        -0.5,
        0.01,
        "DEM minus interpolated",
    );
}

/// Check 8: `compare` gives DEM minus point level by kind, with the fixtures' known answers.
#[test]
#[ignore = "until #583: owd survey-points compare (spec 0035, section 7, P5)"]
fn compare_gives_the_known_bias_of_each_kind() {
    let exp = expected();
    let (dir, doc) = work("compare");
    json(&[
        "survey-points",
        "add",
        &doc,
        &survey(&dir, "soundings.laz"),
        "--json",
    ]);
    let got = json(&["survey-points", "compare", &doc, "--json"]);
    assert_eq!(n(&got["measured"]["n"]), n(&exp["measured"]));
    assert_eq!(n(&got["interpolated"]["n"]), n(&exp["interpolated"]));
    assert_eq!(n(&got["not_stated"]["n"]), 0);
    assert_eq!(n(&got["outside_dem"]), 0);
    near(f(&got["measured"]["mean_m"]), 0.0, 0.01, "measured mean");
    near(f(&got["measured"]["max_abs_m"]), 0.0, 0.01, "measured max");
    near(
        f(&got["interpolated"]["mean_m"]),
        -f(&exp["interpolated_bias_m"]),
        0.01,
        "interpolated mean",
    );
    near(
        f(&got["interpolated"]["rms_m"]),
        f(&exp["interpolated_bias_m"]),
        0.01,
        "interpolated RMS",
    );
}
