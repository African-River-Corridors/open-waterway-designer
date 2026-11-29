//! Cross-section earthworks along an alignment: the station walk around the cut models. Mirrors
//! `volumes/sections.py`.
//!
//! Walks the alignment every `station_m`, samples a transverse terrain profile out to
//! `+-maxw_m` at `dx_m` spacing, splits it wet/dry against the present river polygon, applies Cut
//! Model A or B ([`crate::cut_model`]), and integrates cut area x station spacing into dredge
//! (wet) and excavation (dry) volumes. The pool water level per chainage comes from the caller.
//!
//! Terrain comes in as a sampler `terrain(xs, ys) -> z` (NaN where unknown), so the same code
//! runs on an analytic surface, a grid, or a raster DEM.
//!
//! Quantities only: m2, m3, metres of face height.

use crate::cut_model::{
    CUT_MODEL, CUT_MODEL_B, DX_M, MAXW_M, STATION_M, WET_SLOPE_H_PER_V, cut_model_a_bench_gate,
    cut_model_a_section_face, normalise_model, section_area_weighted,
};
use crate::geom::{Polygon, Pt, linear};
use crate::py_sum;
use crate::pyrepr::repr_str;
use crate::types::{Refusal, TerrainSampler};

/// The pool water level: a number, or a function of chainage.
pub enum Level<'a> {
    Fixed(f64),
    AtChainage(&'a dyn Fn(f64) -> f64),
}

impl Level<'_> {
    fn at(&self, s: f64) -> f64 {
        match self {
            Level::Fixed(v) => *v,
            Level::AtChainage(f) => f(s),
        }
    }
}

/// The bottom half-width: one number, one per station, or a function of the station points.
pub enum HalfWidth<'a> {
    Fixed(f64),
    PerStation(Vec<f64>),
    FromStations(&'a dyn Fn(&[Pt]) -> Vec<f64>),
}

/// One transverse profile and its cut. Offsets are signed: negative left bank, positive right.
#[derive(Debug, Clone, PartialEq)]
pub struct CrossSection {
    pub chainage_m: f64,
    pub x: f64,
    pub y: f64,
    pub heading_rad: f64,
    pub offsets: Vec<f64>,
    /// NaN where unknown.
    pub terrain: Vec<f64>,
    /// True inside the present river.
    pub wet: Vec<bool>,
    /// Bottom half-width.
    pub hb: f64,
    pub wl: f64,
    pub grade: f64,
    pub depth: f64,
    pub model: String,
    /// Design face elevation, NaN where no cut face.
    pub cutface: Vec<f64>,
    pub dredge_area_m2: f64,
    pub excav_area_m2: f64,
    pub max_face_h_m: f64,
    pub bench_left: bool,
    pub bench_right: bool,
    pub tag: String,
    /// True when a sample of the profile lies inside the river polygon and within the channel
    /// under water, `|offset| ≤ hb + wet_slope × depth`: the section has water of its own, so its
    /// dry cut widens the river; with none, its dry cut is a cut-through (ticket C23).
    pub has_water: bool,
    /// The dredge area with each sample's cut times the cut-rate multiplier there (spec 0017
    /// ticket 13); `None` when the walk had no multiplier.
    pub weighted_dredge_area_m2: Option<f64>,
    /// The dry cut area weighted the same way.
    pub weighted_excav_area_m2: Option<f64>,
}

impl CrossSection {
    /// The cut in the river: the dredge area.
    pub fn in_river_area_m2(&self) -> f64 {
        self.dredge_area_m2
    }

    /// The dry cut of a section that has water: a widening of the river.
    pub fn widening_area_m2(&self) -> f64 {
        if self.has_water {
            self.excav_area_m2
        } else {
            0.0
        }
    }

    /// The dry cut of a section with no water of its own: a cut-through across new ground.
    pub fn cut_through_area_m2(&self) -> f64 {
        if self.has_water {
            0.0
        } else {
            self.excav_area_m2
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SectionVolumes {
    pub stations: Vec<CrossSection>,
    pub station_m: f64,
}

/// Dredge and excavation volumes of one tag.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TagVolumes {
    pub dredge_m3: f64,
    pub excav_m3: f64,
}

impl SectionVolumes {
    pub fn dredge_m3(&self) -> f64 {
        py_sum(self.stations.iter().map(|s| s.dredge_area_m2)) * self.station_m
    }

    pub fn excav_m3(&self) -> f64 {
        py_sum(self.stations.iter().map(|s| s.excav_area_m2)) * self.station_m
    }

    pub fn total_m3(&self) -> f64 {
        self.dredge_m3() + self.excav_m3()
    }

    /// The volume in the river: equal to [`SectionVolumes::dredge_m3`].
    pub fn in_river_m3(&self) -> f64 {
        py_sum(self.stations.iter().map(CrossSection::in_river_area_m2)) * self.station_m
    }

    /// The volume that widens the river: the dry cut of the sections that have water.
    pub fn widening_m3(&self) -> f64 {
        py_sum(self.stations.iter().map(CrossSection::widening_area_m2)) * self.station_m
    }

    /// The volume of the cut-through: the dry cut of the sections with no water of their own.
    pub fn cut_through_m3(&self) -> f64 {
        py_sum(self.stations.iter().map(CrossSection::cut_through_area_m2)) * self.station_m
    }

    pub fn max_face_h_m(&self) -> f64 {
        let mut it = self.stations.iter().map(|s| s.max_face_h_m);
        match it.next() {
            None => 0.0,
            Some(first) => it.fold(first, |m, x| if x > m { x } else { m }),
        }
    }

    /// Volumes per tag, in the order each tag first appears.
    pub fn by_tag(&self) -> Vec<(String, TagVolumes)> {
        let mut out: Vec<(String, TagVolumes)> = Vec::new();
        for s in &self.stations {
            let i = match out.iter().position(|(t, _)| *t == s.tag) {
                Some(i) => i,
                None => {
                    out.push((
                        s.tag.clone(),
                        TagVolumes {
                            dredge_m3: 0.0,
                            excav_m3: 0.0,
                        },
                    ));
                    out.len() - 1
                }
            };
            out[i].1.dredge_m3 += s.dredge_area_m2 * self.station_m;
            out[i].1.excav_m3 += s.excav_area_m2 * self.station_m;
        }
        out
    }
}

/// `np.arange(start, stop, step)`: `ceil((stop - start) / step)` values `start + i * delta`, with
/// `delta = (start + step) - start`.
pub(crate) fn arange(start: f64, stop: f64, step: f64) -> Vec<f64> {
    let n = ((stop - start) / step).ceil();
    let n = if n > 0.0 { n as usize } else { 0 };
    let delta = (start + step) - start;
    (0..n).map(|i| start + i as f64 * delta).collect()
}

/// `np.linspace(0, stop, num)`: `i * step`, the last value `stop`.
fn linspace0(stop: f64, num: usize) -> Vec<f64> {
    if num == 1 {
        return vec![0.0];
    }
    let div = (num - 1) as f64;
    let step = stop / div;
    let mut y: Vec<f64> = (0..num)
        .map(|i| {
            if step == 0.0 {
                (i as f64 / div) * stop
            } else {
                i as f64 * step
            }
        })
        .collect();
    y[num - 1] = stop;
    y
}

/// The stations of a line: chainages, plan points and headings (rad), one each per station.
pub type StationFrame = (Vec<f64>, Vec<Pt>, Vec<f64>);

/// `(chainages, xy, headings)` every `station_m` along `line`.
pub fn station_frame(line: &[Pt], station_m: f64) -> Result<StationFrame, String> {
    let length = linear::length(line);
    // `int(line.length // station_m) + 1`: floor division of floats.
    let n = (length / station_m).floor() as i64 + 1;
    let n = if n > 0 { n as usize } else { 0 };
    let dsl = if n == 0 {
        Vec::new()
    } else {
        linspace0(length, n)
    };
    let xy: Vec<Pt> = dsl
        .iter()
        .map(|&d| linear::interpolate(line, d).unwrap_or([f64::NAN, f64::NAN]))
        .collect();
    if xy.len() < 2 {
        return Err(
            "Shape of array too small to calculate a numerical gradient, at least \
                    (edge_order + 1) elements are required."
                .into(),
        );
    }
    // `np.gradient(xy, axis=0)`: forward and backward differences at the ends, central between.
    let m = xy.len();
    let grad = |c: usize| -> Vec<f64> {
        (0..m)
            .map(|i| {
                if i == 0 {
                    xy[1][c] - xy[0][c]
                } else if i == m - 1 {
                    xy[m - 1][c] - xy[m - 2][c]
                } else {
                    (xy[i + 1][c] - xy[i - 1][c]) / 2.0
                }
            })
            .collect()
    };
    let (gx, gy) = (grad(0), grad(1));
    let th: Vec<f64> = (0..m).map(|i| libm::atan2(gy[i], gx[i])).collect();
    Ok((dsl, xy, th))
}

/// Dredge and excavation volumes along `line` under Cut Model A or B.
///
/// `hb` is the bottom half-width; `wl` the pool water level (grade = wl - depth). `tag(s)`
/// optionally labels each station (for `by_tag`). `chunk` only sets how many stations are sampled
/// per terrain call; it never changes a result.
#[allow(clippy::too_many_arguments)]
pub fn section_volumes(
    line: &[Pt],
    terrain: TerrainSampler,
    river_polygon: &[Polygon],
    wl: &Level,
    depth: f64,
    hb: &HalfWidth,
    model: &str,
    wet_slope: f64,
    station_m: f64,
    maxw_m: f64,
    dx_m: f64,
    daylight_run_m: Option<f64>,
    tag: Option<&dyn Fn(f64) -> String>,
    chunk: usize,
) -> Result<SectionVolumes, Refusal> {
    section_volumes_weighted(
        line,
        terrain,
        river_polygon,
        wl,
        depth,
        hb,
        model,
        wet_slope,
        station_m,
        maxw_m,
        dx_m,
        daylight_run_m,
        tag,
        chunk,
        None,
    )
}

/// [`section_volumes`] with the cut-rate multiplier (spec 0017 ticket 13): `weight(xs, ys)` is the
/// multiplier at each sample (no data, NaN, counts as 1). Each station then also has its cut
/// weighted sample by sample. The plain areas are the ones [`section_volumes`] gives, bit for bit.
#[allow(clippy::too_many_arguments)]
pub fn section_volumes_weighted(
    line: &[Pt],
    terrain: TerrainSampler,
    river_polygon: &[Polygon],
    wl: &Level,
    depth: f64,
    hb: &HalfWidth,
    model: &str,
    wet_slope: f64,
    station_m: f64,
    maxw_m: f64,
    dx_m: f64,
    daylight_run_m: Option<f64>,
    tag: Option<&dyn Fn(f64) -> String>,
    chunk: usize,
    weight: Option<TerrainSampler>,
) -> Result<SectionVolumes, Refusal> {
    let mdl = normalise_model(model);
    if mdl != CUT_MODEL && mdl != CUT_MODEL_B {
        return Err(format!(
            "unknown cut model {}; use 'a' or 'b'",
            repr_str(model)
        ));
    }
    let (dsl, xy, th) = station_frame(line, station_m)?;
    let hb_st: Vec<f64> = match hb {
        HalfWidth::Fixed(v) => vec![*v; xy.len()],
        HalfWidth::PerStation(v) => v.clone(),
        HalfWidth::FromStations(f) => f(&xy),
    };
    if hb_st.len() != xy.len() {
        let shape = if hb_st.len() == 1 {
            "(1,)".to_string()
        } else {
            format!("({},)", hb_st.len())
        };
        return Err(format!(
            "hb must give one half-width per station ({}); got {shape}",
            xy.len()
        ));
    }

    let cut = SectionCut::new(
        river_polygon,
        depth,
        &mdl,
        wet_slope,
        maxw_m,
        dx_m,
        daylight_run_m,
        tag,
    );
    let m = cut.offs.len();
    let mut out = SectionVolumes {
        stations: Vec::new(),
        station_m,
    };
    let chunk = chunk.max(1);
    let mut a = 0;
    while a < xy.len() {
        let b = std::cmp::min(a + chunk, xy.len());
        let mut ax = Vec::with_capacity((b - a) * m);
        let mut ay = Vec::with_capacity((b - a) * m);
        for i in a..b {
            cut.sample_points(xy[i], th[i], &mut ax, &mut ay);
        }
        let z_all = terrain(&ax, &ay);
        if z_all.len() != (b - a) * m {
            return Err(format!(
                "cannot reshape array of size {} into shape ({},{})",
                z_all.len(),
                b - a,
                m
            ));
        }
        let w_all = match weight {
            Some(f) => {
                let w = f(&ax, &ay);
                if w.len() != (b - a) * m {
                    return Err(format!(
                        "the multiplier gave {} values for {} samples",
                        w.len(),
                        (b - a) * m
                    ));
                }
                Some(w)
            }
            None => None,
        };
        for (j, i) in (a..b).enumerate() {
            let station = StationAt {
                chainage_m: dsl[i],
                xy: xy[i],
                heading_rad: th[i],
                hb: hb_st[i],
                wl: wl.at(dsl[i]),
            };
            let span = j * m..(j + 1) * m;
            out.stations.push(cut.section(
                &station,
                &ax[span.clone()],
                &ay[span.clone()],
                &z_all[span.clone()],
                w_all.as_ref().map(|w| &w[span]),
            )?);
        }
        a += chunk;
    }
    Ok(out)
}

/// The walks a volume total is the mean of: one for every metre of a 25 m station step.
pub const DEFAULT_WALKS: usize = 25;

/// The areas of one section of [`walks_at_every_place`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaceAreas {
    pub chainage_m: f64,
    pub dredge_area_m2: f64,
    pub excav_area_m2: f64,
    pub max_face_h_m: f64,
    /// See [`CrossSection::has_water`].
    pub has_water: bool,
    pub weighted_dredge_area_m2: Option<f64>,
    pub weighted_excav_area_m2: Option<f64>,
}

/// The volumes of a line as the mean of its station walks at every place.
///
/// Why: one walk with a station every 25 m reads the ground and the bend widening only at its
/// stations. Where they change within 25 m, the total depends on where the stations fall: in a
/// worked example the same line read up to 0.6 % more or less when its stations moved by 1 to
/// 24 m, which hides a real saving between two lines. A walk at every metre reads the line evenly.
/// Each of its sections is cut as a 25 m walk cuts it, with the heading and the bend widening of
/// that walk's own stations, so the cut model and the widening rule do not change: only where the
/// sections stand. The spread of the walks is what one 25 m walk can be out by.
#[derive(Debug, Clone, PartialEq)]
pub struct EveryPlace {
    /// Every section of every walk, in order of chainage.
    pub sections: Vec<PlaceAreas>,
    /// The length each section stands for: the line's length over the number of sections.
    pub slice_m: f64,
    /// The total cut (dredge and dry cut) of each walk alone, in order of its place.
    pub walk_totals_m3: Vec<f64>,
}

impl EveryPlace {
    fn sum(&self, f: impl Fn(&PlaceAreas) -> f64) -> f64 {
        py_sum(self.sections.iter().map(f)) * self.slice_m
    }

    pub fn dredge_m3(&self) -> f64 {
        self.sum(|s| s.dredge_area_m2)
    }

    pub fn excav_m3(&self) -> f64 {
        self.sum(|s| s.excav_area_m2)
    }

    pub fn total_m3(&self) -> f64 {
        self.dredge_m3() + self.excav_m3()
    }

    pub fn in_river_m3(&self) -> f64 {
        self.dredge_m3()
    }

    pub fn widening_m3(&self) -> f64 {
        self.sum(|s| if s.has_water { s.excav_area_m2 } else { 0.0 })
    }

    pub fn cut_through_m3(&self) -> f64 {
        self.sum(|s| if s.has_water { 0.0 } else { s.excav_area_m2 })
    }

    /// The weighted dredge; `None` when the walks had no multiplier.
    pub fn weighted_dredge_m3(&self) -> Option<f64> {
        self.weighted(|s| s.weighted_dredge_area_m2)
    }

    pub fn weighted_excav_m3(&self) -> Option<f64> {
        self.weighted(|s| s.weighted_excav_area_m2)
    }

    fn weighted(&self, f: impl Fn(&PlaceAreas) -> Option<f64>) -> Option<f64> {
        let first = self.sections.first()?;
        f(first)?;
        Some(self.sum(|s| f(s).unwrap_or(0.0)))
    }

    /// The lowest and the highest total of one walk alone.
    pub fn walk_range_m3(&self) -> (f64, f64) {
        self.walk_totals_m3
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| {
                (lo.min(*t), hi.max(*t))
            })
    }

    /// The sampling error of [`EveryPlace::total_m3`], stated as a band: half the gap between the
    /// mean of the walks at even places and the mean of those at odd places. Each half is a walk
    /// every 2 m; the total is their mean, so half their gap is what the total can be out by.
    pub fn band_m3(&self) -> f64 {
        let mean = |odd: usize| {
            let t: Vec<f64> = self
                .walk_totals_m3
                .iter()
                .skip(odd)
                .step_by(2)
                .copied()
                .collect();
            if t.is_empty() {
                f64::NAN
            } else {
                py_sum(t.iter().copied()) / t.len() as f64
            }
        };
        let gap = 0.5 * (mean(0) - mean(1)).abs();
        if gap.is_finite() { gap } else { 0.0 }
    }
}

/// The station walks of `line` at every place: `walks` walks, each with a station every
/// `station_m` or a little less (the line's length over a whole number of steps, at least two), the
/// first station of walk `o` at `(o + 0.5) / walks` of a step from the start. Every section is cut
/// as [`section_volumes_weighted`] cuts a station, with the heading and the half-width of its own
/// walk's stations. Together they are one walk with a section every `station_m / walks` (each
/// standing for that length, so the sections count the line's own length) and their mean is its
/// total. See [`EveryPlace`] for why.
#[allow(clippy::too_many_arguments)]
pub fn walks_at_every_place(
    line: &[Pt],
    terrain: TerrainSampler,
    river_polygon: &[Polygon],
    wl: &Level,
    depth: f64,
    hb: &HalfWidth,
    model: &str,
    wet_slope: f64,
    station_m: f64,
    walks: usize,
    maxw_m: f64,
    dx_m: f64,
    weight: Option<TerrainSampler>,
) -> Result<EveryPlace, Refusal> {
    let mdl = normalise_model(model);
    if mdl != CUT_MODEL && mdl != CUT_MODEL_B {
        return Err(format!(
            "unknown cut model {}; use 'a' or 'b'",
            repr_str(model)
        ));
    }
    let walks = walks.max(1);
    let length = linear::length(line);
    let steps = ((length / station_m).round() as usize).max(2);
    let step = length / steps as f64;
    let cut = SectionCut::new(
        river_polygon,
        depth,
        &mdl,
        wet_slope,
        maxw_m,
        dx_m,
        None,
        None,
    );
    let m = cut.offs.len();
    let mut sections = Vec::with_capacity(steps * walks);
    let mut walk_totals_m3 = Vec::with_capacity(walks);
    let mut buf = CutBuffers::default();
    for o in 0..walks {
        let start = step * (o as f64 + 0.5) / walks as f64;
        let chain: Vec<f64> = (0..steps).map(|i| start + i as f64 * step).collect();
        let xy: Vec<Pt> = chain
            .iter()
            .map(|&d| linear::interpolate(line, d).unwrap_or([f64::NAN, f64::NAN]))
            .collect();
        let th = gradient_headings(&xy);
        let hb_st: Vec<f64> = match hb {
            HalfWidth::Fixed(v) => vec![*v; xy.len()],
            HalfWidth::PerStation(_) => {
                return Err("the walks at every place read the half-width from the line".into());
            }
            HalfWidth::FromStations(f) => f(&xy),
        };
        let mut walk_area = 0.0;
        let mut a = 0;
        while a < xy.len() {
            let b = std::cmp::min(a + DEFAULT_CHUNK, xy.len());
            let mut ax = Vec::with_capacity((b - a) * m);
            let mut ay = Vec::with_capacity((b - a) * m);
            for i in a..b {
                cut.sample_points(xy[i], th[i], &mut ax, &mut ay);
            }
            let z_all = terrain(&ax, &ay);
            let w_all = weight.map(|f| f(&ax, &ay));
            if z_all.len() != (b - a) * m || w_all.as_ref().is_some_and(|w| w.len() != z_all.len())
            {
                return Err(format!(
                    "the terrain or the multiplier gave the wrong number of values for {} samples",
                    (b - a) * m
                ));
            }
            for (j, i) in (a..b).enumerate() {
                let st = StationAt {
                    chainage_m: chain[i],
                    xy: xy[i],
                    heading_rad: th[i],
                    hb: hb_st[i],
                    wl: wl.at(chain[i]),
                };
                let span = j * m..(j + 1) * m;
                let StationAreas { areas, has_water } = cut.areas(
                    &st,
                    &ax[span.clone()],
                    &ay[span.clone()],
                    &z_all[span.clone()],
                    w_all.as_ref().map(|w| &w[span]),
                    &mut buf,
                )?;
                walk_area += areas.dredge + areas.excav;
                sections.push(PlaceAreas {
                    chainage_m: chain[i],
                    dredge_area_m2: areas.dredge,
                    excav_area_m2: areas.excav,
                    max_face_h_m: areas.max_face_h,
                    has_water,
                    weighted_dredge_area_m2: areas.weighted_dredge,
                    weighted_excav_area_m2: areas.weighted_excav,
                });
            }
            a = b;
        }
        walk_totals_m3.push(walk_area * step);
    }
    sections.sort_by(|p, q| p.chainage_m.total_cmp(&q.chainage_m));
    Ok(EveryPlace {
        sections,
        slice_m: step / walks as f64,
        walk_totals_m3,
    })
}

/// Headings of a run of points: central differences, one-sided at the ends (`np.gradient`), as
/// [`station_frame`] reads them.
fn gradient_headings(xy: &[Pt]) -> Vec<f64> {
    let m = xy.len();
    (0..m)
        .map(|i| {
            let (p, q) = if m < 2 {
                return 0.0;
            } else if i == 0 {
                (xy[0], xy[1])
            } else if i == m - 1 {
                (xy[m - 2], xy[m - 1])
            } else {
                (xy[i - 1], xy[i + 1])
            };
            libm::atan2(q[1] - p[1], q[0] - p[0])
        })
        .collect()
}

/// Where one station of a walk stands and what its section is cut to: its chainage, its place,
/// the line's heading there, the bottom half-width and the pool water level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StationAt {
    pub chainage_m: f64,
    pub xy: Pt,
    pub heading_rad: f64,
    pub hb: f64,
    pub wl: f64,
}

/// What every section of a walk shares: the offsets, the river, the depth and the cut model's
/// settings. [`section_volumes_weighted`] and [`section_at`] both cut each section with
/// [`SectionCut::section`], so one station's section is the walk's section there.
struct SectionCut<'a> {
    offs: Vec<f64>,
    sidewhich: Vec<i8>,
    /// Every sample's wet test reads the one river: indexed once (the same answers as
    /// `contains_xy`), or an index the caller built and keeps.
    inside: IndexRef<'a>,
    depth: f64,
    mdl: &'a str,
    wet_slope: f64,
    dx_m: f64,
    daylight_run_m: Option<f64>,
    tag: Option<&'a dyn Fn(f64) -> String>,
}

/// The river's index: built by the walk, or lent by a caller that cuts many sections.
enum IndexRef<'a> {
    Owned(crate::geom::overlay::PolygonIndex),
    Lent(&'a crate::geom::overlay::PolygonIndex),
}

impl IndexRef<'_> {
    fn contains_xy(&self, p: Pt) -> bool {
        match self {
            IndexRef::Owned(i) => i.contains_xy(p),
            IndexRef::Lent(i) => i.contains_xy(p),
        }
    }
}

/// The areas of one station's section and what the section knows of the river, as
/// [`SectionCutter::areas`] gives them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StationAreas {
    pub areas: crate::cut_model::SectionAreas,
    /// The section has water of its own (see [`CrossSection::has_water`]).
    pub has_water: bool,
}

/// The samples of one section, kept between calls so that cutting many sections allocates once:
/// `inside[k]` is the sample inside the river polygon; `wet[k]` inside it and on known ground.
#[derive(Debug, Clone, Default)]
pub struct CutBuffers {
    pub inside: Vec<bool>,
    pub wet: Vec<bool>,
    pub z: Vec<f64>,
}

/// The walk's section, for a caller that cuts many sections of its own lines (the window
/// optimiser, OPT-5): the same offsets, the same wet test and the same area sum as
/// [`section_volumes_weighted`], with the river's index lent so it is built once.
pub struct SectionCutter<'a>(SectionCut<'a>);

impl<'a> SectionCutter<'a> {
    /// The cutter of the walk with these settings. Refuses a cut model the core does not know.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        index: &'a crate::geom::overlay::PolygonIndex,
        depth: f64,
        model: &'a str,
        wet_slope: f64,
        maxw_m: f64,
        dx_m: f64,
        daylight_run_m: Option<f64>,
    ) -> Result<Self, Refusal> {
        if model != CUT_MODEL && model != CUT_MODEL_B {
            return Err(format!(
                "unknown cut model {}; use 'a' or 'b'",
                repr_str(model)
            ));
        }
        let mut cut = SectionCut::new(
            &[],
            depth,
            model,
            wet_slope,
            maxw_m,
            dx_m,
            daylight_run_m,
            None,
        );
        cut.inside = IndexRef::Lent(index);
        Ok(SectionCutter(cut))
    }

    /// The offsets across the line of every section (negative on the left).
    pub fn offsets(&self) -> &[f64] {
        &self.0.offs
    }

    /// The sample points across the line at `xy`, heading `th`, appended to `ax` and `ay`.
    pub fn sample_points(&self, xy: Pt, th: f64, ax: &mut Vec<f64>, ay: &mut Vec<f64>) {
        self.0.sample_points(xy, th, ax, ay);
    }

    /// The areas of the station's section from its samples (as [`SectionCutter::sample_points`]
    /// lays them) and the terrain there: what the walk sums for that station, bit for bit.
    pub fn areas(
        &self,
        st: &StationAt,
        ax: &[f64],
        ay: &[f64],
        z: &[f64],
        weight: Option<&[f64]>,
        buf: &mut CutBuffers,
    ) -> Result<StationAreas, Refusal> {
        self.0.areas(st, ax, ay, z, weight, buf)
    }

    /// The whole section of the station, as the walk keeps it.
    pub fn section(
        &self,
        st: &StationAt,
        ax: &[f64],
        ay: &[f64],
        z: &[f64],
        weight: Option<&[f64]>,
    ) -> Result<CrossSection, Refusal> {
        self.0.section(st, ax, ay, z, weight)
    }
}

impl<'a> SectionCut<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        river_polygon: &[Polygon],
        depth: f64,
        mdl: &'a str,
        wet_slope: f64,
        maxw_m: f64,
        dx_m: f64,
        daylight_run_m: Option<f64>,
        tag: Option<&'a dyn Fn(f64) -> String>,
    ) -> Self {
        let offs = arange(-maxw_m, maxw_m + 0.1 * dx_m, dx_m);
        let sidewhich = offs.iter().map(|&o| if o < 0.0 { -1 } else { 1 }).collect();
        SectionCut {
            offs,
            sidewhich,
            inside: IndexRef::Owned(crate::geom::overlay::PolygonIndex::new(river_polygon)),
            depth,
            mdl,
            wet_slope,
            dx_m,
            daylight_run_m,
            tag,
        }
    }

    /// The sample points across the line at `xy`, heading `th`, appended to `ax` and `ay`.
    fn sample_points(&self, xy: Pt, th: f64, ax: &mut Vec<f64>, ay: &mut Vec<f64>) {
        let nx = -libm::sin(th);
        let ny = libm::cos(th);
        for &o in &self.offs {
            ax.push(xy[0] + o * nx);
            ay.push(xy[1] + o * ny);
        }
    }

    /// The areas of one station's section from its samples, with the wet test and the terrain
    /// left in `buf`: the one path every section of a walk goes through.
    fn areas(
        &self,
        st: &StationAt,
        ax: &[f64],
        ay: &[f64],
        z: &[f64],
        weight: Option<&[f64]>,
        buf: &mut CutBuffers,
    ) -> Result<StationAreas, Refusal> {
        let (offs, sidewhich, depth, wet_slope) =
            (&self.offs, &self.sidewhich, self.depth, self.wet_slope);
        let m = offs.len();
        let (wl_i, hb) = (st.wl, st.hb);
        let grade = wl_i - depth;
        buf.inside.clear();
        buf.inside
            .extend((0..m).map(|k| self.inside.contains_xy([ax[k], ay[k]])));
        buf.z.clear();
        buf.z
            .extend(z.iter().map(|&v| if v.is_finite() { v } else { f64::NAN }));
        buf.wet.clear();
        buf.wet
            .extend((0..m).map(|k| buf.z[k].is_finite() && buf.inside[k]));
        let areas = section_area_weighted(
            &buf.z,
            offs,
            sidewhich,
            hb,
            grade,
            wl_i,
            depth,
            self.mdl,
            &buf.wet,
            wet_slope,
            self.dx_m,
            self.daylight_run_m,
            weight,
        )?;
        // Water of this section: inside the river and within the channel under water.
        let reach = hb + wet_slope * depth;
        let has_water = (0..m).any(|k| buf.inside[k] && offs[k].abs() <= reach);
        Ok(StationAreas { areas, has_water })
    }

    /// The section of one station from its samples: the points `ax`, `ay`, the terrain `z` there
    /// and, with a multiplier, its value `w` there.
    fn section(
        &self,
        st: &StationAt,
        ax: &[f64],
        ay: &[f64],
        z: &[f64],
        weight: Option<&[f64]>,
    ) -> Result<CrossSection, Refusal> {
        let (offs, sidewhich, depth, wet_slope) =
            (&self.offs, &self.sidewhich, self.depth, self.wet_slope);
        let (s, wl_i, hb) = (st.chainage_m, st.wl, st.hb);
        let grade = wl_i - depth;
        let mut buf = CutBuffers::default();
        let StationAreas { areas, has_water } = self.areas(st, ax, ay, z, weight, &mut buf)?;
        let (w, zl) = (buf.inside, buf.z);
        let (dr, ex, fh) = (areas.dredge, areas.excav, areas.max_face_h);
        let bench = cut_model_a_bench_gate(offs, &zl, hb, wl_i, depth, Some(sidewhich), wet_slope);
        let face = cut_model_a_section_face(
            offs,
            &zl,
            hb,
            grade,
            wl_i,
            depth,
            wet_slope,
            self.mdl,
            self.daylight_run_m,
        );
        Ok(CrossSection {
            chainage_m: s,
            x: st.xy[0],
            y: st.xy[1],
            heading_rad: st.heading_rad,
            offsets: offs.clone(),
            terrain: z.to_vec(),
            wet: w,
            hb,
            wl: wl_i,
            grade,
            depth,
            model: self.mdl.to_string(),
            cutface: face.iter().map(|f| f.unwrap_or(f64::NAN)).collect(),
            dredge_area_m2: dr,
            excav_area_m2: ex,
            max_face_h_m: fh,
            bench_left: bench.minus,
            bench_right: bench.plus,
            tag: self.tag.map_or(String::new(), |t| t(s)),
            has_water,
            weighted_dredge_area_m2: areas.weighted_dredge,
            weighted_excav_area_m2: areas.weighted_excav,
        })
    }
}

/// The section of one station, cut as [`section_volumes_weighted`] cuts it: the terrain is read
/// across this one section only (one call, one sample per offset), never along the line. Given a
/// walk's station (its chainage, place, heading, half-width and level) and the walk's settings, it
/// is that walk's section at the station, bit for bit (with no multiplier).
#[allow(clippy::too_many_arguments)]
pub fn section_at(
    station: &StationAt,
    terrain: TerrainSampler,
    river_polygon: &[Polygon],
    depth: f64,
    model: &str,
    wet_slope: f64,
    maxw_m: f64,
    dx_m: f64,
    daylight_run_m: Option<f64>,
    tag: Option<&dyn Fn(f64) -> String>,
) -> Result<CrossSection, Refusal> {
    let mdl = normalise_model(model);
    if mdl != CUT_MODEL && mdl != CUT_MODEL_B {
        return Err(format!(
            "unknown cut model {}; use 'a' or 'b'",
            repr_str(model)
        ));
    }
    let cut = SectionCut::new(
        river_polygon,
        depth,
        &mdl,
        wet_slope,
        maxw_m,
        dx_m,
        daylight_run_m,
        tag,
    );
    let m = cut.offs.len();
    let (mut ax, mut ay) = (Vec::with_capacity(m), Vec::with_capacity(m));
    cut.sample_points(station.xy, station.heading_rad, &mut ax, &mut ay);
    let z = terrain(&ax, &ay);
    if z.len() != m {
        return Err(format!(
            "cannot reshape array of size {} into shape (1,{m})",
            z.len()
        ));
    }
    cut.section(station, &ax, &ay, &z, None)
}

/// Defaults of the Python keyword arguments, for callers that take them all.
pub const DEFAULT_CHUNK: usize = 40;
pub const DEFAULT_STATION_M: f64 = STATION_M;
pub const DEFAULT_MAXW_M: f64 = MAXW_M;
pub const DEFAULT_DX_M: f64 = DX_M;
pub const DEFAULT_WET_SLOPE: f64 = WET_SLOPE_H_PER_V;

/// Wet cross-section area of a trapezoidal channel (m2): (bottom + top) / 2 x depth.
pub fn trapezoid_area(hb: f64, depth: f64, side_slope: f64) -> f64 {
    let top = 2.0 * hb + 2.0 * side_slope * depth;
    0.5 * (2.0 * hb + top) * depth
}
