//! The weirs, the locks and the pools of a design, for the map (MAP-4). Nothing here is stored in
//! the design file: the list is made on demand from the water level along the design line.
//!
//! A **pool** is a stretch of the design line where the water level is flat. A **weir site** is a
//! place where the level steps from one value to another: the lower pool ends there and the upper
//! one begins, and a lock lets the vessel pass. Chainage runs from the river mouth upstream along
//! the design line, so the pool upstream of a weir is the one at the higher chainage.
//!
//! The levels are read the way every stage reads them: from the water stage's answer
//! ([`water_stage::water`]), which takes the optimise stage's pools when it has run and the water
//! profile of the inputs (a pool table from `owd import --water-pools`) otherwise. A constant
//! level and a straight fall have no step, so they give no pool and no weir. A change of the pool
//! level is a step whether or not the water has two points at one chainage there; how a step is
//! told from the river's own slope is set out at [`level_runs`].
//!
//! Pools and weirs are both counted from the mouth (spec 0029): pool 0 is the water below weir 1,
//! weir k stands between pool k − 1 and pool k, and the lock at weir k is lock k. A pool's number is
//! the number of weirs below it. Where open river lies below the first weir there is no pool 0.
//!
//! A weir on one of the engineer's weir sites (spec 0029) carries the site's id and use, and its
//! label reads "Weir 3 · W09 · km 9.9 · lift 1.5 m", km being river km from the mouth. The sites
//! that hold no weir are listed too, for the map's hollow marks.
//!
//! The model of each weir and lock is a **placeholder model, not a design**: simple blocks whose
//! sizes come from the vessel by the rules in [`LockModel`], so that the map has something to
//! show where a structure will stand. No structure has been sized or checked.

use super::crs::Crs;
use super::lineup::{Lineup, Placement};
use super::session::{DesignError, Session};
use super::water_stage::{self, DesignWater, DesignWaterPoint, WaterSource};
use owd_core::geom::{Polygon, Pt, linear};
use serde::Serialize;

/// What every name of the model carries.
pub const PLACEHOLDER_NOTE: &str = "placeholder model, not a design";
/// The lock chamber is this many times the vessel's length.
pub const CHAMBER_LENGTH_FACTOR: f64 = 1.2;
/// The lock chamber is the vessel's beam and this much, in metres.
pub const CHAMBER_SIDE_ROOM_M: f64 = 2.0;
/// The thickness of a chamber wall, a gate block and the weir wall, in metres.
pub const WALL_THICKNESS_M: f64 = 3.0;
/// The top of the chamber walls and the gates is this far above the upstream pool level, in metres.
pub const WALL_FREEBOARD_M: f64 = 1.5;
/// The length of a weir where there is no river polygon to give the river's width, in metres.
pub const DEFAULT_WEIR_LENGTH_M: f64 = 100.0;
/// Two levels closer than this are one level, in metres.
const LEVEL_TOL_M: f64 = 1e-6;

/// The sizes of the placeholder lock and weir, and the rule each one comes from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LockModel {
    /// Always [`PLACEHOLDER_NOTE`].
    pub note: &'static str,
    /// The vessel's length overall, from the sizing stage. `None` before a vessel is chosen.
    pub vessel_length_m: Option<f64>,
    /// The vessel's beam, from the sizing stage.
    pub vessel_beam_m: Option<f64>,
    /// [`CHAMBER_LENGTH_FACTOR`] times the vessel's length. `None` without a vessel: no lock is drawn.
    pub chamber_length_m: Option<f64>,
    /// The vessel's beam and [`CHAMBER_SIDE_ROOM_M`].
    pub chamber_width_m: Option<f64>,
    pub wall_thickness_m: f64,
    /// How far the top of the walls is above the upstream pool level.
    pub wall_freeboard_m: f64,
    /// The weir's length where the river polygon does not give one.
    pub default_weir_length_m: f64,
    /// The rules in words, for the card.
    pub rules: &'static str,
}

impl LockModel {
    /// The model for a vessel of `(length, beam)` in metres.
    pub fn for_vessel(vessel: Option<(f64, f64)>) -> LockModel {
        let vessel = vessel.filter(|(l, b)| l.is_finite() && b.is_finite() && *l > 0.0 && *b > 0.0);
        LockModel {
            note: PLACEHOLDER_NOTE,
            vessel_length_m: vessel.map(|v| v.0),
            vessel_beam_m: vessel.map(|v| v.1),
            chamber_length_m: vessel.map(|v| CHAMBER_LENGTH_FACTOR * v.0),
            chamber_width_m: vessel.map(|v| v.1 + CHAMBER_SIDE_ROOM_M),
            wall_thickness_m: WALL_THICKNESS_M,
            wall_freeboard_m: WALL_FREEBOARD_M,
            default_weir_length_m: DEFAULT_WEIR_LENGTH_M,
            rules: "chamber length = 1.2 x vessel length; chamber width = vessel beam + 2 m; \
                    walls, gates and weir 3 m thick; top of walls 1.5 m above the upstream pool \
                    level; weir crest at the upstream pool level",
        }
    }
}

/// One pool: a stretch of the design line at one water level.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PoolReach {
    /// Counted from the river mouth: the number of weirs below it (pool 0 has none).
    pub number: usize,
    /// Design-line chainage of its downstream end, metres.
    pub from_m: f64,
    /// Design-line chainage of its upstream end, metres.
    pub to_m: f64,
    /// The water level, metres above datum.
    pub level_m: f64,
    /// Its reach of the design line, as `[lon, lat]` points from downstream to upstream.
    pub line: Vec<Pt>,
    /// The middle of the reach, as `[lon, lat]`: where its label goes.
    pub mid: Pt,
}

/// One block of the placeholder model: a flat-topped shape on the map.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelPart {
    /// `weir`, `lock_wall`, `lock_gate` or `lock_chamber` (the water in the chamber).
    pub kind: &'static str,
    /// The outline, as a closed ring of `[lon, lat]` points.
    pub ring: Vec<Pt>,
    /// The level of its top, metres above datum.
    pub top_m: f64,
}

/// One weir site: where one pool ends and the next begins.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WeirSite {
    /// Counted from the river mouth, from 1.
    pub number: usize,
    /// Design-line chainage, metres.
    pub chainage_m: f64,
    /// River chainage from the mouth, km: the site's when the weir stands on one, else where the
    /// level steps.
    pub river_km: f64,
    /// The id of the engineer's weir site it stands on (spec 0029); `None` without one.
    pub site_id: Option<String>,
    /// That site's use: `fixed` or `candidate`.
    pub site_use: Option<&'static str>,
    /// "Weir 3 · W09 · km 9.9 · lift 1.5 m": its number, site id, river km and lift.
    pub label: String,
    /// Its place on the design line, as `[lon, lat]`.
    pub position: Pt,
    /// The bearing of the design line there, heading upstream: degrees clockwise from north.
    pub bearing_deg: f64,
    /// The level of the pool upstream: the level this weir holds.
    pub upstream_level_m: f64,
    /// The level downstream of the weir.
    pub downstream_level_m: f64,
    /// Upstream level less downstream level, metres.
    pub lift_m: f64,
    /// The number of the pool upstream, when the water there is a pool.
    pub upstream_pool: Option<usize>,
    /// The number of the pool downstream.
    pub downstream_pool: Option<usize>,
    /// The length of the weir across the river, bank to bank, metres.
    pub weir_length_m: f64,
    /// True when the length is the river polygon's width there; false for the default length.
    pub clipped_to_river: bool,
    /// The blocks of the placeholder model.
    pub parts: Vec<ModelPart>,
    /// Design-line chainage of the lock (spec 0050): on a straight near the site, or in the cut.
    pub lock_chainage_m: f64,
    /// The weir's place on the river centreline, as `[lon, lat]`.
    pub weir_position: Pt,
    /// River km of the weir from the mouth: where the river's level steps.
    pub weir_river_km: f64,
    /// The lock stands in a cut-through and the weir on the bypassed loop.
    pub cut_through: bool,
    /// At a cut-through, the thin line from the lock to its weir, as `[lon, lat]` points.
    pub link: Option<Vec<Pt>>,
    /// Why the site does not fit ("weir does not reach both banks"); `None` when it fits.
    pub warning: Option<String>,
}

/// The pools and the weir sites of a design, with the placeholder model's sizes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MapStructures {
    pub model: LockModel,
    pub pools: Vec<PoolReach>,
    pub weirs: Vec<WeirSite>,
    /// The changes of the pool level along the water, counted from the water by
    /// [`level_changes`], not from the weirs: a check the map shows beside the weirs drawn
    /// ("18 level steps, 18 weirs drawn"). The two differ when a step has no weir.
    pub level_steps: usize,
    /// The engineer's weir sites (spec 0029), each saying whether a weir stands on it.
    pub sites: Vec<SiteMark>,
}

impl MapStructures {
    /// A design with no pools.
    pub fn none(vessel: Option<(f64, f64)>) -> MapStructures {
        MapStructures {
            model: LockModel::for_vessel(vessel),
            pools: Vec::new(),
            weirs: Vec::new(),
            level_steps: 0,
            sites: Vec::new(),
        }
    }
}

/// One of the engineer's weir sites on the map.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SiteMark {
    pub id: String,
    /// `fixed` or `candidate`.
    pub site_use: &'static str,
    /// River chainage from the mouth, km.
    pub river_km: f64,
    /// Its place on the river centreline, as `[lon, lat]`.
    pub position: Pt,
    /// A weir stands on it.
    pub used: bool,
}

/// One of the engineer's weir sites, for [`structures`]: in the project CRS.
#[derive(Debug, Clone, PartialEq)]
pub struct SiteIn {
    pub id: String,
    pub site_use: &'static str,
    /// River chainage from the mouth, metres.
    pub river_m: f64,
    /// Its place on the river centreline.
    pub point: Pt,
    /// The weir the optimise stage put on it, as stored. `None`: no weir.
    pub weir: Option<SiteWeir>,
}

/// The stored weir on one of the engineer's sites: the levels it holds, metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SiteWeir {
    /// The level of the pool upstream.
    pub pool_level_m: f64,
    pub lift_m: f64,
}

/// A flat stretch of the water level, on design-line chainage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelRun {
    pub from_m: f64,
    pub to_m: f64,
    pub level_m: f64,
}

/// A step of the water level: the level just downstream and just upstream of `chainage_m`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelStep {
    pub chainage_m: f64,
    /// River chainage of the step, metres.
    pub river_m: f64,
    pub downstream_m: f64,
    pub upstream_m: f64,
}

/// The level each point of the water reads as for its pool: its own, but in a gap between two
/// pools that do not touch (`BetweenPools`), the level of the pool below the gap. A pool is held by
/// the structure at its downstream end, so the lower pool's level holds up to the upper pool's
/// weir, at the end of the gap. A line that starts in a gap takes the gap's first level.
fn pool_levels(water: &DesignWater) -> Vec<f64> {
    let mut below: Option<f64> = None;
    water
        .points
        .iter()
        .map(|p| {
            if p.source == WaterSource::BetweenPools {
                *below.get_or_insert(p.level_m)
            } else {
                below = Some(p.level_m);
                p.level_m
            }
        })
        .collect()
}

/// True when the level at `p` is held by a structure: in a pool, held flat beyond the pools, or in a
/// gap between two pools. Not the river's own level (`Given`, `OpenRiver`).
fn held(p: &DesignWaterPoint) -> bool {
    matches!(p.source, WaterSource::Pool | WaterSource::BetweenPools)
}

/// The flat stretches and the steps of the water along the design line. Empty when the water has
/// no step and no pool (a constant level, a fall): then the design has no pools to show.
///
/// A step and a slope are told apart by where the level comes from (the water stage's source), not
/// by how steep the change is:
///
/// - Two points at one chainage with two levels: a step, whatever their source.
/// - A level that changes between two points both held by a structure (a pool, or a gap between
///   two pools): a step. A pool is flat, so its level changes only at a weir. The step is at the
///   upper point: where the upper pool's level is first read. Inside a gap the lower pool's level
///   holds (see [`pool_levels`]), so the step is at the gap's upstream end.
/// - A level that changes between two points of the river's own level (a given profile, or open
///   river outside the pools): a slope. No pool there and no weir. A pool table from
///   `owd import --water-pools` is stored with its steps at one chainage, so it reads as steps.
pub fn level_runs(water: &DesignWater) -> (Vec<LevelRun>, Vec<LevelStep>) {
    let levels = pool_levels(water);
    let mut runs: Vec<LevelRun> = Vec::new();
    let mut steps = Vec::new();
    let mut open: Option<(f64, f64)> = None;
    let close = |open: &mut Option<(f64, f64)>, at: f64, runs: &mut Vec<LevelRun>| {
        if let Some((from, level)) = open.take()
            && at > from
        {
            runs.push(LevelRun {
                from_m: from,
                to_m: at,
                level_m: level,
            });
        }
    };
    for (i, w) in water.points.windows(2).enumerate() {
        let (a, b) = (&w[0], &w[1]);
        let (la, lb) = (levels[i], levels[i + 1]);
        let same_level = (lb - la).abs() <= LEVEL_TOL_M;
        let one_place = b.chainage.0 - a.chainage.0 <= 1e-9;
        if !same_level && (one_place || (held(a) && held(b))) {
            // A step: at one place, or between two points of pooled water, at the upper one.
            close(&mut open, b.chainage.0, &mut runs);
            steps.push(LevelStep {
                chainage_m: b.chainage.0,
                river_m: b.river_chainage.0,
                downstream_m: la,
                upstream_m: lb,
            });
        } else if one_place {
            // Two points at one place and one level: nothing changes.
            continue;
        } else if same_level {
            if open.is_none_or(|(_, level)| (level - la).abs() > LEVEL_TOL_M) {
                close(&mut open, a.chainage.0, &mut runs);
                open = Some((a.chainage.0, la));
            }
        } else {
            // The river's own level slopes here: no pool.
            close(&mut open, a.chainage.0, &mut runs);
        }
    }
    if let Some(last) = water.points.last() {
        close(&mut open, last.chainage.0, &mut runs);
    }
    let pooled = water
        .stretches
        .iter()
        .any(|s| s.source == WaterSource::Pool);
    if steps.is_empty() && !pooled {
        return (Vec::new(), Vec::new());
    }
    (runs, steps)
}

/// Each pool's number (spec 0029): the number of weirs below it, so pool 0 reaches the mouth and
/// weir k stands between pool k − 1 and pool k.
pub fn pool_numbers(runs: &[LevelRun], steps: &[LevelStep]) -> Vec<usize> {
    runs.iter()
        .map(|r| {
            steps
                .iter()
                .filter(|s| s.chainage_m <= r.from_m + 1e-6)
                .count()
        })
        .collect()
}

/// The changes of the pool level along the water, counted from the water itself: the legend's
/// check beside the weirs drawn. Written apart from [`level_runs`], which places the weirs, so a
/// step that `level_runs` misses leaves the two counts apart and the legend warns. The rules are
/// those of [`level_runs`]: a change at one chainage, a change between two points of a pool, and a
/// gap between two pools whose two ends differ count once each; the river's own slope does not.
pub fn level_changes(water: &DesignWater) -> usize {
    let differ = |a: f64, b: f64| (a - b).abs() > LEVEL_TOL_M;
    let mut count = 0;
    // The level where the line entered the gap between two pools it is in.
    let mut gap_entered = water
        .points
        .first()
        .filter(|p| p.source == WaterSource::BetweenPools)
        .map(|p| p.level_m);
    for w in water.points.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let gap = (
            a.source == WaterSource::BetweenPools,
            b.source == WaterSource::BetweenPools,
        );
        match gap {
            (false, true) => gap_entered = Some(a.level_m),
            (true, true) => {}
            (true, false) => {
                if gap_entered.take().is_some_and(|l| differ(l, b.level_m)) {
                    count += 1;
                }
            }
            (false, false) => {
                let one_place = b.chainage.0 - a.chainage.0 <= 1e-9;
                let pooled = a.source == WaterSource::Pool && b.source == WaterSource::Pool;
                if differ(a.level_m, b.level_m) && (one_place || pooled) {
                    count += 1;
                }
            }
        }
    }
    count
}

/// Where the line `c + u * n` (unit `n`) crosses the edges of `polygons`, as the reach of the
/// river around `c`: `(left, right)` with `left <= 0 <= right`, in metres. `None` when `c` is not
/// inside a polygon.
pub(super) fn river_span(polygons: &[Polygon], c: Pt, n: Pt) -> Option<(f64, f64)> {
    let mut crossings: Vec<f64> = Vec::new();
    for p in polygons {
        for ring in core::iter::once(&p.exterior).chain(&p.holes) {
            for e in ring.windows(2) {
                let (a, b) = (e[0], e[1]);
                let d = [b[0] - a[0], b[1] - a[1]];
                // c + u n = a + t d
                let det = d[0] * n[1] - d[1] * n[0];
                if det.abs() < 1e-12 {
                    continue;
                }
                let r = [a[0] - c[0], a[1] - c[1]];
                let u = (d[0] * r[1] - d[1] * r[0]) / det;
                let t = (n[0] * r[1] - n[1] * r[0]) / det;
                // Half-open, so a crossing at a shared vertex is counted once.
                if (0.0..1.0).contains(&t) {
                    crossings.push(u);
                }
            }
        }
    }
    let right: Vec<f64> = crossings.iter().copied().filter(|u| *u > 0.0).collect();
    if right.len().is_multiple_of(2) {
        return None;
    }
    let near_right = right.iter().copied().fold(f64::INFINITY, f64::min);
    let near_left = crossings
        .iter()
        .copied()
        .filter(|u| *u <= 0.0)
        .fold(f64::NEG_INFINITY, f64::max);
    (near_left.is_finite() && near_right.is_finite()).then_some((near_left, near_right))
}

/// The corners of the rectangle around `c` that runs from `a0` to `a1` along the unit `t` and
/// from `b0` to `b1` along the unit `n`, as a closed ring.
fn block(c: Pt, t: Pt, n: Pt, along: (f64, f64), across: (f64, f64)) -> Vec<Pt> {
    let at = |a: f64, b: f64| [c[0] + a * t[0] + b * n[0], c[1] + a * t[1] + b * n[1]];
    vec![
        at(along.0, across.0),
        at(along.1, across.0),
        at(along.1, across.1),
        at(along.0, across.1),
        at(along.0, across.0),
    ]
}

/// Turns points of the project CRS into longitude and latitude in degrees.
pub type ToLonLat<'a> = &'a dyn Fn(&[Pt]) -> Result<Vec<Pt>, String>;

/// What the list is made from, in the project CRS (metres).
pub struct StructuresIn<'a> {
    /// The design line, from the mouth.
    pub line: &'a [Pt],
    /// The water level along it.
    pub water: &'a DesignWater,
    /// The river polygon(s): a weir is clipped to the river's width. Empty: the default length.
    pub polygons: &'a [Polygon],
    /// The vessel's length overall and beam, metres.
    pub vessel: Option<(f64, f64)>,
    /// The engineer's weir sites (spec 0029). Empty: none.
    pub sites: &'a [SiteIn],
    /// The locks and weirs lined up with the channel (spec 0050), one for each step. `None`: each
    /// lock and weir stands where the level steps, across the design line.
    pub lineup: Option<&'a Lineup>,
}

/// The pools and the weir sites of a design line. `to_lon_lat` turns points of the project CRS
/// into longitude and latitude in degrees.
pub fn structures(input: &StructuresIn, to_lon_lat: ToLonLat) -> Result<MapStructures, String> {
    let model = LockModel::for_vessel(input.vessel);
    let (runs, steps) = level_runs(input.water);
    let level_steps = level_changes(input.water);
    let mut sites = Vec::with_capacity(input.sites.len());
    for s in input.sites {
        sites.push(SiteMark {
            id: s.id.clone(),
            site_use: s.site_use,
            river_km: s.river_m / 1000.0,
            position: to_lon_lat(&[s.point])?[0],
            used: s.weir.is_some(),
        });
    }
    let line = input.line;
    if line.len() < 2 || (runs.is_empty() && steps.is_empty()) {
        return Ok(MapStructures {
            level_steps,
            sites,
            ..MapStructures::none(input.vessel)
        });
    }
    let numbers = pool_numbers(&runs, &steps);
    let length = linear::length(line);
    let at = |s: f64| linear::interpolate(line, s.clamp(0.0, length)).unwrap_or(line[0]);
    let mut pools = Vec::with_capacity(runs.len());
    for (i, r) in runs.iter().enumerate() {
        let reach = match linear::substring(line, r.from_m, r.to_m) {
            owd_core::geom::Geometry::LineString(l) => l,
            _ => vec![at(r.from_m), at(r.to_m)],
        };
        let mut pts = to_lon_lat(&reach)?;
        let mid = to_lon_lat(&[at((r.from_m + r.to_m) / 2.0)])?[0];
        pts.dedup();
        pools.push(PoolReach {
            number: numbers[i],
            from_m: r.from_m,
            to_m: r.to_m,
            level_m: r.level_m,
            line: pts,
            mid,
        });
    }
    let pool_at = |c: f64, upstream: bool| {
        runs.iter()
            .position(|r| ((if upstream { r.from_m } else { r.to_m }) - c).abs() < 1e-6)
            .map(|i| numbers[i])
    };
    let mut weirs = Vec::with_capacity(steps.len());
    // The line-up holds one lock and weir for each step, or none is read.
    let placed: Option<&[Placement]> = input
        .lineup
        .map(|l| l.weirs.as_slice())
        .filter(|p| p.len() == steps.len());
    for (i, s) in steps.iter().enumerate() {
        let place = placed.map(|p| &p[i]);
        let half = model
            .chamber_length_m
            .map_or(25.0, |l| l / 2.0)
            .clamp(5.0, (length / 2.0).max(5.0));
        let (c, back, ahead, t) = match place {
            // The lock on its straight, along the straight's chord.
            Some(p) => {
                let (c, t) = (p.lock.at, p.lock.dir);
                let back = [c[0] - half * t[0], c[1] - half * t[1]];
                let ahead = [c[0] + half * t[0], c[1] + half * t[1]];
                (c, back, ahead, t)
            }
            None => {
                let c = at(s.chainage_m);
                // The line's direction there, heading upstream: across a chord, so a vertex at the
                // site does not turn it.
                let (mut back, mut ahead) = (at(s.chainage_m - half), at(s.chainage_m + half));
                let (mut dx, mut dy) = (ahead[0] - back[0], ahead[1] - back[1]);
                let mut norm = libm::hypot(dx, dy);
                if norm < 1e-9 {
                    // A chord with no length (the line turns back on itself there): the first
                    // segment of the line with a length, so every step keeps its weir.
                    let seg = line
                        .windows(2)
                        .find(|w| libm::hypot(w[1][0] - w[0][0], w[1][1] - w[0][1]) > 1e-9)
                        .unwrap_or(&line[..2]);
                    (dx, dy) = (seg[1][0] - seg[0][0], seg[1][1] - seg[0][1]);
                    norm = libm::hypot(dx, dy).max(1e-12);
                    back = [c[0] - dx / norm, c[1] - dy / norm];
                    ahead = [c[0] + dx / norm, c[1] + dy / norm];
                }
                (c, back, ahead, [dx / norm, dy / norm])
            }
        };
        // To the left of the line, looking upstream.
        let n = [-t[1], t[0]];
        // The weir's line: square to the river at its own place (spec 0050), else across the
        // design line at the lock. `lock_on` is where the lock stands on it; `None` at a cut.
        let (wc, wt, wn, span, lock_on) = match place {
            Some(p) => {
                let (wc, wn) = (p.weir.at, p.weir.across);
                let u = (c[0] - wc[0]) * wn[0] + (c[1] - wc[1]) * wn[1];
                (
                    wc,
                    p.weir.along,
                    wn,
                    p.weir.span,
                    p.cut.is_none().then_some(u),
                )
            }
            None => (c, t, n, river_span(input.polygons, c, n), Some(0.0)),
        };
        let (left, right) =
            span.unwrap_or((-DEFAULT_WEIR_LENGTH_M / 2.0, DEFAULT_WEIR_LENGTH_M / 2.0));
        let wall_top = s.upstream_m + WALL_FREEBOARD_M;
        let w = WALL_THICKNESS_M;
        let mut shapes: Vec<(&'static str, Vec<Pt>, f64)> = Vec::new();
        // The weir stops at the outside of the lock walls: the navigation channel passes through
        // the lock, not over the weir.
        let clear = match (model.chamber_length_m, model.chamber_width_m) {
            (Some(len), Some(wid)) => {
                let (a, b) = (len / 2.0, wid / 2.0);
                shapes.push((
                    "lock_chamber",
                    block(c, t, n, (-a + w, a - w), (-b, b)),
                    s.downstream_m,
                ));
                shapes.push(("lock_wall", block(c, t, n, (-a, a), (b, b + w)), wall_top));
                shapes.push(("lock_wall", block(c, t, n, (-a, a), (-b - w, -b)), wall_top));
                shapes.push(("lock_gate", block(c, t, n, (-a, -a + w), (-b, b)), wall_top));
                shapes.push(("lock_gate", block(c, t, n, (a - w, a), (-b, b)), wall_top));
                b + w
            }
            _ => 0.0,
        };
        let weir_block = |from: f64, to: f64| block(wc, wt, wn, (-w / 2.0, w / 2.0), (from, to));
        match lock_on {
            Some(u) if clear > 0.0 => {
                if right > u + clear {
                    shapes.push(("weir", weir_block(u + clear, right), s.upstream_m));
                }
                if left < u - clear {
                    shapes.push(("weir", weir_block(left, u - clear), s.upstream_m));
                }
            }
            // No lock drawn, or the lock in a cut: the weir runs bank to bank.
            _ => shapes.push(("weir", weir_block(left, right), s.upstream_m)),
        }
        let mut parts = Vec::with_capacity(shapes.len());
        for (kind, ring, top_m) in shapes {
            parts.push(ModelPart {
                kind,
                ring: to_lon_lat(&ring)?,
                top_m,
            });
        }
        let ll = to_lon_lat(&[c, back, ahead])?;
        let mid_lat = ((ll[1][1] + ll[2][1]) / 2.0).to_radians();
        let bearing = libm::atan2(
            (ll[2][0] - ll[1][0]) * libm::cos(mid_lat),
            ll[2][1] - ll[1][1],
        )
        .to_degrees()
        .rem_euclid(360.0);
        // The engineer's site the weir stands on: the site whose stored weir holds this step's pool
        // level and lift; of two, the nearer in river chainage. Not by river chainage alone: where
        // the line cuts through near a site, the step's river chainage is read off the far leg.
        let holds = |w: SiteWeir| {
            (w.pool_level_m - s.upstream_m).abs() <= LEVEL_TOL_M
                && (w.lift_m - (s.upstream_m - s.downstream_m)).abs() <= LEVEL_TOL_M
        };
        let site = input
            .sites
            .iter()
            .filter(|x| x.weir.is_some_and(holds))
            .min_by(|a, b| {
                (a.river_m - s.river_m)
                    .abs()
                    .total_cmp(&(b.river_m - s.river_m).abs())
            });
        let river_km = site.map_or(s.river_m, |x| x.river_m) / 1000.0;
        let lift_m = s.upstream_m - s.downstream_m;
        let label = match site {
            Some(x) => format!(
                "Weir {} · {} · km {river_km:.1} · lift {lift_m:.1} m",
                i + 1,
                x.id
            ),
            None => format!("Weir {} · km {river_km:.1} · lift {lift_m:.1} m", i + 1),
        };
        weirs.push(WeirSite {
            number: i + 1,
            chainage_m: s.chainage_m,
            river_km,
            site_id: site.map(|x| x.id.clone()),
            site_use: site.map(|x| x.site_use),
            label,
            position: ll[0],
            bearing_deg: bearing,
            upstream_level_m: s.upstream_m,
            downstream_level_m: s.downstream_m,
            lift_m: s.upstream_m - s.downstream_m,
            upstream_pool: pool_at(s.chainage_m, true),
            downstream_pool: pool_at(s.chainage_m, false),
            weir_length_m: right - left,
            clipped_to_river: span.is_some(),
            parts,
            lock_chainage_m: place.map_or(s.chainage_m, |p| p.lock.line_m),
            weir_position: to_lon_lat(&[wc])?[0],
            weir_river_km: place.map_or(river_km, |p| p.weir.river_m / 1000.0),
            cut_through: place.is_some_and(|p| p.cut.is_some()),
            link: match place {
                Some(p) if p.cut.is_some() => Some(to_lon_lat(&[c, wc])?),
                _ => None,
            },
            warning: place.and_then(Placement::warning),
        });
    }
    Ok(MapStructures {
        model,
        pools,
        level_steps,
        weirs,
        sites,
    })
}

/// What the pool water (the flooded area of each pool) is made from: the design line with its
/// chainage, the pools, and the river polygon, all in longitude and latitude.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PoolWaterIn {
    /// The whole design line, as `[lon, lat]` points from the mouth.
    pub line: Vec<Pt>,
    /// The design-line chainage of each point of `line`, metres.
    pub chainage_m: Vec<f64>,
    /// The pools: `(number, from_m, to_m, level_m)`.
    pub pools: Vec<(usize, f64, f64, f64)>,
    /// The rings of the river polygon(s), as `[lon, lat]` points. Empty: no polygon.
    pub polygon: Vec<Vec<Pt>>,
}

/// The line, water and polygon the list is made from.
struct Basis {
    line: Vec<Pt>,
    water: DesignWater,
    polygons: Vec<Polygon>,
    crs: super::crs::Utm,
    sites: Vec<SiteIn>,
}

impl Session {
    /// The vessel's length overall and beam as the sizing stage stored them, metres.
    fn stored_vessel(&self) -> Option<(f64, f64)> {
        let r = &self.doc["stages"]["sizing"]["results"];
        Some((r["loa_m"].as_f64()?, r["beam_m"].as_f64()?))
    }

    /// `None` when the design has no design line, no river, no water level, or a CRS in degrees.
    fn structures_basis(&self) -> Option<Basis> {
        let epsg = self.doc["project"]["crs"]["epsg"].as_u64()?;
        let Crs::Utm(crs) = Crs::from_epsg(epsg as u32).ok()? else {
            return None;
        };
        let input = self.water_input()?;
        let water = water_stage::water(&input).ok()?;
        Some(Basis {
            sites: self.site_marks(&input.centreline.0),
            line: input.design_line.0,
            water,
            polygons: self.river_polygons().unwrap_or_default(),
            crs,
        })
    }

    /// The engineer's weir sites on the river centreline `centre`, each with the weir the
    /// optimise stage's stored cascade has on it.
    fn site_marks(&self, centre: &[Pt]) -> Vec<SiteIn> {
        let weirs = &self.doc["stages"]["optimise"]["results"]["cascade"]["weirs"];
        let weir = |id: &str| {
            let w = weirs
                .as_array()?
                .iter()
                .find(|w| w["site_id"] == id && w["use"].is_string())?;
            Some(SiteWeir {
                pool_level_m: w["pool_level_m"].as_f64()?,
                lift_m: w["lift_m"].as_f64()?,
            })
        };
        self.weir_sites()
            .into_iter()
            .map(|s| SiteIn {
                weir: weir(&s.id),
                site_use: s.site_use.name(),
                river_m: s.chainage_m,
                point: linear::interpolate(centre, s.chainage_m).unwrap_or([f64::NAN; 2]),
                id: s.id,
            })
            .collect()
    }

    /// The weirs, the locks and the pools of the design, for the map: made now from the water
    /// level along the design line the later stages read. Nothing is stored. A design with no
    /// pools gives an empty list.
    pub fn map_structures(&self) -> Result<MapStructures, DesignError> {
        let vessel = self.stored_vessel();
        let Some(b) = self.structures_basis() else {
            return Ok(MapStructures::none(vessel));
        };
        let crs = b.crs;
        let lineup = self.stored_lineup(linear::length(&b.line));
        structures(
            &StructuresIn {
                line: &b.line,
                water: &b.water,
                polygons: &b.polygons,
                vessel,
                sites: &b.sites,
                lineup: lineup.as_ref(),
            },
            &|pts| crs.inverse_all(pts),
        )
        .map_err(DesignError::Input)
    }

    /// The pool whose water stands at `at` (project CRS), by the chainage of the nearest point of
    /// the design line: its number from the mouth and its level. Past either end of the pools, the
    /// nearest pool. `None` when the design has no pools.
    pub fn pool_at(&self, at: Pt) -> Option<(usize, f64)> {
        let b = self.structures_basis()?;
        let (runs, _) = level_runs(&b.water);
        let (_, ch) = super::feature_place::line_distance(&b.line, at);
        if !ch.is_finite() {
            return None;
        }
        let off = |r: &LevelRun| (r.from_m - ch).max(ch - r.to_m).max(0.0);
        runs.iter()
            .enumerate()
            .min_by(|(_, p), (_, q)| off(p).total_cmp(&off(q)))
            .map(|(i, r)| (i + 1, r.level_m))
    }

    /// What the pool water is made from. `None` when the design has no pools.
    pub fn pool_water_input(&self) -> Result<Option<PoolWaterIn>, DesignError> {
        let Some(b) = self.structures_basis() else {
            return Ok(None);
        };
        let (runs, steps) = level_runs(&b.water);
        if runs.is_empty() || b.line.len() < 2 {
            return Ok(None);
        }
        let err = DesignError::Input;
        let mut chainage_m = Vec::with_capacity(b.line.len());
        let mut s = 0.0;
        for (i, p) in b.line.iter().enumerate() {
            if i > 0 {
                s += libm::hypot(p[0] - b.line[i - 1][0], p[1] - b.line[i - 1][1]);
            }
            chainage_m.push(s);
        }
        let mut polygon = Vec::new();
        for p in &b.polygons {
            for ring in core::iter::once(&p.exterior).chain(&p.holes) {
                polygon.push(b.crs.inverse_all(ring).map_err(err)?);
            }
        }
        Ok(Some(PoolWaterIn {
            line: b.crs.inverse_all(&b.line).map_err(err)?,
            chainage_m,
            pools: runs
                .iter()
                .zip(pool_numbers(&runs, &steps))
                .map(|(r, n)| (n, r.from_m, r.to_m, r.level_m))
                .collect(),
            polygon,
        }))
    }
}
