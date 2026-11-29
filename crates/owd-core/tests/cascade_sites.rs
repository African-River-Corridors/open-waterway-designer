//! Spec 0029 (weir sites from the engineer), in the cascade search: a `fixed` site always holds a
//! weir, the search chooses among the `candidate` sites only, and two fixed sites closer than the
//! spacing are refused before the search, by both ids.
//!
//! A synthetic straight river, 20 km, its water rising 1 m per km. No real place or result.
//!
//! Label: property.

use owd_core::optimise::cascade::{CascadeConfig, search_cascade};

const LENGTH: f64 = 20_000.0;

/// Cut on a river rising 1 m per km: a pool at `level` over `a..b` cuts where the natural water is
/// above the pool, more for each metre, so more weirs cut less.
fn cut(a: f64, b: f64, level: f64) -> Result<f64, String> {
    let n = 40;
    let dx = (b - a) / f64::from(n);
    let mut c = 0.0;
    for i in 0..n {
        let x = a + (f64::from(i) + 0.5) * dx;
        c += (x / 1000.0 - level).max(0.0) * dx * 50.0;
    }
    Ok(c)
}

fn config(sites: &[(f64, &str, bool)], lifts: Vec<f64>) -> CascadeConfig {
    let mut cfg = CascadeConfig::new(sites.iter().map(|s| s.0).collect(), lifts, LENGTH, 20.0);
    cfg.site_ids = Some(sites.iter().map(|s| s.1.to_string()).collect());
    cfg.site_fixed = Some(sites.iter().map(|s| s.2).collect());
    cfg
}

fn lifts() -> Vec<f64> {
    (1..=10).map(f64::from).collect()
}

fn ids(cfg: &CascadeConfig, structure: f64) -> Vec<String> {
    let cfg = cfg.clone().validated().unwrap();
    let s = search_cascade(&cfg, &cut, &|_| structure).unwrap();
    s.best()
        .expect("a cascade")
        .weirs
        .iter()
        .map(|w| w.site_id.clone())
        .collect()
}

#[test]
fn every_fixed_site_holds_a_weir_whatever_the_structures_cost() {
    let sites = [
        (5000.0, "A", true),
        (10_000.0, "B", false),
        (15_000.0, "C", true),
    ];
    let cfg = config(&sites, lifts());
    // Cheap structures and dear ones: the fixed sites hold weirs in both.
    for structure in [1.0, 1.0e12] {
        let got = ids(&cfg, structure);
        assert!(got.contains(&"A".to_string()), "{structure}: {got:?}");
        assert!(got.contains(&"C".to_string()), "{structure}: {got:?}");
    }
    // Without the fixed flags, dear structures would leave A or C out: the flag is what holds them.
    let mut free = cfg.clone();
    free.site_fixed = None;
    let got = ids(&free, 1.0e12);
    assert!(
        !(got.contains(&"A".to_string()) && got.contains(&"C".to_string())),
        "{got:?}"
    );
}

#[test]
fn every_ranked_cascade_holds_every_fixed_site() {
    let sites = [
        (4000.0, "A", false),
        (8000.0, "B", true),
        (12_000.0, "C", false),
        (16_000.0, "D", false),
    ];
    let mut cfg = config(&sites, lifts());
    cfg.k_best = 20;
    let cfg = cfg.validated().unwrap();
    let s = search_cascade(&cfg, &cut, &|_| 1.0e5).unwrap();
    assert!(!s.cascades.is_empty());
    for c in &s.cascades {
        assert!(c.weirs.iter().any(|w| w.site_id == "B"), "{c:?}");
    }
}

#[test]
fn no_weir_stands_off_the_sites_given() {
    let sites = [
        (3000.0, "P", false),
        (9000.0, "Q", false),
        (14_000.0, "R", false),
    ];
    let cfg = config(&sites, lifts()).validated().unwrap();
    let s = search_cascade(&cfg, &cut, &|_| 1.0).unwrap();
    for c in &s.cascades {
        for w in &c.weirs {
            let at = sites.iter().find(|s| s.1 == w.site_id).expect("a given id");
            assert_eq!(at.0, w.chainage_m);
        }
    }
}

#[test]
fn two_fixed_sites_closer_than_the_spacing_are_refused_by_both_ids() {
    let sites = [(5000.0, "F1", true), (5100.0, "F2", true)];
    let mut cfg = config(&sites, lifts());
    cfg.min_spacing_m = 500.0;
    let e = cfg.validated().unwrap_err();
    assert!(e.contains("F1") && e.contains("F2"), "{e}");
}

#[test]
fn two_candidate_sites_closer_than_the_spacing_are_never_both_used() {
    let sites = [(5000.0, "K1", false), (5100.0, "K2", false)];
    let mut cfg = config(&sites, lifts());
    cfg.min_spacing_m = 500.0;
    cfg.k_best = 50;
    // One weir lifts 10 m at most: a floor the single weir can reach.
    cfg.terminal_min_level_m = 5.0;
    let cfg = cfg.validated().unwrap();
    // Structures cost nothing: without the spacing, both would be used.
    let s = search_cascade(&cfg, &cut, &|_| 0.0).unwrap();
    assert!(!s.cascades.is_empty());
    for c in &s.cascades {
        let n = c
            .weirs
            .iter()
            .filter(|w| w.site_id == "K1" || w.site_id == "K2")
            .count();
        assert!(n <= 1, "{c:?}");
    }
}

#[test]
fn a_fixed_site_beyond_the_end_is_refused_by_its_id() {
    let sites = [(5000.0, "A", true), (25_000.0, "Z", true)];
    let e = config(&sites, lifts()).validated().unwrap_err();
    assert!(e.contains("Z"), "{e}");
}

#[test]
fn the_fixed_flags_must_match_the_sites_one_to_one() {
    let mut cfg = config(&[(5000.0, "A", true)], lifts());
    cfg.site_fixed = Some(vec![true, false]);
    assert!(cfg.validated().is_err());
}

#[test]
fn the_top_pool_is_never_below_the_floor_and_may_go_above_it() {
    let sites = [
        (5000.0, "A", false),
        (10_000.0, "B", false),
        (15_000.0, "C", false),
    ];
    let mut cfg = config(&sites, vec![3.0, 7.0]);
    cfg.terminal_min_level_m = 18.0;
    cfg.k_best = 30;
    let cfg = cfg.validated().unwrap();
    let s = search_cascade(&cfg, &cut, &|_| 1.0).unwrap();
    assert!(!s.cascades.is_empty());
    let tops: Vec<f64> = s
        .cascades
        .iter()
        .map(|c| c.reaches.last().unwrap().level_m)
        .collect();
    assert!(tops.iter().all(|t| *t >= 18.0 - 1e-9), "{tops:?}");
    // No sum of 3 and 7 m lifts is 18 m: the search goes above the floor.
    assert!(tops.iter().all(|t| *t > 18.0), "{tops:?}");
}
