//! The window optimiser's result holds R_min wherever the starting line did: a window
//! that changes the line's length moves where the radius check reads every place after it, so a
//! coarse bend far from any window can read under R_min on the joined line.
//!
//! Label: property

use owd_core::geom::overlay::PolygonIndex;
use owd_core::geom::{Pt, linear};
use owd_core::optimise::lattice::LatticeConfig;
use owd_core::optimise::window::line::radius_reading;
use owd_core::optimise::window::run::{
    Adopted, JoinVerdict, WindowConfig, WindowInputs, WindowsResult, join_verdict, optimise_windows,
};
use owd_core::optimise::window::scorer::HalfWidthRule;
use owd_core::synthetic::window::{self as fx, path, river_of};

const R_MIN: f64 = 300.0;
const LOA: f64 = 75.0;
const BW: f64 = 30.0;

/// The coarse lattice of `window_cases.rs`.
fn coarse() -> WindowConfig {
    let mut c = WindowConfig::defaults(R_MIN, LOA, BW, 4.0);
    c.lattice.n_heading = 32;
    c.lattice.pitch_m = 16.0;
    c.lattice.straight_len_m = Some(32.0);
    c.lattice.radii_m = Some(owd_core::optimise::window::run::geometric_radii(
        R_MIN, 6, 8.0,
    ));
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
    c
}

/// A bend of `r` turning `turn` radians left from the pose `(x, y, th)`, drawn as chords of `seg`
/// metres with their ends on the arc (a coarse line, as a polished or hand-drawn line can be).
fn coarse_arc(x: f64, y: f64, th: f64, r: f64, turn: f64, seg: f64) -> (Vec<Pt>, (f64, f64, f64)) {
    let n = (r * turn / seg).round() as usize;
    let dth = seg / r;
    let pts = (1..=n)
        .map(|i| {
            let a = i as f64 * dth;
            let (lx, ly) = (r * libm::sin(a), r * (1.0 - libm::cos(a)));
            [
                x + libm::cos(th) * lx - libm::sin(th) * ly,
                y + libm::sin(th) * lx + libm::cos(th) * ly,
            ]
        })
        .collect();
    let a = n as f64 * dth;
    let (lx, ly) = (r * libm::sin(a), r * (1.0 - libm::cos(a)));
    (
        pts,
        (
            x + libm::cos(th) * lx - libm::sin(th) * ly,
            y + libm::sin(th) * lx + libm::cos(th) * ly,
            th + a,
        ),
    )
}

/// The hump reach of `window_cases.rs` (a 3 km straight river, the starting line humping 30 m into
/// a 15 m bank over 800 m in its middle), run on into a bend of `bend_r` drawn in 40 m chords. The
/// straight before the bend is `lead_m` long and the one after it `tail_m`; the bend reach is
/// frozen, so no window touches it. Returns the fixture and the frozen reach.
fn hump_then_coarse_bend(lead_m: f64, tail_m: f64, bend_r: f64) -> (fx::WindowFixture, (f64, f64)) {
    let mut f = fx::hump_reach(3000.0, 80.0, 30.0, 800.0, 15.0);
    let (turn, seg) = (0.6, 40.0);
    let mut line = f.start_line.clone();
    line.push([3000.0 + lead_m, 0.0]);
    let frozen_from = linear::length(&line) - 0.5 * lead_m;
    let (arc, (x, y, th)) = coarse_arc(3000.0 + lead_m, 0.0, 0.0, bend_r, turn, seg);
    line.extend(arc);
    line.push([x + tail_m * libm::cos(th), y + tail_m * libm::sin(th)]);
    let frozen = (frozen_from, linear::length(&line));
    // The river: the straight reach, then the same bend drawn finely, and on past the end.
    let centre = path(
        (-fx::RUN_ON_M, 0.0, 0.0),
        &[
            (f64::INFINITY, fx::RUN_ON_M + 3000.0 + lead_m),
            (bend_r, (turn / (seg / bend_r)).round() * seg / bend_r),
            (f64::INFINITY, tail_m + fx::RUN_ON_M),
        ],
        5.0,
    );
    f.river = river_of(&centre, 40.0);
    f.centreline = centre;
    f.start_line = line;
    let r = PolygonIndex::new(&f.river);
    f.ground = Box::new(move |x, y| {
        if r.contains_xy([x, y]) {
            fx::BED_M
        } else if y > 0.0 && x < 3000.0 {
            15.0
        } else {
            fx::BANK_M
        }
    });
    (f, frozen)
}

fn run(f: &fx::WindowFixture, frozen: (f64, f64), cfg: &WindowConfig) -> WindowsResult {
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
        weirs_m: vec![],
        cut_throughs_m: vec![],
        forced_stretches_m: vec![],
        permitted_m: vec![],
        frozen_m: vec![frozen],
        clock: &clock,
        cancel: &never,
    };
    optimise_windows(&inp, cfg).unwrap()
}

/// The case that showed the fault: the window over the hump is adopted and shortens the line by
/// about 2.8 m, so every 10 m sample of the radius check after it moves. The coarse bend 1.5 km on
/// reads 297 m on the starting line (a pass at R_min 300 m) and 286 m on the joined line: a failure
/// no window holds. The window is undone and the result holds R_min where the start did.
#[test]
fn a_window_that_moves_the_check_onto_a_failure_downstream_is_undone() {
    let cfg = coarse();
    let (f, frozen) = hump_then_coarse_bend(600.0, 605.0, 320.0);
    let (r0, ok0) = radius_reading(&f.start_line, R_MIN);
    assert!(ok0, "the starting line holds R_min: {r0:.1} m");
    let out = run(&f, frozen, &cfg);
    assert!(
        out.radius_ok,
        "the result reads {:.1} m against {r0:.1} m for the start; warnings {:?}",
        out.min_radius_m, out.warnings
    );
    let hump = out
        .windows
        .iter()
        .find(|w| w.pass == 1 && w.start_m < 1500.0 && w.end_m > 1500.0)
        .expect("a window holds the hump");
    assert_eq!((hump.adopted, hump.reason), (Adopted::None, "radius"));
    assert!(out.min_radius_m >= r0 - 1e-6, "{:.1}", out.min_radius_m);
}

/// The negative control: 4 m more straight before the bend and the joined line's samples miss the
/// bend's corners; the window over the hump stays adopted and the line is much cheaper.
#[test]
fn a_window_whose_shift_leaves_the_bend_holding_r_min_is_kept() {
    let cfg = coarse();
    let (f, frozen) = hump_then_coarse_bend(604.0, 605.0, 320.0);
    assert!(radius_reading(&f.start_line, R_MIN).1);
    let out = run(&f, frozen, &cfg);
    assert!(out.radius_ok, "{:.1}", out.min_radius_m);
    assert!(
        out.windows.iter().any(|w| w.adopted == Adopted::Found),
        "{:?}",
        out.windows
            .iter()
            .map(|w| (w.reason, w.gain_pct))
            .collect::<Vec<_>>()
    );
    assert!(out.result_total.cost < 0.9 * out.start_total.cost);
}

/// A failure no window holds: the frozen bend is drawn at 250 m, under R_min, so the
/// starting line fails there and no window may mend it. The result fails R_min too, and its final
/// warning says so, with both readings.
#[test]
fn a_result_that_still_fails_r_min_says_so_in_its_last_warning() {
    let cfg = coarse();
    let (f, frozen) = hump_then_coarse_bend(600.0, 605.0, 250.0);
    let (r0, ok0) = radius_reading(&f.start_line, R_MIN);
    assert!(!ok0, "the starting line fails R_min: {r0:.1} m");
    let out = run(&f, frozen, &cfg);
    assert!(!out.radius_ok, "{:.1}", out.min_radius_m);
    let want = format!(
        "the result reads {:.0} m, under R_min ({R_MIN:.0} m); the starting line read {r0:.0} m",
        out.min_radius_m
    );
    assert_eq!(
        out.warnings.last(),
        Some(&want),
        "all warnings: {:?}",
        out.warnings
    );
}

/// A line of straights and arcs: `(radius, turn)` as [`path`] reads them, from the origin.
fn line(parts: &[(f64, f64)]) -> Vec<Pt> {
    path((0.0, 0.0, 0.0), parts, 2.0)
}

/// The lattice the join check reads (R_min, no minimum straight).
fn lattice() -> LatticeConfig {
    let mut lat = LatticeConfig::new(R_MIN);
    lat.min_straight_m = 0.0;
    lat
}

/// Two new failures: one far from any window (at about 470 m), one inside the adopted window (at
/// about 2,120 m). The first one is no window's doing on its own, but it must not hide the second: the window
/// that holds the second is undone, not the one before the first.
#[test]
fn a_failure_no_window_holds_does_not_hide_one_a_window_holds() {
    let inf = f64::INFINITY;
    let cur = line(&[
        (inf, 400.0),
        (2.0 * R_MIN, 0.6),
        (inf, 1500.0),
        (2.0 * R_MIN, -0.6),
        (inf, 600.0),
    ]);
    let joined = line(&[
        (inf, 400.0),
        (0.8 * R_MIN, 0.6),
        (inf, 1500.0),
        (0.8 * R_MIN, -0.6),
        (inf, 600.0),
    ]);
    assert_eq!(
        join_verdict(
            &cur,
            &joined,
            &[(0.0, 100.0), (1900.0, 2400.0)],
            &[true, true],
            &lattice()
        ),
        JoinVerdict::Undo(1, "radius")
    );
}

/// The starting line fails R_min by a little (0.97 R_min, under the 2 % reading tolerance); the
/// window makes the same bend much tighter (0.8 R_min). The start's own failure nearby does not
/// excuse it.
#[test]
fn a_window_that_makes_the_starts_own_failure_worse_is_undone() {
    let inf = f64::INFINITY;
    let at = |r: f64| line(&[(inf, 800.0), (r, 0.6), (inf, 800.0)]);
    let (cur, joined) = (at(0.97 * R_MIN), at(0.8 * R_MIN));
    assert!(!radius_reading(&cur, R_MIN).1);
    assert_eq!(
        join_verdict(&cur, &joined, &[(500.0, 1300.0)], &[true], &lattice()),
        JoinVerdict::Undo(0, "radius")
    );
    // The same bend no tighter than the start's: kept.
    assert_eq!(
        join_verdict(&cur, &cur, &[(500.0, 1300.0)], &[true], &lattice()),
        JoinVerdict::Keep(vec![])
    );
}

/// A crossing no adopted window holds is said, and the radius check still runs after it.
#[test]
fn a_crossing_no_window_holds_does_not_hide_a_radius_failure() {
    let inf = f64::INFINITY;
    // A full turn and a bit, on a gentle circle, early on: the line crosses itself there.
    let looped = |r: f64| {
        line(&[
            (inf, 300.0),
            (3.0 * R_MIN, 6.6),
            (inf, 1500.0),
            (r, 0.6),
            (inf, 600.0),
        ])
    };
    let cur = line(&[
        (inf, 300.0),
        (inf, 3.0 * R_MIN * 6.6),
        (inf, 1500.0),
        (2.0 * R_MIN, 0.6),
        (inf, 600.0),
    ]);
    let joined = looped(0.8 * R_MIN);
    let len = owd_core::geom::linear::length(&joined);
    let span = (len - 900.0, len - 400.0);
    assert_eq!(
        join_verdict(&cur, &joined, &[span], &[true], &lattice()),
        JoinVerdict::Undo(0, "radius")
    );
}
