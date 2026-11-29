//! `owd import --weir-sites` and what `owd optimise` prints of them (spec 0029, weir sites from
//! the engineer), on the synthetic river and a GeoTIFF DEM written from its terrain, with a short
//! straight river line. No real place or result.
//!
//! Label: property

mod common;

use owd_core::geom::Pt;
use owd_core::synthetic::{RiverParams, synthetic_river};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tiff::encoder::{TiffEncoder, colortype};
use tiff::tags::Tag;

const SHIFT: Pt = [500_000.0, 600_000.0];
const UTM30: &str = r#","crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:EPSG::32630"}}"#;

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_owd"))
        .args(args)
        .output()
        .expect("owd runs")
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn code(o: &Output) -> i32 {
    o.status.code().expect("exited normally")
}

fn work_dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("owd-sites-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The synthetic river's terrain as a float32 GeoTIFF in UTM 30N, 10 m pixels.
fn write_dem(path: &Path) {
    let river = synthetic_river(RiverParams::default()).unwrap();
    let (x0, y1, px) = (SHIFT[0] - 400.0, SHIFT[1] + 900.0, 10.0);
    let (w, h) = (700usize, 180usize);
    let data: Vec<f32> = (0..h)
        .flat_map(|r| (0..w).map(move |c| (r, c)))
        .map(|(r, c)| {
            let (x, y) = (x0 + (c as f64 + 0.5) * px, y1 - (r as f64 + 0.5) * px);
            river.terrain(x - SHIFT[0], y - SHIFT[1]) as f32
        })
        .collect();
    let file = std::fs::File::create(path).unwrap();
    let mut enc = TiffEncoder::new(file).unwrap();
    let mut img = enc
        .new_image::<colortype::Gray32Float>(w as u32, h as u32)
        .unwrap();
    img.encoder()
        .write_tag(Tag::Unknown(33550), &[px, px, 0.0][..])
        .unwrap();
    img.encoder()
        .write_tag(Tag::Unknown(33922), &[0.0, 0.0, 0.0, x0, y1, 0.0][..])
        .unwrap();
    let keys: [u16; 16] = [1, 1, 0, 3, 1024, 0, 1, 1, 1025, 0, 1, 1, 3072, 0, 1, 32630];
    img.encoder()
        .write_tag(Tag::Unknown(34735), &keys[..])
        .unwrap();
    img.write_data(&data).unwrap();
}

/// A design on a straight 1 km river line, sized, aligned, with a DEM and a water level of 0.
fn design(dir: &Path) -> String {
    let river = synthetic_river(RiverParams::default()).unwrap();
    let ring: Vec<Pt> = river
        .polygon
        .exterior
        .iter()
        .map(|p| [p[0] + SHIFT[0], p[1] + SHIFT[1]])
        .collect();
    let line = [[SHIFT[0], SHIFT[1]], [SHIFT[0] + 1000.0, SHIFT[1]]];
    let c = dir.join("centreline.geojson");
    let p = dir.join("polygon.geojson");
    std::fs::write(
        &c,
        format!(
            r#"{{"type":"LineString"{UTM30},"coordinates":{}}}"#,
            json!(line)
        ),
    )
    .unwrap();
    std::fs::write(
        &p,
        format!(
            r#"{{"type":"Polygon"{UTM30},"coordinates":{}}}"#,
            json!([ring])
        ),
    )
    .unwrap();
    let doc = dir.join("sites.owd").to_str().unwrap().to_string();
    let dem = dir.join("river-dem.tif");
    write_dem(&dem);
    let (c, p, dem) = (
        c.to_str().unwrap(),
        p.to_str().unwrap(),
        dem.to_str().unwrap(),
    );
    for s in [
        vec!["new", &doc, "--title", "Sites", "--date", "2026-11-27"],
        vec![
            "import",
            &doc,
            "--centreline",
            c,
            "--polygon",
            p,
            "--dem",
            dem,
        ],
        vec![
            "size",
            &doc,
            "--rule-set",
            "pianc-wg141",
            "--set-input",
            "se_quality=B",
            "--vessel",
            "CEMT_IV",
            "--draught",
            "2.5",
        ],
        vec!["align", &doc, "--method", "rolling-circle"],
        vec!["import", &doc, "--water-level", "0"],
    ] {
        let o = run(&s);
        assert_eq!(code(&o), 0, "{s:?}: {}", err(&o));
    }
    doc
}

/// The run view of the saved design's active option (format 0.6, spec 0033).
fn read_doc(doc: &str) -> Value {
    common::read_view(doc)
}

#[test]
fn a_csv_of_sites_imports_and_optimise_prints_the_sites_it_used() {
    let dir = work_dir("csv");
    let doc = design(&dir);
    let csv = dir.join("sites.csv");
    std::fs::write(&csv, "id,river_km,use\nW1,0.3,fixed\nW2,0.6\n").unwrap();
    let o = run(&["import", &doc, "--weir-sites", csv.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert!(
        out(&o).contains("weir sites: 2 (1 fixed, 1 candidate)"),
        "{}",
        out(&o)
    );
    let saved = read_doc(&doc);
    assert_eq!(
        saved["inputs"]["weir_sites"],
        json!([
            {"id": "W1", "chainage_m": 300.0, "use": "fixed"},
            {"id": "W2", "chainage_m": 600.0, "use": "candidate"},
        ])
    );

    let o = run(&["optimise", &doc, "--lifts", "0.5,1"]);
    assert!(code(&o) <= 1, "{}", err(&o));
    let text = out(&o);
    assert!(
        text.contains("weir sites: 2 from the engineer (1 fixed, 1 candidate); "),
        "{text}"
    );
    assert!(
        text.contains("  weir  site  use        river km  lift m  pool m"),
        "{text}"
    );
    assert!(
        text.contains("  1     W1    fixed         0.300 "),
        "{text}"
    );
    let weirs = read_doc(&doc)["stages"]["optimise"]["results"]["cascade"]["weirs"].clone();
    assert_eq!(weirs[0]["site_id"], "W1");
    assert_eq!(weirs[0]["use"], "fixed");
}

#[test]
fn a_point_off_the_river_is_refused_by_its_id() {
    let dir = work_dir("geojson");
    let doc = design(&dir);
    let pt = |id: &str, x: f64, y: f64| {
        json!({"type": "Feature", "properties": {"id": id},
               "geometry": {"type": "Point", "coordinates": [SHIFT[0] + x, SHIFT[1] + y]}})
    };
    let gj = dir.join("sites.geojson");
    std::fs::write(
        &gj,
        format!(
            r#"{{"type":"FeatureCollection"{UTM30},"features":{}}}"#,
            json!([pt("N1", 200.0, 10.0), pt("FAR", 500.0, 300.0)])
        ),
    )
    .unwrap();
    let o = run(&["import", &doc, "--weir-sites", gj.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(err(&o).contains("FAR"), "{}", err(&o));
    // A wider snap distance takes it.
    let o = run(&[
        "import",
        &doc,
        "--weir-sites",
        gj.to_str().unwrap(),
        "--site-snap",
        "400",
    ]);
    assert_eq!(code(&o), 0, "{}", err(&o));
}

#[test]
fn with_no_sites_optimise_chooses_no_weirs_and_says_so() {
    let dir = work_dir("none");
    let doc = design(&dir);
    let o = run(&["optimise", &doc, "--lifts", "0.5,1"]);
    assert!(code(&o) <= 1, "{}", err(&o));
    assert!(
        out(&o).contains(
            "weirs: none (no weir sites given: no weirs; the water level is the inputs')"
        ),
        "{}",
        out(&o)
    );
    let saved = read_doc(&doc);
    assert_eq!(
        saved["stages"]["optimise"]["results"]["cascade"]["weirs"],
        json!([])
    );
}

/// Spec 0050: after the weir list, `owd optimise` prints where each lock and weir stand.
#[test]
fn optimise_prints_the_locks_and_weirs_on_the_channel_after_the_weir_list() {
    let dir = work_dir("lineup");
    let doc = design(&dir);
    let csv = dir.join("sites.csv");
    std::fs::write(&csv, "id,river_km,use\nW1,0.3,fixed\nW2,0.6\n").unwrap();
    let o = run(&["import", &doc, "--weir-sites", csv.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let o = run(&["optimise", &doc, "--lifts", "0.5,1"]);
    assert!(code(&o) <= 1, "{}", err(&o));
    let text = out(&o);
    let list = text.find("  weir  site  use").expect("the weir list");
    let table = text
        .find("locks and weirs on the channel\n")
        .unwrap_or_else(|| panic!("{text}"));
    assert!(table > list, "{text}");
    assert!(
        text.contains(
            "  weir  site  lock at design km  straight      weir at river km  weir in river  cut-through"
        ),
        "{text}"
    );
    assert!(text.contains("  1     W1    "), "{text}");
    let lineup = read_doc(&doc)["stages"]["optimise"]["results"]["lineup"].clone();
    assert_eq!(lineup["weirs"][0]["site_id"], "W1");
}
