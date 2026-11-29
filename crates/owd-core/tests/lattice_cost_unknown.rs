//! A line over holes in the ground model says how much of it could not be costed
//! (`LatticeResult::cost_unknown_m`).
//!
//! The ground model (DEM) can have holes: patches with no data, read as NaN. A move of the pool
//! search may be laid while at least `min_valid_fraction` of its fairway samples are on known
//! ground, and its cost is read on that known ground only. So a line can run over a hole and pay
//! nothing there. The result must say how much of the line that is.
//!
//! The river is synthetic: straight, 3 km long and 80 m wide at -12 m, in ground at +3 m. The
//! channel is 50 m wide at the bed, 3.25 m under a pool at 0 m, so the river costs only its length.
//! The pool is searched in three pieces of 1 km. Two round holes, 15 m in radius, sit on the river's
//! axis in the first and the last piece, where the line runs.
//!
//! Label: property

use owd_core::geom::offset::{Cap, buffer_line};
use owd_core::geom::overlay::contains_xy;
use owd_core::geom::{Geometry, Polygon, Pt};
use owd_core::optimise::lattice::{
    HalfWidthSpec, LatticeConfig, PoolOptions, PoolsResult, SectionSpec, optimise_pools,
};

const R_MIN: f64 = 340.0;
const RIVER_HALF: f64 = 40.0;
const LEN: f64 = 3000.0;
const HOLE_R: f64 = 15.0;
/// The holes' centres, on the river's axis.
const HOLES: [Pt; 2] = [[700.0, 0.0], [2300.0, 0.0]];

fn river_line() -> Vec<Pt> {
    (0..=300).map(|i| [f64::from(i) * 10.0, 0.0]).collect()
}

fn polygons(cl: &[Pt], half: f64) -> Vec<Polygon> {
    match buffer_line(cl, half, 16, Cap::Round).unwrap() {
        Geometry::Polygon(p) => vec![p],
        Geometry::MultiPolygon(p) => p,
        other => panic!("the river came out as {other:?}"),
    }
}

fn spec() -> SectionSpec {
    let mut spec = SectionSpec::new(HalfWidthSpec::Fixed(25.0));
    spec.side_slope_h_per_v = 3.0;
    spec.rake_half_m = 100.0;
    spec.rake_step_m = 8.0;
    spec.ds_step_m = 16.0;
    spec.length_weight = 1.0;
    spec
}

/// The pool searched on the river, with no data inside each of `holes`.
fn run(holes: &'static [Pt]) -> PoolsResult {
    let cl = river_line();
    let river = polygons(&cl, RIVER_HALF);
    let wet = river.clone();
    let terrain = move |xs: &[f64], ys: &[f64]| -> Vec<f64> {
        xs.iter()
            .zip(ys)
            .map(|(&x, &y)| {
                if holes
                    .iter()
                    .any(|c| libm::hypot(x - c[0], y - c[1]) <= HOLE_R)
                {
                    f64::NAN
                } else if contains_xy(&wet, [x, y]) {
                    -12.0
                } else {
                    3.0
                }
            })
            .collect()
    };
    let mut c = LatticeConfig::new(R_MIN);
    c.pitch_m = 24.0;
    c.max_pool_piece_m = 1000.0;
    let c = c.validated().unwrap();
    optimise_pools(
        &cl,
        &terrain,
        &river,
        &[(0.0, LEN, 0.0)],
        3.25,
        &spec(),
        &c,
        None,
        PoolOptions {
            corridor_half_m: 300.0,
            cell_m: 8.0,
        },
        true,
    )
    .unwrap()
}

#[test]
fn a_line_over_two_holes_reports_the_length_it_could_not_cost() {
    let r = run(&HOLES);
    let rows: Vec<_> = r
        .pools
        .iter()
        .map(|p| (p.start_m, p.end_m, p.used, p.result.cost_unknown_m))
        .collect();
    println!("{rows:?}");
    assert_eq!(r.pools.len(), 3, "three pieces of 1 km");
    for p in &r.pools {
        assert!(p.used, "{:?}", p.kept_baseline_because);
    }
    // Each hole is 30 m across, and its middle covers more than 40 % of the fairway: the piece
    // that runs over it reports some metres. Cross-sections are read about `ds_step_m` (16 m)
    // apart, so the count may run one section past each edge of the hole, never more.
    for i in [0, 2] {
        let u = r.pools[i].result.cost_unknown_m;
        assert!(u > 0.0 && u <= 2.0 * HOLE_R + 2.0 * 16.0, "piece {i}: {u}");
    }
    // The middle piece runs on known ground only.
    assert_eq!(r.pools[1].result.cost_unknown_m, 0.0);
}

#[test]
fn a_line_on_known_ground_reports_none() {
    let r = run(&[]);
    for p in &r.pools {
        assert!(p.used, "{:?}", p.kept_baseline_because);
        assert_eq!(p.result.cost_unknown_m, 0.0);
    }
}
