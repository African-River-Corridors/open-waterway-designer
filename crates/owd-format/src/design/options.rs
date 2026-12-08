//! Design options as data (spec 0033 sections 2 and 3, task B2; spec 0028).
//!
//! A design holds the shared project data once (step 1: the river as it is) and one or more
//! options (steps 2 to 6: the choices an engineer compares). Which part of today's 0.5 document
//! goes where is the partition table: [`TOP`], [`INPUTS`] and [`STAGES`]. The table covers every
//! key the 0.5 schema allows, each in exactly one place.
//!
//! - [`split`] cuts a 0.5-shaped document into its shared part and one option's part.
//! - [`view`] puts the shared part and one option's part back together into a **run view**: a
//!   0.5-shaped value. The session and the stages work on it as they work on a 0.5 document today,
//!   so no stage contract and no stage hash changes.
//! - [`merge`] splits a run view again by the same table, so a run's results go back into its
//!   option and any shared change goes to the shared part.
//!
//! The three are pure: they read values and return values.
//!
//! Task B3 writes them to disk as format 0.6: [`file`] writes the shared part and the options,
//! [`read_file`] reads them back and checks the option rules ([`check`]). The session works on the
//! active option's run view and makes, renames, deletes, activates and prefers options.

use super::session::{DesignError, Session};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Where one key of the document goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Held once in the design, read by every option.
    Shared,
    /// Held by each option.
    Option,
}

/// The top-level keys, but for `inputs` and `stages`, which [`INPUTS`] and [`STAGES`] split.
pub const TOP: &[(&str, Part)] = &[
    ("format_version", Part::Shared),
    ("engine_version", Part::Shared),
    ("project", Part::Shared),
    ("reach", Part::Shared),
    ("low_confidence_width", Part::Shared),
    ("provenance", Part::Shared),
    // Made from the option's Rule Sets and vessel (round 5, answer 4).
    ("fits", Part::Option),
];

/// The keys of `inputs`.
pub const INPUTS: &[(&str, Part)] = &[
    ("left_bank", Part::Shared),
    ("right_bank", Part::Shared),
    ("centreline", Part::Shared),
    ("river_polygon", Part::Shared),
    ("dem", Part::Shared),
    ("bed_model", Part::Shared),
    ("water_level", Part::Shared),
    ("banks", Part::Shared),
    ("mouth", Part::Shared),
    ("buildings", Part::Shared),
    ("points_of_interest", Part::Shared),
    ("settlements", Part::Shared),
    ("roads", Part::Shared),
    // Spec 0030: every option shows the one layer. Format 0.6 (spec 0033, task B8) writes it in
    // the shared part of the design file.
    ("structures_layer", Part::Shared),
    // Each option sets its own (round 5, answer 3).
    ("waterway_reaches", Part::Option),
    ("rates", Part::Option),
    ("constraints", Part::Option),
    // The engineer's weir sites (spec 0029) belong to the option, as the weirs do (spec 0028), so
    // two options can compare two site lists. A close call, open to Niall (27 Nov 2026).
    ("weir_sites", Part::Option),
    // The run inputs and the design line settings.
    ("run", Part::Option),
    ("seed_legs", Part::Option),
    ("fixed", Part::Option),
];

/// The keys of `stages`.
pub const STAGES: &[(&str, Part)] = &[
    // It reads only the river and belongs to no vessel (spec 0016).
    ("reference_line", Part::Shared),
    ("sizing", Part::Option),
    ("alignment", Part::Option),
    ("optimise", Part::Option),
    // The window optimiser after the weir search (spec 0034): one more stage of the option.
    ("refine", Part::Option),
    ("volumes", Part::Option),
    ("water", Part::Option),
    ("plan_cut", Part::Option),
    // Made from the option's Rule Sets and vessel (round 5, answer 4).
    ("envelope", Part::Option),
];

/// Where `key` goes: a top-level key (`project`), or `inputs.<key>` or `stages.<key>`. `None` for
/// a key the table does not know, and for `inputs` and `stages` themselves, which are split.
pub fn part_of(key: &str) -> Option<Part> {
    let (table, k) = match key.split_once('.') {
        Some(("inputs", k)) => (INPUTS, k),
        Some(("stages", k)) => (STAGES, k),
        Some(_) => return None,
        None => (TOP, key),
    };
    table.iter().find(|(t, _)| *t == k).map(|(_, p)| *p)
}

/// One option's part of a design: its inputs, its stage records and its fits.
///
/// It refuses unknown fields, and so does the schema's `$defs/option`. A later field of the option
/// record (for example `results_state`, task B6) must be added here, to `option_value` and
/// `read_option`, and to the schema first, or a file holding it is refused.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionData {
    pub inputs: Map<String, Value>,
    pub stages: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fits: Option<Value>,
}

/// One option: its name and colour, and its part of the design (spec 0033 section 2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignOption {
    /// Never changes. Lower case letters, digits and `-`.
    pub id: String,
    /// What the engineer calls it. A rename changes this only.
    pub name: String,
    /// The colour code, `#rrggbb` in lower case, so a new colour set does not recolour old designs
    /// (round 5, answer 5).
    pub colour: String,
    #[serde(flatten)]
    pub data: OptionData,
}

impl DesignOption {
    /// An option, with its id, name and colour checked.
    pub fn new(id: &str, name: &str, colour: &str, data: OptionData) -> Result<Self, DesignError> {
        if !is_id(id) {
            return Err(DesignError::Input(format!(
                "the option id {id:?} is not valid: use lower case letters, digits and -"
            )));
        }
        if name.trim().is_empty() {
            return Err(DesignError::Input(format!(
                "the option {id} has no name: give it one"
            )));
        }
        if !is_colour(colour) {
            return Err(DesignError::Input(format!(
                "the colour {colour:?} of option {id} is not a colour code: write it as #rrggbb, \
                 in lower case"
            )));
        }
        Ok(DesignOption {
            id: id.into(),
            name: name.into(),
            colour: colour.into(),
            data,
        })
    }

    /// A new option that copies this one's part of the design, results and all. Its view is the
    /// same, so it is fresh at once (spec 0033 section 3).
    pub fn copy_as(&self, id: &str, name: &str, colour: &str) -> Result<Self, DesignError> {
        DesignOption::new(id, name, colour, self.data.clone())
    }
}

/// True for an option id: one or more lower case letters, digits and `-`.
pub fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// True for a colour code `#rrggbb`, in lower case.
pub fn is_colour(c: &str) -> bool {
    let b = c.as_bytes();
    b.len() == 7
        && b[0] == b'#'
        && b[1..]
            .iter()
            .all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(x))
}

fn object<'a>(v: &'a Value, at: &str) -> Result<&'a Map<String, Value>, DesignError> {
    v.as_object()
        .ok_or_else(|| DesignError::Input(format!("{at} is not a JSON object")))
}

fn unknown(key: &str) -> DesignError {
    DesignError::Input(format!(
        "the document has a key {key} that is neither shared nor an option's"
    ))
}

/// Cut a 0.5-shaped document (a run view) into its shared part and one option's part.
///
/// The shared part holds the shared top-level keys, `inputs` with the shared inputs, and `stages`
/// with the shared stages when there are any. A key the table does not know is refused by name,
/// so nothing is lost on the way.
pub fn split(doc: &Value) -> Result<(Value, OptionData), DesignError> {
    let mut shared = Map::new();
    let mut option = OptionData::default();
    let mut shared_inputs = Map::new();
    let mut shared_stages = Map::new();
    for (k, v) in object(doc, "the document")? {
        match k.as_str() {
            "inputs" | "stages" => {
                let (table, into) = if k == "inputs" {
                    (INPUTS, &mut shared_inputs)
                } else {
                    (STAGES, &mut shared_stages)
                };
                for (ik, iv) in object(v, k)? {
                    match table.iter().find(|(t, _)| t == ik).map(|(_, p)| *p) {
                        Some(Part::Shared) => {
                            into.insert(ik.clone(), iv.clone());
                        }
                        Some(Part::Option) if k == "inputs" => {
                            option.inputs.insert(ik.clone(), iv.clone());
                        }
                        Some(Part::Option) => {
                            option.stages.insert(ik.clone(), iv.clone());
                        }
                        None => return Err(unknown(&format!("{k}.{ik}"))),
                    }
                }
            }
            _ => match part_of(k) {
                Some(Part::Shared) => {
                    shared.insert(k.clone(), v.clone());
                }
                // `fits` is the one option key at the top.
                Some(Part::Option) => option.fits = Some(v.clone()),
                None => return Err(unknown(k)),
            },
        }
    }
    shared.insert("inputs".into(), Value::Object(shared_inputs));
    if !shared_stages.is_empty() {
        shared.insert("stages".into(), Value::Object(shared_stages));
    }
    Ok((Value::Object(shared), option))
}

/// Check that every key of `map` goes to `want` in `table`, naming each one that does not.
fn check_keys(
    map: &Map<String, Value>,
    table: &[(&str, Part)],
    prefix: &str,
    want: Part,
    errors: &mut Vec<String>,
) {
    for k in map.keys() {
        let at = format!("{prefix}{k}");
        match table.iter().find(|(t, _)| t == k).map(|(_, p)| *p) {
            Some(p) if p == want => {}
            Some(Part::Shared) => errors.push(format!("{at} is shared data, not an option's")),
            Some(Part::Option) => errors.push(format!("{at} belongs to an option, not shared")),
            None => errors.push(format!("{at} is neither shared nor an option's")),
        }
    }
}

/// The run view of one option: the shared part and the option's part together, as a 0.5-shaped
/// document. A shared part holding an option key, or an option holding a shared key, is refused,
/// one line per key, so the two key sets never overlap.
pub fn view(shared: &Value, option: &OptionData) -> Result<Value, DesignError> {
    let top = object(shared, "the shared part")?;
    let empty = Map::new();
    let shared_inputs = match top.get("inputs") {
        Some(v) => object(v, "the shared inputs")?,
        None => &empty,
    };
    let shared_stages = match top.get("stages") {
        Some(v) => object(v, "the shared stages")?,
        None => &empty,
    };
    let mut errors = Vec::new();
    for k in top.keys() {
        match (k.as_str(), part_of(k)) {
            ("inputs" | "stages", _) | (_, Some(Part::Shared)) => {}
            (_, Some(Part::Option)) => errors.push(format!("{k} belongs to an option, not shared")),
            (_, None) => errors.push(format!("{k} is neither shared nor an option's")),
        }
    }
    check_keys(shared_inputs, INPUTS, "inputs.", Part::Shared, &mut errors);
    check_keys(shared_stages, STAGES, "stages.", Part::Shared, &mut errors);
    check_keys(&option.inputs, INPUTS, "inputs.", Part::Option, &mut errors);
    check_keys(&option.stages, STAGES, "stages.", Part::Option, &mut errors);
    if !errors.is_empty() {
        return Err(DesignError::Document(errors));
    }

    // Keys in table order, so the same parts always give the same view.
    let ordered = |table: &[(&str, Part)], a: &Map<String, Value>, b: &Map<String, Value>| {
        let mut out = Map::new();
        for (k, _) in table {
            if let Some(v) = a.get(*k).or_else(|| b.get(*k)) {
                out.insert((*k).into(), v.clone());
            }
        }
        out
    };
    let mut doc = Map::new();
    for (k, p) in TOP {
        let v = match p {
            Part::Shared => top.get(*k),
            Part::Option => option.fits.as_ref(),
        };
        if let Some(v) = v {
            doc.insert((*k).into(), v.clone());
        }
        // `inputs` and `stages` follow `project` (always in the table), as in a 0.5 document.
        if *k == "project" {
            doc.insert(
                "inputs".into(),
                Value::Object(ordered(INPUTS, shared_inputs, &option.inputs)),
            );
            doc.insert(
                "stages".into(),
                Value::Object(ordered(STAGES, shared_stages, &option.stages)),
            );
        }
    }
    Ok(Value::Object(doc))
}

/// Write a run view back: the new shared part, and `option` with its part taken from the view.
/// Its id, name and colour are kept.
pub fn merge(view: &Value, option: &DesignOption) -> Result<(Value, DesignOption), DesignError> {
    let (shared, data) = split(view)?;
    Ok((
        shared,
        DesignOption {
            data,
            ..option.clone()
        },
    ))
}

// --- the 0.6 file (task B3) ------------------------------------------------------------------

/// The option colour set of spec 0028: the app's six option line colours (`--opt-1` to `--opt-6`
/// in `app/src/tokens.css`), kept apart from the layer colours. A new option takes the first one no
/// option uses.
pub const COLOURS: [&str; 6] = [
    "#b8432d", "#2c6f7c", "#5a7a24", "#a65f12", "#96487f", "#5b58a0",
];

/// The keys of a 0.6 file that hold the options, beside the shared part. No hash reads them.
pub const OPTIONS: &str = "options";
pub const ACTIVE: &str = "active_option";
pub const PREFERRED: &str = "preferred_option";

/// The colour for a new option: the first in [`COLOURS`] that no option uses, else the next in turn.
pub fn next_colour(options: &[DesignOption]) -> &'static str {
    COLOURS
        .iter()
        .find(|c| !options.iter().any(|o| o.colour == **c))
        .copied()
        .unwrap_or(COLOURS[options.len() % COLOURS.len()])
}

/// The id for a new option: `opt-N`, with the smallest N from 1 that no option uses.
pub fn next_id(options: &[DesignOption]) -> String {
    (1..)
        .map(|n| format!("opt-{n}"))
        .find(|id| !options.iter().any(|o| o.id == *id))
        .expect("an unused id")
}

/// `map`'s keys in `table` order. A key the table does not know goes last, so nothing is lost.
fn in_order(map: &Map<String, Value>, table: &[(&str, Part)]) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, _) in table {
        if let Some(v) = map.get(*k) {
            out.insert((*k).into(), v.clone());
        }
    }
    for (k, v) in map {
        if !out.contains_key(k) {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

/// One option as it is written in the file.
fn option_value(o: &DesignOption) -> Value {
    let mut m = Map::new();
    m.insert("id".into(), Value::String(o.id.clone()));
    m.insert("name".into(), Value::String(o.name.clone()));
    m.insert("colour".into(), Value::String(o.colour.clone()));
    m.insert(
        "inputs".into(),
        Value::Object(in_order(&o.data.inputs, INPUTS)),
    );
    m.insert(
        "stages".into(),
        Value::Object(in_order(&o.data.stages, STAGES)),
    );
    if let Some(f) = &o.data.fits {
        m.insert("fits".into(), f.clone());
    }
    Value::Object(m)
}

/// Read one option from the file. The schema has checked its shape.
fn read_option(v: &Value, at: &str) -> Result<DesignOption, DesignError> {
    let text = |k: &str| {
        v[k].as_str()
            .map(str::to_string)
            .ok_or_else(|| DesignError::Input(format!("{at}/{k} is not a string")))
    };
    let map = |k: &str| object(&v[k], &format!("{at}/{k}")).cloned();
    Ok(DesignOption {
        id: text("id")?,
        name: text("name")?,
        colour: text("colour")?,
        data: OptionData {
            inputs: map("inputs")?,
            stages: map("stages")?,
            fits: v.get("fits").cloned(),
        },
    })
}

/// The format 0.6 design file: the shared part, then the options, the active one and the preferred
/// one (spec 0033 section 2). Keys are written in table order, so the same design always gives the
/// same text.
pub fn file(
    shared: &Value,
    options: &[DesignOption],
    active: &str,
    preferred: Option<&str>,
) -> Result<Value, DesignError> {
    let top = object(shared, "the shared part")?;
    let mut doc = Map::new();
    for (k, p) in TOP {
        if *p == Part::Shared
            && let Some(v) = top.get(*k)
        {
            doc.insert((*k).into(), v.clone());
        }
        if *k == "project" {
            if let Some(v) = top.get("inputs") {
                doc.insert(
                    "inputs".into(),
                    Value::Object(in_order(object(v, "inputs")?, INPUTS)),
                );
            }
            if let Some(v) = top.get("stages") {
                doc.insert(
                    "stages".into(),
                    Value::Object(in_order(object(v, "stages")?, STAGES)),
                );
            }
        }
    }
    for (k, v) in top {
        if !doc.contains_key(k) {
            doc.insert(k.clone(), v.clone());
        }
    }
    doc.insert(
        OPTIONS.into(),
        Value::Array(options.iter().map(option_value).collect()),
    );
    doc.insert(ACTIVE.into(), Value::String(active.into()));
    doc.insert(
        PREFERRED.into(),
        preferred.map_or(Value::Null, |p| Value::String(p.into())),
    );
    Ok(Value::Object(doc))
}

/// A format 0.6 file as read: the shared part, the options, the active one and the preferred one.
pub struct FileParts {
    pub shared: Value,
    pub options: Vec<DesignOption>,
    pub active: String,
    pub preferred: Option<String>,
}

/// Read a format 0.6 file that the schema has checked. The rules the schema cannot state are
/// checked here ([`check`]), and each option's view is built once, so overlapping keys are refused.
pub fn read_file(file: &Value) -> Result<FileParts, DesignError> {
    let top = object(file, "the document")?;
    let mut shared = Map::new();
    for (k, v) in top {
        if ![OPTIONS, ACTIVE, PREFERRED].contains(&k.as_str()) {
            shared.insert(k.clone(), v.clone());
        }
    }
    let shared = Value::Object(shared);
    let list = file[OPTIONS]
        .as_array()
        .ok_or_else(|| DesignError::Input("the document has no list of options".into()))?;
    let options = list
        .iter()
        .enumerate()
        .map(|(i, v)| read_option(v, &format!("/options/{i}")))
        .collect::<Result<Vec<_>, _>>()?;
    let active = file[ACTIVE].as_str().unwrap_or_default().to_string();
    let preferred = file[PREFERRED].as_str().map(str::to_string);
    let mut errors = check(&options, &active, preferred.as_deref());
    for o in &options {
        if let Err(e) = view(&shared, &o.data) {
            let lines = match e {
                DesignError::Document(l) => l,
                other => vec![other.to_string()],
            };
            errors.extend(lines.into_iter().map(|l| format!("option {}: {l}", o.id)));
        }
    }
    if !errors.is_empty() {
        return Err(DesignError::Document(errors));
    }
    Ok(FileParts {
        shared,
        options,
        active,
        preferred,
    })
}

/// The option rules the schema cannot state (spec 0033 section 7), one line per break: at least
/// one option; ids well formed and unique; names given and unique; colours as `#rrggbb`; the active
/// and the preferred option name an option.
pub fn check(options: &[DesignOption], active: &str, preferred: Option<&str>) -> Vec<String> {
    let mut errors = Vec::new();
    if options.is_empty() {
        errors.push("/options: a design holds at least one option".into());
    }
    for (i, o) in options.iter().enumerate() {
        if !is_id(&o.id) {
            errors.push(format!(
                "/options/{i}/id: {:?} is not an option id: use lower case letters, digits and -",
                o.id
            ));
        }
        if options[..i].iter().any(|p| p.id == o.id) {
            errors.push(format!("/options/{i}/id: the id {} is used twice", o.id));
        }
        if o.name.trim().is_empty() {
            errors.push(format!(
                "/options/{i}/name: the option {} has no name",
                o.id
            ));
        }
        if options[..i].iter().any(|p| p.name == o.name) {
            errors.push(format!(
                "/options/{i}/name: the name {:?} is used twice",
                o.name
            ));
        }
        if !is_colour(&o.colour) {
            errors.push(format!(
                "/options/{i}/colour: {:?} is not a colour code: write it as #rrggbb, in lower case",
                o.colour
            ));
        }
    }
    if !options.iter().any(|o| o.id == active) {
        errors.push(format!("/{ACTIVE}: {active:?} names no option"));
    }
    if let Some(p) = preferred
        && !options.iter().any(|o| o.id == p)
    {
        errors.push(format!("/{PREFERRED}: {p:?} names no option"));
    }
    errors
}

// --- the session's options (task B3) ---------------------------------------------------------

impl Session {
    /// The shared part and every option, with the active one's part taken from the run view.
    pub(super) fn parts(&self) -> Result<(Value, Vec<DesignOption>), DesignError> {
        let (shared, data) = split(&self.doc)?;
        let mut options = self.options.clone();
        if let Some(o) = options.iter_mut().find(|o| o.id == self.active) {
            o.data = data;
        }
        Ok((shared, options))
    }

    /// The format 0.6 file as a value.
    pub(super) fn file_value(&self) -> Result<Value, DesignError> {
        let (shared, options) = self.parts()?;
        file(&shared, &options, &self.active, self.preferred.as_deref())
    }

    /// A session on another run view, with this one's Rule Sets and attached files. For reading
    /// an option that is not active; it holds no options of its own.
    pub(super) fn on_view(&self, doc: Value) -> Session {
        Session {
            doc,
            options: Vec::new(),
            active: String::new(),
            preferred: None,
            water_sampling: self.water_sampling,
            library: self.library.clone(),
            notes: Vec::new(),
            multiplier: self.multiplier.clone(),
            old_mouth_pending: false,
            features: self.features.clone(),
            structures: self.structures.clone(),
        }
    }

    /// The place of the option named by `option`, its id or its name. An unknown one is refused
    /// with the names listed.
    pub(super) fn option_at(&self, option: &str) -> Result<usize, DesignError> {
        self.options
            .iter()
            .position(|o| o.id == option)
            .or_else(|| self.options.iter().position(|o| o.name == option))
            .ok_or_else(|| {
                let names: Vec<&str> = self.options.iter().map(|o| o.name.as_str()).collect();
                DesignError::Input(format!(
                    "there is no option {option:?}: the options are {}",
                    names.join(", ")
                ))
            })
    }

    /// A name for an option, trimmed, given and used by no other option.
    fn free_name(&self, name: &str, except: Option<usize>) -> Result<String, DesignError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(DesignError::Input(
                "the option's name is empty: give it one".into(),
            ));
        }
        let taken = self
            .options
            .iter()
            .enumerate()
            .any(|(i, o)| Some(i) != except && o.name == name);
        if taken {
            return Err(DesignError::Input(format!(
                "an option is already named {name:?}: give this one another name"
            )));
        }
        Ok(name.into())
    }

    /// Every option, in file order, each with its whole part of the design.
    pub fn options(&self) -> Vec<DesignOption> {
        self.parts()
            .expect("the run view splits: the stages write only keys the partition table knows")
            .1
    }

    /// The id of the active option: the one the session's document is the run view of.
    pub fn active_option(&self) -> &str {
        &self.active
    }

    /// The id of the preferred option, the one the report and drawings show in full, if any.
    pub fn preferred_option(&self) -> Option<&str> {
        self.preferred.as_deref()
    }

    /// The option the drawings and the report show when none is named: the preferred one, else
    /// the active one (spec 0028).
    pub fn shown_option(&self) -> &str {
        self.preferred.as_deref().unwrap_or(&self.active)
    }

    /// This design with `option` (its id or name) active, so its document is that option's run
    /// view: for the readers of one option, such as the drawings, the report and the trace. `self`
    /// does not change. An unknown option is refused with the names listed.
    pub fn with_option(&self, option: &str) -> Result<Session, DesignError> {
        let mut s = self.clone();
        s.activate_option(option)?;
        Ok(s)
    }

    /// The name of the option with id `id`, if there is one. Cheap: unlike `options`, it copies
    /// no option's part, so a snapshot can read it on every change.
    pub fn option_name(&self, id: &str) -> Option<&str> {
        self.options
            .iter()
            .find(|o| o.id == id)
            .map(|o| o.name.as_str())
    }

    /// Every option's id and name, in file order. Cheap, as `option_name` is.
    pub fn option_list(&self) -> Vec<(&str, &str)> {
        self.options
            .iter()
            .map(|o| (o.id.as_str(), o.name.as_str()))
            .collect()
    }

    /// Make a new option named `name`, a copy of the option `from` (its id or name), or of the
    /// active option when `from` is `None`: its inputs, its stage records and its fits. Its view is
    /// the same as the one it copies, so it is as fresh. It takes a new id and the next colour.
    /// The active option does not change. Returns the new option's id.
    pub fn new_option(&mut self, name: &str, from: Option<&str>) -> Result<String, DesignError> {
        let name = self.free_name(name, None)?;
        let data = match from {
            Some(f) if self.options[self.option_at(f)?].id != self.active => {
                self.options[self.option_at(f)?].data.clone()
            }
            _ => split(&self.doc)?.1,
        };
        let id = next_id(&self.options);
        let colour = next_colour(&self.options);
        self.options
            .push(DesignOption::new(&id, &name, colour, data)?);
        Ok(id)
    }

    /// Rename an option. Its id does not change; nothing goes stale.
    pub fn rename_option(&mut self, option: &str, name: &str) -> Result<(), DesignError> {
        let at = self.option_at(option)?;
        self.options[at].name = self.free_name(name, Some(at))?;
        Ok(())
    }

    /// Delete an option. The last one is refused: a design always has one. When the active option
    /// goes, the preferred one becomes active, else the first left; a deleted preferred option
    /// leaves none preferred.
    pub fn delete_option(&mut self, option: &str) -> Result<(), DesignError> {
        let at = self.option_at(option)?;
        if self.options.len() == 1 {
            return Err(DesignError::Input(
                "the last option cannot be deleted: a design always has one".into(),
            ));
        }
        let id = self.options[at].id.clone();
        if id == self.active {
            let next = self
                .preferred
                .clone()
                .filter(|p| *p != id)
                .unwrap_or_else(|| {
                    let i = if at == 0 { 1 } else { 0 };
                    self.options[i].id.clone()
                });
            self.activate_option(&next)?;
        }
        if self.preferred.as_deref() == Some(id.as_str()) {
            self.preferred = None;
        }
        self.options.retain(|o| o.id != id);
        Ok(())
    }

    /// Make an option active: the session's document becomes its run view. The option that was
    /// active keeps its part, results and all. It moves no hash.
    pub fn activate_option(&mut self, option: &str) -> Result<(), DesignError> {
        let at = self.option_at(option)?;
        if self.options[at].id == self.active {
            return Ok(());
        }
        let (shared, data) = split(&self.doc)?;
        let doc = view(&shared, &self.options[at].data)?;
        if let Some(o) = self.options.iter_mut().find(|o| o.id == self.active) {
            o.data = data;
        }
        self.options[at].data = OptionData::default();
        self.active = self.options[at].id.clone();
        self.doc = doc;
        Ok(())
    }

    /// Mark an option as preferred, or none with `None`. At most one is. It moves no hash.
    pub fn prefer_option(&mut self, option: Option<&str>) -> Result<(), DesignError> {
        self.preferred = match option {
            Some(o) => Some(self.options[self.option_at(o)?].id.clone()),
            None => None,
        };
        Ok(())
    }
}
