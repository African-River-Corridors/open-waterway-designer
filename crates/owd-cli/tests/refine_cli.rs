//! `owd refine` (spec 0034): the window optimiser as a command of its own, after `owd optimise`,
//! on the synthetic river and a GeoTIFF DEM written from its terrain, with a short straight river
//! line. `owd optimise --method windows` is refused with the way to it. No real place or result.
//!
//! Label: property

use owd_core::geom::Pt;
use owd_core::synthetic::{RiverParams, synthetic_river};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tiff::encoder::{TiffEncoder, colortype};
use tiff::tags::Tag;

mod common;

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
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("owd-refine-{name}"));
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
    let doc = dir.join("refine.owd").to_str().unwrap().to_string();
    let dem = dir.join("river-dem.tif");
    write_dem(&dem);
    let (c, p, dem) = (
        c.to_str().unwrap(),
        p.to_str().unwrap(),
        dem.to_str().unwrap(),
    );
    for s in [
        vec!["new", &doc, "--title", "Refine", "--date", "2026-11-28"],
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

/// The run view of the design's active option: its stages hold the refine stage (spec 0033).
fn read_doc(doc: &str) -> Value {
    common::read_view(doc)
}

/// A coarse window optimiser, written into the file, so the command runs in seconds.
fn coarse(doc: &str) {
    let mut d = read_doc(doc);
    d["stages"]["refine"] = json!({
        "settings": {
            "n_heading": 32, "pitch_m": 16.0, "cell_m": 4.0, "n_radii": 4,
            "search_rake_step_m": 4.0, "search_ds_m": 12.0, "second_pass": false,
            "polish_spacings_m": [150.0], "polish_station_m": 30.0,
            "max_expand": 200000, "threads": 1,
            "window_target_m": 500.0, "window_min_m": 300.0, "window_max_m": 700.0,
        },
        "results": null,
        "depends_on": null,
    });
    common::write_view(doc, &d);
}

#[test]
fn optimise_refuses_the_window_method_and_names_owd_refine() {
    let dir = work_dir("method");
    let doc = design(&dir);
    let o = run(&["optimise", &doc, "--method", "windows"]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(err(&o).contains("use `owd refine`"), "{}", err(&o));
    assert!(read_doc(&doc)["stages"]["optimise"]["results"].is_null());
}

#[test]
fn owd_refine_runs_after_optimise_and_off_switches_it_off() {
    let dir = work_dir("run");
    let doc = design(&dir);
    // Before the optimise stage has run, refused in plain words.
    let o = run(&["refine", &doc]);
    assert_eq!(code(&o), 2, "{}", out(&o));
    assert!(err(&o).contains("optimise"), "{}", err(&o));

    let o = run(&["optimise", &doc, "--lifts", "0.5,1"]);
    assert!(code(&o) <= 1, "{}", err(&o));
    coarse(&doc);
    let o = run(&["refine", &doc]);
    assert!(code(&o) <= 1, "{}", err(&o));
    assert!(out(&o).contains("window"), "{}", out(&o));
    let d = read_doc(&doc);
    assert_eq!(d["stages"]["refine"]["settings"]["enabled"], json!(true));
    assert_eq!(
        d["stages"]["refine"]["results"]["design_line"]["method"],
        json!("windows")
    );
    assert_eq!(
        d["stages"]["optimise"]["results"]["design_line"]["method"],
        json!("lattice")
    );

    let o = run(&["refine", &doc, "--off"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let off = read_doc(&doc);
    assert_eq!(off["stages"]["refine"]["settings"]["enabled"], json!(false));
    assert_eq!(
        off["stages"]["refine"]["results"],
        d["stages"]["refine"]["results"]
    );
}
