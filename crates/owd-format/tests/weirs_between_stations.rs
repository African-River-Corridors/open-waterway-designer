//! A weir at every change of the pool level, also where the level changes between two points of
//! the water and not at one chainage (map fault: a design 211 km long drew 11 weirs for 19 level
//! changes, and the legend's check agreed with itself).
//!
//! The designs are synthetic and need no session: a straight river whose centreline is the design
//! line, so design-line chainage is river chainage. The water stage's answer is made by
//! [`water_stage::water`] and the map's list by [`structures`], as the session makes them.
//!
//! Label: property

use owd_format::design::structures::{StructuresIn, level_changes, structures};
use owd_format::design::water_stage::{
    self, BeyondPools, DesignWater, DesignWaterPoint, Pool, WaterIn, WaterSource, WaterStretch,
};
use owd_format::types::{Chainage, Polyline, WaterProfile};

fn straight(length_m: f64) -> Polyline {
    Polyline(vec![[0.0, 0.0], [length_m, 0.0]])
}

fn pool(from: f64, to: f64, level_m: f64) -> Pool {
    Pool {
        from: Chainage(from),
        to: Chainage(to),
        level_m,
        min_level_m: None,
        max_level_m: None,
    }
}

fn input(length_m: f64, given: Option<WaterProfile>, pools: Vec<Pool>) -> WaterIn {
    WaterIn {
        centreline: straight(length_m),
        design_line: straight(length_m),
        given,
        pools,
        beyond_pools: BeyondPools::HoldPoolLevel,
        step_m: 25.0,
        locks: vec![],
    }
}

/// `x` to a micrometre: chainages pass through a projection onto the river.
fn round(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

/// The map's list for `water` on a straight line of `length_m`, in the line's own metres.
fn map(length_m: f64, water: &DesignWater) -> owd_format::design::structures::MapStructures {
    let line = straight(length_m).0;
    structures(
        &StructuresIn {
            line: &line,
            water,
            polygons: &[],
            vessel: Some((80.0, 9.5)),
            sites: &[],
            lineup: None,
        },
        &|pts| Ok(pts.to_vec()),
    )
    .unwrap()
}

/// A pool table stored as the session stores it: each row, then its level at the next row's chainage.
fn pool_table(rows: &[[f64; 2]]) -> WaterProfile {
    let mut pts = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        pts.push(*r);
        if let Some(next) = rows.get(i + 1) {
            pts.push([next[0], r[1]]);
        }
    }
    WaterProfile::from_pairs(&pts)
}

#[test]
fn far_from_the_mouth_a_step_of_the_pool_table_keeps_both_its_points_and_its_weir() {
    // Stations every 25 m. The steps lie 10 m and 5 m past a station, far up a long line: there
    // a millionth of a millimetre is less than half the spacing of two numbers the computer holds.
    let rows = [
        [0.0, 20.0],
        [1_010.0, 26.0],
        [100_005.0, 32.0],
        [150_010.0, 38.0],
    ];
    let water = water_stage::water(&input(200_000.0, Some(pool_table(&rows)), vec![])).unwrap();
    for r in &rows[1..] {
        let here: Vec<f64> = water
            .points
            .iter()
            .filter(|p| (p.chainage.0 - r[0]).abs() < 1e-6)
            .map(|p| p.level_m)
            .collect();
        // The step's two points, lower level first. Where the table ends (its last step), the
        // level is held flat beyond it: two more points there, at the upper level.
        assert_eq!(
            here[..2],
            [r[1] - 6.0, r[1]],
            "two points at the step at {} m",
            r[0]
        );
        assert!(here[2..].iter().all(|l| *l == r[1]), "{here:?}");
    }
    let m = map(200_000.0, &water);
    assert_eq!(m.level_steps, 3);
    assert_eq!(m.weirs.len(), m.level_steps, "a weir at each step");
    for (w, r) in m.weirs.iter().zip(&rows[1..]) {
        assert!(
            (w.chainage_m - r[0]).abs() < 1e-6,
            "{} at {}",
            w.chainage_m,
            r[0]
        );
        assert_eq!(
            (w.downstream_level_m, w.upstream_level_m),
            (r[1] - 6.0, r[1])
        );
    }
}

#[test]
fn between_two_pools_that_do_not_touch_the_level_steps_at_the_upper_pools_weir() {
    // The pools of the optimise stage need not touch: between them the water stage reads the level
    // straight from one pool's to the next one's (`BetweenPools`). Here 25 m and 10 m of it.
    let pools = vec![
        pool(0.0, 1_000.0, 51.0),
        pool(1_025.0, 2_000.0, 57.0),
        pool(2_010.0, 3_000.0, 60.0),
    ];
    let water = water_stage::water(&input(3_000.0, None, pools)).unwrap();
    assert!(
        water
            .stretches
            .iter()
            .any(|s| s.source == WaterSource::BetweenPools),
        "the water has a gap between pools"
    );
    let m = map(3_000.0, &water);
    assert_eq!(m.level_steps, 2, "two changes of the pool level");
    assert_eq!(m.weirs.len(), 2, "a weir at each");
    let at: Vec<(f64, f64, f64)> = m
        .weirs
        .iter()
        .map(|w| {
            (
                round(w.chainage_m),
                w.downstream_level_m,
                w.upstream_level_m,
            )
        })
        .collect();
    // A pool is held by the structure at its downstream end: the weir is where the upper pool
    // starts, and the lower pool's level holds up to it.
    assert_eq!(at, [(1_025.0, 51.0, 57.0), (2_010.0, 57.0, 60.0)]);
    let pools: Vec<(f64, f64, f64)> = m
        .pools
        .iter()
        .map(|p| (round(p.from_m), round(p.to_m), p.level_m))
        .collect();
    assert_eq!(
        pools,
        [
            (0.0, 1_025.0, 51.0),
            (1_025.0, 2_010.0, 57.0),
            (2_010.0, 3_000.0, 60.0)
        ]
    );
}

#[test]
fn weirs_and_pools_are_numbered_from_the_mouth_and_each_weir_lies_between_two_pools_in_turn() {
    let pools = vec![
        pool(0.0, 1_000.0, 51.0),
        pool(1_025.0, 2_000.0, 57.0),
        pool(2_010.0, 3_000.0, 60.0),
        pool(3_000.0, 4_000.0, 64.0),
    ];
    let water = water_stage::water(&input(4_000.0, None, pools)).unwrap();
    let m = map(4_000.0, &water);
    assert_eq!(m.pools.len(), 4);
    assert_eq!(m.weirs.len(), 3);
    for (i, p) in m.pools.iter().enumerate() {
        assert_eq!(p.number, i);
    }
    for (i, w) in m.weirs.iter().enumerate() {
        let k = i + 1;
        assert_eq!(w.number, k);
        // The lowest pool reaches the mouth with no weir below it: it is pool 0, and weir k stands
        // between pool k - 1 and pool k (spec 0029).
        assert_eq!((w.downstream_pool, w.upstream_pool), (Some(k - 1), Some(k)));
        assert_eq!(
            m.pools[k - 1].to_m,
            w.chainage_m,
            "the lower pool ends at the weir"
        );
        assert_eq!(
            m.pools[k].from_m, w.chainage_m,
            "the upper pool starts at it"
        );
    }
}

#[test]
fn an_open_river_reach_that_slopes_has_no_pool_and_no_weir() {
    // Open river below one pool: the river's own level rises 2 m a kilometre up to the pool.
    let mut i = input(
        3_000.0,
        Some(WaterProfile::from_pairs(&[[0.0, 5.0], [3_000.0, 11.0]])),
        vec![pool(2_000.0, 3_000.0, 14.0)],
    );
    i.beyond_pools = BeyondPools::OpenRiver;
    let water = water_stage::water(&i).unwrap();
    let m = map(3_000.0, &water);
    assert_eq!(
        m.level_steps, 1,
        "the open river slopes: only the weir is a step"
    );
    assert_eq!(m.weirs.len(), 1);
    let w = &m.weirs[0];
    assert_eq!(
        (
            round(w.chainage_m),
            round(w.downstream_level_m),
            w.upstream_level_m
        ),
        (2_000.0, 9.0, 14.0)
    );
    assert_eq!((w.downstream_pool, w.upstream_pool), (None, Some(1)));
    assert_eq!(m.pools.len(), 1);
    assert_eq!(
        (round(m.pools[0].from_m), round(m.pools[0].to_m)),
        (2_000.0, 3_000.0)
    );

    // A given profile that only slopes is a river with no pools.
    let fall = input(
        3_000.0,
        Some(WaterProfile::from_pairs(&[
            [0.0, 5.0],
            [1_000.0, 5.0],
            [1_025.0, 11.0],
            [3_000.0, 13.0],
        ])),
        vec![],
    );
    let water = water_stage::water(&fall).unwrap();
    let m = map(3_000.0, &water);
    assert_eq!((m.level_steps, m.weirs.len()), (0, 0), "{m:?}");
}

fn point(at: f64, level_m: f64, source: WaterSource) -> DesignWaterPoint {
    DesignWaterPoint {
        chainage: Chainage(at),
        river_chainage: Chainage(at),
        level_m,
        source,
        min_level_m: None,
        max_level_m: None,
        held_flat: false,
    }
}

fn stretch(from: f64, to: f64, source: WaterSource, pool: Option<usize>) -> WaterStretch {
    WaterStretch {
        from: Chainage(from),
        to: Chainage(to),
        source,
        pool,
        pool_level_m: None,
        min_level_m: None,
        max_level_m: None,
        held_flat: false,
    }
}

#[test]
fn a_pool_level_that_changes_between_two_points_is_a_step_with_its_weir() {
    // Water as an older engine stored it: 51 m at one station and 57 m at the next, 25 m on,
    // both in pools. A pool is flat, so the change is a step, at the upper pool's first point.
    use WaterSource::Pool as P;
    let water = DesignWater {
        length_m: 200.0,
        points: vec![
            point(0.0, 51.0, P),
            point(100.0, 51.0, P),
            point(125.0, 57.0, P),
            point(200.0, 57.0, P),
        ],
        stretches: vec![
            stretch(0.0, 125.0, P, Some(0)),
            stretch(125.0, 200.0, P, Some(1)),
        ],
    };
    assert_eq!(level_changes(&water), 1);
    let m = map(200.0, &water);
    assert_eq!(m.level_steps, 1);
    assert_eq!(m.weirs.len(), 1);
    assert_eq!(
        (
            m.weirs[0].chainage_m,
            m.weirs[0].downstream_level_m,
            m.weirs[0].upstream_level_m
        ),
        (125.0, 51.0, 57.0)
    );
    assert_eq!(m.pools.len(), 2);
    assert_eq!(
        (m.weirs[0].downstream_pool, m.weirs[0].upstream_pool),
        (Some(0), Some(1))
    );
}

#[test]
fn the_legends_step_count_reads_the_water_itself() {
    use WaterSource::{BetweenPools as B, Given as G, OpenRiver as O, Pool as P};
    let water = |points: Vec<DesignWaterPoint>| DesignWater {
        length_m: points.last().unwrap().chainage.0,
        stretches: vec![],
        points,
    };
    // A step at one chainage.
    let at_one_place = water(vec![
        point(0.0, 1.0, G),
        point(10.0, 1.0, G),
        point(10.0, 2.0, G),
        point(20.0, 2.0, G),
    ]);
    assert_eq!(level_changes(&at_one_place), 1);
    // A gap between pools, entered at 51 m and left at 57 m: one change, wherever it slopes.
    let gap = water(vec![
        point(0.0, 51.0, P),
        point(10.0, 51.0, P),
        point(10.0, 51.0, B),
        point(20.0, 54.0, B),
        point(35.0, 57.0, B),
        point(35.0, 57.0, P),
        point(50.0, 57.0, P),
    ]);
    assert_eq!(level_changes(&gap), 1);
    // A gap between two pools at one level: no change.
    let flat_gap = water(vec![
        point(0.0, 51.0, P),
        point(10.0, 51.0, B),
        point(20.0, 51.0, P),
    ]);
    assert_eq!(level_changes(&flat_gap), 0);
    // The river's own slope, given or open: no change of a pool level.
    let slopes = water(vec![
        point(0.0, 1.0, G),
        point(10.0, 2.0, G),
        point(20.0, 3.0, O),
        point(30.0, 4.0, O),
    ]);
    assert_eq!(level_changes(&slopes), 0);
    // And the map draws what the water says, for each.
    for w in [&at_one_place, &gap, &flat_gap, &slopes] {
        let m = map(w.length_m, w);
        assert_eq!(m.level_steps, level_changes(w));
        assert_eq!(m.weirs.len(), m.level_steps, "{w:?}");
    }
}
