//! The optimise stage (spec 0002): the weir cascade search sets the weir sites and pool levels, and
//! the pool lattice refines the design line (spec 0017 ticket 6: one design line per run). Its line
//! is stored as `results.design_line`; once it is there, it is the design line the later stages read. The calls are those of the `optimise_pools` example:
//! `build_level_table`, `search_cascade` with an earthworks reach cost, then `optimise_pools`.
//!
//! It is always the weir cascade and the pool lattice: the window optimiser is the refine stage
//! after it (spec 0034, `super::refine`), which starts from this stage's line and never writes here.
//!
//! A design with no DEM has no ground to cut: the stage then skips the cascade and searches the whole
//! line on plan area, the m2 of channel footprint outside the river polygon (`PLAN_AREA`), and says so.
//!
//! The baseline is the alignment's design line, else the river centreline. Chainages are
//! metres along it. Weights are settings, not prices: 1.0 / 1.0 minimises volume.

use super::lineup::{
    DEFAULT_LOCK_SEARCH_M, DEFAULT_STRAIGHT_TOL_M, Lineup, LineupIn, LineupSettings, WeirAt,
    line_up,
};
use super::session::{DesignError, ENGINE_VERSION, Session, Stage, StageStatus};
use crate::types::TerrainSampler;
use owd_core::alignment::radius_check::{default_check_chord, min_radius_on_chord, radius_ok};
use owd_core::cut_model::CUT_MODEL;
use owd_core::geom::{Pt, linear};
use owd_core::optimise::buildings::with_building_cost;
use owd_core::optimise::cascade::{
    CascadeConfig, SectionOptions, build_level_table, cascade_levels, earthworks_reach_cost,
    search_cascade,
};
use owd_core::optimise::flood::{
    BANK_FULL_ESTIMATE, BankProfile, FloodField, FloodTable, FloodTerms, explain_blocked,
    with_flood_cost,
};
use owd_core::optimise::lattice::{
    DEFAULT_SEAM_HEADING_TOL_DEG, DEFAULT_SEAM_WINDOW_M, HalfWidthSpec, Joint, JointKind,
    LatticeConfig, NO_CORRIDOR_REASON, PoolOptions, SectionSpec, optimise_pools, seam_span_m,
};
use owd_core::volumes::sections::HalfWidth;
use serde_json::{Value, json};

/// What `optimised_on` says when the stage ran with no DEM: the search cost was the plan area of
/// the channel's footprint outside the river polygon (m2, times the land weight), plus the length
/// cost, and not a volume.
pub const PLAN_AREA: &str = "plan_area";

/// The same, in plain words: in the lattice's details and among the design line's warnings.
pub const PLAN_AREA_NOTE: &str = "the design has no DEM, so the design line was optimised on plan \
    area (the m2 of channel outside the river polygon), not on volume: no weirs or pool levels were \
    chosen. Import a DEM and run the optimise stage again to optimise on volume";

/// The id and the method of the lattice's design line.
const LATTICE: &str = "lattice";

/// The default distance from the design line out to which flooded land is counted, in metres.
pub const FLOOD_DISTANCE_M: f64 = 1500.0;
/// The default side of a cell of the flood grid, in metres.
pub const FLOOD_CELL_M: f64 = 25.0;
/// The default least depth of water at a building that counts it as flooded, in metres (BLD-1).
pub const BUILDING_MIN_DEPTH_M: f64 = 0.3;

/// The default largest lift of a weir, in metres (spec 0029).
pub const DEFAULT_MAX_LIFT_M: f64 = 10.0;

/// What the cascade says when it had no weir sites to search (spec 0029).
pub const NO_SITES_NOTE: &str = "no weir sites given: no weirs; the water level is the inputs'";

/// Why a settings file with `cut_search_m` is refused (spec 0050 amendment A1).
pub const CUT_SEARCH_GONE: &str = "the optimise stage has no setting `cut_search_m`: it was \
     removed (spec 0050 amendment A1). A site has its lock in a cut only when it is on the cut's \
     loop; a site off the loop has its lock and weir side by side. Delete the setting";

/// The settings of the optimise stage, typed. A key the stage does not know is refused by name.
#[derive(Debug, Clone, PartialEq)]
pub struct OptimiseSettings {
    /// Candidate weir chainages along the design line, in metres, all of use `candidate`; `None`:
    /// the engineer's weir sites (`inputs.weir_sites`), else no weir search (spec 0029).
    pub candidate_sites_m: Option<Vec<f64>>,
    /// The lifts a weir may have, in metres.
    pub lifts_m: Vec<f64>,
    /// The largest lift a weir may have, in metres (spec 0029): a lift on the menu above it is
    /// refused before the search. Written only when it is not [`DEFAULT_MAX_LIFT_M`].
    pub max_lift_m: f64,
    pub terminal_min_level_m: f64,
    pub min_spacing_m: f64,
    /// The water level below the first weir; `None`: the water level at the line's start.
    pub base_level_m: Option<f64>,
    pub k_best: i64,
    /// The weight of dredging in the cost.
    pub wet_weight: f64,
    /// The weight of dry cut in the cost.
    pub dry_weight: f64,
    /// The cost of one metre of design line (sailing distance), in the units of the cut cost (one
    /// m3 of cut at weight 1 costs 1). The pool lattice pays it for every metre of its line and of
    /// the baseline it compares with. 0 (the default) is off; then it is not written into the
    /// document, so a design run without it reads, hashes and saves as before.
    pub length_weight: f64,
    /// The cost of one m2 of land taken, in m3 of cut per m2: the pool lattice pays it for every m2
    /// of the channel's footprint at the water surface that lies outside the river polygon, cut or
    /// no cut, on its line and on the baseline it compares with. A value equal to the channel depth
    /// prices land like a cut of the full depth. 0 (the default) is off; then it is not written into
    /// the document, so a design run without it reads, hashes and saves as before.
    pub land_weight: f64,
    /// The cost of one hectare of land a pool floods outside the river polygon, in the units of
    /// the cut cost (money, when the weights are prices). The weir search adds it to the cost of
    /// each pool, so it trades cut against flooded land. 0 (the default) is off; then it is not
    /// written into the document, so a design run without it reads, hashes and saves as before.
    /// It needs a DEM.
    pub flood_cost_per_ha: f64,
    /// No pool may stand more than this many metres above bank-full anywhere in its reach. `None`
    /// (the default) is no limit, and is not written. Bank-full is an estimate from the DEM.
    pub max_above_bank_m: Option<f64>,
    /// Flooded land is counted out to this distance from the design line, in metres. Written only
    /// when it is not the default.
    pub flood_distance_m: f64,
    /// The side of a cell of the flood grid, in metres. Written only when it is not the default.
    pub flood_cell_m: f64,
    /// Report each pool's flooded land and its height above bank-full with no flood cost and no
    /// limit set. Off by default, and not written then.
    pub flood_report: bool,
    /// The cost of one building a pool floods, in the units of the cut cost (BLD-1): the
    /// engineer's price, such as a resettlement cost. The weir search adds it per building to the
    /// cost of each pool. 0 (the default) is off; then it is not written. It needs a DEM and a
    /// buildings file.
    pub building_cost: f64,
    /// A building counts as flooded only where the water at its centroid is at least this deep, in
    /// metres. Written only when it is not the default.
    pub building_min_depth_m: f64,
    pub structure_fixed: f64,
    pub structure_per_lift: f64,
    pub structure_power: f64,
    pub cut_model: String,
    pub station_m: f64,
    pub maxw_m: f64,
    pub half_width_m: Option<f64>,
    pub side_slope: f64,
    pub rake_half_m: f64,
    pub rake_step_m: f64,
    pub ds_step_m: f64,
    pub pitch_m: f64,
    pub n_heading: i64,
    pub radius_multiples: Vec<f64>,
    pub corridor_half_m: f64,
    /// Hold the pool search to the corridor: no point of the lattice's line may lie further than
    /// `corridor_half_m` from the baseline (the alignment's design line, else the river centreline).
    /// False (the default) is the search as it was, where the corridor only feeds the heuristic;
    /// then it is not written into the document.
    pub corridor_limit: bool,
    /// Put the seams of a long pool (the boundaries of the pieces it is searched in) where the
    /// baseline is straightest and inside the river polygon, within `seam_window_m` of the even
    /// split. False (the default) is the rule as it was; then it is not written into the document.
    pub seams_on_straights: bool,
    /// How far a seam may move from the even split, in metres (default 1,500). Written only when it
    /// is not the default.
    pub seam_window_m: f64,
    /// Do not pin the line to the baseline's point and heading at a seam or at a weir site between
    /// two pools: the line passes a gate on the cross-line there, and the next search starts from
    /// the pose it ended on. At a weir site it is straight for `weir_straight_m` through the gate.
    /// False (the default) pins both, as before; then it is not written into the document.
    pub free_seams: bool,
    /// The lateral room of a gate either side of the baseline, in metres; `None` (the default): the
    /// stretch of the cross-line inside the river polygon, no further than half of
    /// `corridor_half_m` from the baseline. Written only when set.
    pub seam_offset_m: Option<f64>,
    /// How far the line's heading at a gate may be from the baseline's, in degrees (default 30).
    /// Written only when it is not the default.
    pub seam_heading_tol_deg: f64,
    /// The straight the line has through a weir site between two pools with `free_seams`, in
    /// metres; `None` (the default): two lengths of the vessel the sizing stage sized for. Written
    /// only when set.
    pub weir_straight_m: Option<f64>,
    /// Between a left curve and a right curve the line runs straight for at least this length, in
    /// metres. 0 (the default) is off; then it is not written into the document.
    pub min_straight_m: f64,
    /// The straight a lock needs (spec 0050), in metres; `None` (the default): `weir_straight_m`,
    /// else two vessel lengths. Written only when set.
    pub lock_straight_m: Option<f64>,
    /// How far from its site a lock is searched for, in metres (default 500). The three line-up
    /// settings are written only when they are not the default.
    pub lock_search_m: f64,
    /// The most a lock's straight may leave its chord, in metres (default 1).
    pub straight_tol_m: f64,
    pub cell_m: f64,
    pub check_chord_m: Option<f64>,
}

impl Default for OptimiseSettings {
    fn default() -> Self {
        OptimiseSettings {
            candidate_sites_m: None,
            lifts_m: vec![0.5, 1.0],
            max_lift_m: DEFAULT_MAX_LIFT_M,
            terminal_min_level_m: 0.5,
            min_spacing_m: 0.0,
            base_level_m: None,
            k_best: 5,
            wet_weight: 1.0,
            dry_weight: 1.0,
            length_weight: 0.0,
            land_weight: 0.0,
            flood_cost_per_ha: 0.0,
            max_above_bank_m: None,
            flood_distance_m: FLOOD_DISTANCE_M,
            flood_cell_m: FLOOD_CELL_M,
            flood_report: false,
            building_cost: 0.0,
            building_min_depth_m: BUILDING_MIN_DEPTH_M,
            structure_fixed: 1.0e5,
            structure_per_lift: 2.0e5,
            structure_power: 1.0,
            cut_model: CUT_MODEL.to_string(),
            station_m: 25.0,
            maxw_m: 200.0,
            half_width_m: None,
            side_slope: 3.0,
            rake_half_m: 250.0,
            rake_step_m: 4.0,
            ds_step_m: 8.0,
            pitch_m: 12.0,
            n_heading: 16,
            radius_multiples: vec![1.0, 1.5, 3.0],
            corridor_half_m: 350.0,
            corridor_limit: false,
            seams_on_straights: false,
            seam_window_m: DEFAULT_SEAM_WINDOW_M,
            free_seams: false,
            seam_offset_m: None,
            seam_heading_tol_deg: DEFAULT_SEAM_HEADING_TOL_DEG,
            weir_straight_m: None,
            min_straight_m: 0.0,
            lock_straight_m: None,
            lock_search_m: DEFAULT_LOCK_SEARCH_M,
            straight_tol_m: DEFAULT_STRAIGHT_TOL_M,
            cell_m: 2.0,
            check_chord_m: None,
        }
    }
}

impl OptimiseSettings {
    /// The settings as the stage writes them into the document.
    pub fn to_value(&self) -> Value {
        let mut v = json!({
            "candidate_sites_m": self.candidate_sites_m,
            "lifts_m": self.lifts_m,
            "terminal_min_level_m": self.terminal_min_level_m,
            "min_spacing_m": self.min_spacing_m,
            "base_level_m": self.base_level_m,
            "k_best": self.k_best,
            "wet_weight": self.wet_weight,
            "dry_weight": self.dry_weight,
            "structure_fixed": self.structure_fixed,
            "structure_per_lift": self.structure_per_lift,
            "structure_power": self.structure_power,
            "cut_model": self.cut_model,
            "station_m": self.station_m,
            "maxw_m": self.maxw_m,
            "half_width_m": self.half_width_m,
            "side_slope": self.side_slope,
            "rake_half_m": self.rake_half_m,
            "rake_step_m": self.rake_step_m,
            "ds_step_m": self.ds_step_m,
            "pitch_m": self.pitch_m,
            "n_heading": self.n_heading,
            "radius_multiples": self.radius_multiples,
            "corridor_half_m": self.corridor_half_m,
            "cell_m": self.cell_m,
            "check_chord_m": self.check_chord_m,
        });
        // Written only when it is on: a design that never set it keeps the same settings, and so
        // the same dependency hash, as before the setting existed. On, it is part of the hash, so a
        // change makes the optimise stage stale.
        if self.length_weight != 0.0 {
            v["length_weight"] = json!(self.length_weight);
        }
        if self.max_lift_m != DEFAULT_MAX_LIFT_M {
            v["max_lift_m"] = json!(self.max_lift_m);
        }
        if self.land_weight != 0.0 {
            v["land_weight"] = json!(self.land_weight);
        }
        if self.corridor_limit {
            v["corridor_limit"] = json!(true);
        }
        // The flood settings, the same way: each is written only when it is not its default.
        if self.flood_cost_per_ha != 0.0 {
            v["flood_cost_per_ha"] = json!(self.flood_cost_per_ha);
        }
        if let Some(m) = self.max_above_bank_m {
            v["max_above_bank_m"] = json!(m);
        }
        if self.flood_distance_m != FLOOD_DISTANCE_M {
            v["flood_distance_m"] = json!(self.flood_distance_m);
        }
        if self.flood_cell_m != FLOOD_CELL_M {
            v["flood_cell_m"] = json!(self.flood_cell_m);
        }
        if self.flood_report {
            v["flood_report"] = json!(true);
        }
        // The buildings (BLD-1), the same way.
        if self.building_cost != 0.0 {
            v["building_cost"] = json!(self.building_cost);
        }
        if self.building_min_depth_m != BUILDING_MIN_DEPTH_M {
            v["building_min_depth_m"] = json!(self.building_min_depth_m);
        }
        // The settings of the joins (OPT-3), each written only when it is not its default.
        if self.seams_on_straights {
            v["seams_on_straights"] = json!(true);
        }
        if self.seam_window_m != DEFAULT_SEAM_WINDOW_M {
            v["seam_window_m"] = json!(self.seam_window_m);
        }
        if self.free_seams {
            v["free_seams"] = json!(true);
        }
        if let Some(o) = self.seam_offset_m {
            v["seam_offset_m"] = json!(o);
        }
        if self.seam_heading_tol_deg != DEFAULT_SEAM_HEADING_TOL_DEG {
            v["seam_heading_tol_deg"] = json!(self.seam_heading_tol_deg);
        }
        if let Some(w) = self.weir_straight_m {
            v["weir_straight_m"] = json!(w);
        }
        if self.min_straight_m != 0.0 {
            v["min_straight_m"] = json!(self.min_straight_m);
        }
        // The line-up of the locks and weirs (spec 0050): only when not the default, so a design
        // that never set them hashes as before.
        if let Some(l) = self.lock_straight_m {
            v["lock_straight_m"] = json!(l);
        }
        for (k, x, d) in [
            ("lock_search_m", self.lock_search_m, DEFAULT_LOCK_SEARCH_M),
            (
                "straight_tol_m",
                self.straight_tol_m,
                DEFAULT_STRAIGHT_TOL_M,
            ),
        ] {
            if x != d {
                v[k] = json!(x);
            }
        }
        v
    }

    /// The flood terms are on: the search or the report reads flooded land and bank-full.
    pub fn flood_on(&self) -> bool {
        self.flood_cost_per_ha != 0.0
            || self.max_above_bank_m.is_some()
            || self.flood_report
            || self.building_cost != 0.0
    }

    /// Lay the settings of `source` (an object, or null for none) over these. A key the stage does
    /// not know, or a value of the wrong kind, is refused by name.
    fn apply(&self, source: &Value) -> Result<OptimiseSettings, DesignError> {
        let mut out = self.clone();
        let Some(o) = source.as_object() else {
            return Ok(out);
        };
        let f = |k: &str| num(source, k);
        let list = |k: &str| nums(source, k);
        let maybe = |k: &str| match &o[k] {
            Value::Null => Ok(None),
            v => v.as_f64().map(Some).ok_or_else(|| {
                DesignError::Input(format!("the setting `{k}` must be a number or null"))
            }),
        };
        let whole = |k: &str| {
            o[k].as_i64().ok_or_else(|| {
                DesignError::Input(format!("the setting `{k}` must be a whole number"))
            })
        };
        for (k, v) in o {
            match k.as_str() {
                "site_step_m" => {
                    return Err(DesignError::Input(
                        "the setting `site_step_m` is gone (spec 0029): OWD no longer makes weir \
                         sites. Give the engineer's weir sites with `owd import --weir-sites FILE`; \
                         with none, the optimise stage chooses no weirs"
                            .into(),
                    ));
                }
                "max_lift_m" => {
                    let m = f(k)?;
                    if !(m.is_finite() && m > 0.0) {
                        return Err(DesignError::Input(
                            "the setting `max_lift_m` must be a number of metres > 0 (the largest \
                             lift of a weir)"
                                .into(),
                        ));
                    }
                    out.max_lift_m = m;
                }
                "candidate_sites_m" => {
                    out.candidate_sites_m = match v {
                        Value::Null => None,
                        _ => Some(list(k)?),
                    }
                }
                "lifts_m" => out.lifts_m = list(k)?,
                "terminal_min_level_m" => out.terminal_min_level_m = f(k)?,
                "min_spacing_m" => out.min_spacing_m = f(k)?,
                "base_level_m" => out.base_level_m = maybe(k)?,
                "k_best" => out.k_best = whole(k)?,
                "wet_weight" => out.wet_weight = f(k)?,
                "dry_weight" => out.dry_weight = f(k)?,
                "length_weight" => {
                    let w = f(k)?;
                    if !(w.is_finite() && w >= 0.0) {
                        return Err(DesignError::Input(
                            "the setting `length_weight` must be a number >= 0 (a cost per metre \
                             of design line; 0 is off)"
                                .into(),
                        ));
                    }
                    out.length_weight = w;
                }
                "land_weight" => {
                    let w = f(k)?;
                    if !(w.is_finite() && w >= 0.0) {
                        return Err(DesignError::Input(
                            "the setting `land_weight` must be a number >= 0 (a cost per m2 of \
                             channel footprint outside the river polygon, in m3 of cut per m2; 0 \
                             is off)"
                                .into(),
                        ));
                    }
                    out.land_weight = w;
                }
                "flood_cost_per_ha" => {
                    let w = f(k)?;
                    if !(w.is_finite() && w >= 0.0) {
                        return Err(DesignError::Input(
                            "the setting `flood_cost_per_ha` must be a number >= 0 (a cost per \
                             hectare of land a pool floods outside the river polygon; 0 is off)"
                                .into(),
                        ));
                    }
                    out.flood_cost_per_ha = w;
                }
                "max_above_bank_m" => {
                    let m = maybe(k)?;
                    if m.is_some_and(|m| !(m.is_finite() && m >= 0.0)) {
                        return Err(DesignError::Input(
                            "the setting `max_above_bank_m` must be a number of metres >= 0, or \
                             null for no limit (the most a pool may stand above bank-full)"
                                .into(),
                        ));
                    }
                    out.max_above_bank_m = m;
                }
                "flood_distance_m" => {
                    let d = f(k)?;
                    if !(d.is_finite() && d > 0.0) {
                        return Err(DesignError::Input(
                            "the setting `flood_distance_m` must be a number of metres > 0 (how \
                             far from the design line flooded land is counted)"
                                .into(),
                        ));
                    }
                    out.flood_distance_m = d;
                }
                "flood_cell_m" => {
                    let d = f(k)?;
                    if !(d.is_finite() && d > 0.0) {
                        return Err(DesignError::Input(
                            "the setting `flood_cell_m` must be a number of metres > 0 (the side \
                             of a cell of the flood grid)"
                                .into(),
                        ));
                    }
                    out.flood_cell_m = d;
                }
                "flood_report" => {
                    out.flood_report = v.as_bool().ok_or_else(|| {
                        DesignError::Input(
                            "the setting `flood_report` must be true or false".into(),
                        )
                    })?
                }
                "building_cost" => {
                    let w = f(k)?;
                    if !(w.is_finite() && w >= 0.0) {
                        return Err(DesignError::Input(
                            "the setting `building_cost` must be a number >= 0 (a cost per \
                             building a pool floods; 0 is off)"
                                .into(),
                        ));
                    }
                    out.building_cost = w;
                }
                "building_min_depth_m" => {
                    let d = f(k)?;
                    if !(d.is_finite() && d >= 0.0) {
                        return Err(DesignError::Input(
                            "the setting `building_min_depth_m` must be a number of metres >= 0 \
                             (the least depth of water at a building that counts it as flooded)"
                                .into(),
                        ));
                    }
                    out.building_min_depth_m = d;
                }
                "structure_fixed" => out.structure_fixed = f(k)?,
                "structure_per_lift" => out.structure_per_lift = f(k)?,
                "structure_power" => out.structure_power = f(k)?,
                "cut_model" => {
                    out.cut_model = v
                        .as_str()
                        .ok_or_else(|| {
                            DesignError::Input("the setting `cut_model` must be text".into())
                        })?
                        .to_string()
                }
                "station_m" => out.station_m = f(k)?,
                "maxw_m" => out.maxw_m = f(k)?,
                "half_width_m" => out.half_width_m = maybe(k)?,
                "side_slope" => out.side_slope = f(k)?,
                "rake_half_m" => out.rake_half_m = f(k)?,
                "rake_step_m" => out.rake_step_m = f(k)?,
                "ds_step_m" => out.ds_step_m = f(k)?,
                "pitch_m" => out.pitch_m = f(k)?,
                "n_heading" => out.n_heading = whole(k)?,
                "radius_multiples" => out.radius_multiples = list(k)?,
                "corridor_half_m" => out.corridor_half_m = f(k)?,
                "corridor_limit" => {
                    out.corridor_limit = v.as_bool().ok_or_else(|| {
                        DesignError::Input(
                            "the setting `corridor_limit` must be true or false (true holds the \
                             pool search inside the corridor)"
                                .into(),
                        )
                    })?
                }
                "seams_on_straights" => {
                    out.seams_on_straights = v.as_bool().ok_or_else(|| {
                        DesignError::Input(
                            "the setting `seams_on_straights` must be true or false (true puts the \
                             seams of a long pool on straights of the baseline)"
                                .into(),
                        )
                    })?
                }
                "free_seams" => {
                    out.free_seams = v.as_bool().ok_or_else(|| {
                        DesignError::Input(
                            "the setting `free_seams` must be true or false (true lets the line \
                             pass a seam or a weir site through a gate, off the baseline's pose)"
                                .into(),
                        )
                    })?
                }
                "seam_window_m" => {
                    out.seam_window_m = length(v, k, "how far a seam may move from the even split")?
                }
                "min_straight_m" => {
                    out.min_straight_m = length(
                        v,
                        k,
                        "the straight between a left curve and a right curve; 0 is off",
                    )?
                }
                "seam_offset_m" => {
                    out.seam_offset_m = match v {
                        Value::Null => None,
                        _ => Some(length(
                            v,
                            k,
                            "the room of a gate either side of the baseline; null takes the \
                             river's width there",
                        )?),
                    }
                }
                "lock_straight_m" => {
                    out.lock_straight_m = match v {
                        Value::Null => None,
                        _ => Some(length(
                            v,
                            k,
                            "the straight a lock needs; null takes `weir_straight_m`",
                        )?),
                    }
                }
                "lock_search_m" => {
                    out.lock_search_m =
                        length(v, k, "how far from its site a lock is searched for")?
                }
                "straight_tol_m" => {
                    out.straight_tol_m =
                        length(v, k, "how far a lock's straight may leave its chord")?
                }
                // Removed by spec 0050 amendment A1: refused by name, never quietly ignored.
                "cut_search_m" => return Err(DesignError::Input(CUT_SEARCH_GONE.into())),
                "weir_straight_m" => {
                    out.weir_straight_m = match v {
                        Value::Null => None,
                        _ => Some(length(
                            v,
                            k,
                            "the straight through a weir site; null takes two vessel lengths",
                        )?),
                    }
                }
                "seam_heading_tol_deg" => {
                    let t = v
                        .as_f64()
                        .filter(|t| *t > 0.0 && *t < 90.0)
                        .ok_or_else(|| {
                            DesignError::Input(
                            "the setting `seam_heading_tol_deg` must be a number of degrees above \
                             0 and below 90 (how far the line's heading at a gate may be from the \
                             baseline's)"
                                .into(),
                        )
                        })?;
                    out.seam_heading_tol_deg = t;
                }
                "cell_m" => out.cell_m = f(k)?,
                "check_chord_m" => out.check_chord_m = maybe(k)?,
                // The stage is always the weir cascade and the pool lattice (spec 0034): `lattice`
                // is taken and not kept; the window optimiser is the refine stage.
                "method" if *v == "lattice" => {}
                "method" | "windows" => {
                    return Err(DesignError::Input(super::refine::USE_REFINE.into()));
                }
                other => {
                    return Err(DesignError::Input(format!(
                        "the optimise stage has no setting `{other}`"
                    )));
                }
            }
        }
        // The largest lift (spec 0029): a lift on the menu above it is refused before the search.
        if let Some(l) = out.lifts_m.iter().find(|l| **l > out.max_lift_m) {
            return Err(DesignError::Input(format!(
                "the lift {l} m on the lift menu (`lifts_m`) is above the largest lift `max_lift_m` \
                 {} m: take it off the menu, or raise `max_lift_m`",
                out.max_lift_m
            )));
        }
        Ok(out)
    }
}

/// A length setting: a finite number of metres >= 0, or a plain refusal that says what it is.
fn length(v: &Value, key: &str, what: &str) -> Result<f64, DesignError> {
    v.as_f64()
        .filter(|x| x.is_finite() && *x >= 0.0)
        .ok_or_else(|| {
            DesignError::Input(format!(
                "the setting `{key}` must be a number of metres >= 0 ({what})"
            ))
        })
}

fn num(v: &Value, key: &str) -> Result<f64, DesignError> {
    v[key]
        .as_f64()
        .ok_or_else(|| DesignError::Input(format!("the setting `{key}` must be a number")))
}

fn nums(v: &Value, key: &str) -> Result<Vec<f64>, DesignError> {
    v[key]
        .as_array()
        .and_then(|a| a.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>())
        .ok_or_else(|| DesignError::Input(format!("the setting `{key}` must be a list of numbers")))
}

fn refuse(m: String) -> DesignError {
    DesignError::Input(m)
}

/// The weir sites one run of the search goes through, on the baseline's chainage.
struct SitePlan {
    chainage_m: Vec<f64>,
    ids: Vec<String>,
    fixed: Vec<bool>,
    /// River chainage from the mouth of each site.
    river_m: Vec<f64>,
    /// The engineer's sites (`inputs.weir_sites`), not the setting's chainages.
    engineer: bool,
}

impl SitePlan {
    /// How many sites were given, of each use, and how many hold a weir.
    fn summary(&self, used: usize) -> Value {
        let fixed = self.fixed.iter().filter(|f| **f).count();
        json!({
            "given": self.ids.len(),
            "fixed": fixed,
            "candidate": self.ids.len() - fixed,
            "used": used,
        })
    }
}

impl Session {
    /// The weir sites the search goes through: the setting's chainages (`candidate_sites_m`, all
    /// candidates), else the engineer's sites put on the baseline. `None`: no sites, no search.
    fn site_plan(&self, typed: &OptimiseSettings) -> Result<Option<SitePlan>, DesignError> {
        let given = self.weir_sites();
        match &typed.candidate_sites_m {
            Some(_) if !given.is_empty() => Err(DesignError::Input(
                "the design has weir sites from the engineer (`inputs.weir_sites`) and the setting \
                 `candidate_sites_m` too: give the sites one way"
                    .into(),
            )),
            Some(list) if !list.is_empty() => Ok(Some(SitePlan {
                chainage_m: list.clone(),
                ids: (1..=list.len()).map(|i| format!("S{i}")).collect(),
                fixed: vec![false; list.len()],
                river_m: list.clone(),
                engineer: false,
            })),
            _ if given.is_empty() => Ok(None),
            _ => {
                let baseline: Vec<Pt> = match super::design_line::alignment_line_of(&self.doc) {
                    Some(l) => l.line.0,
                    None => self.base_line()?,
                };
                let centre = self.river_centreline()?;
                let on_baseline = |c: f64| {
                    let p = linear::interpolate(&centre, c).unwrap_or([f64::NAN; 2]);
                    linear::project(&baseline, p)
                };
                Ok(Some(SitePlan {
                    chainage_m: given.iter().map(|s| on_baseline(s.chainage_m)).collect(),
                    ids: given.iter().map(|s| s.id.clone()).collect(),
                    fixed: given
                        .iter()
                        .map(|s| s.site_use == super::weir_sites::SiteUse::Fixed)
                        .collect(),
                    river_m: given.iter().map(|s| s.chainage_m).collect(),
                    engineer: true,
                }))
            }
        }
    }

    /// The optimise settings: the defaults, then the document's, then `overrides`. A key the stage
    /// does not know, in the document or from the caller, is refused by name.
    pub(super) fn optimise_settings(
        &self,
        overrides: &Value,
    ) -> Result<OptimiseSettings, DesignError> {
        OptimiseSettings::default()
            .apply(&self.doc["stages"]["optimise"]["settings"])?
            .apply(overrides)
    }

    /// Set optimise settings in the document: the defaults, then what the document holds, then
    /// `settings`, through the same reading as `owd optimise` (its flags, such as `--length-weight`,
    /// are overrides of the run). Nothing runs; a fresh optimise stage whose settings change shows as
    /// stale. The app shell and the web session call this. A key the stage does not know, or a bad
    /// value, is refused by name and changes nothing.
    pub fn set_optimise_settings(&mut self, settings: &Value) -> Result<(), DesignError> {
        let merged = self.optimise_settings(settings)?;
        self.doc["stages"]["optimise"]["settings"] = merged.to_value();
        Ok(())
    }

    /// Run the optimise stage: choose weir sites and pool levels, then refine the design line in
    /// the pools with the lattice (replacing the line an earlier run made). `terrain` is the DEM in the project CRS.
    pub fn run_optimise(
        &mut self,
        overrides: &Value,
        terrain: Option<TerrainSampler>,
    ) -> Result<(), DesignError> {
        // The settings first, before the terrain or any work: an unknown key changes nothing.
        self.optimise_settings(overrides)?;
        match self.stage_status(Stage::Sizing) {
            StageStatus::Stale => {
                return Err(DesignError::StaleUpstream {
                    stage: Stage::Optimise,
                    run_first: Stage::Sizing,
                });
            }
            StageStatus::NotRun => {
                return Err(DesignError::Input(
                    "the sizing stage has not been run: choose a ruleset and a vessel class first"
                        .into(),
                ));
            }
            StageStatus::Fresh => {}
        }
        if self.stage_status(Stage::Alignment) == StageStatus::Stale {
            return Err(DesignError::StaleUpstream {
                stage: Stage::Optimise,
                run_first: Stage::Alignment,
            });
        }
        // A design that names a DEM is optimised on volume, and cannot run while the file is
        // missing. A design with no DEM at all is optimised on plan area (see `PLAN_AREA`): there is
        // no ground to cut, so no cascade, and the line is searched for the least channel footprint
        // outside the river polygon.
        let terrain: Option<TerrainSampler> = match (self.dem_path().map(str::to_string), terrain) {
            (Some(_), Some(t)) => Some(t),
            (Some(dem_path), None) => {
                return Err(DesignError::Input(format!(
                    "the DEM `{dem_path}` is missing: the optimise stage cannot run without it"
                )));
            }
            (None, _) => None,
        };
        let plan_area = terrain.is_none();
        // Start the count of coarser reads afresh: a grid read from an overview is said below.
        let _ = owd_core::types::grid::take_grid_read();

        let typed = self.optimise_settings(overrides)?;
        // Flooded land and bank-full are read from the ground levels. With no DEM the stage runs on
        // plan area and chooses no weirs, so there is no pool to price or to limit: a flood cost, a
        // limit above bank-full or the flood report is refused, never dropped.
        if plan_area && typed.flood_on() {
            let what = if typed.building_cost != 0.0 {
                "a building cost (`building_cost`)"
            } else if typed.flood_cost_per_ha != 0.0 {
                "a flood cost (`flood_cost_per_ha`)"
            } else if typed.max_above_bank_m.is_some() {
                "a limit above bank-full (`max_above_bank_m`)"
            } else {
                "the flood report (`flood_report`)"
            };
            return Err(DesignError::Input(format!(
                "{what} cannot be worked out without a DEM: flooded land and bank-full are read \
                 from the ground levels, and with no DEM the optimise stage runs on plan area and \
                 chooses no weirs. Import a DEM (`owd import --dem FILE`), or run with the flood \
                 cost and the building cost at 0, no limit and no flood report."
            )));
        }
        // The weir sites the search goes through (spec 0029): the engineer's, or the setting's
        // chainages. None: no weir search, no weirs, and the water level stays the inputs'.
        let site_plan = self.site_plan(&typed)?;
        // A building cost with no buildings to count is refused here, before any work (BLD-1).
        let stage_buildings = if typed.flood_on() {
            self.stage_buildings(typed.building_cost)?
        } else {
            None
        };
        if !plan_area && site_plan.is_none() && typed.flood_on() {
            return Err(DesignError::Input(
                "the flood cost, the bank limit, the building cost and the flood report price the \
                 pools the weir search makes, and with no weir sites there is no weir search. Give \
                 the weir sites (`owd import --weir-sites FILE`), or run with them off."
                    .into(),
            ));
        }
        let settings = typed.to_value();
        let size = self.channel_size()?;
        let (depth, r_min) = (size.design_depth_m, size.min_bend_radius_m);
        // The bottom half-width: the sizing's, unless the settings fix one.
        let half_width = match &settings["half_width_m"] {
            Value::Null => size.bottom_width_straight_m / 2.0,
            v => v.as_f64().filter(|h| *h > 0.0).ok_or_else(|| {
                DesignError::Input(
                    "the setting `half_width_m` must be a positive number of metres or null".into(),
                )
            })?,
        };

        let baseline: Vec<Pt> = match super::design_line::alignment_line_of(&self.doc) {
            Some(l) => l.line.0,
            None => self.base_line()?,
        };
        let length = linear::length(&baseline);
        let river = self.river_polygons().ok_or_else(|| {
            DesignError::Input("the optimise stage needs the river polygon: import it first".into())
        })?;

        let (wet, dry) = (num(&settings, "wet_weight")?, num(&settings, "dry_weight")?);
        // On plan area there is no ground: a flat sampler well below the bed, so nothing is cut.
        let no_ground = move |xs: &[f64], _: &[f64]| vec![-(depth + 1000.0); xs.len()];
        // What each pool floods, and the warnings of it: filled by the cascade when the flood terms
        // are on.
        let mut flood_warnings: Vec<String> = Vec::new();
        let mut flood_report: Option<Value> = None;
        let (terrain, base_level, pools, cascade): (TerrainSampler, Option<f64>, Vec<_>, Value) =
            if let (Some(terrain), Some(plan)) = (terrain, &site_plan) {
                // The water level below the first weir: a setting, else the document's profile at the start
                // of the baseline (the profile of the inputs; the stage's own pool levels come after).
                let centre = self.river_centreline()?;
                let base_level = match settings["base_level_m"].as_f64() {
                    Some(b) => b,
                    None => {
                        let profile = self
                            .input_water_profile()
                            .ok_or_else(|| self.needs_water_profile(Stage::Optimise))?;
                        self.water_level_along(&profile, &baseline, &centre)(0.0)
                    }
                };

                // The cascade search, through the given sites only.
                let mut cfg = CascadeConfig::new(
                    plan.chainage_m.clone(),
                    nums(&settings, "lifts_m")?,
                    length,
                    num(&settings, "terminal_min_level_m")?,
                );
                cfg.site_ids = Some(plan.ids.clone());
                cfg.site_fixed = Some(plan.fixed.clone());
                cfg.base_level_m = base_level;
                cfg.min_spacing_m = num(&settings, "min_spacing_m")?;
                cfg.k_best = typed.k_best;
                let cfg = cfg.validated().map_err(refuse)?;
                let table = build_level_table(
                    &baseline,
                    terrain,
                    &river,
                    &cascade_levels(&cfg),
                    depth,
                    &HalfWidth::Fixed(half_width),
                    settings["cut_model"].as_str(),
                    Some(num(&settings, "station_m")?),
                    Some(num(&settings, "maxw_m")?),
                    None,
                    SectionOptions::default(),
                )
                .map_err(refuse)?;
                let (fixed, coeff, power) = (
                    num(&settings, "structure_fixed")?,
                    num(&settings, "structure_per_lift")?,
                    num(&settings, "structure_power")?,
                );
                let reach = earthworks_reach_cost(&table, wet, dry);
                let structure = move |lift: f64| fixed + coeff * libm::pow(lift, power);
                // The flood terms (off by default: then the search is the one above, unchanged). The ground
                // beside the baseline is read once; every (site, site, level) is then two reads of a table.
                let flood_ground = if typed.flood_on() {
                    let field = FloodField::build(
                        &baseline,
                        terrain,
                        &river,
                        typed.flood_distance_m,
                        typed.flood_cell_m,
                    )
                    .map_err(refuse)?;
                    let banks = BankProfile::new(&field);
                    if typed.max_above_bank_m.is_some() && !banks.known() {
                        return Err(DesignError::Input(format!(
                            "bank-full cannot be estimated, so `max_above_bank_m` cannot be held: no cell \
                             of the flood grid ({} m cells) touches the river polygon with a DEM value. \
                             Use smaller cells (`flood_cell_m`) or check the river polygon and the DEM.",
                            typed.flood_cell_m
                        )));
                    }
                    let mut breaks: Vec<f64> = vec![cfg.start_m, cfg.terminal_m];
                    breaks.extend(cfg.candidate_sites_m.iter().copied());
                    let flood_table = FloodTable::new(&field, &breaks, &cascade_levels(&cfg));
                    // The buildings on the same field, counted by the same rule (BLD-1).
                    let buildings = match &stage_buildings {
                        Some(set) => Some(super::flood_buildings::building_ground(
                            set.clone(),
                            self.building_filters(),
                            &field,
                            terrain,
                            &breaks,
                            &cascade_levels(&cfg),
                            typed.building_min_depth_m,
                        )?),
                        None => None,
                    };
                    Some((field, flood_table, banks, buildings))
                } else {
                    None
                };
                let flood_terms =
                    flood_ground
                        .as_ref()
                        .map(|(field, flood_table, banks, _)| FloodTerms {
                            field,
                            table: flood_table,
                            banks,
                            cost_per_ha: typed.flood_cost_per_ha,
                            max_above_bank_m: typed.max_above_bank_m,
                        });
                let buildings = flood_ground.as_ref().and_then(|g| g.3.as_ref());
                let counted = |i: usize| buildings.is_some_and(|b| b.counted[i]);
                let search = match flood_terms {
                    Some(terms) => {
                        let flooded = with_flood_cost(&reach, terms);
                        // A building cost of 0 leaves the search as it was, byte for byte.
                        match buildings.filter(|_| typed.building_cost != 0.0) {
                            Some(b) => search_cascade(
                                &cfg,
                                &with_building_cost(
                                    &flooded,
                                    b.terms(&counted, typed.building_cost),
                                ),
                                &structure,
                            ),
                            None => search_cascade(&cfg, &flooded, &structure),
                        }
                    }
                    None => search_cascade(&cfg, &reach, &structure),
                }
                .map_err(refuse)?;
                let Some(best) = search.best() else {
                    // The limit is to blame only when the search reaches the top level without it.
                    let without_limit = || {
                        search_cascade(&cfg, &reach, &structure)
                            .map(|s| s.best().is_some())
                            .unwrap_or(false)
                    };
                    if let (Some(terms), Some(limit)) = (flood_terms, typed.max_above_bank_m)
                        && without_limit()
                    {
                        let mut kept: Vec<f64> = cfg
                            .candidate_sites_m
                            .iter()
                            .copied()
                            .filter(|c| cfg.start_m < *c && *c <= cfg.terminal_m)
                            .collect();
                        kept.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
                        return Err(DesignError::Input(explain_blocked(
                            terms.banks,
                            limit,
                            cfg.start_m,
                            cfg.base_level_m,
                            &kept,
                            &cfg.lifts_m,
                            &search.levels_m,
                            cfg.terminal_m,
                            cfg.terminal_min_level_m,
                            cfg.min_spacing_m,
                        )));
                    }
                    return Err(DesignError::Input(
                        "no cascade reaches the terminal level: raise the lifts or the candidate sites"
                            .into(),
                    ));
                };
                let pools = best.pools();
                // What each pool of the chosen cascade floods, and how it stands against the banks.
                let building_rows = buildings.map(|b| {
                    super::flood_buildings::buildings_report(b, &pools, typed.building_cost)
                });
                let settlement_ha = match (
                    flood_ground.as_ref(),
                    self.features(super::features::FeatureInput::Settlements),
                ) {
                    (Some(g), Some(set)) => Some(super::flood_buildings::settlement_hectares(
                        set, &g.0, &pools,
                    )),
                    _ => None,
                };
                flood_report = flood_terms.map(|terms| {
                    let mut total_m2 = 0.0;
                    let mut any_limit = false;
                    let rows: Vec<Value> = pools
                        .iter()
                        .enumerate()
                        .map(|(i, &(a, b, level))| {
                            let f = terms.field.flooded(a, b, level);
                            let e = terms.banks.at_ends(a, b, level);
                            total_m2 += f.area_m2;
                            any_limit |= f.reaches_limit;
                            if f.reaches_limit {
                                flood_warnings.push(format!(
                                    "the pool from {a:.0} m to {b:.0} m at {level:.2} m floods land out to \
                                     the edge of the flood grid ({:.0} m from the line, or the edge of the \
                                     DEM): its {:.1} ha of flooded land is a lower bound",
                                    typed.flood_distance_m,
                                    f.area_ha()
                                ));
                            }
                            let mut row = json!({
                                "start_m": a, "end_m": b, "level_m": level,
                                // The lift of the weir at the pool's lower end; none below the first weir.
                                "lift_m": i.checked_sub(1).and_then(|w| best.weirs.get(w)).map(|w| w.lift_m),
                                "flooded_ha": f.area_ha(),
                                "flood_cost": typed.flood_cost_per_ha * f.area_ha(),
                                "reaches_limit": f.reaches_limit,
                                "above_bank_lower_m": num_or_null(e.above_bank_lower_m),
                                "above_bank_upper_m": num_or_null(e.above_bank_upper_m),
                                "max_above_bank_m": num_or_null(e.max_above_bank_m),
                                "depth_over_river_lower_m": num_or_null(e.depth_over_river_lower_m),
                                "depth_over_river_upper_m": num_or_null(e.depth_over_river_upper_m),
                            });
                            // BLD-1: the buildings and the settlement land of the pool, when loaded.
                            if let Some((_, per)) = &building_rows
                                && let Some(Value::Object(m)) = per.get(i)
                            {
                                for (k, v) in m {
                                    row[k] = v.clone();
                                }
                            }
                            if let Some(ha) = &settlement_ha {
                                row["settlement_flooded_ha"] = json!(ha[i]);
                            }
                            row
                        })
                        .collect();
                    let flood_cost = typed.flood_cost_per_ha * total_m2 / 10_000.0;
                    let building_cost = building_rows
                        .as_ref()
                        .and_then(|(t, _)| t["building_cost"].as_f64())
                        .filter(|_| typed.building_cost != 0.0)
                        .unwrap_or(0.0);
                    json!({
                        "flood_cost_per_ha": typed.flood_cost_per_ha,
                        "max_above_bank_m": typed.max_above_bank_m,
                        "distance_m": typed.flood_distance_m,
                        "cell_m": typed.flood_cell_m,
                        "bank_full": BANK_FULL_ESTIMATE,
                        "flooded_ha": total_m2 / 10_000.0,
                        "flood_cost": flood_cost,
                        // The cut part of the cascade's reach cost: the reach cost less the flood cost.
                        "cut_cost": best.reach_cost() - flood_cost - building_cost,
                        "reaches_limit": any_limit,
                        "pools": rows,
                    })
                })
                .map(|mut report| {
                    if let Some((t, _)) = &building_rows {
                        report["buildings"] = t.clone();
                    }
                    if let Some(ha) = &settlement_ha {
                        report["settlement_flooded_ha"] = json!(ha.iter().sum::<f64>());
                    }
                    report
                });
                let mut cascade = json!({
                    "total_cost": best.total_cost,
                    "reach_cost": best.reach_cost(),
                    "structure_cost": best.structure_cost(),
                    "weirs": best.weirs.iter().map(|w| {
                        let mut v = json!({
                            "site_id": w.site_id, "chainage_m": w.chainage_m,
                            "pool_level_m": w.pool_level_m, "lift_m": w.lift_m,
                            "structure_cost": w.structure_cost,
                        });
                        // The engineer's site: its use and river chainage beside the weir.
                        if let Some(i) = plan.engineer.then(|| plan.ids.iter().position(|id| *id == w.site_id)).flatten() {
                            v["use"] = json!(if plan.fixed[i] { "fixed" } else { "candidate" });
                            v["river_chainage_m"] = json!(plan.river_m[i]);
                        }
                        v
                    }).collect::<Vec<_>>(),
                });
                if plan.engineer {
                    cascade["sites"] = plan.summary(best.weirs.len());
                }
                (terrain, Some(base_level), pools, cascade)
            } else if let Some(terrain) = terrain {
                // No weir sites (spec 0029): no weir search, no weirs; the water stays the inputs'.
                (
                    terrain,
                    None,
                    Vec::new(),
                    json!({
                        "total_cost": null, "reach_cost": null, "structure_cost": null,
                        "weirs": [], "note": NO_SITES_NOTE,
                        "sites": {"given": 0, "fixed": 0, "candidate": 0, "used": 0},
                    }),
                )
            } else {
                // No weirs are chosen and no pool level is set: the water stays the inputs'.
                (
                    &no_ground,
                    None,
                    Vec::new(),
                    json!({"total_cost": null, "reach_cost": null, "structure_cost": null, "weirs": []}),
                )
            };
        // What the lattice searches: the cascade's pools, or on plan area the whole line as one
        // stretch (cut into pieces like any long pool) at a water level of 0, which no cost reads.
        let stretches: Vec<(f64, f64, f64)> = if plan_area {
            vec![(0.0, length, 0.0)]
        } else if pools.is_empty() {
            // No weir sites: the whole line as one stretch, at the inputs' water level halfway along
            // it. The lattice reads one level a stretch; the stages after it read the inputs' level.
            let profile = self
                .input_water_profile()
                .ok_or_else(|| self.needs_water_profile(Stage::Optimise))?;
            let centre = self.river_centreline()?;
            let mid = self.water_level_along(&profile, &baseline, &centre)(length / 2.0);
            vec![(0.0, length, mid)]
        } else {
            pools.clone()
        };
        // The land weight in force: the setting, or on plan area 1 when the setting is 0 (the cost
        // is then the m2 of footprint outside the river polygon, plus the length cost).
        let land_weight = if plan_area && typed.land_weight == 0.0 {
            1.0
        } else {
            typed.land_weight
        };

        // The pool lattice.
        let mut spec = SectionSpec::new(HalfWidthSpec::Fixed(half_width));
        spec.side_slope_h_per_v = num(&settings, "side_slope")?;
        spec.dry_weight = dry;
        spec.wet_weight = wet;
        spec.rake_half_m = num(&settings, "rake_half_m")?;
        spec.rake_step_m = num(&settings, "rake_step_m")?;
        spec.ds_step_m = num(&settings, "ds_step_m")?;
        // The length cost is the lattice's only. The cascade prices reaches by their cut along the
        // baseline: every cascade covers the whole baseline, so a cost per metre would add the same
        // weight x length to each and change no choice of weirs. It stays out of the cascade, whose
        // numbers are then the same with the weight on or off.
        spec.length_weight = typed.length_weight;
        // The land cost is the lattice's only as well: the cascade prices every candidate reach
        // along the same baseline, whose land take does not depend on the pool level in this
        // measure. Its footprint is the channel's plan width at the water surface: the bottom width
        // plus the side slopes (`side_slope`) up through the design depth.
        spec.land_weight = land_weight;
        spec.land_depth_m = depth;
        let mut lattice = LatticeConfig::new(r_min);
        lattice.pitch_m = num(&settings, "pitch_m")?;
        lattice.n_heading = typed.n_heading;
        lattice.radius_multiples = nums(&settings, "radius_multiples")?;
        lattice.corridor_limit = typed.corridor_limit;
        lattice.seams_on_straights = typed.seams_on_straights;
        lattice.seam_window_m = typed.seam_window_m;
        lattice.free_seams = typed.free_seams;
        lattice.seam_offset_m = typed.seam_offset_m;
        lattice.seam_heading_tol_deg = typed.seam_heading_tol_deg;
        lattice.min_straight_m = typed.min_straight_m;
        // The straight through a weir site: the setting, else two lengths of the sizing's vessel.
        // It is also the length either side of a seam over which the baseline's radius is read.
        lattice.weir_straight_m = typed.weir_straight_m.unwrap_or(2.0 * size.loa_m);
        let lattice = lattice.validated().map_err(refuse)?;
        let out = optimise_pools(
            &baseline,
            terrain,
            &river,
            &stretches,
            depth,
            &spec,
            &lattice,
            None,
            PoolOptions {
                corridor_half_m: num(&settings, "corridor_half_m")?,
                cell_m: num(&settings, "cell_m")?,
            },
            true,
        )
        .map_err(refuse)?;

        let chord = match &settings["check_chord_m"] {
            Value::Null => default_check_chord(r_min),
            v => v.as_f64().ok_or_else(|| {
                DesignError::Input("the setting `check_chord_m` must be a number or null".into())
            })?,
        };
        let measured =
            min_radius_on_chord(&out.line, chord).map_err(|e| DesignError::Input(e.message))?;
        let checks = json!({
            "r_min_m": r_min,
            "radius_ok": radius_ok(measured, r_min),
            "measured_min_radius_m": measured,
            "radius_check_chord_m": chord,
            // A design line must never contain a loop (issue #569): a failed check, as R_min.
            "no_self_crossing": {
                "ok": out.self_crossing_m.is_none(),
                "first_crossing_m": out.self_crossing_m,
            },
        });
        let mut details = json!({
            "n_replaced": out.n_replaced(),
            "pools": out.pools.iter().map(|p| json!({
                "start_m": p.start_m, "end_m": p.end_m, "water_level_m": p.water_level_m,
                "converged": p.result.converged, "cost": p.result.cost,
                "used": p.used,
                "kept_baseline_because": p.kept_baseline_because,
                "baseline_cost": p.baseline_cost,
                "measured_min_radius_m": num_or_null(p.result.measured_min_radius_m),
                "radius_check_chord_m": p.result.radius_check_chord_m,
                "radius_ok": p.result.radius_ok,
                "goal_closed": p.result.goal_closed,
                "expansions": p.result.expansions,
                "hit_cap": p.result.hit_cap,
                "end_moved_from_m": p.end_moved_from_m,
                "start_moved_from_m": p.start_moved_from_m,
                "piece": p.piece.map(|c| json!({
                    "index": c.index, "count": c.count,
                    "pool_start_m": c.pool_start_m, "pool_end_m": c.pool_end_m,
                })),
            })).collect::<Vec<_>>(),
            "joins": out.joins.iter().map(|j| json!({
                "at_m": j.at_m,
                "position_gap_m": num_or_null(j.position_gap_m),
                "heading_gap_deg": num_or_null(j.heading_gap_rad.to_degrees()),
                "measured_min_radius_m": num_or_null(j.measured_min_radius_m),
                "radius_check_chord_m": out.radius_check_chord_m,
                "radius_ok": j.radius_ok,
            })).collect::<Vec<_>>(),
            "self_crossing_m": out.self_crossing_m,
        });
        // A pool whose cost leaves out line on unknown ground says how long it is. When every
        // metre is costed, nothing is added.
        if let Some(ps) = details["pools"].as_array_mut() {
            for (d, p) in ps.iter_mut().zip(&out.pools) {
                if p.result.cost_unknown_m > 0.0 {
                    d["cost_unknown_m"] = json!(p.result.cost_unknown_m);
                }
            }
        }
        // With a length weight on, the details say so, and give each pool's line length and its
        // part of the cost, so the cut part (cost - length_cost) can be read apart. Off, nothing is
        // added: the details are the same as before the setting existed.
        if typed.length_weight != 0.0 {
            details["length_weight"] = json!(typed.length_weight);
            if let Some(ps) = details["pools"].as_array_mut() {
                for (d, p) in ps.iter_mut().zip(&out.pools) {
                    let len: f64 = p.result.prim_seq.iter().map(|q| q.2).sum();
                    if p.result.converged {
                        d["line_length_m"] = json!(len);
                        d["length_cost"] = json!(typed.length_weight * len);
                    }
                }
            }
        }
        // With a land weight on, the same: the footprint's width, and each pool's land area and
        // land cost (its line's, and its baseline's for comparison). The cut part of a pool's cost
        // is cost - length_cost - land_cost.
        if land_weight != 0.0 {
            details["land_weight"] = json!(land_weight);
            details["land_footprint_width_m"] =
                json!(2.0 * (half_width + spec.side_slope_h_per_v * depth));
            if let Some(ps) = details["pools"].as_array_mut() {
                for (d, p) in ps.iter_mut().zip(&out.pools) {
                    if let Some(a) = p.result.land_area_m2 {
                        d["land_area_m2"] = json!(a);
                        d["land_cost"] = json!(land_weight * a);
                    }
                    if let Some(a) = p.baseline_land_area_m2 {
                        d["baseline_land_area_m2"] = json!(a);
                    }
                }
            }
        }
        // On plan area the details say so in plain words, and no pool carries a water level: the
        // level the search ran at is a placeholder that no cost read.
        if plan_area {
            details["optimised_on"] = json!(PLAN_AREA);
            details["optimised_on_note"] = json!(PLAN_AREA_NOTE);
            details["land_weight_defaulted"] = json!(typed.land_weight == 0.0);
            if let Some(ps) = details["pools"].as_array_mut() {
                for d in ps.iter_mut() {
                    d["water_level_m"] = Value::Null;
                }
            }
        }
        // With a setting of the joins on (OPT-3), the details say so and give every seam and every
        // weir site between two pools: where it is and why, how the line was held there, and what
        // the joined line does there. Off, nothing is added.
        if typed.seams_on_straights {
            details["seams_on_straights"] = json!(true);
            details["seam_window_m"] = json!(typed.seam_window_m);
            details["seam_radius_span_m"] = json!(seam_span_m(&lattice));
        }
        if typed.free_seams {
            details["free_seams"] = json!(true);
            details["seam_heading_tol_deg"] = json!(typed.seam_heading_tol_deg);
            details["weir_straight_m"] = json!(lattice.weir_straight_m);
        }
        if typed.min_straight_m != 0.0 {
            details["min_straight_m"] = json!(typed.min_straight_m);
        }
        if typed.seams_on_straights || typed.free_seams {
            let of = |kind: JointKind| -> Vec<Value> {
                out.joints
                    .iter()
                    .filter(|j| j.kind == kind)
                    .map(joint_json)
                    .collect()
            };
            details["seams"] = json!(of(JointKind::Seam));
            details["weirs"] = json!(of(JointKind::Weir));
        }
        // When the search grid or the flood field read their ground from an overview of a
        // sectioned DEM (COG-1), the details say at what cell size. A DEM in memory is always read
        // at full resolution, and the details are then as they were.
        if let Some(cell) = owd_core::types::grid::take_grid_read() {
            details["ground_read_cell_m"] = json!(cell);
            details["ground_read_note"] = json!(format!(
                "The search grid and the flood field read the ground from an overview of the DEM \
                 with {cell} m cells, the coarsest no larger than their own cells. The volumes \
                 read the DEM at full resolution."
            ));
        }
        // With the corridor limit on, the details say so, with the half-width the line was held to.
        if typed.corridor_limit {
            details["corridor_limit"] = json!(true);
            details["corridor_half_m"] = json!(typed.corridor_half_m);
        }
        let river_geometry = self
            .river_geometry()
            .map_err(super::rule_sets::stage_error)?;
        let mut refined = super::design_line::finish(
            LATTICE,
            "Pool lattice",
            LATTICE,
            settings.clone(),
            out.line.clone(),
            checks,
            details,
            &river_geometry,
        );
        // The lattice does not steer by the constraints yet (spec 0017 ticket 16, line refinement):
        // its line reports what its footprint enters and fails `no_go_clear` when it enters a no-go
        // area or hard-exclusion ground, as every design line does (ticket 13).
        self.mark_optimised_constraints(&mut refined)?;
        // The lock and the weir of each chosen site lined up with the channel (spec 0050): the
        // design line's level steps at the lock, the river's at the weir. No level moves.
        let mut profile_points = self.pool_profile(&baseline, &pools)?;
        let lock_straight_m = typed.lock_straight_m.unwrap_or(lattice.weir_straight_m);
        let lineup = self.line_up_weirs(
            refined.cut_offs.as_deref(),
            &cascade,
            &profile_points,
            &refined.line.0,
            &typed,
            lock_straight_m,
        )?;
        if let Some(l) = &lineup {
            set_lineup_checks(&mut refined, l);
            let triples: Vec<(f64, f64, f64)> = profile_points
                .chunks(2)
                .filter(|c| c.len() == 2)
                .map(|c| (c[0][0], c[1][0], c[0][1]))
                .collect();
            profile_points = l
                .river_pools(&triples)
                .into_iter()
                .flat_map(|(a, b, level)| [[a, level], [b, level]])
                .collect();
        }
        // The design line's own sanity check, one warning for each pool (or piece) whose search
        // hit its limit (issue #559), and one for each pool join that does not hold R_min (issue #6).
        if let Some(w) = refined.sanity["warnings"].as_array_mut() {
            if plan_area {
                w.push(json!(PLAN_AREA_NOTE));
            }
            for p in out.capped_pools() {
                w.push(json!(capped_warning(p, lattice.max_expand)));
            }
            for j in out.failed_joins() {
                w.push(json!(join_warning(j, r_min, out.radius_check_chord_m)));
            }
            // A pool that could not close on its end pose (issue #565): kept as the baseline, or
            // closed on a moved search end. A loop in the line is already a warning of the line's
            // own sanity check, with its chainage.
            for p in out.unclosed_pools() {
                w.push(json!(unclosed_warning(p)));
            }
            for p in out.moved_boundaries() {
                w.push(json!(moved_warning(p)));
            }
            // A seam or weir site that `free_seams` could not free, and a weir site whose straight is
            // shorter than asked: named, never silent.
            for j in &out.joints {
                if let Some(text) = joint_warning(j) {
                    w.push(json!(text));
                }
            }
            // A pool whose corridor could not be built was not searched: named, never silent.
            for p in out
                .pools
                .iter()
                .filter(|p| p.kept_baseline_because == Some(NO_CORRIDOR_REASON))
            {
                w.push(json!(format!(
                    "{} keeps the baseline: {NO_CORRIDOR_REASON} ({:.0} m either side), so it was \
                     not searched",
                    pool_name(p),
                    typed.corridor_half_m
                )));
            }
            // A pool with no line inside the corridor keeps its baseline (`corridor_limit`).
            for p in out.no_line_in_corridor_pools() {
                w.push(json!(corridor_warning(p, typed.corridor_half_m)));
            }
            // A pool whose line crossed itself or the rest of the line keeps its baseline (#569).
            for p in out.looped_pools() {
                w.push(json!(looped_warning(p)));
            }
            // A used pool whose line runs on unknown ground: its cost leaves those metres out.
            for p in out
                .pools
                .iter()
                .filter(|p| p.used && p.result.cost_unknown_m > 0.0)
            {
                w.push(json!(unknown_cost_warning(p)));
            }
            // A pool whose flooded land runs to the edge of the flood grid: its area is a lower bound.
            for f in &flood_warnings {
                w.push(json!(f));
            }
            // A site whose lock has no straight or whose weir does not reach both banks (spec
            // 0050): named, never moved.
            if let Some(l) = &lineup {
                push_lineup_warnings(w, l);
            }
        }

        let st = &mut self.doc["stages"]["optimise"];
        st["settings"] = settings;
        st["results"] = json!({
            "baseline": {"type": "LineString", "coordinates": baseline},
            "base_level_m": base_level,
            "profile": profile_points,
            "pools": pools.iter().map(|&(a, b, l)| json!([a, b, l])).collect::<Vec<_>>(),
            "cascade": cascade,
            "design_line": refined,
        });
        if let Some(l) = &lineup {
            st["results"]["lineup"] = json!(l);
        }
        // With the flood terms on, the cascade says what each pool floods; off, nothing is added.
        if let Some(f) = flood_report {
            st["results"]["cascade"]["flood"] = f;
        }
        // Written on plan area only, so a run on volume keeps the bytes it had.
        if plan_area {
            st["results"]["optimised_on"] = json!(PLAN_AREA);
        }
        st["engine_version"] = json!(ENGINE_VERSION);
        let h = self.dependency_hash(Stage::Optimise);
        self.doc["stages"]["optimise"]["depends_on"] = json!(h);
        Ok(())
    }
}

impl Session {
    /// The chosen weirs of `cascade` lined up on `line` (spec 0050). `profile` is the pools on
    /// river chainage, two points each. `None` with no weir, or when the pools do not match the
    /// weirs.
    fn line_up_weirs(
        &self,
        cut_offs: Option<&[super::design_line::CutOff]>,
        cascade: &Value,
        profile: &[[f64; 2]],
        line: &[Pt],
        typed: &OptimiseSettings,
        lock_straight_m: f64,
    ) -> Result<Option<Lineup>, DesignError> {
        let Some(chosen) = cascade["weirs"].as_array().filter(|w| !w.is_empty()) else {
            return Ok(None);
        };
        if profile.len() != 2 * (chosen.len() + 1) {
            return Ok(None);
        }
        let weirs: Vec<WeirAt> = chosen
            .iter()
            .enumerate()
            .map(|(i, w)| WeirAt {
                number: i + 1,
                site_id: w["site_id"].as_str().map(str::to_string),
                // The engineer's site's river chainage; else where the pools meet on the river.
                river_m: w["river_chainage_m"]
                    .as_f64()
                    .unwrap_or(profile[2 * i + 1][0]),
            })
            .collect();
        let centre = self.river_centreline()?;
        let polygons = self.river_polygons().unwrap_or_default();
        Ok(Some(line_up(&LineupIn {
            line,
            centre: &centre,
            polygons: &polygons,
            weirs: &weirs,
            settings: LineupSettings {
                lock_straight_m,
                lock_search_m: typed.lock_search_m,
                straight_tol_m: typed.straight_tol_m,
            },
            cut_offs,
        })))
    }

    /// Line up the optimise stage's chosen weirs on `line` (spec 0050), with its pools, and put
    /// the line-up's checks and warnings on the line. The refine stage lines up its own line so,
    /// by the same rules. `None` with no weir.
    pub(super) fn line_up_stored_weirs(
        &self,
        line: &mut super::design_line::DesignLine,
        typed: &OptimiseSettings,
        lock_straight_m: f64,
    ) -> Result<Option<Lineup>, DesignError> {
        let opt = &self.doc["stages"]["optimise"]["results"];
        let baseline: Vec<Pt> = opt["baseline"]["coordinates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?]))
            .collect();
        let pools: Vec<(f64, f64, f64)> = opt["pools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| Some((p[0].as_f64()?, p[1].as_f64()?, p[2].as_f64()?)))
            .collect();
        let profile = self.pool_profile(&baseline, &pools)?;
        let lineup = self.line_up_weirs(
            line.cut_offs.as_deref(),
            &opt["cascade"],
            &profile,
            &line.line.0,
            typed,
            lock_straight_m,
        )?;
        if let Some(l) = &lineup {
            set_lineup_checks(line, l);
            if let Some(w) = line.sanity["warnings"].as_array_mut() {
                push_lineup_warnings(w, l);
            }
        }
        Ok(lineup)
    }

    /// The stored line-up (spec 0050) of the design line the later stages read, when it was made
    /// on `line_length_m` of design line: the refine stage's while it is switched on and fresh
    /// (spec 0034), else the optimise stage's. `None` before it, or for another line.
    pub fn stored_lineup(&self, line_length_m: f64) -> Option<Lineup> {
        let stage = if self.refine_enabled() && self.refine_status() == StageStatus::Fresh {
            super::refine::STAGE
        } else {
            "optimise"
        };
        let v = &self.doc["stages"][stage]["results"]["lineup"];
        let l: Lineup = serde_json::from_value(v.clone()).ok()?;
        ((l.line_length_m - line_length_m).abs() < 1e-6).then_some(l)
    }

    /// Mark what an optimised line's footprint enters (the no-go areas, hard-exclusion ground), as
    /// every design line does (ticket 13). Nothing when the design has no constraints.
    pub(super) fn mark_optimised_constraints(
        &self,
        refined: &mut super::design_line::DesignLine,
    ) -> Result<(), DesignError> {
        if let Some(c) = self.constraints()?.filter(|c| !c.is_empty()) {
            let raster = match self.stage_multiplier() {
                Ok(r) => r,
                Err(path) => {
                    return Err(refuse(format!(
                        "OPTIMISE_NO_MULTIPLIER: the cut-rate multiplier raster `{path}` is not \
                         there to read: put it beside the design, or set it again"
                    )));
                }
            };
            let epsg = self.multiplier_epsg();
            let weight = match &raster {
                Some(r) => Some((
                    super::constraints::multiplier_sampler(r, epsg)
                        .map_err(super::rule_sets::stage_error)?,
                    super::constraints::multiplier_cell_m(r, epsg)
                        .map_err(super::rule_sets::stage_error)?,
                )),
                None => None,
            };
            let m = weight
                .as_ref()
                .map(|(w, cell_m)| super::constraints::Multiplier {
                    at: w as TerrainSampler,
                    cell_m: *cell_m,
                });
            super::design_line::mark_constraints(refined, &self.channel_size()?, &c, m.as_ref());
        }
        Ok(())
    }
}

/// The line-up's checks `lock_on_straight` and `weir_in_river` on `line` (spec 0050).
fn set_lineup_checks(line: &mut super::design_line::DesignLine, l: &Lineup) {
    let checks = l.checks();
    line.checks["lock_on_straight"] = checks["lock_on_straight"].clone();
    line.checks["weir_in_river"] = checks["weir_in_river"].clone();
}

/// One warning for each site whose lock has no straight or whose weir does not reach both banks
/// (spec 0050): named, never moved.
fn push_lineup_warnings(warnings: &mut Vec<Value>, l: &Lineup) {
    for p in &l.weirs {
        if let Some(why) = p.warning() {
            let site = p
                .site_id
                .as_deref()
                .map_or(String::new(), |id| format!(" ({id})"));
            warnings.push(json!(format!("weir {}{site}: {why}", p.number)));
        }
    }
}

/// One seam or weir site, as the details give it.
fn joint_json(j: &Joint) -> Value {
    let mut v = json!({
        "at_m": j.at_m,
        "baseline_local_radius_m": j.local_radius_m,
        "in_river": j.in_river,
        "straight_through_m": num_or_null(j.straight_through_m),
    });
    if let Some(n) = j.nominal_m {
        v["nominal_m"] = json!(n);
        v["placed_because"] = json!(j.placed_because);
    }
    if j.gate_lo_m.is_some() {
        v["free"] = json!(j.free);
        v["pinned_because"] = json!(j.pinned_because);
        v["gate_m"] = json!([j.gate_lo_m, j.gate_hi_m]);
        v["offset_m"] = json!(j.offset_m);
        v["heading_off_deg"] = json!(j.heading_off_rad.map(f64::to_degrees));
    }
    if let Some(need) = j.straight_required_m {
        v["straight_required_m"] = json!(need);
        v["straight_ok"] = json!(j.straight_ok);
    }
    v
}

/// The sanity warning for a seam or weir site that is pinned although `free_seams` is on, or for a
/// weir site whose straight is shorter than asked. `None` when there is nothing to say.
fn joint_warning(j: &Joint) -> Option<String> {
    let what = match j.kind {
        JointKind::Seam => "the seam",
        JointKind::Weir => "the weir site",
    };
    if let Some(because) = j.pinned_because {
        let mut text = format!(
            "{what} at {:.0} m is pinned to the baseline's point and heading: {because}",
            j.at_m
        );
        if let (JointKind::Weir, Some(need)) = (j.kind, j.straight_required_m) {
            text.push_str(&format!(
                " (the line there is straight for {:.0} m against {need:.0} m asked; the baseline's \
                 local radius there is {:.0} m)",
                j.straight_through_m, j.local_radius_m
            ));
        }
        return Some(text);
    }
    match (j.straight_ok, j.straight_required_m) {
        (Some(false), Some(need)) => Some(format!(
            "{what} at {:.0} m: the line is straight for {:.0} m against {need:.0} m asked",
            j.at_m, j.straight_through_m
        )),
        _ => None,
    }
}

/// The sanity warning for a pool join that does not hold R_min.
fn join_warning(j: &owd_core::optimise::lattice::PoolJoin, r_min: f64, chord: f64) -> String {
    let mut w = format!(
        "the pool lattice's join at {:.0} m reads a radius of {:.0} m on a {:.0} m chord against R_min {:.0} m",
        j.at_m, j.measured_min_radius_m, chord, r_min
    );
    if j.position_gap_m > 1e-6 || j.heading_gap_rad > 1e-6 {
        w.push_str(&format!(
            " (the pool's line ends {:.1} m and {:.1}° from where the next piece starts)",
            j.position_gap_m,
            j.heading_gap_rad.to_degrees()
        ));
    }
    w
}

/// The sanity warning for a pool (or a piece of one) whose search hit its expansion limit, so it
/// keeps the baseline unsearched.
fn capped_warning(p: &owd_core::optimise::lattice::PoolAlignment, max_expand: i64) -> String {
    let what = match p.piece {
        Some(c) => format!(
            "piece {} of {} of the pool from {:.0} m to {:.0} m ({:.0} m to {:.0} m)",
            c.index + 1,
            c.count,
            c.pool_start_m,
            c.pool_end_m,
            p.start_m,
            p.end_m
        ),
        None => format!("the pool from {:.0} m to {:.0} m", p.start_m, p.end_m),
    };
    format!(
        "{what} was not searched: the search hit its limit of {max_expand} expansions, so it keeps \
         the baseline"
    )
}

/// How a pool (or a piece of one) is named in a warning.
fn pool_name(p: &owd_core::optimise::lattice::PoolAlignment) -> String {
    let start = p.start_moved_from_m.unwrap_or(p.start_m);
    let end = p.end_moved_from_m.unwrap_or(p.end_m);
    match p.piece {
        Some(c) => format!(
            "piece {} of {} of the pool from {:.0} m to {:.0} m ({start:.0} m to {end:.0} m)",
            c.index + 1,
            c.count,
            c.pool_start_m,
            c.pool_end_m,
        ),
        None => format!("the pool from {start:.0} m to {end:.0} m"),
    }
}

/// The sanity warning for a pool whose search could not close on its end pose at any end tried, and
/// whose line would have broken its join, so it keeps the baseline (issue #565).
fn unclosed_warning(p: &owd_core::optimise::lattice::PoolAlignment) -> String {
    let inside = if p.kept_baseline_because
        == Some(owd_core::optimise::lattice::UNCLOSED_IN_CORRIDOR_REASON)
    {
        " inside the corridor"
    } else {
        ""
    };
    format!(
        "{} keeps the baseline: its search could not end on the pool's end pose{inside}, even with \
         the end moved, and its line would have joined the next piece {:.1} m and {:.1}° off, \
         breaking R_min or crossing itself",
        pool_name(p),
        p.result.end_err_m,
        p.result.end_heading_err_rad.to_degrees()
    )
}

/// The sanity warning for a pool whose search, held to the corridor (`corridor_limit`), found no
/// line inside it, so it keeps the baseline.
fn corridor_warning(p: &owd_core::optimise::lattice::PoolAlignment, half_m: f64) -> String {
    format!(
        "{} keeps the baseline: the search found no line that stays within {half_m:.0} m of the \
         baseline (`corridor_limit` is on). Widen `corridor_half_m`, or turn the limit off",
        pool_name(p)
    )
}

/// The sanity warning for a pool whose line crossed itself (at every search end tried) or crossed
/// the rest of the design line, so it keeps the baseline (issue #569).
fn looped_warning(p: &owd_core::optimise::lattice::PoolAlignment) -> String {
    format!(
        "{} keeps the baseline: {}",
        pool_name(p),
        p.kept_baseline_because.unwrap_or("its line makes a loop")
    )
}

/// The sanity warning for a pool whose line runs on unknown ground (a hole in the ground model, or a
/// gate's last piece): the pool's cost holds 0 for those metres.
fn unknown_cost_warning(p: &owd_core::optimise::lattice::PoolAlignment) -> String {
    format!(
        "{}: {:.0} m of its line lie on unknown ground, so its cost leaves them out",
        pool_name(p),
        p.result.cost_unknown_m
    )
}

/// The sanity warning for a pool whose search closed only on an end moved along the baseline.
fn moved_warning(p: &owd_core::optimise::lattice::PoolAlignment) -> String {
    let from = p.end_moved_from_m.unwrap_or(p.end_m);
    let (by, way) = if p.end_m >= from {
        (p.end_m - from, "downstream")
    } else {
        (from - p.end_m, "upstream")
    };
    format!(
        "{}: the search could not end on the pool's end pose with a line that does not cross \
         itself, so its search end moved {by:.0} m {way}, to {:.0} m, where it does; the pool's \
         water level and weir are unchanged, so check the line between {:.0} m and {:.0} m",
        pool_name(p),
        p.end_m,
        from.min(p.end_m),
        from.max(p.end_m)
    )
}

/// A finite number, or null (JSON has no NaN).
fn num_or_null(v: f64) -> Value {
    if v.is_finite() { json!(v) } else { Value::Null }
}

#[cfg(test)]
mod tests {
    //! Label: property (a join's warning names where it is, what it reads, and the gap).
    use super::*;
    use owd_core::optimise::lattice::PoolJoin;

    #[test]
    fn a_join_warning_names_the_join_its_radius_and_its_gap() {
        let mut j = PoolJoin {
            at_m: 3937.4,
            position_gap_m: 4.04,
            heading_gap_rad: 27f64.to_radians(),
            measured_min_radius_m: 158.2,
            radius_ok: false,
        };
        assert_eq!(
            join_warning(&j, 340.0, 340.0 / 3.0),
            "the pool lattice's join at 3937 m reads a radius of 158 m on a 113 m chord against \
             R_min 340 m (the pool's line ends 4.0 m and 27.0° from where the next piece starts)"
        );
        j.position_gap_m = 0.0;
        j.heading_gap_rad = 0.0;
        assert!(join_warning(&j, 340.0, 113.0).ends_with("against R_min 340 m"));
    }

    /// Label: property (a capped pool's warning names the pool, or the piece and its pool).
    #[test]
    fn a_capped_warning_names_the_pool_or_the_piece() {
        use owd_core::optimise::lattice::{
            HalfWidthSpec, LatticeConfig, PoolAlignment, PoolPiece, SectionSpec,
        };
        let flat = |xs: &[f64], _: &[f64]| vec![0.0; xs.len()];
        let line = [[0.0, 0.0], [100.0, 0.0]];
        let poly = owd_core::geom::Polygon {
            exterior: vec![
                [0.0, -5.0],
                [100.0, -5.0],
                [100.0, 5.0],
                [0.0, 5.0],
                [0.0, -5.0],
            ],
            holes: vec![],
        };
        let mut cfg = LatticeConfig::new(50.0);
        cfg.max_expand = 1;
        let cfg = cfg.validated().unwrap();
        let mut p: PoolAlignment = owd_core::optimise::lattice::optimise_pool(
            &line,
            &flat,
            core::slice::from_ref(&poly),
            0.0,
            100.0,
            0.0,
            1.0,
            &SectionSpec::new(HalfWidthSpec::Fixed(2.0)),
            &cfg,
            None,
            owd_core::optimise::lattice::PoolOptions {
                corridor_half_m: 20.0,
                cell_m: 5.0,
            },
        )
        .unwrap();
        assert_eq!(
            capped_warning(&p, 4_000_000),
            "the pool from 0 m to 100 m was not searched: the search hit its limit of 4000000 \
             expansions, so it keeps the baseline"
        );
        p.piece = Some(PoolPiece {
            index: 1,
            count: 3,
            pool_start_m: 0.0,
            pool_end_m: 300.0,
        });
        assert!(
            capped_warning(&p, 9)
                .starts_with("piece 2 of 3 of the pool from 0 m to 300 m (0 m to 100 m) was not")
        );

        // Label: property (a moved or unclosed pool's warning names the pool and the move).
        p.piece = None;
        p.end_m = 80.0;
        p.end_moved_from_m = Some(100.0);
        assert_eq!(
            moved_warning(&p),
            "the pool from 0 m to 100 m: the search could not end on the pool's end pose with a \
             line that does not cross itself, so its search end moved 20 m upstream, to 80 m, where \
             it does; the pool's water level and weir are unchanged, so check the line between 80 m \
             and 100 m"
        );
        p.end_m = 100.0;
        p.end_moved_from_m = None;
        p.result.end_err_m = 7.34;
        p.result.end_heading_err_rad = 14f64.to_radians();
        assert_eq!(
            unclosed_warning(&p),
            "the pool from 0 m to 100 m keeps the baseline: its search could not end on the pool's \
             end pose, even with the end moved, and its line would have joined the next piece \
             7.3 m and 14.0° off, breaking R_min or crossing itself"
        );

        // Label: property (a pool whose line runs on unknown ground says how long it is).
        p.result.cost_unknown_m = 12.4;
        assert_eq!(
            unknown_cost_warning(&p),
            "the pool from 0 m to 100 m: 12 m of its line lie on unknown ground, so its cost \
             leaves them out"
        );
    }
}
