//! The design vessel along the design line (spec 0024): what the map needs to move the vessel through
//! the bends and to set its swept path beside the channel and the rule's width.
//!
//! Derived on demand from the channel's stations and the stored sizing; nothing is stored. Each station
//! gives its place, the line's local radius there, the channel's bottom half-width (as the Channel layer
//! draws it), the water level, and the bottom width the selected Rules give at that radius. The rule's
//! width is read at the line's own radius, with no floor at the minimum radius: on a bend tighter than
//! R_min it is wider than the channel, which is sized at R_min. The map works out the swept path itself,
//! from the hull outline moving along the line.

use super::channel::Channel;
use super::session::{DesignError, Session};
use owd_core::cut_model::{WIDEN_RMAX, local_radii};
use serde::Serialize;

/// One station of the design line, for the vessel.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VesselStation {
    pub chainage_m: f64,
    /// The station's place, `[lon, lat]`.
    pub position: [f64; 2],
    /// The line's local radius; `None` on a straight (no finite radius under the straight limit).
    pub radius_m: Option<f64>,
    /// The channel's bottom half-width.
    pub half_width_m: f64,
    pub water_level_m: f64,
    /// The bottom width the selected Rules give at the local radius: the straight width plus the
    /// bend widening there.
    pub rule_width_m: f64,
}

/// The design vessel and the stations of the design line it moves along.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VesselPath {
    pub length_m: f64,
    pub beam_m: f64,
    pub draught_m: f64,
    /// The selection that sized the channel, for the rule's dashed lines.
    pub rule_sets: String,
    pub min_bend_radius_m: f64,
    pub stations: Vec<VesselStation>,
}

impl Session {
    /// The design vessel along `channel`'s line. Refused, with the reason, when the sizing is not
    /// fresh or the design has no project CRS.
    pub fn vessel_path(&self, channel: &Channel) -> Result<VesselPath, DesignError> {
        let size = self.channel_size()?;
        let utm = self.project_utm()?;
        let st = &channel.stations;
        let xs: Vec<f64> = st.iter().map(|s| s.x).collect();
        let ys: Vec<f64> = st.iter().map(|s| s.y).collect();
        let xy: Vec<[f64; 2]> = st.iter().map(|s| [s.x, s.y]).collect();
        let positions = utm.inverse_all(&xy).map_err(DesignError::Input)?;
        let radii = local_radii(&xs, &ys, 2);
        let mut stations = Vec::with_capacity(st.len());
        for ((s, position), r) in st.iter().zip(positions).zip(radii) {
            let radius_m = (r.is_finite() && 0.0 < r && r < WIDEN_RMAX).then_some(r);
            let rule_width_m = match radius_m {
                Some(r) => size
                    .bottom_width_at_m(r)
                    .map_err(super::rule_sets::stage_error)?,
                None => size.bottom_width_straight_m,
            };
            stations.push(VesselStation {
                chainage_m: s.chainage_m,
                position,
                radius_m,
                half_width_m: s.half_width_m,
                water_level_m: s.water_level_m,
                rule_width_m,
            });
        }
        Ok(VesselPath {
            length_m: size.loa_m,
            beam_m: size.beam_m,
            draught_m: size.draught_m,
            rule_sets: size.rule_sets.clone(),
            min_bend_radius_m: size.min_bend_radius_m,
            stations,
        })
    }
}
