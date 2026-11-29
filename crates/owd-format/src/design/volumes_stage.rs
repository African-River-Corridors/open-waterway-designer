//! The volumes stage's typed output (spec 0017, ADR 0015, ticket 9): its stations, its volumes by
//! reach and its totals, so drawings and reports read them instead of walking the line again.
//!
//! [`volumes_stage`] is a pure function from a [`VolumesIn`] and the terrain sampler to a
//! [`Volumes`]. The session's volumes run walks the line with the same code ([`walk`]) and stores
//! the same [`Volumes`] as `stages.volumes.results.sections`, beside the numbers it has always
//! stored.
//!
//! **The totals are the mean of the walks at every place.** The stations every 25 m are what the
//! drawings read. The volumes, by reach and in total, are the mean of 25 walks of the same stations,
//! each moved on 1 m from the last ([`every_place`]): one walk alone reads the ground only where its
//! stations fall, and can be out by more than a real saving between two lines. The totals say how
//! far one walk can be out and how far their mean can be ([`Sampling`]).
//!
//! An island (a hole in the river polygon) is dry land: its samples are not wet, so their cut is dry
//! cut, not dredge. The river polygon reaches the walk with its holes (ticket 3).
//!
//! **What a station keeps.** Every station keeps its numbers: chainage, place, half-width, water
//! level, invert, depth, the bed on the line, the areas by kind, the tallest face, the benches and
//! the top of cut each side. That is all the long section and the plan sheet draw. The section profile (offsets, terrain, wet, cut face: about
//! 400 samples) is kept only at the stations a cross-section sheet draws by default: the station
//! nearest each multiple of [`PROFILE_EVERY_M`] (the default style's section spacing), and the
//! station nearest each chainage in `profile_at` (the session passes the middles of the tight bends
//! and the worst station of each constraint stretch, the default style's extra sections).

use super::sizing::ChannelSize;
use super::volumes::VolumesSettings;
use super::water_stage::{DesignWater, WaterIn, WaterSource, level_reader, water};
use crate::types::{Chainage, Polyline, RiverPolygon, StageError, TerrainSampler};
use owd_core::cut_model::{WIDEN_RMAX, widened_hb_from_shape};
use owd_core::geom::{Polygon, Pt};
use owd_core::volumes::sections::{
    CrossSection, DEFAULT_WALKS, EveryPlace, HalfWidth, Level, SectionVolumes,
    section_volumes_weighted, walks_at_every_place,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The stage's name, as the document stores it.
pub const STAGE: &str = "volumes";

/// The spacing of the stations whose section profile is kept, in metres of design-line chainage:
/// the default drawing style's cross-section spacing (`sections.spacing_m`). An OWD choice, not a
/// standard.
pub const PROFILE_EVERY_M: f64 = 500.0;

/// What the volumes stage reads.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct VolumesIn {
    /// The design line the volumes are taken along.
    pub design_line: Polyline,
    /// The channel's size, from the sizing stage.
    pub size: ChannelSize,
    /// What the water stage reads: the level at each station is read as it reads it.
    pub water: WaterIn,
    /// The river as water, with its islands.
    #[serde(default)]
    pub river_polygon: Option<RiverPolygon>,
    /// The stage's settings.
    #[serde(default)]
    pub settings: VolumesSettings,
    /// Chainages (design line) whose nearest station keeps its section profile, beside one every
    /// [`PROFILE_EVERY_M`].
    #[serde(default)]
    pub profile_at: Vec<f64>,
}

/// A station's cross-section, as the cross-section sheet draws it. Missing terrain or cut face is
/// `null`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SectionProfile {
    /// Offsets across the line, metres (left negative).
    pub offsets_m: Vec<f64>,
    /// The ground (or bed) at each offset.
    pub terrain_m: Vec<Option<f64>>,
    /// True inside the present river.
    pub wet: Vec<bool>,
    /// The design face at each offset, where there is a cut face.
    pub cut_face_m: Vec<Option<f64>>,
}

/// One station of the walk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VolumeStation {
    /// Design-line chainage.
    pub chainage_m: f64,
    /// The station's place in the project CRS.
    pub x: f64,
    pub y: f64,
    /// The line's heading at the station, radians.
    pub heading_rad: f64,
    /// The bottom half-width.
    pub half_width_m: f64,
    /// The design water level.
    pub water_level_m: f64,
    /// The design invert.
    pub invert_m: f64,
    /// The design depth.
    pub depth_m: f64,
    /// The ground on the line (the sample nearest offset zero), when known.
    pub bed_m: Option<f64>,
    pub dredge_area_m2: f64,
    pub excav_area_m2: f64,
    pub in_river_area_m2: f64,
    pub widening_area_m2: f64,
    pub cut_through_area_m2: f64,
    pub max_face_h_m: f64,
    pub bench_left: bool,
    pub bench_right: bool,
    /// True when the section has water of its own (ticket C23).
    pub has_water: bool,
    /// The section's tag.
    pub tag: String,
    /// The top of cut on the left (negative offset) and right: the outermost offset each side
    /// where the cut face is at or below the ground. The plan sheet draws it at every station.
    #[serde(default)]
    pub top_of_cut_left_m: Option<f64>,
    #[serde(default)]
    pub top_of_cut_right_m: Option<f64>,
    /// The section profile, at the stations that keep one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<SectionProfile>,
    /// The dredge area weighted by the cut-rate multiplier, sample by sample (ticket 13). Absent
    /// when the run has no multiplier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weighted_dredge_area_m2: Option<f64>,
    /// The dry cut area weighted the same way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weighted_excav_area_m2: Option<f64>,
}

/// The volumes of one reach: a stretch of the water stage's (one source, one pool).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ReachVolumes {
    /// Design-line chainage where the reach starts.
    pub from: Chainage,
    /// Design-line chainage where it ends.
    pub to: Chainage,
    /// Where its water level comes from.
    pub source: WaterSource,
    /// The pool, by its index in the water stage's input, when it is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<usize>,
    /// The number of stations in it. A station at the boundary of two reaches is in the upper one.
    pub stations: usize,
    pub dredge_m3: f64,
    pub excav_m3: f64,
    pub total_m3: f64,
    /// The dredge weighted by the cut-rate multiplier (ticket 13); absent with no multiplier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weighted_dredge_m3: Option<f64>,
    /// The dry cut weighted by the multiplier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weighted_excav_m3: Option<f64>,
    /// The two weighted volumes added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weighted_total_m3: Option<f64>,
}

/// How much where the stations fall can move the totals. The totals are the mean of `walks` walks of
/// the stations, each moved on from the last by the station step over `walks`; one walk alone reads
/// the line only where its stations fall.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sampling {
    /// The walks the totals are the mean of.
    pub walks: usize,
    /// The length of line each section of the walks stands for, metres.
    pub slice_m: f64,
    /// The total cut can be out by this much either way: half the gap between the mean of the walks
    /// at even places and the mean of those at odd places.
    pub band_m3: f64,
    /// The lowest total cut of one walk alone.
    pub one_walk_min_m3: f64,
    /// The highest total cut of one walk alone.
    pub one_walk_max_m3: f64,
}

/// The totals over the line: the volumes of the walks at every place, the tallest face and the
/// stations of the walk that is kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VolumeTotals {
    pub dredge_m3: f64,
    pub excav_m3: f64,
    pub total_m3: f64,
    pub in_river_m3: f64,
    pub widening_m3: f64,
    pub cut_through_m3: f64,
    pub max_face_h_m: f64,
    pub stations: usize,
    /// The weighted dredge (ticket 13); absent with no multiplier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weighted_dredge_m3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weighted_excav_m3: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weighted_total_m3: Option<f64>,
    /// How much where the stations fall can move the totals. Absent in a document written before
    /// the totals were the mean of the walks at every place: there the totals are one walk's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sampling: Option<Sampling>,
}

/// What the volumes stage returns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Volumes {
    /// The station step of the kept walk, metres.
    pub station_m: f64,
    /// Every station, in order of chainage.
    pub stations: Vec<VolumeStation>,
    /// The volumes by reach, in order.
    pub by_reach: Vec<ReachVolumes>,
    /// The totals.
    pub totals: VolumeTotals,
}

fn refuse(code: &str, message: &str) -> StageError {
    StageError::new(STAGE, code, message)
}

/// The bottom half-width at each station point, as [`walk`] gives it to the core: the fixed one of
/// the settings, else widened in the bends from the size (the same rule, the same radius limit).
pub(super) fn half_widths(
    xy: &[Pt],
    size: &ChannelSize,
    settings: &VolumesSettings,
) -> Result<Vec<f64>, StageError> {
    Ok(match settings.half_width_m {
        Some(h) => vec![h; xy.len()],
        None => widened_hb_from_shape(xy, size.shape()?, WIDEN_RMAX),
    })
}

/// The station walk along `line`: the core's `section_volumes` with the settings, the size, the
/// river and the level at each station. The session's walk and the pure stage both call it.
///
/// Refusals: `VOLUMES_CUT_MODEL` (a cut model the core does not know), `VOLUMES_NO_ELEVATION` (no
/// station has a height at any sample: the terrain does not reach the line; at the first station),
/// `VOLUMES_OUTSIDE_RASTER` (a station with no height at any sample, at its design-line chainage),
/// and `VOLUMES_WALK` for what is left (a terrain sampler that breaks its contract).
///
/// `weight` is the cut-rate multiplier at points (ticket 13): each station then also has its cut
/// weighted sample by sample. The plain cut does not change.
pub(super) fn walk(
    line: &[Pt],
    size: &ChannelSize,
    river: &[Polygon],
    level: &dyn Fn(f64) -> f64,
    settings: &VolumesSettings,
    terrain: TerrainSampler,
    weight: Option<TerrainSampler>,
) -> Result<SectionVolumes, StageError> {
    let model = owd_core::cut_model::normalise_model(&settings.cut_model);
    if model != owd_core::cut_model::CUT_MODEL && model != owd_core::cut_model::CUT_MODEL_B {
        return Err(refuse(
            "VOLUMES_CUT_MODEL",
            &format!(
                "the cut model `{}` is not one OWD knows: use `a` or `b`",
                settings.cut_model
            ),
        ));
    }
    // A fixed half-width needs no channel shape: read the shape only when the bends widen it.
    let engine_shape;
    let from_shape;
    let half_width = match settings.half_width_m {
        Some(h) => HalfWidth::Fixed(h),
        None => {
            engine_shape = size.shape()?;
            from_shape = |xy: &[Pt]| widened_hb_from_shape(xy, engine_shape, WIDEN_RMAX);
            HalfWidth::FromStations(&from_shape)
        }
    };
    let v = section_volumes_weighted(
        line,
        terrain,
        river,
        &Level::AtChainage(level),
        size.design_depth_m,
        &half_width,
        &settings.cut_model,
        settings.wet_slope,
        settings.station_m,
        settings.maxw_m,
        settings.dx_m,
        None,
        None,
        owd_core::volumes::sections::DEFAULT_CHUNK,
        weight,
    )
    .map_err(|e| refuse("VOLUMES_WALK", &e.to_string()))?;
    let blind = |s: &CrossSection| s.terrain.iter().all(|z| !z.is_finite());
    if let Some(first) = v.stations.first()
        && v.stations.iter().all(blind)
    {
        return Err(refuse(
            "VOLUMES_NO_ELEVATION",
            "the terrain has no height anywhere along the design line: the DEM does not reach it",
        )
        .at(Chainage(first.chainage_m)));
    }
    if let Some(s) = v.stations.iter().find(|s| blind(s)) {
        return Err(refuse(
            "VOLUMES_OUTSIDE_RASTER",
            &format!(
                "the station at {:.1} m of the design line is outside the DEM: no height at any \
                 point of its section",
                s.chainage_m
            ),
        )
        .at(Chainage(s.chainage_m)));
    }
    Ok(v)
}

/// The walks of `line` at every place of its stations, cut as [`walk`] cuts its stations: the same
/// settings, the same bend widening (read on each walk's own stations) and the same level. The
/// totals are their mean; [`walk`] keeps the stations the drawings read. Run it after [`walk`],
/// which gives the refusals.
pub(super) fn every_place(
    line: &[Pt],
    size: &ChannelSize,
    river: &[Polygon],
    level: &dyn Fn(f64) -> f64,
    settings: &VolumesSettings,
    terrain: TerrainSampler,
    weight: Option<TerrainSampler>,
) -> Result<EveryPlace, StageError> {
    let engine_shape;
    let from_shape;
    let half_width = match settings.half_width_m {
        Some(h) => HalfWidth::Fixed(h),
        None => {
            engine_shape = size.shape()?;
            from_shape = |xy: &[Pt]| widened_hb_from_shape(xy, engine_shape, WIDEN_RMAX);
            HalfWidth::FromStations(&from_shape)
        }
    };
    walks_at_every_place(
        line,
        terrain,
        river,
        &Level::AtChainage(level),
        size.design_depth_m,
        &half_width,
        &settings.cut_model,
        settings.wet_slope,
        settings.station_m,
        DEFAULT_WALKS,
        settings.maxw_m,
        settings.dx_m,
        weight,
    )
    .map_err(|e| refuse("VOLUMES_WALK", &e))
}

/// How much where the stations fall can move the totals of `every`.
pub(super) fn sampling(every: &EveryPlace) -> Sampling {
    let (one_walk_min_m3, one_walk_max_m3) = every.walk_range_m3();
    Sampling {
        walks: every.walk_totals_m3.len(),
        slice_m: every.slice_m,
        band_m3: every.band_m3(),
        one_walk_min_m3,
        one_walk_max_m3,
    }
}

fn opt(v: f64) -> Option<f64> {
    v.is_finite().then_some(v)
}

/// The terrain on the line: the sample at the offset nearest zero.
fn bed(s: &CrossSection) -> f64 {
    s.offsets
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .map_or(f64::NAN, |(i, _)| s.terrain[i])
}

/// The outermost offsets on each side where the cut face is at or below the ground: the top of cut.
pub(crate) fn top_of_cut(s: &CrossSection) -> (Option<f64>, Option<f64>) {
    let cut = |j: usize| {
        let (t, c) = (s.terrain[j], s.cutface[j]);
        t.is_finite() && c.is_finite() && c <= t
    };
    let lo = (0..s.offsets.len())
        .filter(|&j| s.offsets[j] < 0.0 && cut(j))
        .map(|j| s.offsets[j])
        .reduce(f64::min);
    let hi = (0..s.offsets.len())
        .filter(|&j| s.offsets[j] > 0.0 && cut(j))
        .map(|j| s.offsets[j])
        .reduce(f64::max);
    (lo, hi)
}

fn profile(s: &CrossSection) -> SectionProfile {
    SectionProfile {
        offsets_m: s.offsets.clone(),
        terrain_m: s.terrain.iter().copied().map(opt).collect(),
        wet: s.wet.clone(),
        cut_face_m: s.cutface.iter().copied().map(opt).collect(),
    }
}

/// The index of the station nearest `c`: the first of two equally near (as the gallery picks).
fn nearest(st: &[CrossSection], c: f64) -> Option<usize> {
    (0..st.len()).min_by(|&a, &b| {
        (st[a].chainage_m - c)
            .abs()
            .total_cmp(&(st[b].chainage_m - c).abs())
    })
}

/// The stations that keep their profile: nearest each multiple of [`PROFILE_EVERY_M`] up to the
/// last station, and nearest each of `profile_at`.
fn profiled(st: &[CrossSection], profile_at: &[f64]) -> std::collections::BTreeSet<usize> {
    let mut keep = std::collections::BTreeSet::new();
    let Some(last) = st.last().map(|s| s.chainage_m) else {
        return keep;
    };
    let mut i = 0usize;
    loop {
        let at = i as f64 * PROFILE_EVERY_M;
        if at > last + 1e-9 {
            break;
        }
        keep.extend(nearest(st, at));
        i += 1;
    }
    for &c in profile_at {
        if c.is_finite() {
            keep.extend(nearest(st, c));
        }
    }
    keep
}

/// The output of a walk: its stations (with profiles where kept), and the volumes of the walks at
/// every place (`every`) by the water stage's stretches and in total.
pub(super) fn summarise(
    v: &SectionVolumes,
    every: &EveryPlace,
    water: &DesignWater,
    profile_at: &[f64],
) -> Volumes {
    let keep = profiled(&v.stations, profile_at);
    let stations: Vec<VolumeStation> = v
        .stations
        .iter()
        .enumerate()
        .map(|(i, s)| VolumeStation {
            chainage_m: s.chainage_m,
            x: s.x,
            y: s.y,
            heading_rad: s.heading_rad,
            half_width_m: s.hb,
            water_level_m: s.wl,
            invert_m: s.grade,
            depth_m: s.depth,
            bed_m: opt(bed(s)),
            dredge_area_m2: s.dredge_area_m2,
            excav_area_m2: s.excav_area_m2,
            in_river_area_m2: s.in_river_area_m2(),
            widening_area_m2: s.widening_area_m2(),
            cut_through_area_m2: s.cut_through_area_m2(),
            max_face_h_m: s.max_face_h_m,
            bench_left: s.bench_left,
            bench_right: s.bench_right,
            has_water: s.has_water,
            tag: s.tag.clone(),
            top_of_cut_left_m: top_of_cut(s).0,
            top_of_cut_right_m: top_of_cut(s).1,
            profile: keep.contains(&i).then(|| profile(s)),
            weighted_dredge_area_m2: s.weighted_dredge_area_m2,
            weighted_excav_area_m2: s.weighted_excav_area_m2,
        })
        .collect();
    // Weighted volumes only when every section has them (walks with a multiplier).
    let weighted = !every.sections.is_empty()
        && every
            .sections
            .iter()
            .all(|s| s.weighted_dredge_area_m2.is_some() && s.weighted_excav_area_m2.is_some());
    let sum =
        |xs: &mut dyn Iterator<Item = f64>| owd_core::alignment::bends::py_sum(xs) * every.slice_m;

    // Each station and each section in the last stretch that starts at or before it (the upper one
    // at a boundary).
    let stretches = &water.stretches;
    let reach_of = |c: f64| -> usize { stretches.iter().rposition(|r| r.from.0 <= c).unwrap_or(0) };
    let mut by_reach: Vec<ReachVolumes> = stretches
        .iter()
        .map(|r| ReachVolumes {
            from: r.from,
            to: r.to,
            source: r.source,
            pool: r.pool,
            stations: 0,
            dredge_m3: 0.0,
            excav_m3: 0.0,
            total_m3: 0.0,
            weighted_dredge_m3: None,
            weighted_excav_m3: None,
            weighted_total_m3: None,
        })
        .collect();
    if !by_reach.is_empty() {
        let n = by_reach.len();
        let (mut dredge, mut excav) = (vec![vec![]; n], vec![vec![]; n]);
        let (mut w_dredge, mut w_excav) = (vec![vec![]; n], vec![vec![]; n]);
        for s in &every.sections {
            let k = reach_of(s.chainage_m);
            dredge[k].push(s.dredge_area_m2);
            excav[k].push(s.excav_area_m2);
            w_dredge[k].push(s.weighted_dredge_area_m2.unwrap_or(f64::NAN));
            w_excav[k].push(s.weighted_excav_area_m2.unwrap_or(f64::NAN));
        }
        for s in &v.stations {
            by_reach[reach_of(s.chainage_m)].stations += 1;
        }
        for (k, r) in by_reach.iter_mut().enumerate() {
            r.dredge_m3 = sum(&mut dredge[k].iter().copied());
            r.excav_m3 = sum(&mut excav[k].iter().copied());
            r.total_m3 = r.dredge_m3 + r.excav_m3;
            if weighted {
                let d = sum(&mut w_dredge[k].iter().copied());
                let x = sum(&mut w_excav[k].iter().copied());
                r.weighted_dredge_m3 = Some(d);
                r.weighted_excav_m3 = Some(x);
                r.weighted_total_m3 = Some(d + x);
            }
        }
        // A stretch with no station and no section (two points at one chainage) is not a reach.
        let mut has_section = vec![false; n];
        for s in &every.sections {
            has_section[reach_of(s.chainage_m)] = true;
        }
        let mut k = 0;
        by_reach.retain(|r| {
            let keep = r.stations > 0 || has_section[k];
            k += 1;
            keep
        });
    }
    let (w_dredge, w_excav) = (every.weighted_dredge_m3(), every.weighted_excav_m3());
    Volumes {
        station_m: v.station_m,
        totals: VolumeTotals {
            dredge_m3: every.dredge_m3(),
            excav_m3: every.excav_m3(),
            total_m3: every.total_m3(),
            in_river_m3: every.in_river_m3(),
            widening_m3: every.widening_m3(),
            cut_through_m3: every.cut_through_m3(),
            max_face_h_m: v.max_face_h_m(),
            stations: v.stations.len(),
            weighted_dredge_m3: w_dredge.filter(|_| weighted),
            weighted_excav_m3: w_excav.filter(|_| weighted),
            weighted_total_m3: w_dredge
                .zip(w_excav)
                .map(|(d, x)| d + x)
                .filter(|_| weighted),
            sampling: Some(sampling(every)),
        },
        stations,
        by_reach,
    }
}

/// The volumes stage with no cut-rate multiplier: see [`volumes_stage_with`].
pub fn volumes_stage(input: &VolumesIn, terrain: TerrainSampler) -> Result<Volumes, StageError> {
    volumes_stage_with(input, terrain, None)
}

/// The volumes stage: the walk along the design line, kept as stations, by reach and in total.
/// With `multiplier` (the cut-rate multiplier at points, ticket 13) each station, reach and the
/// totals also hold the cut weighted by it, beside the plain cut, which does not change.
pub fn volumes_stage_with(
    input: &VolumesIn,
    terrain: TerrainSampler,
    multiplier: Option<TerrainSampler>,
) -> Result<Volumes, StageError> {
    if input.design_line.len() < 2 {
        return Err(refuse(
            "VOLUMES_NO_LINE",
            "the volumes are taken along the design line: it needs two points",
        ));
    }
    let w = water(&input.water).map_err(|e| refuse("VOLUMES_NO_WATER", &e.message))?;
    let river: Vec<Polygon> = input
        .river_polygon
        .iter()
        .filter(|p| !p.shell.is_empty())
        .map(RiverPolygon::to_polygon)
        .collect();
    let level = level_reader(&input.water).map_err(|e| refuse("VOLUMES_NO_WATER", &e.message))?;
    let v = walk(
        &input.design_line.0,
        &input.size,
        &river,
        &level,
        &input.settings,
        terrain,
        multiplier,
    )?;
    let every = every_place(
        &input.design_line.0,
        &input.size,
        &river,
        &level,
        &input.settings,
        terrain,
        multiplier,
    )?;
    Ok(summarise(&v, &every, &w, &input.profile_at))
}
