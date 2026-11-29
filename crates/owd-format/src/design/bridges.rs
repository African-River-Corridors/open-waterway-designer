//! Bridges: where a road crosses the river, and how much room the pool water leaves
//! under a deck.
//!
//! A bridge comes from one of two places. A point of interest of kind `bridge` gives its own
//! `deck_level_m`. A road tagged `bridge` (as OpenStreetMap tags it: `yes`, `viaduct` and so on;
//! not `no`) makes a bridge where one of its lines crosses the river polygon. OpenStreetMap draws a
//! bridge as its own short way, from one bank's approach to the other's, so the bridge is that
//! whole line, and its ends stand on the approaches. The deck level is the mean of the ground at
//! the two ends: the road runs onto the deck at about the level of the ground it leaves. One end
//! on the terrain is enough; with neither, the deck level is unknown and the bridge is still drawn
//! flat. This is a placeholder for a check, not a survey of the deck.
//!
//! The clearance is the room from the pool water to the underside of the deck: the deck level less
//! [`DECK_THICKNESS_M`] less the level of the pool the bridge stands in. A river engineer reads it
//! first: a negative clearance puts the deck in the water.

use super::features::FeatureSet;
use super::session::Session;
use owd_core::geom::{Polygon, Pt};
use serde_json::{Map, Value};

/// The distance between the piers of a bridge's placeholder model, metres.
pub const PIER_SPACING_M: f64 = 30.0;
/// The depth of a placeholder deck, from its top (the deck level) to its underside, metres.
pub const DECK_THICKNESS_M: f64 = 1.5;
/// The width of a bridge whose road gives none, metres.
pub const DEFAULT_DECK_WIDTH_M: f64 = 8.0;

/// Whether a road's tags make it a bridge: `bridge` is any text but `no`, or `true`.
pub fn is_bridge(props: &Map<String, Value>) -> bool {
    match props.get("bridge") {
        Some(Value::String(s)) => {
            let s = s.trim();
            !s.is_empty() && !s.eq_ignore_ascii_case("no")
        }
        Some(Value::Bool(b)) => *b,
        _ => false,
    }
}

/// The deck level from the ground at a bridge's two ends: their mean, or the one that is known.
/// NaN when neither is.
pub fn deck_level_from_ends(ends: [f64; 2]) -> f64 {
    match (ends[0].is_finite(), ends[1].is_finite()) {
        (true, true) => (ends[0] + ends[1]) / 2.0,
        (true, false) => ends[0],
        (false, true) => ends[1],
        (false, false) => f64::NAN,
    }
}

fn segments_cross(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    let side = |p: Pt, q: Pt, r: Pt| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    let (d1, d2) = (side(c, d, a), side(c, d, b));
    let (d3, d4) = (side(a, b, c), side(a, b, d));
    ((d1 > 0.0) != (d2 > 0.0)) && ((d3 > 0.0) != (d4 > 0.0))
}

/// Whether a line touches the river: a point of it is on the water, or a piece of it crosses the
/// edge of the river polygon.
pub fn crosses_river(line: &[Pt], river: &[Polygon]) -> bool {
    use super::features::polygon_contains;
    river.iter().any(|poly| {
        line.iter().any(|&p| polygon_contains(poly, p))
            || std::iter::once(&poly.exterior)
                .chain(poly.holes.iter())
                .any(|ring| {
                    let n = ring.len();
                    (0..n).any(|i| {
                        let (c, d) = (ring[i], ring[(i + 1) % n]);
                        line.windows(2).any(|w| segments_cross(w[0], w[1], c, d))
                    })
                })
    })
}

/// A bridge a road makes.
#[derive(Debug, Clone, PartialEq)]
pub struct RoadBridge {
    /// The road's number in the roads file, as the session numbers it.
    pub fid: usize,
    /// Which part of the road's line, from 0.
    pub part: usize,
    /// The road's `name`, else its `ref`; empty with neither.
    pub name: String,
    /// The bridge's line in the project CRS: the road's part, end to end.
    pub line: Vec<Pt>,
    /// The same line in WGS84 longitude and latitude.
    pub lon_lat: Vec<[f64; 2]>,
    /// The ground at the first and the last point; NaN where there is no terrain.
    pub ends_ground_m: [f64; 2],
    /// [`deck_level_from_ends`] of the two.
    pub deck_level_m: f64,
    pub length_m: f64,
    /// The road's `width` when it gives one, else [`DEFAULT_DECK_WIDTH_M`].
    pub width_m: f64,
}

impl RoadBridge {
    /// The middle of the bridge's line, project CRS: where the clearance is read.
    pub fn middle(&self) -> Pt {
        let (a, b) = (self.line[0], self.line[self.line.len() - 1]);
        [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
    }
}

fn width_of(props: &Map<String, Value>) -> f64 {
    let w = match props.get("width") {
        Some(Value::Number(x)) => x.as_f64(),
        Some(Value::String(s)) => s.trim().trim_end_matches('m').trim().parse().ok(),
        _ => None,
    };
    w.filter(|w: &f64| w.is_finite() && *w > 0.0)
        .unwrap_or(DEFAULT_DECK_WIDTH_M)
}

/// The bridges the roads make: each line of a road tagged `bridge` that crosses the river.
/// `ground` gives the terrain at points of the project CRS (NaN off it).
pub fn road_bridges(
    roads: &FeatureSet,
    river: &[Polygon],
    ground: &dyn Fn(&[Pt]) -> Vec<f64>,
) -> Vec<RoadBridge> {
    let inv = roads.project.inverse_fn().ok();
    let mut out = Vec::new();
    for (fid, f) in roads.features.iter().enumerate() {
        if !is_bridge(&f.props) {
            continue;
        }
        for (part, line) in f.lines.iter().enumerate() {
            if line.len() < 2 || !crosses_river(line, river) {
                continue;
            }
            let ends = [line[0], line[line.len() - 1]];
            let g = ground(&ends);
            let ends_ground_m = [
                g.first().copied().unwrap_or(f64::NAN),
                g.get(1).copied().unwrap_or(f64::NAN),
            ];
            let name = if f.name.is_empty() {
                f.props
                    .get("ref")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string()
            } else {
                f.name.clone()
            };
            out.push(RoadBridge {
                fid,
                part,
                name,
                line: line.clone(),
                lon_lat: line
                    .iter()
                    .map(|&p| {
                        inv.as_ref()
                            .and_then(|i| i(p))
                            .unwrap_or([f64::NAN, f64::NAN])
                    })
                    .collect(),
                ends_ground_m,
                deck_level_m: deck_level_from_ends(ends_ground_m),
                length_m: line
                    .windows(2)
                    .map(|w| libm::hypot(w[1][0] - w[0][0], w[1][1] - w[0][1]))
                    .sum(),
                width_m: width_of(&f.props),
            });
        }
    }
    out
}

/// The room under a deck: the pool it stands in, that pool's level, the deck's underside and the
/// clearance from the water to the underside (negative: the underside is under the water).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clearance {
    pub pool: usize,
    pub water_level_m: f64,
    pub underside_m: f64,
    pub clearance_m: f64,
}

impl Session {
    /// The river polygon in the project CRS; empty when the design has none.
    pub fn river_polygon_list(&self) -> Vec<Polygon> {
        self.river_polygons().unwrap_or_default()
    }

    /// The clearance under a deck at `deck_level_m` standing at `at` (project CRS). `None` when
    /// the design has no pools or the deck level is unknown.
    pub fn bridge_clearance(&self, deck_level_m: f64, at: Pt) -> Option<Clearance> {
        if !deck_level_m.is_finite() {
            return None;
        }
        let (pool, water_level_m) = self.pool_at(at)?;
        let underside_m = deck_level_m - DECK_THICKNESS_M;
        Some(Clearance {
            pool,
            water_level_m,
            underside_m,
            clearance_m: underside_m - water_level_m,
        })
    }
}

#[cfg(test)]
mod tests {
    //! Label: property
    use super::*;

    #[test]
    fn a_line_across_a_square_crosses_it_and_one_beside_it_does_not() {
        let sq = Polygon {
            exterior: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            holes: vec![],
        };
        assert!(crosses_river(
            &[[5.0, -5.0], [5.0, 15.0]],
            std::slice::from_ref(&sq)
        ));
        assert!(crosses_river(
            &[[5.0, 5.0], [6.0, 6.0]],
            std::slice::from_ref(&sq)
        ));
        assert!(!crosses_river(&[[15.0, -5.0], [15.0, 15.0]], &[sq]));
    }

    #[test]
    fn a_road_width_reads_as_a_number_or_as_text_in_metres() {
        let w = |v: Value| {
            let mut m = Map::new();
            m.insert("width".into(), v);
            width_of(&m)
        };
        assert_eq!(w(Value::from(6.5)), 6.5);
        assert_eq!(w(Value::from("7 m")), 7.0);
        assert_eq!(w(Value::from("wide")), DEFAULT_DECK_WIDTH_M);
    }
}
