//! The volumes at every place of the stations: the mean of the 25 m walks moved 1 m at a time.
//!
//! The line is straight, 1000 m along x, so every section is square to x and reads one ground
//! level across. The ground is the water level (10 m) on a ridge 5 m long in every 25 m (from 10 to
//! 15 m past each multiple of 25 m) and far below the channel everywhere else. A section on a ridge
//! cuts the area `a` of a section on flat ground; a section off it cuts nothing. The true volume is
//! `a` times the ridges' length: 40 ridges of 5 m, `200 a`.
//!
//! A 25 m walk from the line's start never stands on a ridge and reads nothing. Moved by 10 to 14 m
//! it stands on every ridge and reads five times the truth. The mean over every place reads it.
//!
//! On the synthetic river the same holds on ground that changes smoothly: one walk's total moves with
//! where its stations fall, and the mean of the walks stays within a stated band of a fine reading.
//!
//! Label: property

use owd_core::geom::Pt;
use owd_core::types::TerrainSampler;
use owd_core::volumes::sections::{
    DEFAULT_CHUNK, EveryPlace, HalfWidth, Level, section_volumes, walks_at_every_place,
};

const STATION_M: f64 = 25.0;
const WALKS: usize = 25;

fn line() -> Vec<Pt> {
    vec![[0.0, 0.0], [1000.0, 0.0]]
}

fn flat(xs: &[f64], _ys: &[f64]) -> Vec<f64> {
    vec![10.0; xs.len()]
}

fn ridges(xs: &[f64], _ys: &[f64]) -> Vec<f64> {
    xs.iter()
        .map(|x| {
            let r = x.rem_euclid(STATION_M);
            if (10.0..15.0).contains(&r) {
                10.0
            } else {
                -50.0
            }
        })
        .collect()
}

fn old_walk(terrain: TerrainSampler) -> f64 {
    section_volumes(
        &line(),
        terrain,
        &[],
        &Level::Fixed(10.0),
        2.0,
        &HalfWidth::Fixed(20.0),
        "a",
        3.0,
        STATION_M,
        100.0,
        1.0,
        None,
        None,
        DEFAULT_CHUNK,
    )
    .unwrap()
    .total_m3()
}

fn every_place(terrain: TerrainSampler) -> EveryPlace {
    walks_at_every_place(
        &line(),
        terrain,
        &[],
        &Level::Fixed(10.0),
        2.0,
        &HalfWidth::Fixed(20.0),
        "a",
        3.0,
        STATION_M,
        WALKS,
        100.0,
        1.0,
        None,
    )
    .unwrap()
}

/// The area one section cuts on flat ground at the water level.
fn flat_area() -> f64 {
    old_walk(&flat) / (41.0 * STATION_M)
}

fn close(got: f64, want: f64, what: &str) {
    assert!(
        (got - want).abs() <= 1e-9 * want.abs().max(1.0),
        "{what}: got {got}, want {want}"
    );
}

#[test]
fn the_mean_of_every_place_reads_ridges_a_25_m_walk_misses() {
    let a = flat_area();
    assert!(a > 0.0, "a section on flat ground cuts");
    close(
        old_walk(&ridges),
        0.0,
        "the 25 m walk from the start misses every ridge",
    );

    let v = every_place(&ridges);
    close(
        v.total_m3(),
        200.0 * a,
        "the mean over every place is the true volume",
    );
    assert_eq!(v.walk_totals_m3.len(), WALKS);
    let (lo, hi) = v.walk_range_m3();
    close(lo, 0.0, "the lowest walk misses every ridge");
    close(hi, 1000.0 * a, "the highest walk stands on every ridge");
    let on = v.walk_totals_m3.iter().filter(|t| **t > 0.0).count();
    assert_eq!(
        on, 5,
        "five walks of 25, moved 1 m apart, stand on a 5 m ridge"
    );
}

#[test]
fn on_even_ground_every_walk_agrees_and_counts_the_lines_own_length() {
    let a = flat_area();
    let v = every_place(&flat);
    for t in &v.walk_totals_m3 {
        close(*t, 1000.0 * a, "each walk counts 1000 m of line");
    }
    close(v.total_m3(), 1000.0 * a, "the mean");
    close(v.band_m3(), 0.0, "no spread, no band");
    // The old walk's 41 stations count 1025 m of a line 1000 m long.
    close(
        old_walk(&flat),
        1025.0 * a,
        "the old walk over-counts by one station",
    );
    assert_eq!(v.sections.len(), 40 * WALKS);
    close(v.slice_m, 1.0, "each section stands for 1 m");
    assert!(
        v.sections
            .windows(2)
            .all(|w| w[0].chainage_m < w[1].chainage_m),
        "the sections are in order of chainage"
    );
}

#[test]
fn the_kinds_and_the_weighted_cut_add_up_as_the_walks_do() {
    let weight = |xs: &[f64], _ys: &[f64]| vec![2.0; xs.len()];
    let v = walks_at_every_place(
        &line(),
        &ridges,
        &[],
        &Level::Fixed(10.0),
        2.0,
        &HalfWidth::Fixed(20.0),
        "a",
        3.0,
        STATION_M,
        WALKS,
        100.0,
        1.0,
        Some(&weight),
    )
    .unwrap();
    close(
        v.dredge_m3() + v.excav_m3(),
        v.total_m3(),
        "dredge and dry cut",
    );
    close(
        v.in_river_m3() + v.widening_m3() + v.cut_through_m3(),
        v.total_m3(),
        "the three kinds",
    );
    close(
        v.weighted_excav_m3().unwrap(),
        2.0 * v.excav_m3(),
        "a multiplier of 2 doubles the dry cut",
    );
    assert!(every_place(&ridges).weighted_excav_m3().is_none());
}

/// The synthetic river, 2.4 km of its bends, and a design line cut straight across them: the line
/// runs in and out of the river and past the hill, so the ground changes within every 25 m.
fn river() -> owd_core::synthetic::SyntheticRiver {
    owd_core::synthetic::synthetic_river(owd_core::synthetic::RiverParams {
        length_m: 2400.0,
        ..Default::default()
    })
    .unwrap()
}

/// What the mean of the walks may be out by against a fine reading, as a share of it.
const BAND_SHARE: f64 = 5.0e-4;

/// The sample step across a section: 2 m keeps the test short in a debug build.
const DX_M: f64 = 2.0;

#[test]
fn on_a_synthetic_river_one_walk_spreads_and_the_mean_stays_within_the_band_of_a_fine_reading() {
    let r = river();
    let line: Vec<Pt> = vec![[0.0, 0.0], [2400.0, 120.0]];
    let polygon = std::slice::from_ref(&r.polygon);
    let terrain = |xs: &[f64], ys: &[f64]| -> Vec<f64> {
        xs.iter().zip(ys).map(|(x, y)| r.terrain(*x, *y)).collect()
    };
    let wl = |s: f64| r.params.water_level_at_mouth_m + r.params.bed_slope * s;
    let walk = |station_m: f64| {
        section_volumes(
            &line,
            &terrain,
            polygon,
            &Level::AtChainage(&wl),
            3.0,
            &HalfWidth::Fixed(20.0),
            "a",
            3.0,
            station_m,
            100.0,
            DX_M,
            None,
            None,
            DEFAULT_CHUNK,
        )
        .unwrap()
    };
    // The fine reading: a section every 0.5 m, its mean area times the line's length.
    let fine = walk(0.5);
    let length = owd_core::geom::linear::length(&line);
    let fine_m3 = fine
        .stations
        .iter()
        .map(|s| s.dredge_area_m2 + s.excav_area_m2)
        .sum::<f64>()
        / fine.stations.len() as f64
        * length;
    let band = BAND_SHARE * fine_m3;

    let v = walks_at_every_place(
        &line,
        &terrain,
        polygon,
        &Level::AtChainage(&wl),
        3.0,
        &HalfWidth::Fixed(20.0),
        "a",
        3.0,
        STATION_M,
        WALKS,
        100.0,
        DX_M,
        None,
    )
    .unwrap();
    let (lo, hi) = v.walk_range_m3();
    assert!(
        hi - lo > 5.0 * band,
        "one 25 m walk spreads by {} m3 by where its stations fall: more than five bands ({band} m3)",
        hi - lo
    );
    assert!(
        lo < fine_m3 && fine_m3 < hi,
        "the walks straddle the fine reading"
    );
    assert!(
        (v.total_m3() - fine_m3).abs() <= band,
        "the mean of the walks, {} m3, is within {band} m3 of the fine reading, {fine_m3} m3",
        v.total_m3()
    );
    assert!(
        v.band_m3() > 0.0 && v.band_m3() <= band,
        "the stated band, {} m3, is within the test's band",
        v.band_m3()
    );
    // The old volumes: one 25 m walk from the line's start.
    let old = walk(STATION_M).total_m3();
    assert!(
        (old - fine_m3).abs() > band,
        "one walk, {old} m3, is outside the band of the fine reading, {fine_m3} m3"
    );
}
