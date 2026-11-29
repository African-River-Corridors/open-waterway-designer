//! Weir sites from the engineer (spec 0029): the places a weir may stand, each with an id and a
//! use. A `fixed` site must hold a weir; a `candidate` site may. The optimise stage's weir search
//! goes through these sites only: OWD never makes one up. With no sites there is no weir search.
//!
//! The sites are stored in `inputs.weir_sites` as river chainage from the mouth (metres along the
//! river centreline), so they turn with the river when its mouth is stated. They come from a CSV of
//! `id,river_km,use` or a GeoJSON of points (properties `id`, `use`) put on the centreline.

use super::crs::Crs;
use super::session::{DesignError, Session};
use owd_core::geom::{Pt, linear};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The key of the sites in `inputs`.
pub const INPUT: &str = "weir_sites";

/// A point further than this from the river centreline is refused, in metres.
pub const DEFAULT_SNAP_M: f64 = 200.0;

/// What a site is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SiteUse {
    /// A weir must stand here.
    Fixed,
    /// The search may put a weir here.
    Candidate,
}

impl SiteUse {
    pub fn name(self) -> &'static str {
        match self {
            SiteUse::Fixed => "fixed",
            SiteUse::Candidate => "candidate",
        }
    }

    /// `fixed` or `candidate`; empty is a candidate.
    fn parse(text: &str, id: &str) -> Result<SiteUse, String> {
        match text.trim() {
            "" | "candidate" => Ok(SiteUse::Candidate),
            "fixed" => Ok(SiteUse::Fixed),
            other => Err(format!(
                "weir site {id}: the use `{other}` is not `fixed` or `candidate`"
            )),
        }
    }
}

/// One weir site.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeirSiteInput {
    pub id: String,
    /// River chainage from the mouth, metres.
    pub chainage_m: f64,
    #[serde(rename = "use")]
    pub site_use: SiteUse,
}

/// The sites of a CSV of `id,river_km,use` (a header line is optional; `use` may be left out).
pub fn parse_csv(text: &str) -> Result<Vec<WeirSiteInput>, String> {
    let mut out = Vec::new();
    for (n, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split(',').map(str::trim).collect();
        if n == 0 && cells.first().is_some_and(|c| c.eq_ignore_ascii_case("id")) {
            continue;
        }
        if cells.len() < 2 || cells.len() > 3 || cells[0].is_empty() {
            return Err(format!(
                "weir sites, line {}: `{line}` is not `id,river_km,use`",
                n + 1
            ));
        }
        let id = cells[0].to_string();
        let km: f64 = cells[1]
            .parse()
            .ok()
            .filter(|k: &f64| k.is_finite())
            .ok_or_else(|| {
                format!(
                    "weir site {id} (line {}): the river km `{}` is not a number",
                    n + 1,
                    cells[1]
                )
            })?;
        let site_use = SiteUse::parse(cells.get(2).copied().unwrap_or(""), &id)?;
        out.push(WeirSiteInput {
            id,
            chainage_m: km * 1000.0,
            site_use,
        });
    }
    Ok(out)
}

/// The sites of a GeoJSON of points (WGS84, or a UTM zone named in its `crs`), each put on the
/// river centreline `centre` (project CRS): its chainage is where it projects. A point further than
/// `snap_m` from the centreline is refused, by id.
pub fn parse_geojson(
    text: &str,
    project: super::crs::Utm,
    centre: &[Pt],
    snap_m: f64,
) -> Result<Vec<WeirSiteInput>, String> {
    let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("weir sites: not valid JSON: {e}"))?;
    let crs = match root.get("crs") {
        None | Some(Value::Null) => Crs::Wgs84,
        Some(c) => Crs::parse(
            c.pointer("/properties/name")
                .and_then(Value::as_str)
                .ok_or("weir sites: the `crs` member has no `properties.name`")?,
        )?,
    };
    let feats: Vec<&Value> = match root.get("type").and_then(Value::as_str) {
        Some("FeatureCollection") => root
            .get("features")
            .and_then(Value::as_array)
            .ok_or("weir sites: a FeatureCollection needs a `features` list")?
            .iter()
            .collect(),
        Some("Feature") => vec![&root],
        _ => return Err("weir sites: give a GeoJSON FeatureCollection of points".into()),
    };
    let fwd = project.forward_fn()?;
    let to_project = |p: Pt| -> Option<Pt> {
        match crs {
            Crs::Utm(u) if u == project => Some(p),
            Crs::Utm(u) => fwd(u.inverse_fn().ok()?(p)?),
            Crs::Wgs84 => fwd(p),
        }
    };
    let mut out = Vec::with_capacity(feats.len());
    for (i, f) in feats.iter().enumerate() {
        let props = &f["properties"];
        let id = match &props["id"] {
            Value::String(s) if !s.trim().is_empty() => s.trim().to_string(),
            Value::Number(n) => n.to_string(),
            _ => return Err(format!("weir sites: feature {} has no `id`", i + 1)),
        };
        let g = &f["geometry"];
        if g["type"] != "Point" {
            return Err(format!("weir site {id}: its geometry is not a Point"));
        }
        let p = g["coordinates"]
            .as_array()
            .and_then(|c| Some([c.first()?.as_f64()?, c.get(1)?.as_f64()?]))
            .and_then(to_project)
            .ok_or_else(|| format!("weir site {id}: its point cannot be read"))?;
        let site_use = SiteUse::parse(props["use"].as_str().unwrap_or(""), &id)?;
        let chainage_m = linear::project(centre, p);
        let on = linear::interpolate(centre, chainage_m).unwrap_or(p);
        let off = libm::hypot(p[0] - on[0], p[1] - on[1]);
        if off > snap_m {
            return Err(format!(
                "weir site {id} is {off:.0} m from the river centreline, more than {snap_m} m: \
                 move it onto the river, or give its river km in a CSV"
            ));
        }
        out.push(WeirSiteInput {
            id,
            chainage_m,
            site_use,
        });
    }
    Ok(out)
}

impl Session {
    /// The engineer's weir sites, in order of river chainage. Empty: none given.
    pub fn weir_sites(&self) -> Vec<WeirSiteInput> {
        let mut s: Vec<WeirSiteInput> =
            serde_json::from_value(self.doc["inputs"][INPUT].clone()).unwrap_or_default();
        s.sort_by(|a, b| a.chainage_m.total_cmp(&b.chainage_m));
        s
    }

    /// Set the weir sites (replacing any). Each id once, each site on the river. An empty list
    /// clears them. The optimise stage reads them, so it goes stale.
    pub fn set_weir_sites(&mut self, sites: &[WeirSiteInput]) -> Result<(), DesignError> {
        if sites.is_empty() {
            if let Some(o) = self.doc["inputs"].as_object_mut() {
                o.remove(INPUT);
            }
            return Ok(());
        }
        let len = linear::length(&self.base_line()?);
        for (i, s) in sites.iter().enumerate() {
            if sites[..i].iter().any(|o| o.id == s.id) {
                return Err(DesignError::Input(format!(
                    "the weir site id {} is given twice: each site needs its own id",
                    s.id
                )));
            }
            if !(s.chainage_m.is_finite() && (0.0..=len + 1e-6).contains(&s.chainage_m)) {
                return Err(DesignError::Input(format!(
                    "weir site {} at river km {:.3} is off the river (km 0 to {:.3})",
                    s.id,
                    s.chainage_m / 1000.0,
                    len / 1000.0
                )));
            }
        }
        let mut sorted = sites.to_vec();
        sorted.sort_by(|a, b| a.chainage_m.total_cmp(&b.chainage_m));
        self.doc["inputs"][INPUT] = json!(sorted);
        Ok(())
    }

    /// Import weir sites from a file's text: GeoJSON points (put on the river centreline, refused
    /// beyond `snap_m`, default [`DEFAULT_SNAP_M`]) or a CSV of `id,river_km,use`.
    pub fn import_weir_sites(
        &mut self,
        text: &str,
        snap_m: Option<f64>,
    ) -> Result<usize, DesignError> {
        let snap = snap_m.unwrap_or(DEFAULT_SNAP_M);
        if !(snap.is_finite() && snap > 0.0) {
            return Err(DesignError::Input(
                "the snap distance for weir sites must be a number of metres > 0".into(),
            ));
        }
        let sites = if text
            .trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with('{')
        {
            let epsg = self.doc["project"]["crs"]["epsg"].as_u64().ok_or_else(|| {
                DesignError::Input("load the river first: weir sites go on its centreline".into())
            })?;
            let Crs::Utm(utm) = Crs::from_epsg(epsg as u32).map_err(DesignError::Input)? else {
                return Err(DesignError::Input(
                    "the project CRS is not a UTM zone".into(),
                ));
            };
            parse_geojson(text, utm, &self.base_line()?, snap)
        } else {
            parse_csv(text)
        }
        .map_err(DesignError::Input)?;
        if sites.is_empty() {
            return Err(DesignError::Input("the weir sites file has no site".into()));
        }
        self.set_weir_sites(&sites)?;
        Ok(sites.len())
    }
}
