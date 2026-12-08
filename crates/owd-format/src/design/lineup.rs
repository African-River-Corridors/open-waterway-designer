//! The lock and the weir of each chosen site, lined up with the channel (spec 0050).
//!
//! The weir search (spec 0029) sets which sites hold a weir and the pool levels. This step places
//! the lock and the weir of each one, so the model looks like a scheme an engineer would draw, and
//! says where a site does not fit. It never changes a level or a site.
//!
//! The rules:
//!
//! 1. **The lock stands on a straight.** It is centred on the middle of the straightest stretch of
//!    `lock_straight_m` of the design line within `lock_search_m` of the site. A stretch is
//!    straight when no point of the line is more than `straight_tol_m` from the chord between its
//!    ends. Of stretches equally straight, the nearest to the site wins.
//! 2. **The weir spans the river.** It stands on the river centreline, square to the river, bank to
//!    bank across the river polygon.
//! 3. **At a cut-through, the lock goes in the cut and the weir on the old loop.** A cut-through is
//!    a run of the design line outside the river polygon that joins the river at both ends, with a
//!    loop of river between the joins at least [`LOOP_FACTOR`] times the run's length. A site on the
//!    loop (on the river between the two joins) has its lock in the cut (rule 1, searched along
//!    the cut) and its weir on the loop, at the loop point nearest the lock whose line across the
//!    river does not cross the channel. A site off the loop, however near, is rule 4. Every site
//!    on the loop has its own lock in the cut: the locks stand in the order of their weirs, at
//!    least `lock_straight_m` apart, each leaving room for those above it; each weir stands above
//!    the weir below it on the loop.
//! 4. **Elsewhere the lock and the weir stand side by side:** the weir across the river through the
//!    lock, at the river point nearest the lock.
//! 5. **Where the levels step.** On the design line at the lock ([`Lineup::lock_steps`]); on the
//!    river at the weir ([`Lineup::river_pools`]).
//! 6. **Report, never force.** With no straight, the lock stays at the site and the site is flagged
//!    with the best stretch found. In a cut with no straight, the lock stays in the cut, flagged: out
//!    of it, the open cut would join the two pools round the weir. A cut with no room left for a
//!    lock's straight keeps the lock in the cut, centred in the room left, flagged with that room.
//!    A weir that does not reach both banks is flagged. The site never moves.
//!
//! The blocks drawn at each place are still the placeholder model of [`super::structures`]; the
//! lock and weir model comes later, through the structures seam of spec 0017.

use super::design_line::{CutOff, cut_offs};
use super::structures::river_span;
use super::water_stage::LockStep;
use crate::types::Chainage;
use owd_core::geom::{Polygon, Pt, linear};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// How far from the site the lock is searched for, along the design line, metres.
pub const DEFAULT_LOCK_SEARCH_M: f64 = 500.0;
/// The most a straight stretch may leave its chord, metres.
pub const DEFAULT_STRAIGHT_TOL_M: f64 = 1.0;
/// The river between the two joins of a cut-through is at least this many times the cut's length.
pub const LOOP_FACTOR: f64 = 1.5;
/// A run of the line outside the river shorter than this is no cut-through, metres: the line only
/// grazes a bank.
pub const MIN_CUT_M: f64 = 50.0;
/// The step between the lock centres tried, metres.
const SEARCH_STEP_M: f64 = 1.0;
/// The step between the loop points tried for a weir, metres.
const LOOP_STEP_M: f64 = 5.0;
/// Two stretches whose offsets differ by less than this are equally straight, metres.
const OFFSET_TIE_M: f64 = 1e-3;
/// Two loop points whose distances to the lock differ by less than this are equally near, metres:
/// the lower one wins, so the loop holds the upper pool.
const DISTANCE_TIE_M: f64 = 1.0;
/// Half the chord the river's heading is read on, metres.
const RIVER_HEADING_HALF_M: f64 = 25.0;

/// The settings of the line-up.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LineupSettings {
    /// The length of straight the lock needs, metres. The optimise stage's `weir_straight_m` until
    /// the lock model sets it per lock.
    pub lock_straight_m: f64,
    /// How far from the site the lock is searched for, along the design line, metres.
    pub lock_search_m: f64,
    /// The most a straight stretch may leave its chord, metres.
    pub straight_tol_m: f64,
}

impl LineupSettings {
    /// The spec's defaults, with a lock that needs `lock_straight_m` of straight.
    pub fn new(lock_straight_m: f64) -> LineupSettings {
        LineupSettings {
            lock_straight_m,
            lock_search_m: DEFAULT_LOCK_SEARCH_M,
            straight_tol_m: DEFAULT_STRAIGHT_TOL_M,
        }
    }
}

/// One chosen weir, as the search left it.
#[derive(Debug, Clone, PartialEq)]
pub struct WeirAt {
    /// Counted from the mouth, from 1.
    pub number: usize,
    pub site_id: Option<String>,
    /// The site's river chainage, metres.
    pub river_m: f64,
}

/// What the line-up reads, in the project CRS (metres).
pub struct LineupIn<'a> {
    /// The design line, from the mouth.
    pub line: &'a [Pt],
    /// The river centreline, from the mouth.
    pub centre: &'a [Pt],
    /// The river polygon(s). Empty: no cut-through is found and no weir is checked.
    pub polygons: &'a [Polygon],
    /// The chosen weirs, from the mouth.
    pub weirs: &'a [WeirAt],
    pub settings: LineupSettings,
    /// The design line's runs outside the river, when the line already has them
    /// (`DesignLine::cut_offs`); `None`: they are made here.
    pub cut_offs: Option<&'a [CutOff]>,
}

/// A cut-through: a run of the design line outside the river that bypasses a loop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CutThrough {
    /// Design-line chainage where the line leaves the river, metres.
    pub line_from_m: f64,
    /// Design-line chainage where it joins the river again.
    pub line_to_m: f64,
    /// River chainage of the loop's downstream end.
    pub river_from_m: f64,
    /// River chainage of the loop's upstream end.
    pub river_to_m: f64,
}

/// Where a lock stands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LockPlace {
    /// Design-line chainage of its middle, metres.
    pub line_m: f64,
    /// Its middle, in the project CRS.
    pub at: Pt,
    /// The unit chord of its stretch, heading upstream.
    pub dir: Pt,
    /// The stretch is within `straight_tol_m` of its chord.
    pub on_straight: bool,
    /// How far the best stretch found leaves its chord, metres.
    pub offset_m: f64,
    /// The length of straight it needed, metres.
    pub straight_m: f64,
    /// How far it was searched for, metres; `None` when it was searched along a cut.
    pub search_m: Option<f64>,
    /// The length of cut left for it, metres, when that is less than its straight: the locks
    /// below it in the cut took the rest. `None` when it had room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_m: Option<f64>,
}

/// Where a weir stands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WeirPlace {
    /// River chainage, metres.
    pub river_m: f64,
    /// On the river centreline.
    pub at: Pt,
    /// The river's unit heading there, upstream.
    pub along: Pt,
    /// The unit line across the river, to the left looking upstream: the weir's line.
    pub across: Pt,
    /// Where the weir's line meets the banks, metres along `across` from `at` (`left <= 0 <= right`).
    /// `None` when it does not meet both.
    pub span: Option<(f64, f64)>,
    /// The weir's line meets both banks of the river polygon.
    pub in_river: bool,
    /// Bank to bank, metres; 0 when it does not meet both.
    pub length_m: f64,
}

/// One chosen weir, its lock and its weir placed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Placement {
    /// Counted from the mouth, from 1.
    pub number: usize,
    /// The engineer's site id, when the site is one of theirs.
    pub site_id: Option<String>,
    /// The site's river chainage, metres: unchanged.
    pub site_river_m: f64,
    /// The site's place on the design line: design-line chainage, metres.
    pub site_line_m: f64,
    /// Where its lock stands.
    pub lock: LockPlace,
    /// Where its weir stands.
    pub weir: WeirPlace,
    /// The cut-through it stands at (an index of [`Lineup::cuts`]): lock in the cut, weir on the loop.
    pub cut: Option<usize>,
}

impl Placement {
    /// Why the site does not fit, in words for its card. `None` when it fits.
    pub fn warning(&self) -> Option<String> {
        let mut why = Vec::new();
        if let Some(room) = self.lock.room_m {
            why.push(format!(
                "no room for a straight of {:.0} m in the cut: {room:.0} m left",
                self.lock.straight_m
            ));
        } else if !self.lock.on_straight {
            let place = match self.lock.search_m {
                Some(m) => format!("within {m:.0} m"),
                None => "in the cut".to_string(),
            };
            why.push(format!(
                "no straight of {:.0} m {place}: best stretch leaves its chord by {:.1} m",
                self.lock.straight_m, self.lock.offset_m
            ));
        }
        if !self.weir.in_river {
            why.push("weir does not reach both banks".to_string());
        }
        (!why.is_empty()).then(|| why.join("; "))
    }
}

/// The locks and weirs of a design, lined up with the channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Lineup {
    /// The settings it was lined up with.
    pub settings: LineupSettings,
    /// The length of the design line it was lined up on, metres.
    pub line_length_m: f64,
    /// False when there was no river polygon: no weir was checked against the banks.
    pub river_checked: bool,
    /// The cut-throughs of the design line.
    pub cuts: Vec<CutThrough>,
    /// The chosen weirs, from the mouth, each with its lock and its weir placed.
    pub weirs: Vec<Placement>,
}

impl Lineup {
    /// The design line's level steps at each lock: the water stage's `locks`.
    pub fn lock_steps(&self) -> Vec<LockStep> {
        self.weirs
            .iter()
            .map(|w| LockStep {
                chainage: Chainage(w.lock.line_m),
            })
            .collect()
    }

    /// The pools `(from, to, level)` on river chainage with each step between two pools moved to
    /// its weir, the river's level stepping there. Levels and the ends of the water never move.
    /// Unchanged unless there is one pool more than weirs.
    pub fn river_pools(&self, pools: &[(f64, f64, f64)]) -> Vec<(f64, f64, f64)> {
        let mut out = pools.to_vec();
        if out.len() != self.weirs.len() + 1 {
            return out;
        }
        for (i, w) in self.weirs.iter().enumerate() {
            let at = w.weir.river_m.clamp(out[i].0, out[i + 1].1);
            out[i].1 = at;
            out[i + 1].0 = at;
        }
        out
    }

    /// The checks `lock_on_straight` and `weir_in_river`, each with `ok` and, per failing weir, its
    /// number, site id and what was measured against the limit.
    pub fn checks(&self) -> Value {
        let s = &self.settings;
        let bent: Vec<Value> = self
            .weirs
            .iter()
            .filter(|w| !w.lock.on_straight)
            .map(|w| {
                let mut f = json!({
                    "weir": w.number, "site_id": w.site_id,
                    "offset_m": w.lock.offset_m, "limit_m": s.straight_tol_m,
                    "straight_m": w.lock.straight_m,
                });
                if let Some(room) = w.lock.room_m {
                    f["room_m"] = json!(room);
                }
                f
            })
            .collect();
        let weir_in_river = if self.river_checked {
            let dry: Vec<Value> = self
                .weirs
                .iter()
                .filter(|w| !w.weir.in_river)
                .map(|w| json!({"weir": w.number, "site_id": w.site_id, "in_river": false}))
                .collect();
            json!({"ok": dry.is_empty(), "failing": dry})
        } else {
            json!({"ok": null, "failing": [], "note": "no river polygon: no weir is checked against the banks"})
        };
        json!({
            "lock_on_straight": {"ok": bent.is_empty(), "failing": bent},
            "weir_in_river": weir_in_river,
        })
    }

    /// The table `owd optimise` prints after the weir list.
    pub fn table(&self) -> String {
        let mut out = String::from("locks and weirs on the channel\n");
        out.push_str(&format!(
            "  {:<6}{:<6}{:<19}{:<14}{:<18}{:<15}{}\n",
            "weir",
            "site",
            "lock at design km",
            "straight",
            "weir at river km",
            "weir in river",
            "cut-through"
        ));
        for w in &self.weirs {
            let straight = format!(
                "{} ({:.1} m)",
                if w.lock.on_straight { "yes" } else { "NO" },
                w.lock.offset_m
            );
            let in_river = match (self.river_checked, w.weir.in_river) {
                (false, _) => "not checked",
                (true, true) => "yes",
                (true, false) => "NO",
            };
            let cut = if w.cut.is_some() {
                "lock in cut, weir on loop"
            } else {
                "no"
            };
            out.push_str(&format!(
                "  {:<6}{:<6}{:<19}{:<14}{:<18}{:<15}{}\n",
                w.number,
                w.site_id.as_deref().unwrap_or("-"),
                format!("{:.3}", w.lock.line_m / 1000.0),
                straight,
                format!("{:.3}", w.weir.river_m / 1000.0),
                in_river,
                cut
            ));
        }
        out
    }
}

/// The design line with its chainage at each point.
struct Line<'a> {
    pts: &'a [Pt],
    cum: Vec<f64>,
}

impl<'a> Line<'a> {
    fn new(pts: &'a [Pt]) -> Line<'a> {
        let mut cum = Vec::with_capacity(pts.len());
        let mut s = 0.0;
        for (i, p) in pts.iter().enumerate() {
            if i > 0 {
                s += libm::hypot(p[0] - pts[i - 1][0], p[1] - pts[i - 1][1]);
            }
            cum.push(s);
        }
        Line { pts, cum }
    }

    fn length(&self) -> f64 {
        self.cum.last().copied().unwrap_or(0.0)
    }

    fn at(&self, s: f64) -> Pt {
        linear::interpolate(self.pts, s.clamp(0.0, self.length())).unwrap_or(self.pts[0])
    }

    /// The stretch of `len` centred on `c`, as [`Line::stretch`] reads it.
    fn stretch_at(&self, c: f64, len: f64) -> (f64, Pt) {
        let half = len / 2.0;
        self.stretch((c - half).max(0.0), (c + half).min(self.length()))
    }

    /// The stretch `[lo, hi]`: how far its farthest point leaves the chord, and the chord's unit.
    /// A line's farthest point from a chord is one of its corners, so the corners inside are read.
    fn stretch(&self, lo: f64, hi: f64) -> (f64, Pt) {
        let (a, b) = (self.at(lo), self.at(hi));
        let first = self.cum.partition_point(|c| *c <= lo);
        let last = self.cum.partition_point(|c| *c < hi);
        let offset = self.pts[first..last.max(first)]
            .iter()
            .map(|p| linear::point_segment_distance(*p, a, b))
            .fold(0.0, f64::max);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let n = libm::hypot(dx, dy).max(1e-12);
        (offset, [dx / n, dy / n])
    }
}

/// The straightest stretch of `len` centred in `[lo, hi]`; the nearest to `near` among equals.
/// `(centre, offset, chord unit)`. A range too short for a stretch tries its middle only.
fn straightest(line: &Line, len: f64, lo: f64, hi: f64, near: f64) -> (f64, f64, Pt) {
    let half = len / 2.0;
    let total = line.length();
    let (lo, hi) = (lo.max(half), hi.min(total - half));
    let mut centres: Vec<f64> = Vec::new();
    if hi < lo {
        centres.push(near.clamp(0.0, total));
    } else {
        let n = ((hi - lo) / SEARCH_STEP_M).floor() as usize;
        centres.extend((0..=n).map(|i| lo + SEARCH_STEP_M * i as f64));
        centres.push(hi);
        if (lo..=hi).contains(&near) {
            centres.push(near);
        }
    }
    let mut best: Option<(f64, f64, Pt)> = None;
    for c in centres {
        let (offset, dir) = line.stretch((c - half).max(0.0), (c + half).min(total));
        let better = match best {
            None => true,
            Some((bc, bo, _)) => {
                offset < bo - OFFSET_TIE_M
                    || (offset <= bo + OFFSET_TIE_M && (c - near).abs() < (bc - near).abs())
            }
        };
        if better {
            best = Some((c, offset, dir));
        }
    }
    best.expect("at least one centre")
}

/// The cut-throughs of the design line: its runs outside the river (`known`, else [`cut_offs`])
/// that join the river at both ends and bypass a loop.
fn cut_throughs(
    line: &Line,
    centre: &[Pt],
    polygons: &[Polygon],
    known: Option<&[CutOff]>,
) -> Vec<CutThrough> {
    let total = line.length();
    let runs = match known {
        Some(k) => k.to_vec(),
        None => cut_offs(line.pts, polygons, centre).unwrap_or_default(),
    };
    runs.into_iter()
        .filter(|c| {
            let (len, river) = (c.to.0 - c.from.0, c.river_to.0 - c.river_from.0);
            c.from.0 > 0.0 && c.to.0 < total && len >= MIN_CUT_M && river >= LOOP_FACTOR * len
        })
        .map(|c| CutThrough {
            line_from_m: c.from.0,
            line_to_m: c.to.0,
            river_from_m: c.river_from.0,
            river_to_m: c.river_to.0,
        })
        .collect()
}

/// The river's place and heading at river chainage `r`, and its line across.
fn river_at(centre: &[Pt], r: f64) -> (Pt, Pt, Pt) {
    let total = linear::length(centre);
    let at = |c: f64| linear::interpolate(centre, c.clamp(0.0, total)).unwrap_or(centre[0]);
    let (a, b) = (at(r - RIVER_HEADING_HALF_M), at(r + RIVER_HEADING_HALF_M));
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let n = libm::hypot(dx, dy).max(1e-12);
    let along = [dx / n, dy / n];
    (at(r), along, [-along[1], along[0]])
}

/// The weir at river chainage `r`.
fn weir_at(centre: &[Pt], polygons: &[Polygon], r: f64) -> WeirPlace {
    let (at, along, across) = river_at(centre, r);
    let span = if polygons.is_empty() {
        None
    } else {
        river_span(polygons, at, across)
    };
    WeirPlace {
        river_m: r,
        at,
        along,
        across,
        span,
        in_river: span.is_some(),
        length_m: span.map_or(0.0, |(l, r)| r - l),
    }
}

/// The weir on the loop of `cut`, above river chainage `floor` (the weir below it on the loop):
/// the loop point nearest the lock whose line across the river does not cross the design line,
/// the lower of two equally near. Every point crossing it: the nearest point.
fn weir_on_loop(input: &LineupIn, cut: &CutThrough, lock: Pt, floor: f64) -> WeirPlace {
    let n = ((cut.river_to_m - cut.river_from_m) / LOOP_STEP_M).floor() as usize;
    let mut best: Option<(f64, WeirPlace)> = None;
    let mut nearest: Option<(f64, WeirPlace)> = None;
    for i in 1..n {
        let r = cut.river_from_m + LOOP_STEP_M * i as f64;
        if r <= floor {
            continue;
        }
        let w = weir_at(input.centre, input.polygons, r);
        let d = libm::hypot(w.at[0] - lock[0], w.at[1] - lock[1]);
        let closer =
            |b: &Option<(f64, WeirPlace)>| b.as_ref().is_none_or(|(bd, _)| d < bd - DISTANCE_TIE_M);
        if closer(&nearest) {
            nearest = Some((d, w.clone()));
        }
        let Some((l, rr)) = w.span else { continue };
        let ends = [
            [w.at[0] + l * w.across[0], w.at[1] + l * w.across[1]],
            [w.at[0] + rr * w.across[0], w.at[1] + rr * w.across[1]],
        ];
        if !linear::line_intersection(&ends, input.line).0.is_empty() {
            continue;
        }
        if closer(&best) {
            best = Some((d, w));
        }
    }
    best.or(nearest).map(|(_, w)| w).unwrap_or_else(|| {
        let r = if floor < cut.river_from_m {
            cut.river_from_m
        } else {
            (floor + cut.river_to_m) / 2.0
        };
        weir_at(input.centre, input.polygons, r)
    })
}

/// Line up the lock and the weir of each chosen weir.
pub fn line_up(input: &LineupIn) -> Lineup {
    let s = input.settings;
    let line = Line::new(input.line);
    let cuts = if input.line.len() < 2 || input.centre.len() < 2 {
        Vec::new()
    } else {
        cut_throughs(&line, input.centre, input.polygons, input.cut_offs)
    };
    let mut weirs = Vec::with_capacity(input.weirs.len());
    if input.line.len() < 2 || input.centre.len() < 2 {
        return Lineup {
            settings: s,
            line_length_m: line.length(),
            river_checked: !input.polygons.is_empty(),
            cuts,
            weirs,
        };
    }
    // Every site on a cut's loop, between its two joins on the river, has its lock in the cut.
    let cut_of: Vec<Option<usize>> = input
        .weirs
        .iter()
        .map(|w| {
            cuts.iter()
                .position(|c| (c.river_from_m..=c.river_to_m).contains(&w.river_m))
        })
        .collect();
    let half = s.lock_straight_m / 2.0;
    // Each lock stands at least a lock's length past the one below it: locks never meet or pass.
    let mut lowest = f64::NEG_INFINITY;
    // The weir below on the same loop: the next weir there stands above it.
    let mut weir_below: Option<(usize, f64)> = None;
    for (k, (w, &cut)) in input.weirs.iter().zip(&cut_of).enumerate() {
        let site_pt = linear::interpolate(input.centre, w.river_m).unwrap_or(input.centre[0]);
        let site_line_m = linear::project(input.line, site_pt);
        // In a cut, the room left above the lock below, when it is too short for the straight.
        let room = cut.and_then(|i| {
            let from = cuts[i].line_from_m.max(lowest - half);
            let left = cuts[i].line_to_m - from;
            (left < s.lock_straight_m).then_some((from.min(cuts[i].line_to_m), left.max(0.0)))
        });
        let lock = if let (Some(i), Some((from, room_m))) = (cut, room) {
            // No room: the lock stays in the cut, centred in the room left, flagged with it.
            let line_m = from + room_m / 2.0;
            let (offset, dir) = line.stretch(from, cuts[i].line_to_m);
            // The next lock in the cut, if any, is centred in what is left above this one.
            lowest = line_m + room_m / 2.0 + half;
            LockPlace {
                line_m,
                at: line.at(line_m),
                dir,
                on_straight: false,
                offset_m: offset,
                straight_m: s.lock_straight_m,
                search_m: None,
                room_m: Some(room_m),
            }
        } else {
            let (lo, hi, search_m) = match cut {
                Some(i) => {
                    // Leave room for the locks above it in the cut, as far as the cut allows.
                    let above = cut_of[k + 1..].iter().filter(|c| **c == Some(i)).count() as f64;
                    let lo = (cuts[i].line_from_m + half).max(lowest);
                    let top = cuts[i].line_to_m - half;
                    (lo, (top - above * s.lock_straight_m).max(lo).min(top), None)
                }
                None => (
                    site_line_m - s.lock_search_m,
                    site_line_m + s.lock_search_m,
                    Some(s.lock_search_m),
                ),
            };
            let near = match cut {
                Some(i) => site_line_m.clamp(cuts[i].line_from_m, cuts[i].line_to_m),
                None => site_line_m,
            };
            let (centre_m, offset, dir) =
                straightest(&line, s.lock_straight_m, lo.max(lowest), hi, near);
            let on_straight = offset <= s.straight_tol_m;
            // No straight: the lock stays at the site (in a cut, at the cut's best place), flagged.
            let line_m = if on_straight || cut.is_some() {
                centre_m
            } else {
                site_line_m
            };
            // Never at or below the lock below it: then it stands a lock's length past that one.
            let (line_m, offset, dir, on_straight) = if line_m < lowest {
                let (o, d) = line.stretch_at(lowest, s.lock_straight_m);
                (lowest, o, d, o <= s.straight_tol_m)
            } else if line_m == centre_m {
                (line_m, offset, dir, on_straight)
            } else {
                let (_, d) = line.stretch_at(line_m, s.lock_straight_m);
                (line_m, offset, d, on_straight)
            };
            lowest = line_m + s.lock_straight_m;
            LockPlace {
                line_m,
                at: line.at(line_m),
                dir,
                on_straight,
                offset_m: offset,
                straight_m: s.lock_straight_m,
                search_m,
                room_m: None,
            }
        };
        let weir = match cut {
            Some(i) => {
                let floor = weir_below
                    .filter(|(c, _)| *c == i)
                    .map_or(f64::NEG_INFINITY, |(_, r)| r);
                let weir = weir_on_loop(input, &cuts[i], lock.at, floor);
                weir_below = Some((i, weir.river_m));
                weir
            }
            None => weir_at(
                input.centre,
                input.polygons,
                linear::project(input.centre, lock.at),
            ),
        };
        weirs.push(Placement {
            number: w.number,
            site_id: w.site_id.clone(),
            site_river_m: w.river_m,
            site_line_m,
            lock,
            weir,
            cut,
        });
    }
    Lineup {
        settings: s,
        line_length_m: line.length(),
        river_checked: !input.polygons.is_empty(),
        cuts,
        weirs,
    }
}
