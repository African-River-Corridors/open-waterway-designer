//! The window optimiser's four guarantees, end to end, on short synthetic rivers sized for every
//! pull request (a few windows, the coarse lattice of `window_cases.rs`). The result holds R_min
//! where the starting line held it, makes no new short straight between opposite curves, does not
//! cross itself, and is never dearer than the starting line. They run on every pull request; the
//! long runs stay nightly (`window_cases::s2`, `owd-format::optimise_windows`). The undo for R_min
//! has its own pull-request case in `window_radius_gap.rs`.
//!
//! Label: property

use owd_core::geom::Pt;
use owd_core::geom::overlay::PolygonIndex;
use owd_core::optimise::window::line::{radius_reading, short_reversals};
use owd_core::optimise::window::run::{
    Adopted, WindowConfig, WindowInputs, WindowsResult, geometric_radii, optimise_windows,
};
use owd_core::optimise::window::scorer::HalfWidthRule;
use owd_core::synthetic::window::{self as fx, WindowFixture, path, river_of};

const R_MIN: f64 = 300.0;
const LOA: f64 = 75.0;
const BW: f64 = 30.0;

/// The coarse lattice of `window_cases.rs`, one pass.
fn coarse() -> WindowConfig {
    let mut c = WindowConfig::defaults(R_MIN, LOA, BW, 4.0);
    c.lattice.n_heading = 32;
    c.lattice.pitch_m = 16.0;
    c.lattice.straight_len_m = Some(32.0);
    c.lattice.radii_m = Some(geometric_radii(R_MIN, 6, 8.0));
    c.lattice.goal_pos_tol_m = Some(8.0);
    c.lattice = c.lattice.validated().unwrap();
    c.cell_m = 4.0;
    c.search_dx_m = 4.0;
    c.search_ds_m = 12.0;
    c.section.maxw_m = 120.0;
    c.section.dx_m = 2.0;
    c.corridor_half_m = 250.0;
    if let Some(p) = c.polish.as_mut() {
        p.spacings_m = vec![R_MIN / 2.4, R_MIN / 1.44];
        p.station_m = 30.0;
    }
    c.window_time_s = 1.0e9;
    c.second_pass = false;
    c
}

fn run(f: &WindowFixture, cfg: &WindowConfig, weirs_m: Vec<f64>) -> WindowsResult {
    let index = PolygonIndex::new(&f.river);
    let sampler = f.sampler();
    let level = |_: f64| fx::WATER_LEVEL_M;
    let clock = || 0.0;
    let never = || false;
    let rule = HalfWidthRule::new(0.5 * BW, 2000.0, |r: f64| 0.6 * LOA * LOA / r.max(R_MIN));
    let inp = WindowInputs {
        line: &f.start_line,
        river: &f.river,
        river_index: &index,
        centreline: Some(&f.centreline),
        terrain: &sampler,
        plan_area: false,
        level: &level,
        rule: &rule,
        weirs_m,
        cut_throughs_m: vec![],
        forced_stretches_m: vec![],
        permitted_m: vec![],
        frozen_m: vec![],
        clock: &clock,
        cancel: &never,
    };
    optimise_windows(&inp, cfg).unwrap()
}

/// The minimum straight the window lattice holds: one vessel length, in whole straight primitives.
fn held_straight(cfg: &WindowConfig) -> f64 {
    let sl = cfg.lattice.straight_len_m.unwrap();
    (cfg.lattice.min_straight_m / sl - 1e-9).ceil() * sl
}

/// The four guarantees of the result against the starting line, read on the lines themselves.
fn holds_the_guarantees(start: &[Pt], out: &WindowsResult, cfg: &WindowConfig) {
    let (r0, ok0) = radius_reading(start, R_MIN);
    assert!(ok0, "the starting line holds R_min: {r0:.1} m");
    let (r, ok) = radius_reading(&out.line, R_MIN);
    assert!(
        ok && out.radius_ok,
        "R_min: the result reads {r:.1} m where the start read {r0:.1} m; warnings {:?}",
        out.warnings
    );
    let tol = 2.0 * cfg.lattice.pitch_m;
    let before = short_reversals(start, R_MIN, held_straight(cfg), tol);
    let after = short_reversals(&out.line, R_MIN, held_straight(cfg), tol);
    assert!(
        after.len() <= before.len() && out.short_straights.len() <= before.len(),
        "a new short straight between opposite curves (chainage, length): {after:?}"
    );
    assert!(
        out.self_crossing_m.is_none(),
        "the result crosses itself at {:?} m",
        out.self_crossing_m
    );
    assert!(
        out.result_total.cost <= out.start_total.cost * 1.005,
        "dearer: {} -> {}",
        out.start_total.cost,
        out.result_total.cost
    );
    assert_eq!(out.line[0], start[0]);
    assert_eq!(out.line[out.line.len() - 1], start[start.len() - 1]);
}

/// A straight river 200 m wide whose deep water lies 40 m right of the middle up to a weir at
/// 1,200 m and 40 m left of it after; shoals over grade elsewhere in the river. The starting line
/// runs up the middle, over the shoals. Each window alone moves onto the deep water and back to
/// the weir, curving as late as it can; the two together meet at the weir in an S-bend with no
/// straight between its curves.
fn s_at_a_weir() -> WindowFixture {
    let len = 2400.0;
    let start_line = path((0.0, 0.0, 0.0), &[(f64::INFINITY, len)], 10.0);
    let centreline = path(
        (-fx::RUN_ON_M, 0.0, 0.0),
        &[(f64::INFINITY, len + 2.0 * fx::RUN_ON_M)],
        10.0,
    );
    let river = river_of(&centreline, 100.0);
    let r = PolygonIndex::new(&river);
    WindowFixture {
        start_line,
        centreline,
        river,
        ground: Box::new(move |x, y| {
            if !r.contains_xy([x, y]) {
                return fx::BANK_M;
            }
            let deep = if x < 1200.0 { -40.0 } else { 40.0 };
            if (y - deep).abs() < 35.0 {
                fx::BED_M
            } else {
                8.0
            }
        }),
    }
}

/// No new short straight: the two windows' S-bend at the weir is caught and one of them undone,
/// for `short_straight`; the other keeps its line, so the result is still much cheaper.
#[test]
fn two_windows_that_meet_in_an_s_bend_at_a_weir_leave_no_short_straight() {
    let cfg = {
        let mut c = coarse();
        c.weir_straight_m = 0.0;
        c
    };
    let f = s_at_a_weir();
    let out = run(&f, &cfg, vec![1200.0]);
    holds_the_guarantees(&f.start_line, &out, &cfg);
    let reasons: Vec<_> = out.windows.iter().map(|w| (w.adopted, w.reason)).collect();
    assert_eq!(out.windows.len(), 2, "{reasons:?}");
    assert!(
        out.windows.iter().any(|w| w.reason == "short_straight")
            && out.windows.iter().any(|w| w.adopted == Adopted::Found),
        "{reasons:?}"
    );
    assert!(
        out.result_total.cost < 0.9 * out.start_total.cost,
        "{} -> {}",
        out.start_total.cost,
        out.result_total.cost
    );
}

/// S2 on one thread, as it is: a bend against a spur, with arms of 400 m. The line moves off the
/// spur, much cheaper, and holds the four guarantees.
#[test]
fn a_bend_against_a_spur_moves_off_it_and_holds_the_guarantees() {
    let mut cfg = coarse();
    cfg.window_max_m = 4000.0;
    let f = fx::bend_against_spur(250.0, 60.0, 400.0, R_MIN);
    let out = run(&f, &cfg, vec![]);
    holds_the_guarantees(&f.start_line, &out, &cfg);
    assert!(
        out.windows.iter().any(|w| w.adopted == Adopted::Found),
        "{:?}",
        out.windows
    );
    assert!(
        out.result_total.cost <= 0.8 * out.start_total.cost,
        "{} -> {}",
        out.start_total.cost,
        out.result_total.cost
    );
}
