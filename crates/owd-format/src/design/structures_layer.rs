//! The structures layer (spec 0030): one layer file of structures in the project folder, to the
//! published *OWD Structures Layer standard* 1.0 (`docs/standards/structures-layer.md`, schema
//! `schema/owd-structures-layer.schema.json`). Bridges, quays, existing control structures,
//! navigation aids, transshipment points and others, each with a place, a name, a level where it
//! has one and an optional glTF model in the project's `models/` folder.
//!
//! The design references the layer as it references the buildings (BLD-1): by its path from the
//! design's folder and its hash, never by a copy:
//!
//! ```json
//! "structures_layer": {"path": "../structures/structures.geojson", "sha256": "…", "count": 6,
//!                      "crs": "WGS 84", "standard_version": "1.0"}
//! ```
//!
//! In standard 1.0 OWD shows the structures and checks none (`checked` is always false), so no
//! stage reads the layer and it is in no stage hash. A layer edited outside OWD is not refused, as a
//! changed buildings file is: the host attaches it, the record follows the file, and the design says
//! "the structures changed". When a later check reads the layer, that stage adds the layer's
//! fingerprint to its own hash.
//!
//! Format 0.6 (spec 0033, task B8) moves this reference into the shared part of the split design
//! file, and adds the optional `structures` key to `owd-project.json`. The record and the rules
//! here do not change.

use super::crs::{Crs, Utm};
use super::schema;
use super::session::{DesignError, Session};
use owd_core::geom::Pt;
use serde_json::{Map, Value, json};
use std::sync::Arc;

/// The key of the reference under `inputs`.
pub const INPUT: &str = "structures_layer";
/// The version of the standard this OWD reads and writes.
pub const STANDARD_VERSION: &str = "1.0";
/// The member of the layer file that names the standard's version.
pub const VERSION_KEY: &str = "owd_structures_layer";
/// The kinds of structure, in the standard's order.
pub const KINDS: [&str; 6] = [
    "bridge",
    "quay",
    "control_structure",
    "navigation_aid",
    "transshipment_point",
    "other",
];
/// What every structure says in standard 1.0.
pub const NOT_CHECKED: &str = "shown, not checked";
/// Where the first structure added starts a layer, from the project folder. The design records it
/// from its own folder (`../structures/…` from `design/`, `structures/…` from the top level).
pub const DEFAULT_PATH: &str = "structures/structures.geojson";
/// The project's folder for models, from the project folder.
pub const MODELS: &str = "models";

/// The schema, exactly as published in the repository.
pub const SCHEMA_TEXT: &str = include_str!("../../../../schema/owd-structures-layer.schema.json");

/// The parsed schema.
pub fn schema() -> Value {
    serde_json::from_str(SCHEMA_TEXT)
        .expect("schema/owd-structures-layer.schema.json is valid JSON")
}

/// The words the app shows for a kind.
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "bridge" => "Bridge",
        "quay" => "Quay",
        "control_structure" => "Control structure",
        "navigation_aid" => "Navigation aid",
        "transshipment_point" => "Transshipment point",
        _ => "Other",
    }
}

/// Every way `layer` breaks the standard, as `path: message` lines: the schema, and the rule the
/// schema cannot say (each id once).
pub fn validate_layer(layer: &Value) -> Vec<String> {
    let mut errors = schema::validate(&schema(), layer);
    let mut seen = std::collections::HashSet::new();
    for (i, f) in layer["features"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if let Some(id) = f["properties"]["id"].as_str()
            && !seen.insert(id.to_string())
        {
            errors.push(format!(
                "/features/{i}/properties/id: `{id}` is the id of an earlier structure; each id is \
                 used once"
            ));
        }
    }
    errors
}

/// A structure's glTF model.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelRef {
    /// From the layer file's folder, as written.
    pub path: String,
    /// The insertion point of the model's origin, WGS84 longitude and latitude.
    pub lon_lat: Pt,
    /// The turn about the up axis, degrees clockwise from north.
    pub heading_deg: f64,
    /// Model units to metres.
    pub scale: f64,
    /// The level of the model's origin, metres; `None`: the ground.
    pub base_m: Option<f64>,
}

/// One structure, as the session keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Structure {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub status: String,
    /// The geometry in WGS84, as GeoJSON.
    pub geometry: Value,
    /// Its representative point, WGS84: the point, the middle of the line, the centre of the
    /// footprint.
    pub lon_lat: Pt,
    /// Its long axis, degrees clockwise from north: `heading_deg` for a point, the line's own
    /// direction for a line, 0 for a footprint with none.
    pub heading_deg: f64,
    pub level_m: Option<f64>,
    pub model: Option<ModelRef>,
    /// Every property, as read: a field the standard does not know is passed on.
    pub props: Map<String, Value>,
}

/// The structures of one layer file.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub structures: Vec<Structure>,
    /// The file's CRS, by name.
    pub crs: String,
    /// The file as read, so a structure added later keeps everything else in it.
    pub text: String,
}

fn bad(what: impl AsRef<str>) -> String {
    format!("the structures layer: {}", what.as_ref())
}

fn file_crs(root: &Value) -> Result<Crs, String> {
    match root.pointer("/crs/properties/name").and_then(Value::as_str) {
        None => Ok(Crs::Wgs84),
        Some(n) => Crs::parse(n).map_err(bad),
    }
}

fn crs_name(crs: Crs) -> String {
    match crs {
        Crs::Wgs84 => "WGS 84".to_string(),
        Crs::Utm(u) => u.name(),
    }
}

/// Map every position under `v` with `f` (a position is an array of two or three numbers).
fn walk(v: &mut Value, f: &dyn Fn(Pt) -> Option<Pt>) -> Result<(), String> {
    if let Some(a) = v.as_array()
        && (2..=3).contains(&a.len())
        && a.iter().all(Value::is_number)
    {
        let p = [
            a[0].as_f64().unwrap_or(f64::NAN),
            a[1].as_f64().unwrap_or(f64::NAN),
        ];
        let q = f(p).ok_or_else(|| bad("a position cannot be converted"))?;
        let mut out = vec![json!(q[0]), json!(q[1])];
        out.extend(a.iter().skip(2).cloned());
        *v = Value::Array(out);
        return Ok(());
    }
    if let Some(a) = v.as_array_mut() {
        for x in a {
            walk(x, f)?;
        }
    }
    Ok(())
}

/// Metres east and north of `o` for a WGS84 point, on a local flat frame.
fn local(o: Pt, p: Pt) -> Pt {
    let k = 111_320.0;
    [
        (p[0] - o[0]) * k * libm::cos(o[1].to_radians()),
        (p[1] - o[1]) * k,
    ]
}

fn unlocal(o: Pt, q: Pt) -> Pt {
    let k = 111_320.0;
    [
        o[0] + q[0] / (k * libm::cos(o[1].to_radians())),
        o[1] + q[1] / k,
    ]
}

fn positions(v: &Value) -> Vec<Pt> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some([p.get(0)?.as_f64()?, p.get(1)?.as_f64()?]))
        .collect()
}

/// The middle of a WGS84 line by length, and its direction there (degrees clockwise from north).
fn line_middle(line: &[Pt]) -> (Pt, f64) {
    let o = line[0];
    let l: Vec<Pt> = line.iter().map(|&p| local(o, p)).collect();
    let total: f64 = l
        .windows(2)
        .map(|w| libm::hypot(w[1][0] - w[0][0], w[1][1] - w[0][1]))
        .sum();
    let mut run = 0.0;
    for w in l.windows(2) {
        let d = libm::hypot(w[1][0] - w[0][0], w[1][1] - w[0][1]);
        if d > 0.0 && run + d >= total / 2.0 {
            let t = (total / 2.0 - run) / d;
            let at = [
                w[0][0] + t * (w[1][0] - w[0][0]),
                w[0][1] + t * (w[1][1] - w[0][1]),
            ];
            let heading = libm::atan2(w[1][0] - w[0][0], w[1][1] - w[0][1])
                .to_degrees()
                .rem_euclid(360.0);
            return (unlocal(o, at), heading);
        }
        run += d;
    }
    (o, 0.0)
}

/// The area centroid of a WGS84 ring (the mean of its corners when it has no area).
fn ring_centre(ring: &[Pt]) -> Pt {
    let o = ring[0];
    let r: Vec<Pt> = ring.iter().map(|&p| local(o, p)).collect();
    let (mut cx, mut cy, mut a2) = (0.0, 0.0, 0.0);
    for i in 0..r.len() {
        let (a, b) = (r[i], r[(i + 1) % r.len()]);
        let c = a[0] * b[1] - b[0] * a[1];
        a2 += c;
        cx += (a[0] + b[0]) * c;
        cy += (a[1] + b[1]) * c;
    }
    if a2.abs() > 1e-9 {
        unlocal(o, [cx / (3.0 * a2), cy / (3.0 * a2)])
    } else {
        let n = ring.len() as f64;
        [
            ring.iter().map(|p| p[0]).sum::<f64>() / n,
            ring.iter().map(|p| p[1]).sum::<f64>() / n,
        ]
    }
}

/// Read a layer file (GeoJSON text) to the standard. A file that breaks it is refused, with the
/// first few ways it does.
pub fn read_layer(text: &str) -> Result<Layer, String> {
    let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| bad(format!("not valid JSON: {e}")))?;
    let errors = validate_layer(&root);
    if !errors.is_empty() {
        let more = if errors.len() > 3 {
            format!(" (and {} more)", errors.len() - 3)
        } else {
            String::new()
        };
        return Err(bad(format!(
            "it does not follow the OWD Structures Layer standard {STANDARD_VERSION}: {}{more}",
            errors[..errors.len().min(3)].join("; ")
        )));
    }
    let crs = file_crs(&root)?;
    let to_wgs84: Box<dyn Fn(Pt) -> Option<Pt>> = match crs {
        Crs::Wgs84 => Box::new(Some),
        Crs::Utm(u) => Box::new(u.inverse_fn().map_err(bad)?),
    };
    let mut structures = Vec::new();
    for (i, f) in root["features"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let n = i + 1;
        let props = f["properties"].as_object().cloned().unwrap_or_default();
        let mut geometry = f["geometry"].clone();
        walk(&mut geometry["coordinates"], to_wgs84.as_ref())
            .map_err(|e| format!("{e} (structure {n})"))?;
        let c = &geometry["coordinates"];
        let given_heading = props.get("heading_deg").and_then(Value::as_f64);
        let (lon_lat, heading_deg) = match geometry["type"].as_str() {
            Some("Point") => (positions(&json!([c]))[0], given_heading.unwrap_or(0.0)),
            Some("LineString") => {
                let (at, h) = line_middle(&positions(c));
                (at, given_heading.unwrap_or(h))
            }
            _ => (ring_centre(&positions(&c[0])), given_heading.unwrap_or(0.0)),
        };
        let text = |k: &str| {
            props
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let model = match props.get("model") {
            Some(m) => Some(ModelRef {
                path: m["path"].as_str().unwrap_or("").to_string(),
                lon_lat: match m.get("at") {
                    Some(a) => {
                        let mut a = a.clone();
                        walk(&mut a, to_wgs84.as_ref())?;
                        positions(&json!([a]))[0]
                    }
                    None => lon_lat,
                },
                heading_deg: m["heading_deg"].as_f64().unwrap_or(heading_deg),
                scale: m["scale"].as_f64().unwrap_or(1.0),
                base_m: m["base_m"].as_f64(),
            }),
            None => None,
        };
        structures.push(Structure {
            id: text("id"),
            name: text("name"),
            kind: text("kind"),
            status: text("status"),
            geometry,
            lon_lat,
            heading_deg,
            level_m: props.get("level_m").and_then(Value::as_f64),
            model,
            props,
        });
    }
    Ok(Layer {
        structures,
        crs: crs_name(crs),
        text: text.to_string(),
    })
}

impl Layer {
    /// What the app draws and lists: one row per structure, in WGS84, each saying
    /// [`NOT_CHECKED`].
    pub fn app_value(&self) -> Value {
        let rows: Vec<Value> = self
            .structures
            .iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "name": s.name,
                    "kind": s.kind,
                    "kind_label": kind_label(&s.kind),
                    "status": s.status,
                    "geometry": s.geometry,
                    "lon_lat": s.lon_lat,
                    "heading_deg": s.heading_deg,
                    "level_m": s.level_m,
                    "dimensions": s.props.get("dimensions").cloned().unwrap_or(Value::Null),
                    "model": s.model.as_ref().map(|m| json!({
                        "path": m.path,
                        "lon_lat": m.lon_lat,
                        "heading_deg": m.heading_deg,
                        "scale": m.scale,
                        "base_m": m.base_m,
                    })),
                    "source": s.props.get("source").cloned().unwrap_or(Value::Null),
                    "checked": false,
                    "note": NOT_CHECKED,
                    "properties": s.props,
                })
            })
            .collect();
        json!({"crs": self.crs, "standard_version": STANDARD_VERSION, "structures": rows})
    }
}

/// The layer text with `structure` (a GeoJSON Feature to the standard, its positions in WGS84)
/// added at its end. `text` is the layer file as it is (`None`: no file yet, so a new layer in
/// WGS84). Everything else in the file is kept as it is, members the standard does not know too;
/// the new structure's positions are written in the file's CRS. A structure that breaks the
/// standard, or whose id is in the file already, is refused.
pub fn add_structure(text: Option<&str>, structure: &Value) -> Result<String, String> {
    let mut root: Value = match text {
        Some(t) => serde_json::from_str(t.trim_start_matches('\u{feff}'))
            .map_err(|e| bad(format!("not valid JSON: {e}")))?,
        None => json!({"type": "FeatureCollection", VERSION_KEY: STANDARD_VERSION, "features": []}),
    };
    let mut f = structure.clone();
    if !f.is_object() {
        return Err(bad("a structure must be a GeoJSON Feature"));
    }
    if f.get("type").is_none() {
        f["type"] = json!("Feature");
    }
    if let Some(id) = f["properties"]["id"].as_str() {
        f["id"] = json!(id);
    }
    // Checked alone first, so its errors name it and not the rest of the file.
    let alone =
        json!({"type": "FeatureCollection", VERSION_KEY: STANDARD_VERSION, "features": [f]});
    let errors = validate_layer(&alone);
    if !errors.is_empty() {
        return Err(bad(format!(
            "the new structure does not follow the standard: {}",
            errors
                .iter()
                .map(|e| e.replace("/features/0", ""))
                .collect::<Vec<_>>()
                .join("; ")
        )));
    }
    let id = f["properties"]["id"].as_str().unwrap_or("").to_string();
    if root["features"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|g| g["properties"]["id"].as_str() == Some(id.as_str()))
    {
        return Err(bad(format!(
            "it already holds a structure with the id `{id}`: give the new one another id"
        )));
    }
    if let Crs::Utm(u) = file_crs(&root)? {
        let fwd = Utm::forward_fn(u).map_err(bad)?;
        walk(&mut f["geometry"]["coordinates"], &fwd)?;
        if let Some(at) = f["properties"].pointer_mut("/model/at") {
            walk(at, &fwd)?;
        }
    }
    root["features"]
        .as_array_mut()
        .ok_or_else(|| bad("it has no `features` list"))?
        .push(f);
    let errors = validate_layer(&root);
    if !errors.is_empty() {
        return Err(bad(format!(
            "the layer does not follow the standard: {}",
            errors.join("; ")
        )));
    }
    Ok(serde_json::to_string_pretty(&root).expect("a JSON value") + "\n")
}

impl Session {
    /// The reference to the structures layer in the document, or `None`.
    pub fn structures_layer_record(&self) -> Option<&Value> {
        self.doc["inputs"].get(INPUT).filter(|v| v.is_object())
    }

    /// The layer's path from the document's folder.
    pub fn structures_layer_path(&self) -> Option<&str> {
        self.structures_layer_record()?["path"].as_str()
    }

    /// Say the layer's path again (the design moved; nothing goes stale).
    pub fn set_structures_layer_path(&mut self, path: &str) {
        if self.structures_layer_record().is_some() {
            self.doc["inputs"][INPUT]["path"] = json!(path);
        }
    }

    /// The structures in memory, when the layer is attached.
    pub fn structures_layer(&self) -> Option<&Arc<Layer>> {
        self.structures.as_ref()
    }

    fn record_layer(&mut self, path: &str, bytes: &[u8], layer: Layer) -> Result<(), DesignError> {
        let rec = json!({
            "path": path,
            "sha256": super::hash::sha256_hex(bytes),
            "count": layer.structures.len(),
            "crs": layer.crs,
            "standard_version": STANDARD_VERSION,
        });
        self.doc["inputs"]
            .as_object_mut()
            .ok_or_else(|| DesignError::Input("the document has no inputs".into()))?
            .insert(INPUT.into(), rec);
        self.structures = Some(Arc::new(layer));
        Ok(())
    }

    fn read_layer_bytes(bytes: &[u8]) -> Result<Layer, DesignError> {
        let text =
            std::str::from_utf8(bytes).map_err(|_| DesignError::Input(bad("not GeoJSON text")))?;
        read_layer(text).map_err(DesignError::Input)
    }

    /// Reference the layer file `path` (from the document's folder) and keep its structures. The
    /// file is read and checked against the standard; a refusal changes nothing. No stage goes
    /// stale: no stage reads the layer.
    pub fn set_structures_layer(
        &mut self,
        path: &str,
        bytes: &[u8],
    ) -> Result<&Layer, DesignError> {
        let layer = Self::read_layer_bytes(bytes)?;
        self.record_layer(path, bytes, layer)?;
        Ok(self.structures_layer().expect("just set"))
    }

    /// Attach the layer the document names, from the bytes the host found at its path. A file
    /// edited since its hash was recorded is read too, and the record follows it: the result is
    /// the note "the structures changed" to show. A file that breaks the standard is refused, and
    /// the record stays.
    pub fn attach_structures_layer(&mut self, bytes: &[u8]) -> Result<Option<String>, DesignError> {
        let Some(rec) = self.structures_layer_record() else {
            return Err(DesignError::Input(
                "the design names no structures layer".into(),
            ));
        };
        let path = rec["path"].as_str().unwrap_or("?").to_string();
        let same = rec["sha256"].as_str() == Some(super::hash::sha256_hex(bytes).as_str());
        let was = rec["count"].as_u64().unwrap_or(0);
        let layer = Self::read_layer_bytes(bytes)?;
        if same {
            self.structures = Some(Arc::new(layer));
            return Ok(None);
        }
        let now = layer.structures.len();
        self.record_layer(&path, bytes, layer)?;
        Ok(Some(format!(
            "The structures changed: the structures layer `{path}` was edited since the design last \
             saw it. It holds {now} structure{} (it held {was}). They are shown, not checked, so no \
             step goes stale.",
            if now == 1 { "" } else { "s" }
        )))
    }

    /// A warning when the layer the document names is missing (`bytes` is `None`).
    pub fn structures_layer_warning(&self, bytes: Option<&[u8]>) -> Option<String> {
        let path = self.structures_layer_record()?["path"]
            .as_str()
            .unwrap_or("?");
        bytes.is_none().then(|| {
            format!(
                "the structures layer `{path}` is missing: load it again, or the map goes without \
                 the structures"
            )
        })
    }

    /// Remove the layer from the document and from memory.
    pub fn clear_structures_layer(&mut self) {
        if let Some(i) = self.doc["inputs"].as_object_mut() {
            i.shift_remove(INPUT);
        }
        self.structures = None;
    }

    /// The layer's text with `structure` (positions in WGS84) added, a new layer when none is
    /// named. Nothing changes: the host writes the text, then the design records it. A layer named
    /// but not attached is refused: the structure would be added to nothing.
    pub fn layer_text_with(&self, structure: &Value) -> Result<String, DesignError> {
        if self.structures_layer_record().is_some() && self.structures.is_none() {
            return Err(DesignError::Input(
                "the structures layer the design names is not loaded: load it before adding a \
                 structure"
                    .into(),
            ));
        }
        let current = self.structures.as_ref().map(|l| l.text.as_str());
        add_structure(current, structure).map_err(DesignError::Input)
    }

    /// Add `structure` to the layer and record the new file. Returns the new text, for the host
    /// to write at [`Session::structures_layer_path`]; with no layer named yet, the new layer is
    /// recorded at `new_path` (from the design's folder).
    pub fn add_structure(
        &mut self,
        structure: &Value,
        new_path: &str,
    ) -> Result<String, DesignError> {
        let text = self.layer_text_with(structure)?;
        let path = self.structures_layer_path().unwrap_or(new_path).to_string();
        let layer = read_layer(&text).map_err(DesignError::Input)?;
        self.record_layer(&path, text.as_bytes(), layer)?;
        Ok(text)
    }

    /// The structures layer for the app: its record, whether it is attached, and its rows.
    pub fn structures_layer_view(&self) -> Value {
        let Some(rec) = self.structures_layer_record() else {
            return Value::Null;
        };
        let mut v = rec.clone();
        v["attached"] = json!(self.structures.is_some());
        v["label"] = json!("Structures");
        if let Some(l) = &self.structures {
            v["structures"] = l.app_value()["structures"].clone();
        }
        v
    }
}
