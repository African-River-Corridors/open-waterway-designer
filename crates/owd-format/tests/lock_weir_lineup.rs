//! Spec 0050, the lock and the weir lined up with the channel: its ten acceptance checks (seven
//! and eight from amendment A1, nine from amendment A2).
//!
//! Every river here is synthetic and made in the test, in metres of a local plane. No real place
//! or result. The line-up is a pure function ([`line_up`]); the last tests run it through the
//! optimise stage and open the saved design again.
//!
//! Label: property.

use owd_core::geom::offset::{Cap, buffer_line};
use owd_core::geom::overlay::contains_xy;
use owd_core::geom::{Geometry, Polygon, Pt, linear};
use owd_format::design::design_line::cut_offs;
use owd_format::design::lineup::{
    DEFAULT_LOCK_SEARCH_M, DEFAULT_STRAIGHT_TOL_M, Lineup, LineupIn, LineupSettings, WeirAt,
    line_up,
};
use owd_format::design::structures::{StructuresIn, structures};
use owd_format::design::water_stage::{self, LockStep, Pool, WaterIn, WaterSource};
use owd_format::types::{Chainage, Polyline};

/// The river's half width, metres.
const HALF: f64 = 40.0;

fn settings(lock_straight_m: f64) -> LineupSettings {
    LineupSettings::new(lock_straight_m)
}

fn polygon_round(line: &[Pt], half: f64) -> Vec<Polygon> {
    match buffer_line(line, half, 8, Cap::Flat).unwrap() {
        Geometry::Polygon(p) => vec![p],
        Geometry::MultiPolygon(ps) => ps,
        g => panic!("{g:?}"),
    }
}

fn weir(number: usize, id: &str, river_m: f64) -> WeirAt {
    WeirAt {
        number,
        site_id: Some(id.into()),
        river_m,
    }
}

/// Two straights of 2 km joined by an arc of radius 600 m and length 600 m (one radian), turning
/// left, with a point every metre on the arc. Returns the line and the chainage of the arc's middle.
fn arc_river() -> (Vec<Pt>, f64) {
    let r = 600.0;
    let mut line: Vec<Pt> = (0..=20)
        .map(|i| [-2000.0 + 100.0 * i as f64, 0.0])
        .collect();
    for i in 1..=600 {
        let a = i as f64 / r;
        line.push([r * libm::sin(a), r - r * libm::cos(a)]);
    }
    let end = *line.last().unwrap();
    let dir = [libm::cos(1.0), libm::sin(1.0)];
    for i in 1..=20 {
        let d = 100.0 * i as f64;
        line.push([end[0] + d * dir[0], end[1] + d * dir[1]]);
    }
    (line, 2000.0 + 300.0)
}

fn arc_case(lock_search_m: f64) -> Lineup {
    let (line, mid) = arc_river();
    let polygons = polygon_round(&line, HALF);
    let mut s = settings(180.0);
    s.lock_search_m = lock_search_m;
    line_up(&LineupIn {
        line: &line,
        centre: &line,
        polygons: &polygons,
        weirs: &[weir(1, "W01", mid)],
        settings: s,
        cut_offs: None,
    })
}

#[test]
fn the_defaults_are_the_specs() {
    let s = LineupSettings::new(180.0);
    assert_eq!(s.lock_straight_m, 180.0);
    assert_eq!(s.lock_search_m, DEFAULT_LOCK_SEARCH_M);
    assert_eq!(DEFAULT_LOCK_SEARCH_M, 500.0);
    assert_eq!(s.straight_tol_m, DEFAULT_STRAIGHT_TOL_M);
    assert_eq!(DEFAULT_STRAIGHT_TOL_M, 1.0);
}

// 1. Lock moves to the straight.
#[test]
fn check_1_the_lock_moves_to_the_straight() {
    let l = arc_case(500.0);
    let w = &l.weirs[0];
    assert!(w.lock.on_straight, "{w:?}");
    assert!(w.lock.offset_m < 0.01, "{}", w.lock.offset_m);
    // On one of the two straights: 90 m (half the lock) clear of the arc.
    let on_first = w.lock.line_m <= 2000.0 - 90.0 + 1.0;
    let on_second = w.lock.line_m >= 2600.0 + 90.0 - 1.0;
    assert!(on_first || on_second, "{}", w.lock.line_m);
    assert!((w.lock.line_m - 2300.0).abs() <= 500.0);
    assert!(l.checks()["lock_on_straight"]["ok"].as_bool().unwrap());
}

// 2. No straight near.
#[test]
fn check_2_with_no_straight_near_the_lock_stays_and_the_check_names_it() {
    let l = arc_case(50.0);
    let w = &l.weirs[0];
    assert!(!w.lock.on_straight);
    assert!((w.lock.line_m - 2300.0).abs() < 1e-6, "{}", w.lock.line_m);
    // The sagitta of a 180 m arc of radius 600 m.
    let sagitta = 600.0 * (1.0 - libm::cos(90.0 / 600.0));
    assert!((sagitta - 6.74).abs() < 0.01);
    assert!(
        (w.lock.offset_m - sagitta).abs() < 0.1,
        "{}",
        w.lock.offset_m
    );
    let c = &l.checks()["lock_on_straight"];
    assert_eq!(c["ok"], false);
    let f = &c["failing"][0];
    assert_eq!(f["weir"], 1);
    assert_eq!(f["site_id"], "W01");
    assert!((f["offset_m"].as_f64().unwrap() - sagitta).abs() < 0.1);
    assert_eq!(f["limit_m"], 1.0);
    assert_eq!(f["straight_m"], 180.0);
    let why = w.warning().unwrap();
    assert!(
        why.starts_with("no straight of 180 m within 50 m: best stretch leaves its chord by 6.7"),
        "{why}"
    );
}

// 3. Weir square to the river.
#[test]
fn check_3_the_weir_is_square_to_the_river_and_spans_it() {
    // The river runs east along y = 0, 80 m wide; the design line crosses it at 10 degrees.
    let centre: Vec<Pt> = (0..=40)
        .map(|i| [-2000.0 + 100.0 * i as f64, 0.0])
        .collect();
    let polygons = polygon_round(&centre, HALF);
    let a = 10f64.to_radians();
    let line: Vec<Pt> = (-20..=20)
        .map(|i| {
            let d = 100.0 * i as f64;
            [d * libm::cos(a), d * libm::sin(a)]
        })
        .collect();
    let l = line_up(&LineupIn {
        line: &line,
        centre: &centre,
        polygons: &polygons,
        weirs: &[weir(1, "W01", 2000.0)],
        settings: settings(180.0),
        cut_offs: None,
    });
    let w = &l.weirs[0];
    assert!(w.cut.is_none());
    // The weir's line across is square to the river centreline: along y.
    let along = libm::atan2(w.weir.along[1], w.weir.along[0]).to_degrees();
    assert!(along.abs() < 0.5, "the river's heading at the weir {along}");
    let across = libm::atan2(w.weir.across[1], w.weir.across[0]).to_degrees();
    assert!((across - 90.0).abs() < 0.5, "the weir's line {across}");
    assert!(w.weir.in_river);
    assert!((w.weir.length_m - 80.0).abs() < 1.0, "{}", w.weir.length_m);
    assert!(contains_xy(&polygons, w.weir.at));
    assert!(l.checks()["weir_in_river"]["ok"].as_bool().unwrap());
}

// 4. Weir on land.
#[test]
fn check_4_a_weir_that_does_not_reach_both_banks_fails_by_name() {
    // The river polygon stops at x = 0; the centreline and the site go on beyond it.
    let centre: Vec<Pt> = (0..=40)
        .map(|i| [-2000.0 + 100.0 * i as f64, 0.0])
        .collect();
    let polygons = polygon_round(&centre[..=20], HALF);
    let l = line_up(&LineupIn {
        line: &centre,
        centre: &centre,
        polygons: &polygons,
        weirs: &[weir(1, "W01", 1000.0), weir(2, "W02", 3000.0)],
        settings: settings(180.0),
        cut_offs: None,
    });
    assert!(l.weirs[0].weir.in_river);
    assert!(!l.weirs[1].weir.in_river);
    let c = &l.checks()["weir_in_river"];
    assert_eq!(c["ok"], false);
    assert_eq!(c["failing"].as_array().unwrap().len(), 1);
    assert_eq!(c["failing"][0]["weir"], 2);
    assert_eq!(c["failing"][0]["site_id"], "W02");
    assert_eq!(
        l.weirs[1].warning().unwrap(),
        "weir does not reach both banks"
    );
}

/// A river with one meander loop round a neck: 8 km of straight from the west to the neck, the loop
/// north of it, and 8 km of straight to the east. The design line runs straight along y = 0 and
/// crosses the neck. Returns the centreline and the river chainage of the loop's two ends.
fn loop_river() -> (Vec<Pt>, f64, f64) {
    // An omega: control points smoothed four times (Chaikin), so the river has no corner.
    let mut pts: Vec<Pt> = vec![
        [-8000.0, 0.0],
        [-200.0, 0.0],
        [0.0, 0.0],
        [-200.0, 525.0],
        [-150.0, 1050.0],
        [300.0, 1312.5],
        [750.0, 1050.0],
        [800.0, 525.0],
        [600.0, 0.0],
        [800.0, 0.0],
        [8600.0, 0.0],
    ];
    for _ in 0..4 {
        let mut next = vec![pts[0]];
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            next.push([0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]]);
            next.push([0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]]);
        }
        next.push(*pts.last().unwrap());
        pts = next;
    }
    // Densify to 10 m.
    let len = linear::length(&pts);
    let centre: Vec<Pt> = (0..=(len / 10.0) as usize)
        .map(|i| linear::interpolate(&pts, (10.0 * i as f64).min(len)).unwrap())
        .collect();
    // The loop's ends: where the centreline leaves and rejoins y = 0 beside the neck.
    let first = centre.iter().position(|p| p[1] > HALF).unwrap();
    let last = centre.iter().rposition(|p| p[1] > HALF).unwrap();
    let (r0, r1) = (
        linear::project(&centre, centre[first]),
        linear::project(&centre, centre[last]),
    );
    (centre, r0, r1)
}

fn design_straight() -> Vec<Pt> {
    (0..=166)
        .map(|i| [-8000.0 + 100.0 * i as f64, 0.0])
        .collect()
}

fn loop_case(site_river_m: f64) -> (Lineup, Vec<Pt>, Vec<Polygon>, Vec<Pt>) {
    let (centre, _, _) = loop_river();
    let polygons = polygon_round(&centre, HALF);
    let line = design_straight();
    let l = line_up(&LineupIn {
        line: &line,
        centre: &centre,
        polygons: &polygons,
        weirs: &[weir(1, "W07", site_river_m)],
        settings: settings(180.0),
        cut_offs: None,
    });
    (l, line, polygons, centre)
}

/// Pool 0 at 10 m up to the site, pool 1 at 11.5 m beyond it, on river chainage.
fn two_pools(site_river_m: f64, river_len: f64) -> Vec<(f64, f64, f64)> {
    vec![(0.0, site_river_m, 10.0), (site_river_m, river_len, 11.5)]
}

// 5. Lock in the cut, weir on the loop.
#[test]
fn check_5_the_lock_stands_in_the_cut_and_the_weir_on_the_loop() {
    let (centre, r0, r1) = loop_river();
    let loop_m = r1 - r0;
    assert!(
        (2500.0..3500.0).contains(&loop_m),
        "the loop is about 3 km: {loop_m}"
    );
    let site = (r0 + r1) / 2.0;
    let (l, line, polygons, _) = loop_case(site);
    // The same with the design line's own cut-offs given, as the optimise stage gives them.
    let known = cut_offs(&line, &polygons, &centre).unwrap();
    let given = line_up(&LineupIn {
        line: &line,
        centre: &centre,
        polygons: &polygons,
        weirs: &[weir(1, "W07", site)],
        settings: settings(180.0),
        cut_offs: Some(&known),
    });
    assert_eq!(given, l);

    assert_eq!(l.cuts.len(), 1, "{:?}", l.cuts);
    let cut = &l.cuts[0];
    assert!((cut.river_from_m - r0).abs() < 150.0, "{cut:?} {r0}");
    assert!((cut.river_to_m - r1).abs() < 150.0, "{cut:?} {r1}");
    let neck = cut.line_to_m - cut.line_from_m;
    assert!(
        (450.0..800.0).contains(&neck),
        "the neck is about 600 m: {neck}"
    );

    let w = &l.weirs[0];
    assert_eq!(w.cut, Some(0));
    // The lock is on the design line, inside the cut, on a straight.
    assert!(
        w.lock.line_m - 90.0 >= cut.line_from_m - 1e-6
            && w.lock.line_m + 90.0 <= cut.line_to_m + 1e-6,
        "{w:?}"
    );
    assert!(!contains_xy(&polygons, w.lock.at));
    assert!(w.lock.on_straight && w.lock.offset_m < 0.01);
    // The weir is on the loop's centreline, inside the river polygon, and reaches both banks.
    assert!(
        w.weir.river_m > cut.river_from_m && w.weir.river_m < cut.river_to_m,
        "{w:?}"
    );
    let on_centre = linear::interpolate(&centre, w.weir.river_m).unwrap();
    assert!(libm::hypot(on_centre[0] - w.weir.at[0], on_centre[1] - w.weir.at[1]) < 1e-6);
    assert!(contains_xy(&polygons, w.weir.at));
    assert!(w.weir.in_river);
    // Its line across the river does not cross the channel.
    let half = w.weir.length_m / 2.0 + 1.0;
    let n = w.weir.across;
    let ends = [
        [w.weir.at[0] - half * n[0], w.weir.at[1] - half * n[1]],
        [w.weir.at[0] + half * n[0], w.weir.at[1] + half * n[1]],
    ];
    assert!(linear::line_intersection(&ends, &line).0.is_empty());

    // The levels: the river steps at the weir, the design line at the lock.
    let river_len = linear::length(&centre);
    let pools = two_pools(site, river_len);
    let moved = l.river_pools(&pools);
    assert_eq!(moved.len(), 2);
    assert!((moved[0].1 - w.weir.river_m).abs() < 1e-9);
    assert!((moved[1].0 - w.weir.river_m).abs() < 1e-9);
    assert_eq!((moved[0].2, moved[1].2), (10.0, 11.5));
    let water = water_stage::water(&WaterIn {
        centreline: Polyline(centre.clone()),
        design_line: Polyline(line.clone()),
        given: None,
        pools: moved
            .iter()
            .map(|&(a, b, level)| Pool {
                from: Chainage(a),
                to: Chainage(b),
                level_m: level,
                min_level_m: None,
                max_level_m: None,
            })
            .collect(),
        beyond_pools: Default::default(),
        step_m: 10.0,
        locks: l.lock_steps(),
    })
    .unwrap();
    let lock = w.lock.line_m;
    assert!((water.level_at(Chainage(lock - 1.0)) - 10.0).abs() < 1e-9);
    assert!((water.level_at(Chainage(lock + 1.0)) - 11.5).abs() < 1e-9);
    // One step only on the line, at the lock.
    let steps: Vec<f64> = water
        .points
        .windows(2)
        .filter(|p| (p[1].level_m - p[0].level_m).abs() > 1e-9)
        .map(|p| p[1].chainage.0)
        .collect();
    assert_eq!(steps.len(), 1, "{steps:?}");
    assert!((steps[0] - lock).abs() < 1e-6, "{steps:?} {lock}");
    assert!(water.points.iter().all(|p| p.source == WaterSource::Pool));
    // Land beside the loop above the weir is in the upper pool: it floods at 11.5 m.
    let above = (w.weir.river_m + r1) / 2.0;
    let level_on_river = |c: f64| {
        moved
            .iter()
            .rev()
            .find(|p| p.0 <= c && c <= p.1)
            .map(|p| p.2)
            .unwrap()
    };
    assert_eq!(level_on_river(above), 11.5);
    assert_eq!(level_on_river((r0 + w.weir.river_m) / 2.0), 10.0);
}

/// The map of the cut case: the lock blocks in the cut, one weir bank to bank on the loop, a thin
/// line joining them, and the design line's level stepping at the lock.
#[test]
fn check_5_on_the_map_the_lock_is_in_the_cut_and_the_weir_on_the_loop() {
    let (centre, r0, r1) = loop_river();
    let site = (r0 + r1) / 2.0;
    let (l, line, polygons, _) = loop_case(site);
    let pools: Vec<Pool> = l
        .river_pools(&two_pools(site, linear::length(&centre)))
        .iter()
        .map(|&(a, b, level)| Pool {
            from: Chainage(a),
            to: Chainage(b),
            level_m: level,
            min_level_m: None,
            max_level_m: None,
        })
        .collect();
    let water = water_stage::water(&WaterIn {
        centreline: Polyline(centre.clone()),
        design_line: Polyline(line.clone()),
        given: None,
        pools,
        beyond_pools: Default::default(),
        step_m: 10.0,
        locks: l.lock_steps(),
    })
    .unwrap();
    let m = structures(
        &StructuresIn {
            line: &line,
            water: &water,
            polygons: &polygons,
            vessel: Some((80.0, 9.5)),
            sites: &[],
            lineup: Some(&l),
        },
        &|pts| Ok(pts.to_vec()),
    )
    .unwrap();
    assert_eq!(m.weirs.len(), 1);
    let w = &m.weirs[0];
    let p = &l.weirs[0];
    // The level steps on the line at the lock, so the step and the lock agree.
    assert!(
        (w.chainage_m - p.lock.line_m).abs() < 1e-6,
        "{} {}",
        w.chainage_m,
        p.lock.line_m
    );
    assert_eq!(w.lock_chainage_m, p.lock.line_m);
    assert!(w.cut_through);
    assert_eq!(w.position, p.lock.at);
    assert_eq!(w.weir_position, p.weir.at);
    assert!((w.weir_river_km - p.weir.river_m / 1000.0).abs() < 1e-12);
    assert_eq!(w.link.as_deref(), Some(&[p.lock.at, p.weir.at][..]));
    assert_eq!(w.warning, None);
    // One weir, bank to bank, on the loop; the lock blocks in the cut, off the river.
    let weirs: Vec<_> = w.parts.iter().filter(|x| x.kind == "weir").collect();
    assert_eq!(weirs.len(), 1);
    assert!((w.weir_length_m - p.weir.length_m).abs() < 1e-9);
    let mid = |ring: &[Pt]| {
        let n = (ring.len() - 1) as f64;
        let sx: f64 = ring[..ring.len() - 1].iter().map(|q| q[0]).sum();
        let sy: f64 = ring[..ring.len() - 1].iter().map(|q| q[1]).sum();
        [sx / n, sy / n]
    };
    let wm = mid(&weirs[0].ring);
    assert!(libm::hypot(wm[0] - p.weir.at[0], wm[1] - p.weir.at[1]) < 1.0);
    for part in w.parts.iter().filter(|x| x.kind != "weir") {
        assert!(!contains_xy(&polygons, mid(&part.ring)), "{part:?}");
    }
}

// 6. No cut-through near.
#[test]
fn check_6_away_from_a_cut_the_lock_and_the_weir_stand_side_by_side() {
    let (_, _, r1) = loop_river();
    let site = r1 + 5000.0;
    let (l, _, polygons, centre) = loop_case(site);
    let w = &l.weirs[0];
    assert!(w.cut.is_none(), "{w:?}");
    assert!(w.lock.on_straight);
    // The weir is across the river at the lock: the lock is on the weir's line, inside the river.
    let lock_on_river = linear::project(&centre, w.lock.at);
    assert!((w.weir.river_m - lock_on_river).abs() < 1e-6);
    assert!(libm::hypot(w.weir.at[0] - w.lock.at[0], w.weir.at[1] - w.lock.at[1]) < HALF);
    assert!(contains_xy(&polygons, w.lock.at));
    assert!(w.weir.in_river);
}

// 7. Site near a cut, not on its loop (amendment A1).
#[test]
fn check_7_a_site_near_a_cut_but_off_its_loop_stands_side_by_side() {
    let (_, _, r1) = loop_river();
    let site = r1 + 250.0;
    let (l, _, polygons, centre) = loop_case(site);
    assert_eq!(l.cuts.len(), 1, "{:?}", l.cuts);
    let cut = &l.cuts[0];
    assert!(
        site > cut.river_to_m,
        "the site is off the loop: {cut:?} {site}"
    );
    let w = &l.weirs[0];
    assert!(w.cut.is_none(), "{w:?}");
    // Nothing in the cut: the lock is on the line beyond the cut, in the river.
    assert!(
        w.lock.line_m - 90.0 >= cut.line_to_m - 1e-6,
        "{w:?} {cut:?}"
    );
    assert!(contains_xy(&polygons, w.lock.at));
    assert!(w.lock.on_straight && w.lock.search_m == Some(DEFAULT_LOCK_SEARCH_M));
    // The weir is across the river at the lock, off the loop.
    let lock_on_river = linear::project(&centre, w.lock.at);
    assert!((w.weir.river_m - lock_on_river).abs() < 1e-6);
    assert!(w.weir.river_m > cut.river_to_m, "{w:?}");
    assert!(w.weir.in_river);
    assert_eq!(w.warning(), None);
    assert_eq!(l.checks()["lock_on_straight"]["ok"], true);
}

/// The river of check 5, with the design line crossing the neck on one arc of radius 600 m,
/// bowed away from the loop, with a point every metre. Its cut holds no straight.
fn design_curved_cut() -> Vec<Pt> {
    let r: f64 = 600.0;
    let half = libm::asin(450.0 / r);
    let cy = libm::sqrt(r * r - 450.0 * 450.0);
    let mut line: Vec<Pt> = (0..=78)
        .map(|i| [-8000.0 + 100.0 * i as f64, 0.0])
        .collect();
    line.push([-150.0, 0.0]);
    let n = (2.0 * half * r) as usize;
    for i in 1..n {
        let a = -half + i as f64 / r;
        line.push([300.0 + r * libm::sin(a), cy - r * libm::cos(a)]);
    }
    line.push([750.0, 0.0]);
    line.extend((1..=78).map(|i| [750.0 + 100.0 * i as f64, 0.0]));
    line
}

// 8. Curved cut (amendment A1).
#[test]
fn check_8_a_curved_cut_keeps_its_lock_and_the_check_warns_by_name() {
    let (centre, r0, r1) = loop_river();
    let polygons = polygon_round(&centre, HALF);
    let line = design_curved_cut();
    let site = (r0 + r1) / 2.0;
    let l = line_up(&LineupIn {
        line: &line,
        centre: &centre,
        polygons: &polygons,
        weirs: &[weir(1, "W07", site)],
        settings: settings(180.0),
        cut_offs: None,
    });
    assert_eq!(l.cuts.len(), 1, "{:?}", l.cuts);
    let cut = &l.cuts[0];
    let w = &l.weirs[0];
    // The lock stays in the cut: never moved out, where the cut would join the two pools.
    assert_eq!(w.cut, Some(0));
    assert!(
        w.lock.line_m - 90.0 >= cut.line_from_m - 1e-6
            && w.lock.line_m + 90.0 <= cut.line_to_m + 1e-6,
        "{w:?} {cut:?}"
    );
    assert!(!contains_xy(&polygons, w.lock.at));
    // The sagitta of a 180 m arc of radius 600 m.
    let sagitta = 600.0 * (1.0 - libm::cos(90.0 / 600.0));
    assert!(!w.lock.on_straight);
    assert!(
        (w.lock.offset_m - sagitta).abs() < 0.1,
        "{}",
        w.lock.offset_m
    );
    assert_eq!(w.lock.search_m, None);
    // The weir is still on the loop.
    assert!(w.weir.river_m > cut.river_from_m && w.weir.river_m < cut.river_to_m);
    assert!(w.weir.in_river);
    // `lock_on_straight` fails and names the weir, the site and the offset.
    let c = &l.checks()["lock_on_straight"];
    assert_eq!(c["ok"], false, "{c}");
    let f = &c["failing"][0];
    assert_eq!(f["weir"], 1);
    assert_eq!(f["site_id"], "W07");
    assert!(
        (f["offset_m"].as_f64().unwrap() - sagitta).abs() < 0.1,
        "{f}"
    );
    let why = w.warning().unwrap();
    assert!(
        why.starts_with("no straight of 180 m in the cut: best stretch leaves its chord by 6.7"),
        "{why}"
    );
    // It is a warning, not an error: the map still draws the lock in the cut, flagged.
    let water = water_stage::water(&WaterIn {
        centreline: Polyline(centre.clone()),
        design_line: Polyline(line.clone()),
        given: None,
        pools: l
            .river_pools(&two_pools(site, linear::length(&centre)))
            .iter()
            .map(|&(a, b, level)| Pool {
                from: Chainage(a),
                to: Chainage(b),
                level_m: level,
                min_level_m: None,
                max_level_m: None,
            })
            .collect(),
        beyond_pools: Default::default(),
        step_m: 10.0,
        locks: l.lock_steps(),
    })
    .unwrap();
    let m = structures(
        &StructuresIn {
            line: &line,
            water: &water,
            polygons: &polygons,
            vessel: Some((80.0, 9.5)),
            sites: &[],
            lineup: Some(&l),
        },
        &|pts| Ok(pts.to_vec()),
    )
    .unwrap();
    assert_eq!(m.weirs.len(), 1);
    assert!(m.weirs[0].cut_through);
    assert_eq!(m.weirs[0].lock_chainage_m, w.lock.line_m);
    assert_eq!(m.weirs[0].warning.as_deref(), Some(why.as_str()));
}

/// The river and straight design line of check 5, with sites W07 and W08 on the loop 1 km apart.
fn two_on_loop(lock_straight_m: f64) -> (Lineup, Vec<Pt>, Vec<Polygon>, Vec<Pt>, [f64; 2]) {
    let (centre, r0, _) = loop_river();
    let polygons = polygon_round(&centre, HALF);
    let line = design_straight();
    let sites = [r0 + 1000.0, r0 + 2000.0];
    let l = line_up(&LineupIn {
        line: &line,
        centre: &centre,
        polygons: &polygons,
        weirs: &[weir(1, "W07", sites[0]), weir(2, "W08", sites[1])],
        settings: settings(lock_straight_m),
        cut_offs: None,
    });
    (l, line, polygons, centre, sites)
}

/// Both weirs on the loop, in river order, inside the river polygon.
fn assert_weirs_on_the_loop_in_order(l: &Lineup, polygons: &[Polygon]) {
    let cut = &l.cuts[0];
    for w in &l.weirs {
        assert!(
            w.weir.river_m > cut.river_from_m && w.weir.river_m < cut.river_to_m,
            "{w:?} {cut:?}"
        );
        assert!(contains_xy(polygons, w.weir.at), "{w:?}");
        assert!(w.weir.in_river, "{w:?}");
    }
    assert!(l.weirs[1].weir.river_m > l.weirs[0].weir.river_m);
}

// 9. Two sites on one loop (amendment A2).
#[test]
fn check_9_two_sites_on_one_loop_each_have_a_lock_in_the_cut() {
    let (l, line, polygons, _, _) = two_on_loop(180.0);
    assert_eq!(l.cuts.len(), 1, "{:?}", l.cuts);
    let cut = &l.cuts[0];
    let cuts: Vec<Option<usize>> = l.weirs.iter().map(|w| w.cut).collect();
    assert_eq!(cuts, [Some(0), Some(0)]);
    // Both locks in the cut, each on its own straight.
    for w in &l.weirs {
        assert!(
            w.lock.line_m - 90.0 >= cut.line_from_m - 1e-6
                && w.lock.line_m + 90.0 <= cut.line_to_m + 1e-6,
            "{w:?} {cut:?}"
        );
        assert!(!contains_xy(&polygons, w.lock.at), "{w:?}");
        assert!(w.lock.on_straight && w.lock.offset_m < 0.01, "{w:?}");
        assert_eq!(w.lock.search_m, None);
        assert_eq!(w.warning(), None);
    }
    // In river order, a lock's length apart: they never meet or pass.
    let (a, b) = (&l.weirs[0].lock, &l.weirs[1].lock);
    assert!(b.line_m - a.line_m >= 180.0 - 1e-6, "{a:?} {b:?}");
    assert_weirs_on_the_loop_in_order(&l, &polygons);
    // No weir's line across the river crosses the channel.
    for w in &l.weirs {
        let (lo, hi) = w.weir.span.unwrap();
        let n = w.weir.across;
        let ends = [
            [w.weir.at[0] + lo * n[0], w.weir.at[1] + lo * n[1]],
            [w.weir.at[0] + hi * n[0], w.weir.at[1] + hi * n[1]],
        ];
        assert!(
            linear::line_intersection(&ends, &line).0.is_empty(),
            "{w:?}"
        );
    }
    let c = l.checks();
    assert_eq!(c["lock_on_straight"]["ok"], true, "{c}");
    assert_eq!(c["weir_in_river"]["ok"], true, "{c}");
}

// 9. Two sites on one loop, a cut too short for two straights (amendment A2).
#[test]
fn check_9_a_cut_too_short_for_two_locks_keeps_both_and_warns_for_the_one_that_does_not_fit() {
    let (centre, r0, _) = loop_river();
    let neck = {
        let (l, _, _, _) = loop_case(r0 + 1500.0);
        l.cuts[0].line_to_m - l.cuts[0].line_from_m
    };
    // Room for one lock, not two.
    let straight = (0.6 * neck).round();
    let (l, line, polygons, _, sites) = two_on_loop(straight);
    assert_eq!(l.cuts.len(), 1, "{:?}", l.cuts);
    let cut = &l.cuts[0];
    let cuts: Vec<Option<usize>> = l.weirs.iter().map(|w| w.cut).collect();
    assert_eq!(cuts, [Some(0), Some(0)]);
    // Both locks stay in the cut, in order.
    for w in &l.weirs {
        assert!(
            w.lock.line_m > cut.line_from_m && w.lock.line_m < cut.line_to_m,
            "{w:?} {cut:?}"
        );
        assert!(!contains_xy(&polygons, w.lock.at), "{w:?}");
    }
    let (a, b) = (&l.weirs[0].lock, &l.weirs[1].lock);
    assert!(b.line_m > a.line_m, "{a:?} {b:?}");
    // The first fits; the second does not, and the check names it.
    assert!(a.on_straight, "{a:?}");
    assert_eq!(l.weirs[0].warning(), None);
    assert!(!b.on_straight, "{b:?}");
    let room = cut.line_to_m - (a.line_m + straight / 2.0);
    let c = &l.checks()["lock_on_straight"];
    assert_eq!(c["ok"], false, "{c}");
    assert_eq!(c["failing"].as_array().unwrap().len(), 1, "{c}");
    let f = &c["failing"][0];
    assert_eq!(f["weir"], 2);
    assert_eq!(f["site_id"], "W08");
    assert_eq!(f["straight_m"], straight);
    assert!((f["room_m"].as_f64().unwrap() - room).abs() < 1e-6, "{f}");
    let why = l.weirs[1].warning().unwrap();
    assert_eq!(
        why,
        format!("no room for a straight of {straight:.0} m in the cut: {room:.0} m left"),
    );
    assert_weirs_on_the_loop_in_order(&l, &polygons);
    // It is a warning, not an error: the map still draws both locks in the cut, the second flagged.
    let river_len = linear::length(&centre);
    let pools = [
        (0.0, sites[0], 10.0),
        (sites[0], sites[1], 11.5),
        (sites[1], river_len, 13.0),
    ];
    let water = water_stage::water(&WaterIn {
        centreline: Polyline(centre.clone()),
        design_line: Polyline(line.clone()),
        given: None,
        pools: l
            .river_pools(&pools)
            .iter()
            .map(|&(a, b, level)| Pool {
                from: Chainage(a),
                to: Chainage(b),
                level_m: level,
                min_level_m: None,
                max_level_m: None,
            })
            .collect(),
        beyond_pools: Default::default(),
        step_m: 10.0,
        locks: l.lock_steps(),
    })
    .unwrap();
    let m = structures(
        &StructuresIn {
            line: &line,
            water: &water,
            polygons: &polygons,
            vessel: Some((80.0, 9.5)),
            sites: &[],
            lineup: Some(&l),
        },
        &|pts| Ok(pts.to_vec()),
    )
    .unwrap();
    assert_eq!(m.weirs.len(), 2);
    assert!(m.weirs.iter().all(|w| w.cut_through));
    assert_eq!(m.weirs[0].warning, None);
    assert_eq!(m.weirs[1].warning.as_deref(), Some(why.as_str()));
}

/// Only the sites on a cut's loop go in the cut (here one), and the sites beside it stand side by
/// side on their own straights.
#[test]
fn one_cut_takes_only_the_sites_on_its_loop() {
    let (centre, r0, r1) = loop_river();
    let polygons = polygon_round(&centre, HALF);
    let line = design_straight();
    let sites = [
        weir(1, "W05", r0 - 1200.0),
        weir(2, "W06", (r0 + r1) / 2.0),
        weir(3, "W07", r1 + 800.0),
    ];
    let l = line_up(&LineupIn {
        line: &line,
        centre: &centre,
        polygons: &polygons,
        weirs: &sites,
        settings: settings(180.0),
        cut_offs: None,
    });
    let cuts: Vec<Option<usize>> = l.weirs.iter().map(|w| w.cut).collect();
    assert_eq!(cuts, [None, Some(0), None]);
    // Each weir at its own place, in order along the river; each lock in order along the line.
    for w in l.weirs.windows(2) {
        assert!(w[1].weir.river_m > w[0].weir.river_m, "{w:?}");
        assert!(w[1].lock.line_m - w[0].lock.line_m >= 180.0 - 1e-6, "{w:?}");
    }
}

/// Two sites closer than two searches: the locks never meet or pass each other.
#[test]
fn locks_keep_their_order_and_never_overlap() {
    let (line, mid) = arc_river();
    let polygons = polygon_round(&line, HALF);
    // Both near the start of the arc, 100 m apart: alone, each would go to the same place on the
    // first straight.
    let l = line_up(&LineupIn {
        line: &line,
        centre: &line,
        polygons: &polygons,
        weirs: &[weir(1, "W01", mid - 250.0), weir(2, "W02", mid - 150.0)],
        settings: settings(180.0),
        cut_offs: None,
    });
    let (a, b) = (&l.weirs[0].lock, &l.weirs[1].lock);
    assert!(
        b.line_m - a.line_m >= 180.0 - 1e-6,
        "{} {}",
        a.line_m,
        b.line_m
    );
    assert!(l.weirs[1].weir.river_m > l.weirs[0].weir.river_m);
    // The pools keep a length each.
    let pools = l.river_pools(&[
        (0.0, mid - 250.0, 1.0),
        (mid - 250.0, mid - 150.0, 2.0),
        (mid - 150.0, 5000.0, 3.0),
    ]);
    assert!(pools.iter().all(|p| p.1 > p.0), "{pools:?}");
}

// 10. Levels unchanged.
#[test]
fn check_10_the_line_up_moves_structures_never_levels() {
    let (centre, r0, r1) = loop_river();
    let river_len = linear::length(&centre);
    for site in [(r0 + r1) / 2.0, r1 + 250.0, r1 + 1000.0, r1 + 5000.0] {
        let (l, _, _, _) = loop_case(site);
        let pools = two_pools(site, river_len);
        let moved = l.river_pools(&pools);
        assert_eq!(moved.len(), pools.len());
        for (a, b) in moved.iter().zip(&pools) {
            assert_eq!(a.2, b.2, "a level moved");
        }
        assert_eq!(l.weirs.len(), 1);
        assert_eq!(l.weirs[0].site_id.as_deref(), Some("W07"));
        assert_eq!(l.weirs[0].site_river_m, site);
        // The ends of the water do not move.
        assert_eq!(moved[0].0, 0.0);
        assert_eq!(moved[1].1, river_len);
    }
    for l in [arc_case(500.0), arc_case(50.0)] {
        assert_eq!(l.weirs[0].site_id.as_deref(), Some("W01"));
    }
    // The curved cut of check 8.
    let polygons = polygon_round(&centre, HALF);
    let line = design_curved_cut();
    let site = (r0 + r1) / 2.0;
    let l = line_up(&LineupIn {
        line: &line,
        centre: &centre,
        polygons: &polygons,
        weirs: &[weir(1, "W07", site)],
        settings: settings(180.0),
        cut_offs: None,
    });
    assert_eq!(l.weirs[0].site_river_m, site);
    let pools = two_pools(site, river_len);
    let moved = l.river_pools(&pools);
    for (a, b) in moved.iter().zip(&pools) {
        assert_eq!(a.2, b.2, "a level moved");
    }
    // The two sites on one loop of check 9, with a cut long enough and too short.
    for straight in [180.0, 400.0] {
        let (l, _, _, _, sites) = two_on_loop(straight);
        let ids: Vec<Option<&str>> = l.weirs.iter().map(|w| w.site_id.as_deref()).collect();
        assert_eq!(ids, [Some("W07"), Some("W08")]);
        assert_eq!(l.weirs[0].site_river_m, sites[0]);
        assert_eq!(l.weirs[1].site_river_m, sites[1]);
        let pools = [
            (0.0, sites[0], 10.0),
            (sites[0], sites[1], 11.5),
            (sites[1], river_len, 13.0),
        ];
        let moved = l.river_pools(&pools);
        assert_eq!(moved.len(), pools.len());
        for (a, b) in moved.iter().zip(&pools) {
            assert_eq!(a.2, b.2, "a level moved");
        }
        assert_eq!(moved[0].0, 0.0);
        assert_eq!(moved[2].1, river_len);
    }
}

#[test]
fn a_design_line_with_no_lock_steps_reads_as_before() {
    // `locks` empty: the water stage's input hashes as it did before spec 0050.
    let line: Vec<Pt> = vec![[0.0, 0.0], [1000.0, 0.0]];
    let input = WaterIn {
        centreline: Polyline(line.clone()),
        design_line: Polyline(line),
        given: None,
        pools: vec![],
        beyond_pools: Default::default(),
        step_m: 10.0,
        locks: Vec::<LockStep>::new(),
    };
    let v = serde_json::to_value(&input).unwrap();
    assert!(v.get("locks").is_none(), "{v}");
}

#[test]
fn locks_out_of_order_are_refused_by_name() {
    let line: Vec<Pt> = vec![[0.0, 0.0], [1000.0, 0.0]];
    let pool = |a: f64, b: f64, level_m: f64| Pool {
        from: Chainage(a),
        to: Chainage(b),
        level_m,
        min_level_m: None,
        max_level_m: None,
    };
    let lock = |c: f64| LockStep {
        chainage: Chainage(c),
    };
    let e = water_stage::water(&WaterIn {
        centreline: Polyline(line.clone()),
        design_line: Polyline(line),
        given: None,
        pools: vec![
            pool(0.0, 300.0, 1.0),
            pool(300.0, 600.0, 2.0),
            pool(600.0, 1000.0, 3.0),
        ],
        beyond_pools: Default::default(),
        step_m: 10.0,
        locks: vec![lock(600.0), lock(300.0)],
    })
    .unwrap_err();
    assert!(e.message.contains("in order"), "{}", e.message);
}

mod stored {
    //! The line-up through the optimise stage, on spec 0029's synthetic straight river: 20 km,
    //! the water rising 1 m a km, in UTM 30N. No real place or result.

    use owd_format::design::weir_sites::{SiteUse, WeirSiteInput};
    use owd_format::design::{AlignMethod, Role, Session, Stage, StageStatus};
    use owd_format::geotiff::Dem;
    use serde_json::{Value, json};

    const UTM30: &str =
        r#","crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:EPSG::32630"}}"#;
    const X0: f64 = 500_000.0;
    const Y0: f64 = 600_000.0;
    const LENGTH: f64 = 20_000.0;
    const HALF: f64 = 40.0;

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

    fn design() -> Session {
        design_to(LENGTH + 10.0)
    }

    /// The river polygon reaches `to` metres from the start.
    fn design_to(to: f64) -> Session {
        let line = [[X0, Y0], [X0 + LENGTH, Y0]];
        let ring = [
            [X0 - 10.0, Y0 - HALF],
            [X0 + to, Y0 - HALF],
            [X0 + to, Y0 + HALF],
            [X0 - 10.0, Y0 + HALF],
            [X0 - 10.0, Y0 - HALF],
        ];
        let geo = |kind: &str, coords: Value| {
            format!(r#"{{"type":"{kind}"{UTM30},"coordinates":{coords}}}"#)
        };
        let mut s = Session::new("Line-up", "2026-11-27");
        s.import(&[
            (Role::Centreline, &geo("LineString", json!(line))),
            (Role::RiverPolygon, &geo("Polygon", json!([ring]))),
        ])
        .unwrap();
        s.set_rule_sets(&["pianc-wg141"], &[("se_quality", "B")])
            .unwrap();
        s.set_vessel("CEMT_IV", Some(2.5)).unwrap();
        s.run_stage(Stage::Sizing).unwrap();
        s.align(AlignMethod::RollingCircle, &Value::Null, None)
            .unwrap();
        s.set_dem(
            "dem.tif",
            b"dem",
            &Dem {
                width: 2,
                height: 2,
                data: vec![0.0; 4],
                geotransform: [1.0, 0.0, 0.0, 0.0, -1.0, 2.0],
                nodata: None,
                epsg: Some(32630),
            },
        );
        s.set_water_profile(&[[0.0, 0.0], [LENGTH, 20.0]]).unwrap();
        let site = |id: &str, km: f64| WeirSiteInput {
            id: id.into(),
            chainage_m: km * 1000.0,
            site_use: SiteUse::Fixed,
        };
        s.set_weir_sites(&[site("W03", 5.0), site("W07", 10.0), site("W09", 15.0)])
            .unwrap();
        s
    }

    fn settings(extra: Value) -> Value {
        let mut v = json!({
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
        });
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    }

    #[test]
    fn the_table_and_the_checks_are_stored_and_the_design_opens_again() {
        let mut s = design();
        s.run_optimise(&settings(json!({})), Some(&terrain))
            .unwrap();
        let r = &s.document()["stages"]["optimise"]["results"];
        let weirs = r["cascade"]["weirs"].as_array().unwrap();
        let rows = r["lineup"]["weirs"].as_array().unwrap();
        assert_eq!(rows.len(), weirs.len());
        assert_eq!(rows.len(), 3);
        for (row, w) in rows.iter().zip(weirs) {
            assert_eq!(row["site_id"], w["site_id"]);
            assert_eq!(row["site_river_m"], w["river_chainage_m"]);
            assert_eq!(row["cut"], Value::Null);
            assert_eq!(row["weir"]["in_river"], true);
        }
        let checks = &r["design_line"]["checks"];
        assert!(checks["lock_on_straight"]["ok"].is_boolean(), "{checks}");
        assert_eq!(checks["weir_in_river"]["ok"], true);

        // 7. The levels and the sites are the search's: each pool's level is the weir's below it.
        let profile = r["profile"].as_array().unwrap();
        assert_eq!(profile.len(), 2 * (weirs.len() + 1));
        for (i, w) in weirs.iter().enumerate() {
            assert_eq!(profile[2 * (i + 1)][1], w["pool_level_m"]);
            assert_eq!(profile[2 * (i + 1) + 1][1], w["pool_level_m"]);
        }

        // The table owd optimise prints.
        let lineup = s
            .stored_lineup(s.final_line().unwrap().line.length_m())
            .unwrap();
        let table = lineup.table();
        assert!(
            table.starts_with("locks and weirs on the channel\n"),
            "{table}"
        );
        assert!(table.contains("W07"), "{table}");

        // The water stage reads the locks: the design line steps at each, and the map draws each
        // lock there.
        let water = s.water_input().unwrap();
        assert_eq!(water.locks.len(), 3);
        let m = s.map_structures().unwrap();
        assert_eq!(m.weirs.len(), 3);
        for (w, p) in m.weirs.iter().zip(&lineup.weirs) {
            assert!((w.lock_chainage_m - p.lock.line_m).abs() < 1e-9);
            assert!(
                (w.chainage_m - p.lock.line_m).abs() < 1e-3,
                "{} {}",
                w.chainage_m,
                p.lock.line_m
            );
            assert!(!w.cut_through && w.link.is_none());
            assert_eq!(w.warning.is_some(), !p.lock.on_straight);
        }

        // `open` checks the document against the schema.
        let text = s.to_text();
        let back = Session::open(&text).unwrap();
        assert_eq!(back.stage_status(Stage::Optimise), StageStatus::Fresh);
        assert_eq!(back.to_text(), text);
    }

    #[test]
    fn a_weir_on_land_is_a_named_warning_and_the_settings_are_stored() {
        // The river polygon stops at 12 km: the weir at W09 (15 km) does not reach both banks.
        let mut s = design_to(12_000.0);
        s.run_optimise(
            &settings(json!({"lock_search_m": 200.0, "lock_straight_m": 300.0})),
            Some(&terrain),
        )
        .unwrap();
        let st = &s.document()["stages"]["optimise"];
        assert_eq!(st["settings"]["lock_search_m"], 200.0);
        assert_eq!(st["settings"]["lock_straight_m"], 300.0);
        assert!(
            st["settings"].get("straight_tol_m").is_none(),
            "the default is not written"
        );
        assert_eq!(
            st["results"]["lineup"]["settings"]["lock_straight_m"],
            300.0
        );
        let line = &st["results"]["design_line"];
        let c = &line["checks"]["weir_in_river"];
        assert_eq!(c["ok"], false, "{c}");
        assert_eq!(c["failing"].as_array().unwrap().len(), 1);
        assert_eq!(c["failing"][0]["weir"], 3);
        assert_eq!(c["failing"][0]["site_id"], "W09");
        let warnings: Vec<&str> = line["sanity"]["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(
            warnings.contains(&"weir 3 (W09): weir does not reach both banks"),
            "{warnings:?}"
        );
        // The map's card says why.
        let m = s.map_structures().unwrap();
        assert_eq!(
            m.weirs[2].warning.as_deref(),
            Some("weir does not reach both banks")
        );
        // A setting of the wrong kind is refused by name.
        let e = s
            .run_optimise(&settings(json!({"lock_search_m": "far"})), Some(&terrain))
            .unwrap_err()
            .to_string();
        assert!(e.contains("lock_search_m"), "{e}");
    }

    // 7. A settings file with `cut_search_m` is refused, naming it (amendment A1).
    #[test]
    fn check_7_a_settings_file_with_cut_search_m_is_refused_by_name() {
        let mut s = design();
        for v in [json!(900.0), json!(0.0), json!(null)] {
            let e = s
                .run_optimise(&settings(json!({ "cut_search_m": v })), Some(&terrain))
                .unwrap_err()
                .to_string();
            assert!(e.contains("`cut_search_m`"), "{e}");
            assert!(e.contains("removed"), "{e}");
            assert!(e.contains("on the cut's loop"), "{e}");
        }
        assert_eq!(s.stage_status(Stage::Optimise), StageStatus::NotRun);
    }
}

/// After a lock with no room in a short cut, the next lock (a site just above the loop, or a third
/// site on the loop) still stands clear of it: locks never meet or pass (spec 0050, amendment A2).
#[test]
fn no_lock_overlaps_a_crowded_lock() {
    let (centre, r0, r1) = loop_river();
    let polygons = polygon_round(&centre, HALF);
    let line = design_straight();
    let neck = {
        let (l, _, _, _) = loop_case(r0 + 1500.0);
        l.cuts[0].line_to_m - l.cuts[0].line_from_m
    };
    let straight = (0.6 * neck).round();
    for third in [r1 + 50.0, r1 + 200.0, r1 + 400.0, r0 + 2500.0] {
        let l = line_up(&LineupIn {
            line: &line,
            centre: &centre,
            polygons: &polygons,
            weirs: &[
                weir(1, "W07", r0 + 1000.0),
                weir(2, "W08", r0 + 2000.0),
                weir(3, "W09", third),
            ],
            settings: settings(straight),
            cut_offs: None,
        });
        let mut ends = Vec::new();
        for w in &l.weirs {
            let len = w.lock.room_m.unwrap_or(straight);
            let (lo, hi) = (w.lock.line_m - len / 2.0, w.lock.line_m + len / 2.0);
            ends.push((lo, hi));
        }
        for p in ends.windows(2) {
            assert!(
                p[1].0 >= p[0].1 - 1e-6,
                "locks overlap: {:?} then {:?} (third site {third})",
                p[0],
                p[1]
            );
        }
    }
}
