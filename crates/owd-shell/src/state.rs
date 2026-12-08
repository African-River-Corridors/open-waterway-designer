//! What the shell holds besides the design session: the file path, the unsaved flag and the
//! warnings from the last open.
//!
//! This module has no Tauri types, so it is tested like any other Rust. It holds no calculation,
//! validation or default logic: every answer comes from [`Session`].

use crate::run::{Outcome, RunControl, RunJob, RunStage};
use owd_format::design::bank_edit::BankEdit;
use owd_format::design::features::{BuildingFilters, FeatureInput};
use owd_format::design::sections::Stations;
use owd_format::design::{
    AlignMethod, DesignError, NoteKind, OpenNote, Role, Session, Stage, StageStatus,
};
use owd_format::sectioned::{DemFile, Terrain, TerrainRef};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

#[derive(Debug)]
pub struct AppState {
    session: Session,
    path: Option<PathBuf>,
    dirty: bool,
    /// Warnings from the last open: for example a DEM that is missing or has changed.
    warnings: Vec<String>,
    /// What opening a file from an older format changed, each note with its kind. The notes that
    /// ask the user to act are in `warnings` too; the rest are information.
    open_notes: Vec<OpenNote>,
    /// The DEM the document names, when the shell found it next to the document and it reads.
    dem: Option<TerrainRef>,
    /// The DEM file (its bytes in memory, or a file read by range: COG-1), for the identity
    /// check, and where it was read from.
    dem_src: Option<DemFile>,
    dem_file: Option<PathBuf>,
    /// The stage now running on a worker, if any.
    running: Option<(RunStage, Arc<RunControl>)>,
    /// The stations last drawn, with the key they were read under (option and volumes inputs).
    walk: Option<(String, Arc<Stations>)>,
    /// The design as it stood before each bank edit, newest last, for undo (spec 0012).
    bank_undo: Vec<Session>,
    /// What "Start from a river" keeps between its steps (spec 0012).
    reach: crate::reach::ReachMemo,
    /// The memory a terrain grid may take, in bytes, set on this machine (ticket C11b); `None`:
    /// the reader's default. Never written to the document.
    terrain_limit: Option<u64>,
    /// The terrain the runs have read, kept for the next run on the same DEM (spec 0034, part 3).
    /// Shared with the designs this shell opens after this one.
    kept: Arc<crate::kept::KeptTerrain>,
    /// The point the river flows towards, for the next bank import (ticket B2b); `None`: the
    /// banks' own direction. Recorded in the imported banks' provenance, not kept otherwise.
    downstream: Option<[f64; 2]>,
    /// The Rule Set files loaded in this shell, as text, for the life of the shell: every design
    /// opened later loads them too (ticket #491).
    rule_set_texts: Vec<String>,
    /// Where each feature file (BLD-1: buildings, points of interest, settlements; roads) was read from,
    /// so a save elsewhere says its path again from there. By [`FeatureInput`] order.
    feature_files: [Option<PathBuf>; 4],
    /// Each feature file as the map draws it (WGS84 GeoJSON text), made when it is loaded or
    /// attached. Never stored: the design holds only the reference.
    feature_maps: [Option<Arc<String>>; 4],
    /// Where the structures layer (spec 0030) was read from or written to, so a save elsewhere says
    /// its path again from there, and its models are found beside it.
    structures_file: Option<PathBuf>,
}

/// A feature file as the map draws it (WGS84 GeoJSON text).
fn feature_map(input: FeatureInput, bytes: &[u8]) -> Result<Arc<String>, String> {
    let text = owd_format::design::features::file_text(input, bytes).map_err(message)?;
    let v = owd_format::design::features::map_geojson(input, &text)?;
    Ok(Arc::new(v.to_string()))
}

/// How many bank edits can be undone.
const UNDO_LIMIT: usize = 50;

/// The memory of a sectioned DEM's cache of decoded blocks under the terrain limit `limit`
/// (`None`: the reader's default cache).
fn cache_budget(limit: Option<u64>) -> u64 {
    limit.unwrap_or(owd_format::sectioned::terrain::DEFAULT_CACHE_BYTES)
}

/// The terrain in `file`: in sections when it is a large tiled file (its cache within `limit`),
/// else whole, with `limit` as the most a whole grid may take (COG-1).
pub fn open_dem(
    file: &DemFile,
    limit: Option<u64>,
) -> Result<TerrainRef, owd_format::geotiff::GeoTiffError> {
    owd_format::sectioned::open_terrain(
        file.source().clone(),
        owd_format::sectioned::SECTIONED_FROM_BYTES,
        limit.unwrap_or_else(owd_format::geotiff::grid_limit),
        cache_budget(limit),
    )
}

/// The stations to fetch or make off the main thread.
pub struct WalkJob {
    session: Session,
    dem: Option<TerrainRef>,
    epsg: Option<u32>,
    option: String,
    key: String,
    cached: Option<Arc<Stations>>,
    /// Chainages whose nearest station must have its section profile.
    profiles_at: Vec<f64>,
}

/// The stations and the design they were read from, to draw from.
#[derive(Debug)]
pub struct Walked {
    pub session: Session,
    pub walk: Arc<Stations>,
    key: String,
}

impl WalkJob {
    /// Ask for the section profile of the station nearest each of `chainages` too.
    pub fn with_profiles_at(mut self, chainages: &[f64]) -> WalkJob {
        self.profiles_at = chainages.to_vec();
        self
    }

    /// The cached stations, or the volumes stage's stored ones through
    /// [`Session::section_stations`], the door the drawings use. The line is walked again on the
    /// DEM only when a station asked for has no stored profile. A refusal is the session's reason.
    pub fn run(self) -> Result<Walked, String> {
        let walk = match self.cached {
            Some(w) if w.profiles_at(&self.profiles_at) => w,
            _ => {
                let dem = self
                    .dem
                    .ok_or("the sections need the DEM the volumes were run on: it is missing or has changed")?;
                let sampler =
                    owd_format::design::terrain::dem_sampler(&dem, self.epsg).map_err(message)?;
                Arc::new(
                    self.session
                        .section_stations(&self.option, &self.profiles_at, Some(&sampler))
                        .map_err(message)?,
                )
            }
        };
        Ok(Walked {
            session: self.session,
            walk,
            key: self.key,
        })
    }
}

/// What the host writes after a structure is added (spec 0030): the layer file, and the model
/// copied into the project's `models/` folder. The design records the layer only when the host
/// says both were written ([`AppState::structure_written`]).
#[derive(Debug, Clone, PartialEq)]
pub struct StructureWrite {
    pub layer_file: PathBuf,
    pub layer_text: String,
    pub model: Option<(PathBuf, Vec<u8>)>,
}

/// `p` with each `name/..` and `.` taken out, by the names alone (no disk).
fn normal_path(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out: Vec<Component> = Vec::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir if matches!(out.last(), Some(Component::Normal(_))) => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out.iter().collect()
}

/// `target` from the folder `base` by the names alone, both normal and from the same root (two
/// absolute paths, or two from the same place). `None` when one still climbs, or their roots differ.
fn path_from(base: &Path, target: &Path) -> Option<String> {
    use std::path::Component;
    let (b, t) = (normal_path(base), normal_path(target));
    let climbs = |p: &Path| p.components().any(|c| c == Component::ParentDir);
    if climbs(&b) || climbs(&t) || b.has_root() != t.has_root() {
        return None;
    }
    let (bc, tc): (Vec<_>, Vec<_>) = (b.components().collect(), t.components().collect());
    let common = bc.iter().zip(&tc).take_while(|(x, y)| x == y).count();
    if b.has_root() && common == 0 {
        return None;
    }
    let mut parts: Vec<String> = vec!["..".to_string(); bc.len() - common];
    parts.extend(
        tc[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    Some(parts.join("/"))
}

/// `target` relative to the folder `base`, using `..` where it must climb. Both are made absolute
/// first, so the document stays portable when it is saved somewhere else.
fn relative_to(base: &Path, target: &Path) -> String {
    // A target that is not there (a DEM file the document names but that is missing) is resolved
    // by its folder, so its path stays relative instead of turning absolute on save.
    let resolved = std::fs::canonicalize(target).ok().or_else(|| {
        let folder = std::fs::canonicalize(target.parent()?).ok()?;
        Some(folder.join(target.file_name()?))
    });
    let (Ok(b), Some(t)) = (std::fs::canonicalize(base), resolved) else {
        // No disk to ask (the browser), or a folder that is not there: two relative paths are
        // compared by their names.
        return lexical_relative(base, target)
            .unwrap_or_else(|| target.to_string_lossy().replace('\\', "/"));
    };
    let (bc, tc): (Vec<_>, Vec<_>) = (b.components().collect(), t.components().collect());
    let common = bc.iter().zip(&tc).take_while(|(x, y)| x == y).count();
    let mut parts: Vec<String> = vec!["..".to_string(); bc.len() - common];
    parts.extend(
        tc[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    parts.join("/")
}

/// `target` from the folder `base`, by the names alone: both relative, from the same place. `None`
/// when either is absolute or climbs above that place.
fn lexical_relative(base: &Path, target: &Path) -> Option<String> {
    use std::path::Component;
    let names = |p: &Path| -> Option<Vec<String>> {
        let mut out: Vec<String> = Vec::new();
        for c in p.components() {
            match c {
                Component::CurDir => {}
                Component::ParentDir => {
                    out.pop()?;
                }
                Component::Normal(n) => out.push(n.to_string_lossy().into_owned()),
                Component::RootDir | Component::Prefix(_) => return None,
            }
        }
        Some(out)
    };
    let (b, t) = (names(base)?, names(target)?);
    let common = b.iter().zip(&t).take_while(|(x, y)| x == y).count();
    let mut parts: Vec<String> = vec!["..".to_string(); b.len() - common];
    parts.extend(t[common..].iter().cloned());
    Some(parts.join("/"))
}

/// A custom vessel from the form's fields: each a number or the text typed (empty for none). A
/// field that is not a number is refused by name; the vessel's own checks come after.
fn custom_from_fields(
    f: &Value,
) -> Result<owd_core::rules::custom::CustomVessel, owd_core::rules::custom::Refusal> {
    use owd_core::rules::custom::{CustomVessel, Formation, Refusal};
    let text = |k: &str| match &f[k] {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let not_a_number = |field: &'static str, t: &str| Refusal {
        field,
        message: format!("the custom vessel's {field} must be a number, not `{t}`"),
    };
    let optional = |field: &'static str| -> Result<Option<f64>, Refusal> {
        let t = text(field);
        if t.is_empty() {
            return Ok(None);
        }
        t.parse::<f64>()
            .map(Some)
            .map_err(|_| not_a_number(field, &t))
    };
    let required = |field: &'static str| -> Result<f64, Refusal> {
        optional(field)?.ok_or_else(|| Refusal {
            field,
            message: format!("the custom vessel needs its {field}"),
        })
    };
    let count = |field: &'static str| -> Result<Option<u32>, Refusal> {
        let t = text(field);
        if t.is_empty() {
            return Ok(None);
        }
        t.parse::<u32>()
            .map(Some)
            .map_err(|_| not_a_number(field, &t))
    };
    let formation = Formation::parse(&text("formation")).map_err(|e| Refusal {
        field: "formation",
        message: e.raw_message().to_string(),
    })?;
    let gb = text("gb_class");
    Ok(CustomVessel {
        name: text("name"),
        loa_m: required("loa_m")?,
        beam_m: required("beam_m")?,
        draught_m: required("draught_m")?,
        formation,
        n_abreast: count("n_abreast")?,
        n_in_line: count("n_in_line")?,
        gb_class: (!gb.is_empty()).then_some(gb),
        air_draught_m: optional("air_draught_m")?,
        deadweight_t: optional("deadweight_t")?,
    })
}

/// A refusal by size, with the way to raise the limit in the app.
fn with_limit_hint(mut m: String) -> String {
    if m.contains(owd_format::geotiff::TOO_LARGE) {
        m.push_str(". Raise the terrain memory limit in the app's settings");
    }
    m
}

fn message(e: DesignError) -> String {
    e.to_string()
}

impl AppState {
    /// A new channel design. `created` is today's date, `YYYY-MM-DD`, read by the shell.
    pub fn new_design(title: &str, created: &str) -> AppState {
        AppState {
            session: Session::new(title, created),
            path: None,
            dirty: false,
            warnings: Vec::new(),
            open_notes: Vec::new(),
            dem: None,
            dem_src: None,
            dem_file: None,
            running: None,
            walk: None,
            bank_undo: Vec::new(),
            reach: Default::default(),
            terrain_limit: None,
            kept: Arc::default(),
            rule_set_texts: Vec::new(),
            downstream: None,
            feature_files: Default::default(),
            feature_maps: Default::default(),
            structures_file: None,
        }
    }

    /// Open `.owd` text that was read from `path`. `dem_bytes` is the DEM file the document
    /// names, if the shell found it next to the document.
    /// A path with the old file extension is refused with a message to rename it (spec 0006).
    pub fn open(path: &Path, text: &str, dem_bytes: Option<&[u8]>) -> Result<AppState, String> {
        AppState::open_owned(path, text, dem_bytes.map(<[u8]>::to_vec))
    }

    /// [`AppState::open`] for a caller that owns the DEM file's bytes: they are kept as they are,
    /// not copied (a large DEM in the browser, where memory is short).
    pub fn open_owned(path: &Path, text: &str, dem: Option<Vec<u8>>) -> Result<AppState, String> {
        AppState::open_with_file(path, text, dem.map(DemFile::from_bytes))
    }

    /// [`AppState::open`] with the DEM as a file read by range (COG-1): a large tiled file is never
    /// read whole, only the blocks the stages and the map ask for.
    pub fn open_with_file(
        path: &Path,
        text: &str,
        dem: Option<DemFile>,
    ) -> Result<AppState, String> {
        let dem_bytes = dem.as_ref();
        owd_format::design::check_file_name(&path.to_string_lossy()).map_err(message)?;
        let mut session = Session::open(text).map_err(message)?;
        // A file from format 0.4 records no mouth: with no water level to tell, its DEM tells, when
        // it is the file whose hash was recorded.
        if session.old_mouth_pending() {
            let epsg = session.document()["project"]["crs"]["epsg"]
                .as_u64()
                .map(|c| c as u32);
            let dem = owd_format::design::stage_terrain(&session, dem_bytes)
                .ok()
                .and_then(|f| open_dem(f, None).ok());
            let sampler = dem
                .as_ref()
                .and_then(|d| owd_format::design::terrain::dem_sampler(d, epsg).ok());
            session.settle_old_mouth(
                sampler
                    .as_ref()
                    .map(|s| s as owd_format::types::TerrainSampler),
            );
        }
        // What opening changed (a file from an older format): the notes that ask the user to act
        // show as warnings, before the DEM's warning. The rest are information, shown apart.
        let open_notes = session.open_notes_by_kind().to_vec();
        let mut warnings: Vec<String> = open_notes
            .iter()
            .filter(|n| n.kind == NoteKind::Action)
            .map(|n| n.text.clone())
            .collect();
        warnings.extend(session.dem_warning(dem_bytes));
        // A feature file the design names is attached by the host after the open (BLD-1); until
        // then it shows as missing.
        for input in FeatureInput::ALL {
            warnings.extend(session.features_warning(input, None));
        }
        warnings.extend(session.structures_layer_warning(None));
        let dem_file = session
            .dem_path()
            .map(|rel| path.parent().unwrap_or(Path::new(".")).join(rel));
        let mut state = AppState {
            session,
            path: Some(path.to_path_buf()),
            dirty: false,
            warnings,
            open_notes,
            dem: dem_bytes.and_then(|f| open_dem(f, None).ok()),
            dem_src: dem,
            dem_file,
            running: None,
            walk: None,
            bank_undo: Vec::new(),
            reach: Default::default(),
            terrain_limit: None,
            kept: Arc::default(),
            rule_set_texts: Vec::new(),
            downstream: None,
            feature_files: Default::default(),
            feature_maps: Default::default(),
            structures_file: None,
        };
        // A layer named outside the project is never read: its warning says so, and the rest opens.
        if let Err(e) = state.structures_layer_place() {
            state.drop_structures_warnings();
            state.warnings.push(e);
        }
        Ok(state)
    }

    /// Open a design of a project folder (PROJ-1). `design` is the design file and `dem` the DEM
    /// the project names with its bytes, both by their paths from the project folder. The design
    /// records its DEM from its own folder (`../terrain/x.tif`), never the project folder itself.
    ///
    /// A design that records no DEM takes the project's, as Load does. A design that records the
    /// same DEM (by its hash) under another path is pointed at the project's, and is unsaved until
    /// the user saves it. A DEM whose hash differs gives the usual warning, and nothing is changed.
    /// The second value says what was changed, in words for the user.
    pub fn open_in_project(
        design: &Path,
        text: &str,
        dem: Option<(&Path, DemFile)>,
        date: &str,
    ) -> Result<(AppState, Option<String>), String> {
        let Some((dem_file, bytes)) = dem else {
            return Ok((AppState::open_owned(design, text, None)?, None));
        };
        if AppState::dem_path(text).is_none() {
            let mut state = AppState::open_owned(design, text, None)?;
            state.load_dem_file(dem_file, bytes, date)?;
            let note = format!(
                "The design did not name a DEM: it now names the project's, `{}`. Save to keep that.",
                state.session.dem_path().unwrap_or("?")
            );
            return Ok((state, Some(note)));
        }
        let mut state = AppState::open_with_file(design, text, Some(bytes))?;
        // The terrain rule's one reader says whether this is the file the design recorded.
        let same_file =
            owd_format::design::stage_terrain(&state.session, state.dem_src.as_ref()).is_ok();
        let mut note = None;
        if same_file {
            let before = state.session.dem_path().map(str::to_string);
            state.dem_file = Some(dem_file.to_path_buf());
            state.point_dem_from(design);
            let after = state.session.dem_path().map(str::to_string);
            if before != after {
                state.dirty = true;
                note = Some(format!(
                    "The design named its DEM as `{}`. In this project it is `{}`: Save to keep that, so the command line finds the DEM too.",
                    before.as_deref().unwrap_or("?"),
                    after.as_deref().unwrap_or("?")
                ));
            }
        }
        Ok((state, note))
    }

    /// The DEM path the document names, relative to the document, if any.
    pub fn dem_path(text: &str) -> Option<String> {
        let doc: Value = serde_json::from_str(text).ok()?;
        doc["inputs"]["dem"]["path"].as_str().map(str::to_string)
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// The draught as typed: empty is the vessel class's own; anything else must be a number. Whether
    /// the number is acceptable is the session's to say.
    pub fn parse_draught(text: &str) -> Result<Option<f64>, String> {
        let t = text.trim();
        if t.is_empty() {
            return Ok(None);
        }
        t.parse::<f64>()
            .map(Some)
            .map_err(|_| format!("the draught must be a number of metres, not `{t}`"))
    }

    /// Choose the Rule Sets (by id) and the set inputs (`(name, value)`), marked `typed`. With a
    /// vessel class chosen, the channel is sized at once; the stages after sizing that had results
    /// show as stale, and nothing else runs. A choice the session refuses leaves the design as it
    /// was.
    pub fn set_rule_sets(&mut self, ids: &[&str], inputs: &[(&str, &str)]) -> Result<(), String> {
        self.edit_sizing(|s| s.set_rule_sets(ids, inputs))
    }

    /// Choose a vessel class and a draught, and size the channel at once. As
    /// [`AppState::set_rule_sets`] otherwise.
    pub fn set_vessel(
        &mut self,
        vessel_standard_id: &str,
        draught_m: Option<f64>,
    ) -> Result<(), String> {
        self.edit_sizing(|s| s.set_vessel(vessel_standard_id, draught_m))
    }

    /// Check a custom vessel's fields as the form has them (spec 0015 T2): `{"refusal":
    /// {"field", "message"} | null, "warnings": [...]}`. Nothing changes.
    pub fn check_custom_vessel(&self, fields: &Value) -> Value {
        match custom_from_fields(fields) {
            Err(r) => json!({"refusal": {"field": r.field, "message": r.message}, "warnings": []}),
            Ok(v) => match v.refusal() {
                Some(r) => {
                    json!({"refusal": {"field": r.field, "message": r.message}, "warnings": []})
                }
                None => json!({"refusal": null, "warnings": v.warnings()}),
            },
        }
    }

    /// Choose a custom vessel from the form's fields, and size the channel at once. A refusal
    /// names its field and leaves the design as it was. As [`AppState::set_vessel`] otherwise.
    pub fn set_custom_vessel(&mut self, fields: &Value) -> Result<(), String> {
        let v = custom_from_fields(fields).map_err(|r| r.message)?;
        self.edit_sizing(|s| s.set_custom_vessel(&v).map(|_| ()))
    }

    /// Make a sizing choice, then size the channel when it has a vessel class. All or nothing.
    fn edit_sizing(
        &mut self,
        choose: impl FnOnce(&mut Session) -> Result<(), DesignError>,
    ) -> Result<(), String> {
        self.refuse_while_running()?;
        let before = self.session.clone();
        let outcome = choose(&mut self.session).and_then(|()| {
            let settings = &self.session.document()["stages"]["sizing"]["settings"];
            let has_vessel =
                !settings["vessel_standard_id"].is_null() || settings["custom_vessel"].is_object();
            if has_vessel {
                self.session.run_stage(Stage::Sizing)
            } else {
                Ok(())
            }
        });
        match outcome {
            Ok(()) => {
                self.dirty = true;
                Ok(())
            }
            Err(e) => {
                self.session = before;
                Err(message(e))
            }
        }
    }

    /// The constraint stretches of the volumes stage as GeoJSON lines in WGS84, for the map: each
    /// the part of its option's design line between the stretch's ends. From the session.
    pub fn stretches_geojson(&self) -> Result<Value, String> {
        let text = self
            .session
            .export_stretches_geojson(true, self.dem_src.as_ref())
            .map_err(message)?;
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }

    /// Run every stage that is due, in order, through the session's one loop, on the document's
    /// DEM when it is the file whose hash was recorded (as [`AppState::begin_run`] and `owd run`).
    /// Returns the names of the stages that ran.
    pub fn run_stale(&mut self) -> Result<Vec<&'static str>, String> {
        self.refuse_while_running()?;
        self.confirm_rule_sets()?;
        let dem = self.usable_dem();
        let sampler = match dem.as_deref() {
            Some(d) => Some(
                owd_format::design::terrain::dem_sampler(d, self.project_epsg())
                    .map_err(message)?,
            ),
            None => None,
        };
        let terrain: Option<owd_format::types::TerrainSampler> = sampler
            .as_ref()
            .map(|s| s as owd_format::types::TerrainSampler);
        let before = self.session.clone();
        match self.session.run_stale_with(terrain) {
            Ok(ran) => {
                if !ran.is_empty() {
                    self.dirty = true;
                }
                Ok(ran.into_iter().map(Stage::name).collect())
            }
            Err(e) => {
                self.session = before;
                Err(message(e))
            }
        }
    }

    /// Call `f` on the session and the document's DEM, when it is the file whose hash was recorded.
    fn on_terrain<R>(
        &mut self,
        f: impl FnOnce(&mut Session, Option<owd_format::types::TerrainSampler>) -> R,
    ) -> Result<R, String> {
        let dem = self.usable_dem();
        let sampler = match dem.as_deref() {
            Some(d) => Some(
                owd_format::design::terrain::dem_sampler(d, self.project_epsg())
                    .map_err(message)?,
            ),
            None => None,
        };
        let terrain: Option<owd_format::types::TerrainSampler> = sampler
            .as_ref()
            .map(|s| s as owd_format::types::TerrainSampler);
        Ok(f(&mut self.session, terrain))
    }

    /// Run the due stages of one option, by its id (or name), as `owd run --option` does. The
    /// active option does not change. A failure names the option and leaves the design as it was.
    /// Returns the names of the stages that ran.
    pub fn run_option(&mut self, option: &str) -> Result<Vec<&'static str>, String> {
        self.refuse_while_running()?;
        self.confirm_rule_sets()?;
        let r = self
            .on_terrain(|s, t| s.run_option_with(option, t))?
            .map_err(|f| f.to_string())?;
        if !r.ran.is_empty() {
            self.dirty = true;
        }
        Ok(r.ran.into_iter().map(Stage::name).collect())
    }

    /// Run all options: every option with a stage due, one after another, in file order, as `owd
    /// run` does. A failing option stops the run: the options before it keep what ran, and the
    /// error names it. Returns `[{id, name, ran}]`, one for each option that ran.
    pub fn run_all_options(&mut self) -> Result<Value, String> {
        self.refuse_while_running()?;
        self.confirm_rule_sets()?;
        let run = self.on_terrain(|s, t| s.run_options_with(t))?;
        if !run.ran.is_empty() {
            self.dirty = true;
        }
        if let Some(f) = run.failed {
            return Err(f.to_string());
        }
        Ok(Value::Array(
            run.ran
                .iter()
                .map(|r| {
                    let ran: Vec<&str> = r.ran.iter().map(|s| s.name()).collect();
                    json!({"id": r.id, "name": r.name, "ran": ran})
                })
                .collect(),
        ))
    }

    /// Make another option active, by its id (or name), as `owd option activate` does: the
    /// design's run view becomes that option's part. Nothing runs and no hash moves; the file
    /// records the active option, so the design has a change to save.
    pub fn activate_option(&mut self, option: &str) -> Result<(), String> {
        self.refuse_while_running()?;
        if option == self.session.active_option() {
            return Ok(());
        }
        self.session
            .activate_option(option)
            .map_err(|e| e.to_string())?;
        self.dirty = true;
        Ok(())
    }

    /// The option comparison table and the checks list, from the session.
    pub fn option_table(&self) -> Value {
        self.session.option_table(self.dem_src.as_ref())
    }

    /// The plan map's geometry in WGS84, from the session.
    pub fn map_geometry(&self) -> Result<Value, String> {
        self.session.map_geometry().map_err(message)
    }

    /// The weirs, the locks and the pools of the design, for the map (MAP-4): made now from the
    /// water level along the design line, never stored. An empty list when the design has no pools.
    pub fn map_structures(&self) -> Result<Value, String> {
        let list = self.session.map_structures().map_err(message)?;
        serde_json::to_value(list).map_err(|e| e.to_string())
    }

    /// What the pool water (the ground each pool floods) is made from. `None` with no pools.
    pub fn pool_water_input(
        &self,
    ) -> Result<Option<owd_format::design::structures::PoolWaterIn>, String> {
        self.session.pool_water_input().map_err(message)
    }

    /// The DEM, to draw the offline hillshade from. `None` when there is none to read.
    pub fn dem(&self) -> Option<TerrainRef> {
        self.dem.clone()
    }

    pub fn refuse_while_running(&self) -> Result<(), String> {
        match &self.running {
            Some((stage, _)) => Err(format!(
                "the {} stage is running: wait for it, or press Cancel",
                stage.name()
            )),
            None => Ok(()),
        }
    }

    /// A fetch rewrites the file on disk, so unsaved changes would be lost: refuse them.
    pub fn refuse_unsaved_fetch(&self) -> Result<(), String> {
        self.refuse_while_running()?;
        if self.dirty {
            Err("save the design first: fetching the DEM rewrites the file".into())
        } else {
            Ok(())
        }
    }

    /// Import vector inputs (GeoJSON text, already read by the shell). A refusal changes nothing.
    /// Each is marked `user` in the provenance, dated `date` (`YYYY-MM-DD`, read by the shell).
    pub fn load_inputs(&mut self, items: &[(Role, String)], date: &str) -> Result<(), String> {
        self.refuse_while_running()?;
        let list: Vec<(Role, &str)> = items.iter().map(|(r, t)| (*r, t.as_str())).collect();
        let done =
            crate::import::import_toward(&mut self.session, &list, None, date, self.downstream)
                .map_err(|e| e.to_string())?;
        // What the bank checks found shows with the other warnings; an earlier import's go.
        self.warnings.retain(|w| {
            !w.starts_with("the banks ") && !w.starts_with("the left bank and the right bank cross")
        });
        self.warnings.extend(done.report.warnings);
        self.bank_undo.clear();
        self.dirty = true;
        Ok(())
    }

    /// Import a bank dataset file (ticket B7): the banks, the river polygon and what the source says
    /// about them, through the one import. A refusal changes nothing.
    pub fn load_bank_dataset(&mut self, text: &str, date: &str) -> Result<(), String> {
        self.refuse_while_running()?;
        let done = crate::import::import_bank_dataset(&mut self.session, text, date)
            .map_err(|e| e.to_string())?;
        self.warnings.retain(|w| {
            !w.starts_with("the banks ") && !w.starts_with("the left bank and the right bank cross")
        });
        self.warnings.extend(done.report.warnings);
        self.bank_undo.clear();
        self.dirty = true;
        Ok(())
    }

    /// The bank dataset file of the design: the text of `owd export --banks FILE` (with `wgs84`,
    /// `--wgs84`).
    pub fn export_bank_dataset(&self, wgs84: bool) -> Result<String, String> {
        self.session
            .export_bank_dataset(wgs84)
            .map_err(|e| e.to_string())
    }

    /// Edit one bank (spec 0012): `side` is `left_bank` or `right_bank`. The input is marked
    /// `edited`, the river polygon and centreline are rebuilt, and every later stage is stale. A
    /// refusal (a crossing, a bad index) changes nothing.
    pub fn edit_bank(&mut self, side: Role, edit: BankEdit, date: &str) -> Result<(), String> {
        self.refuse_while_running()?;
        let before = self.session.clone();
        self.session.edit_bank(side, edit, date).map_err(|e| {
            self.session = before.clone();
            message(e)
        })?;
        self.bank_undo.push(before);
        if self.bank_undo.len() > UNDO_LIMIT {
            self.bank_undo.remove(0);
        }
        self.dirty = true;
        Ok(())
    }

    /// Undo the last bank edit. Refused when there is none.
    pub fn undo_bank_edit(&mut self) -> Result<(), String> {
        self.refuse_while_running()?;
        self.session = self
            .bank_undo
            .pop()
            .ok_or("there is no bank edit to undo")?;
        self.dirty = true;
        Ok(())
    }

    /// Reference a DEM file and keep it for the stages. A DEM the stages could not sample is
    /// refused, with the CRS named. It is marked `user` in the provenance, dated `date`.
    pub fn load_dem(&mut self, file: &Path, bytes: Vec<u8>, date: &str) -> Result<(), String> {
        self.load_dem_file(file, DemFile::from_bytes(bytes), date)
    }

    /// [`AppState::load_dem`] for a file read by range (COG-1): a large tiled file is opened in
    /// sections, so loading reads its directories and nothing more.
    pub fn load_dem_file(&mut self, file: &Path, bytes: DemFile, date: &str) -> Result<(), String> {
        self.refuse_while_running()?;
        let base = self.path.as_deref().and_then(Path::parent);
        let rel = match base {
            Some(b) => relative_to(b, file),
            None => file.to_string_lossy().into_owned(),
        };
        let name = file.display().to_string();
        let terrain = crate::import::Terrain {
            path: &rel,
            name: &name,
            file: &bytes,
            limit_bytes: self.terrain_limit,
        };
        let done = crate::import::import(&mut self.session, &[], Some(terrain), date)
            .map_err(|e| with_limit_hint(e.to_string()))?;
        self.dem = done.dem;
        self.dem_src = Some(bytes);
        self.dem_file = Some(file.to_path_buf());
        self.warnings.clear();
        // The warnings went; the information about the older format stays until the design is saved.
        self.open_notes.retain(|n| n.kind == NoteKind::Info);
        self.dirty = true;
        Ok(())
    }

    /// Set the memory a terrain grid may take on this machine, in bytes (`None`: the default). It
    /// is a setting of the machine, never written to the document. A terrain file the design names
    /// but that did not open under the old limit is read again under the new one.
    pub fn set_terrain_limit_bytes(&mut self, limit: Option<u64>) -> Result<(), String> {
        if limit == Some(0) {
            return Err("the terrain memory limit must be a positive number of bytes".into());
        }
        // The browser addresses 4 GiB at most.
        #[cfg(target_arch = "wasm32")]
        if let Some(l) = limit
            && l > u64::from(u32::MAX)
        {
            return Err(format!(
                "the terrain memory limit of {l} bytes is over what the browser can address \
                 ({} bytes, 4 GiB)",
                u32::MAX
            ));
        }
        // A sectioned DEM: the limit is the memory of its cache of decoded blocks, not the file.
        // Its blocks may share the kept terrain's memory: then this is its budget too.
        if let Some(sec) = self.dem.as_ref().and_then(|d| d.sectioned()) {
            sec.set_cache_budget(cache_budget(limit));
        }
        // The kept terrain was read under the old limit: it is read again under the new one.
        if limit != self.terrain_limit {
            self.kept.clear();
        }
        self.terrain_limit = limit;
        if self.dem.is_none()
            && let Some(file) = &self.dem_src
        {
            self.dem = open_dem(file, limit).ok();
        }
        Ok(())
    }

    /// The terrain memory limit set on this machine, in bytes; `None`: the default.
    pub fn terrain_limit_bytes(&self) -> Option<u64> {
        self.terrain_limit
    }

    /// Set the terrain memory limit from the app's field: a number of GiB, or empty for the
    /// default. Text that is not a positive number is refused by name.
    pub fn set_terrain_limit_gib_text(&mut self, text: &str) -> Result<(), String> {
        let t = text.trim();
        if t.is_empty() {
            return self.set_terrain_limit_bytes(None);
        }
        let gib = t
            .parse::<f64>()
            .ok()
            .filter(|g| g.is_finite() && *g > 0.0)
            .ok_or_else(|| {
                format!("the terrain memory limit must be a positive number of GiB, not `{t}`")
            })?;
        let bytes = (gib * f64::from(1u32 << 30)).ceil().max(1.0);
        self.set_terrain_limit_bytes(Some(bytes.min(u64::MAX as f64) as u64))
    }

    /// Set the point the river flows towards (longitude, latitude, WGS84) for the bank imports
    /// that follow, as `owd import --downstream` does; `None`: the banks' own direction. A point
    /// that is not a longitude and latitude is refused.
    pub fn set_downstream_point(&mut self, point: Option<[f64; 2]>) -> Result<(), String> {
        if let Some([lon, lat]) = point
            && !(lon.is_finite() && lat.is_finite() && lon.abs() <= 180.0 && lat.abs() <= 90.0)
        {
            return Err(format!(
                "the downstream point ({lon}, {lat}) is not a longitude and latitude"
            ));
        }
        self.downstream = point;
        Ok(())
    }

    /// Set the downstream point from the app's field: `LON,LAT`, or empty for none. Text that is
    /// not two numbers is refused by name.
    pub fn set_downstream_point_text(&mut self, text: &str) -> Result<(), String> {
        let t = text.trim();
        if t.is_empty() {
            return self.set_downstream_point(None);
        }
        let nums: Vec<f64> = t
            .split(',')
            .map(|p| p.trim().parse::<f64>())
            .collect::<Result<_, _>>()
            .map_err(|_| format!("the downstream point must be `LON,LAT`, not `{t}`"))?;
        match nums[..] {
            [lon, lat] => self.set_downstream_point(Some([lon, lat])),
            _ => Err(format!("the downstream point must be `LON,LAT`, not `{t}`")),
        }
    }

    /// The downstream point set for the next bank import, if any.
    pub fn downstream_point(&self) -> Option<[f64; 2]> {
        self.downstream
    }

    /// This state, keeping the machine settings of `old` (the terrain memory limit): for a shell
    /// that replaces its state when a file is opened or a new design begun.
    pub fn with_machine_settings_of(mut self, old: &AppState) -> AppState {
        let _ = self.set_terrain_limit_bytes(old.terrain_limit);
        // The terrain the old design's runs read stays kept: a design on the same DEM uses it.
        self.kept = old.kept.clone();
        // The Rule Set files loaded in this shell stay loaded. Each loaded once before, so a
        // refusal here can only be the same file again.
        for text in &old.rule_set_texts {
            if self.session.load_rule_set(text).is_ok() {
                self.rule_set_texts.push(text.clone());
            }
        }
        self
    }

    /// Load a Rule Set file's text for the life of this shell (the app's "Load Rule Set file",
    /// `owd --rule-set-file`): the design can select it at once, and every design opened later
    /// loads it too. Returns `id@version`. A refused file changes nothing.
    pub fn load_rule_set_text(&mut self, text: &str) -> Result<String, String> {
        self.refuse_while_running()?;
        let id = self.session.load_rule_set(text).map_err(message)?;
        if !self.rule_set_texts.iter().any(|t| t == text) {
            self.rule_set_texts.push(text.to_string());
        }
        Ok(id)
    }

    /// The Rule Sets, set inputs and vessel classes to choose from for sizing (ticket #499): the
    /// built-in sets, then each set loaded from a file in this shell, marked `"from_file": true`.
    pub fn sizing_choices(&self) -> Value {
        self.session.sizing_choices_for()
    }

    /// The Rule Sets the design was sized with, confirmed before a stage runs: a set that is not
    /// built in and not loaded, or a file that changed, is refused with what to give (ticket #491).
    pub(crate) fn confirm_rule_sets(&self) -> Result<(), String> {
        match self.session.rule_set_problem() {
            Some(e) => Err(message(e)),
            None => Ok(()),
        }
    }

    fn project_epsg(&self) -> Option<u32> {
        self.session.document()["project"]["crs"]["epsg"]
            .as_u64()
            .map(|c| c as u32)
    }

    /// Set settings of one alignment method (`rolling_circle`, `reroute`, `centreline`) in the
    /// design, as `owd align` does with its flags (`--use-water`). Nothing runs. A refusal changes
    /// nothing.
    pub fn set_alignment_settings(&mut self, method: &str, settings: &Value) -> Result<(), String> {
        self.refuse_while_running()?;
        let method = AlignMethod::from_name(method)
            .ok_or_else(|| format!("`{method}` is not an alignment method"))?;
        self.session
            .set_alignment_settings(method, settings)
            .map_err(message)?;
        self.dirty = true;
        Ok(())
    }

    /// Set optimise settings in the design (`length_weight`, the weights, ...), through the same
    /// reading as `owd optimise` and its flags (`--length-weight`). Nothing runs; a fresh optimise
    /// stage whose settings change goes stale. A refusal changes nothing.
    pub fn set_optimise_settings(&mut self, settings: &Value) -> Result<(), String> {
        self.refuse_while_running()?;
        self.session
            .set_optimise_settings(settings)
            .map_err(message)?;
        self.dirty = true;
        Ok(())
    }

    /// Set refine settings in the design (spec 0034): the switch, `enabled`, and the window
    /// settings, as `owd refine` and `owd refine --off` do. Nothing runs; a fresh refine stage whose
    /// window settings change goes stale, and the switch moves the volumes between the two lines.
    /// A refusal changes nothing.
    pub fn set_refine_settings(&mut self, settings: &Value) -> Result<(), String> {
        self.refuse_while_running()?;
        self.session
            .set_refine_settings(settings)
            .map_err(message)?;
        self.dirty = true;
        Ok(())
    }

    /// The stages the app's Run steps through, in order (one run loop): the session's, with the
    /// refine stage before the volumes while it is switched on and not fresh (spec 0034). The
    /// session runs it inside the volumes; the app runs it on its own, so step 4b shows it running.
    /// It is listed only once the optimise stage it starts from is fresh or due before it.
    fn due_names(&self) -> Vec<&'static str> {
        let stages = self.session.due_stages();
        let optimise_ready = stages.contains(&Stage::Optimise)
            || self.session.stage_status(Stage::Optimise) == StageStatus::Fresh;
        let mut out = Vec::new();
        for s in stages {
            if s == Stage::Volumes && optimise_ready && self.session.refine_due() {
                out.push(RunStage::Refine.name());
            }
            out.push(s.name());
        }
        out
    }

    /// Set the run inputs from the app's fields (spec 0017, ticket 11): the objective
    /// (`SENSE:MEASURE`, empty for none), the limits (one `MEASURE<=VALUE` a line, empty for none)
    /// and the target level (empty for none), through `Session::edit_run_inputs`, as `owd
    /// run-inputs` does. The app sends all three, so each replaces what is stored. No stage goes
    /// stale. A refusal changes nothing.
    pub fn set_run_inputs(
        &mut self,
        objective: &str,
        limits: &str,
        target_level: &str,
    ) -> Result<(), String> {
        self.refuse_while_running()?;
        let limits: Vec<String> = limits
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect();
        self.session
            .edit_run_inputs(&owd_format::design::run_inputs::RunInputsEdit {
                objective: Some(objective),
                limits: Some(&limits),
                target_level: Some(target_level),
            })
            .map_err(message)?;
        self.dirty = true;
        Ok(())
    }

    /// Set the no-go areas (spec 0017, ticket 13) from GeoJSON text, as `owd constraints --no-go`
    /// reads it, through `Session::set_constraints`. Empty text removes them. The stages that read
    /// them go stale. A refusal changes nothing.
    pub fn set_no_go(&mut self, geojson: &str) -> Result<(), String> {
        use owd_format::design::constraints::{ConstraintsEdit, no_go_from_geojson};
        self.refuse_while_running()?;
        let areas = if geojson.trim().is_empty() {
            Vec::new()
        } else {
            let v: Value = serde_json::from_str(geojson)
                .map_err(|e| format!("the no-go areas are not JSON: {e}"))?;
            no_go_from_geojson(&v).map_err(|e| format!("{}: {}", e.code, e.message))?
        };
        self.session
            .set_constraints(ConstraintsEdit {
                no_go: Some(areas),
                multiplier: None,
            })
            .map_err(message)?;
        self.dirty = true;
        Ok(())
    }

    /// Set the cut-rate multiplier raster (spec 0017, ticket 13) from a GeoTIFF the user picked,
    /// as `owd constraints --multiplier` does, through `Session::set_constraints`: recorded by its
    /// path (relative to the design's folder), hash, CRS and nodata, and attached. A refusal changes
    /// nothing.
    pub fn set_cut_rate_multiplier(&mut self, file: &Path, bytes: Vec<u8>) -> Result<(), String> {
        use owd_format::design::constraints::{ConstraintsEdit, MultiplierFile};
        self.refuse_while_running()?;
        let rel = match self.path.as_deref().and_then(Path::parent) {
            Some(b) => relative_to(b, file),
            None => file
                .file_name()
                .map_or_else(|| file.to_string_lossy(), |n| n.to_string_lossy())
                .into_owned(),
        };
        self.session
            .set_constraints(ConstraintsEdit {
                no_go: None,
                multiplier: Some(Some(MultiplierFile {
                    path: &rel,
                    bytes: &bytes,
                })),
            })
            .map_err(message)?;
        self.dirty = true;
        Ok(())
    }

    /// Remove the cut-rate multiplier raster (spec 0017, ticket 13).
    pub fn clear_cut_rate_multiplier(&mut self) -> Result<(), String> {
        use owd_format::design::constraints::ConstraintsEdit;
        self.refuse_while_running()?;
        self.session
            .set_constraints(ConstraintsEdit {
                no_go: None,
                multiplier: Some(None),
            })
            .map_err(message)?;
        self.dirty = true;
        Ok(())
    }

    /// State the river mouth from the app's field: `downstream` or `LON,LAT`, as `owd import
    /// --mouth` reads it, through the same shell call. The river inputs are turned to run from the
    /// mouth when it is at their far end, and the stages that read them go stale. A refusal (no
    /// river yet, or `downstream` with neither a water level nor a DEM to say which end is lower)
    /// changes nothing.
    pub fn set_mouth(&mut self, text: &str) -> Result<(), String> {
        self.refuse_while_running()?;
        let dem = self.usable_dem();
        let sampler = match dem.as_deref() {
            Some(d) => Some(
                owd_format::design::terrain::dem_sampler(d, self.project_epsg())
                    .map_err(message)?,
            ),
            None => None,
        };
        crate::import::set_mouth(
            &mut self.session,
            text,
            sampler
                .as_ref()
                .map(|s| s as owd_format::types::TerrainSampler),
        )
        .map_err(message)?;
        self.dirty = true;
        Ok(())
    }

    /// Rename the study (spec 0019). The title is no stage's input, so nothing goes stale. An empty
    /// title is refused and changes nothing.
    pub fn set_title(&mut self, title: &str) -> Result<(), String> {
        self.refuse_while_running()?;
        self.session.set_title(title).map_err(message)?;
        self.dirty = true;
        Ok(())
    }

    /// Set the water level from a pool table: the text of `owd import --water-pools FILE`, read by
    /// the session's one reader. A refusal changes nothing.
    pub fn set_water_pools(&mut self, table: &str) -> Result<(), String> {
        self.refuse_while_running()?;
        let before = self.session.clone();
        match self.session.set_water_pools_text(table) {
            Ok(()) => {
                self.dirty = true;
                Ok(())
            }
            Err(e) => {
                self.session = before;
                Err(message(e))
            }
        }
    }

    /// Set the water level: a level at the river's start, and optionally a fall per metre of
    /// river. A refusal changes nothing.
    pub fn set_water(&mut self, level_m: f64, fall_per_m: Option<f64>) -> Result<(), String> {
        self.refuse_while_running()?;
        let before = self.session.clone();
        let done = match fall_per_m {
            Some(f) => self.session.set_water_fall(level_m, f),
            None => self.session.set_water_profile(&[[0.0, level_m]]),
        };
        match done {
            Ok(()) => {
                self.dirty = true;
                Ok(())
            }
            Err(e) => {
                self.session = before;
                Err(message(e))
            }
        }
    }

    /// Set the water level from the level and the fall per metre as typed: the one reader of that
    /// text, for the desktop app and the web build. Each text is trimmed; an empty level is refused,
    /// an empty fall means no fall. Then as [`AppState::set_water`]; a refusal changes nothing.
    pub fn set_water_text(&mut self, level: &str, fall: &str) -> Result<(), String> {
        let num = |t: &str, what: &str| -> Result<Option<f64>, String> {
            let t = t.trim();
            if t.is_empty() {
                return Ok(None);
            }
            t.parse::<f64>()
                .map(Some)
                .map_err(|_| format!("the {what} must be a number, not `{t}`"))
        };
        let level = num(level, "water level")?.ok_or("give a water level in metres")?;
        let fall = num(fall, "fall per metre")?;
        self.set_water(level, fall)
    }

    /// The DEM, only when it is the file whose hash the design recorded: the terrain rule
    /// ([`owd_format::design::stage_terrain`]) says whether to use the DEM the shell holds.
    fn usable_dem(&self) -> Option<TerrainRef> {
        let bytes = self.dem_src.as_ref();
        owd_format::design::stage_terrain(&self.session, bytes)
            .ok()
            .and(self.dem.clone())
    }

    /// A text that changes when the channel drawn on the map may have changed (MAP-5): the design
    /// line, what the volumes depend on, and whether the DEM the volumes read is held.
    pub fn channel_key(&self) -> String {
        format!(
            "{}|{:?}",
            self.session.channel_key(),
            self.usable_dem().map(|d| Arc::as_ptr(&d))
        )
    }

    /// The channel of the design line for the map (MAP-5): its edges as lines and polygons, and
    /// the cut as a surface over the DEM when the volumes are fresh and the DEM they read is
    /// held. Derived now; nothing is written to the design. A refusal is the session's reason
    /// (no design line, no sizing or no water level yet).
    pub fn channel(
        &self,
    ) -> Result<
        (
            owd_format::design::channel::ChannelGeometry,
            Option<owd_format::design::channel::CutSurface>,
        ),
        String,
    > {
        let dem = self.usable_dem();
        let sampler = match dem.as_deref() {
            Some(d) => owd_format::design::terrain::dem_sampler(d, self.project_epsg()).ok(),
            None => None,
        };
        let terrain: Option<owd_format::types::TerrainSampler> = sampler
            .as_ref()
            .map(|s| s as owd_format::types::TerrainSampler);
        let channel = self.session.channel(terrain).map_err(message)?;
        let geometry = self.session.channel_geometry(&channel).map_err(message)?;
        let cut = match (dem.as_deref(), terrain) {
            (Some(d), Some(_)) => self.session.cut_surface(&channel, d).map_err(message)?,
            _ => None,
        };
        Ok((geometry, cut))
    }

    /// Get ready to draw the sections of an option: the cached walk if the design has not changed
    /// since, else a job that makes it.
    pub fn begin_walk(&self, option: &str) -> WalkJob {
        let key = format!(
            "{option}|{}",
            self.session.document()["stages"]["volumes"]["depends_on"]
        );
        // A kept walk holds only while the volumes are fresh on this design: a stale one has no walk to draw.
        let fresh = self.session.stage_status(Stage::Volumes) == StageStatus::Fresh;
        let cached = self
            .walk
            .as_ref()
            .filter(|(k, _)| fresh && *k == key)
            .map(|(_, w)| w.clone());
        WalkJob {
            session: self.session.clone(),
            dem: self.usable_dem(),
            epsg: self.project_epsg(),
            option: option.to_string(),
            key,
            cached,
            profiles_at: Vec::new(),
        }
    }

    /// Keep a walk made off-thread for the next draw.
    pub fn keep_walk(&mut self, walked: &Walked) {
        self.walk = Some((walked.key.clone(), walked.walk.clone()));
    }

    /// Begin running a stage: a job over a copy of the design. The design itself changes only when
    /// [`AppState::finish_run`] gets a finished stage.
    pub fn begin_run(
        &mut self,
        stage: &str,
        method: Option<&str>,
    ) -> Result<(RunJob, Arc<RunControl>), String> {
        self.refuse_while_running()?;
        self.confirm_rule_sets()?;
        let stage =
            RunStage::from_name(stage).ok_or_else(|| format!("`{stage}` is not a stage"))?;
        let method = match method {
            Some(m) => Some(
                AlignMethod::from_name(m)
                    .ok_or_else(|| format!("`{m}` is not an alignment method"))?,
            ),
            None => None,
        };
        // The DEM is used only when it is the file whose hash was recorded.
        let dem = self.usable_dem();
        let kept = dem.as_ref().and_then(|d| {
            self.kept.set_budget(self.kept_budget(d));
            if let Some(sec) = d.sectioned() {
                self.kept.take_in(sec);
            }
            let of = crate::kept::Fingerprint::of(
                &self.session.document()["inputs"]["dem"],
                self.project_epsg(),
            )?;
            Some((self.kept.clone(), of))
        });
        let control = Arc::new(RunControl::default());
        self.running = Some((stage, control.clone()));
        let job = RunJob {
            session: self.session.clone(),
            stage,
            method,
            dem,
            project_epsg: self.project_epsg(),
            control: control.clone(),
            kept,
        };
        Ok((job, control))
    }

    /// The memory the kept terrain may take with the DEM `dem`. A whole DEM: the terrain memory
    /// limit, less its grid. A sectioned DEM: the limit its blocks keep to, which they share with
    /// the kept heights ([`crate::kept::KeptTerrain::take_in`]).
    fn kept_budget(&self, dem: &TerrainRef) -> u64 {
        if dem.sectioned().is_some() {
            return cache_budget(self.terrain_limit);
        }
        let limit = self
            .terrain_limit
            .unwrap_or_else(owd_format::geotiff::grid_limit);
        limit.saturating_sub(8 * dem.width() as u64 * dem.height() as u64)
    }

    /// The kept terrain this shell's runs share (spec 0034, part 3).
    pub fn kept_terrain(&self) -> &crate::kept::KeptTerrain {
        &self.kept
    }

    /// Ask the running stage to stop. `false` when nothing runs.
    pub fn cancel_run(&self) -> bool {
        match &self.running {
            Some((_, c)) => {
                c.cancel.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// Take the end of a run. A finished stage replaces the design; a cancelled or failed one
    /// leaves it as it was. Returns the outcome's name, or the failure's reason.
    pub fn finish_run(&mut self, outcome: Outcome) -> Result<&'static str, String> {
        self.running = None;
        match outcome {
            Outcome::Done(session) => {
                self.session = *session;
                self.dirty = true;
                Ok("done")
            }
            Outcome::Cancelled => Ok("cancelled"),
            Outcome::Failed(reason) => Err(reason),
        }
    }

    /// The design line options as GeoJSON in longitude and latitude, from the session: the screening
    /// label, the checks and any failed check ride in the file. The same text as `owd export
    /// --geojson --wgs84` on the saved file.
    pub fn export_geojson(&self) -> Result<String, String> {
        self.session
            .export_geojson(true, self.dem_src.as_ref())
            .map_err(message)
    }

    /// The channel limits as GeoJSON in longitude and latitude. The same text as
    /// `owd export --geojson --limits --wgs84` on the saved file.
    pub fn export_limits_geojson(&self) -> Result<String, String> {
        self.session.export_limits_geojson(true).map_err(message)
    }

    /// The inputs of the drawing sheets of an option, by its id or name (spec 0004, ticket 8; spec
    /// 0033), to run off the lock.
    pub fn sheets_job(&self, option: &str) -> crate::sheets::SheetsJob {
        crate::sheets::SheetsJob::new(self.session.to_text(), self.dem_src.clone(), option)
    }

    /// The inputs of the reports of the design (spec 0014, ticket 6), to run off the lock. `option`
    /// is the option, by its id or name (none: the preferred one, else the active one, as `owd
    /// report`).
    pub fn report_job(
        &self,
        option: Option<&str>,
        ask: crate::report::ReportAsk,
    ) -> crate::report::ReportJob {
        crate::report::ReportJob::new(self.session.to_text(), self.dem_src.clone(), option, ask)
            .with_extras(owd_report::Extras {
                building_conflicts: self.building_conflicts(),
            })
    }

    /// The quantity table as CSV, from the session. The same text as `owd export --csv`.
    pub fn export_csv(&self) -> String {
        self.session.export_csv(self.dem_src.as_ref())
    }

    /// The DEM path is stored relative to the document: say it again from the folder `path` is in.
    /// Only the path changes; the DEM's hash stays, so no stage goes stale. The feature files too.
    fn point_dem_from(&mut self, path: &Path) {
        if let Some(file) = &self.dem_file {
            let rel = relative_to(path.parent().unwrap_or(Path::new(".")), file);
            self.session.set_dem_path(&rel);
        }
        for input in FeatureInput::ALL {
            if let Some(file) = &self.feature_files[input as usize] {
                let rel = relative_to(path.parent().unwrap_or(Path::new(".")), file);
                self.session.set_features_path(input, &rel);
            }
        }
        if let Some(file) = &self.structures_file {
            let rel = relative_to(path.parent().unwrap_or(Path::new(".")), file);
            self.session.set_structures_layer_path(&rel);
        }
    }

    /// Reference a feature file (BLD-1) and keep its features: `file` is where it was read from
    /// (from the project folder in the browser), its path recorded from the design's folder. A
    /// refusal changes nothing.
    pub fn load_features(
        &mut self,
        input: FeatureInput,
        file: &Path,
        bytes: &[u8],
    ) -> Result<(), String> {
        self.refuse_while_running()?;
        let base = self.path.as_deref().and_then(Path::parent);
        let rel = match base {
            Some(b) => relative_to(b, file),
            None => file.to_string_lossy().into_owned(),
        };
        let mut s = self.session.clone();
        s.set_features(input, &rel, bytes).map_err(message)?;
        let map = feature_map(input, bytes)?;
        self.session = s;
        self.feature_maps[input as usize] = Some(map);
        self.feature_files[input as usize] = Some(file.to_path_buf());
        self.drop_feature_warnings(input);
        self.dirty = true;
        Ok(())
    }

    /// Attach the feature file the design names, found by the host at its recorded path (or at
    /// `file`, the project's path for it). A file that is not the one recorded is refused, and its
    /// warning stays.
    pub fn attach_features(
        &mut self,
        input: FeatureInput,
        file: Option<&Path>,
        bytes: &[u8],
    ) -> Result<(), String> {
        match self.session.attach_features(input, bytes) {
            Ok(()) => {
                self.feature_maps[input as usize] = Some(feature_map(input, bytes)?);
                if let Some(f) = file {
                    self.feature_files[input as usize] = Some(f.to_path_buf());
                }
                self.drop_feature_warnings(input);
                Ok(())
            }
            Err(e) => {
                self.drop_feature_warnings(input);
                self.warnings
                    .extend(self.session.features_warning(input, Some(bytes)));
                Err(message(e))
            }
        }
    }

    /// Remove a feature input from the design.
    pub fn clear_features(&mut self, input: FeatureInput) -> Result<(), String> {
        self.refuse_while_running()?;
        if self.session.feature_record(input).is_none() {
            return Ok(());
        }
        self.session.clear_features(input);
        self.feature_files[input as usize] = None;
        self.feature_maps[input as usize] = None;
        self.drop_feature_warnings(input);
        self.dirty = true;
        Ok(())
    }

    /// The project folder of the design: the folder of a design at the top level, the parent of a
    /// design in the project's `design/` folder. In the browser the paths are from the project
    /// folder, so this is the empty path. `None` with no design path.
    pub fn project_dir(&self) -> Option<PathBuf> {
        let folder = self.path.as_deref()?.parent().unwrap_or(Path::new(""));
        // The standard folder for designs (`owd_format::project::FOLDERS`).
        if folder.file_name() == Some(std::ffi::OsStr::new("design")) {
            return Some(folder.parent().unwrap_or(Path::new("")).to_path_buf());
        }
        Some(folder.to_path_buf())
    }

    /// Whether `file` stays inside the project folder. Paths from the project folder (the
    /// browser's) must not climb out of it; a path on disk must be under [`AppState::project_dir`].
    /// With no design path there is no project to leave.
    fn in_project(&self, file: &Path) -> bool {
        use std::path::Component;
        let Some(design) = self.path.as_deref() else {
            return true;
        };
        let file = normal_path(file);
        if file.components().any(|c| c == Component::ParentDir) {
            return false;
        }
        if design.is_relative() {
            return file.is_relative();
        }
        self.project_dir()
            .is_some_and(|p| file.starts_with(normal_path(&p)))
    }

    /// Where the structures layer is: the file it was read from or written to, else the design's
    /// folder joined to the path the design records, else (no layer yet) where the first structure
    /// added starts one, `structures/structures.geojson` in the project folder. `None` with no
    /// design path and no layer. A layer outside the project folder is refused, in words to show.
    pub fn structures_layer_place(&self) -> Result<Option<PathBuf>, String> {
        use owd_format::design::structures_layer::DEFAULT_PATH;
        let file = match (&self.structures_file, self.path.as_deref()) {
            (Some(f), _) => f.clone(),
            (None, None) => return Ok(None),
            (None, Some(design)) => match self.session.structures_layer_path() {
                Some(rel) => normal_path(&design.parent().unwrap_or(Path::new("")).join(rel)),
                None => self.project_dir().unwrap_or_default().join(DEFAULT_PATH),
            },
        };
        if self.in_project(&file) {
            return Ok(Some(file));
        }
        let named = self
            .session
            .structures_layer_path()
            .map_or_else(|| file.to_string_lossy().into_owned(), str::to_string);
        Err(format!(
            "the structures layer `{named}` is outside the project folder: OWD reads and writes \
             the layer only inside the project, in its structures/ folder. Load a layer from there"
        ))
    }

    /// Where the structures layer is ([`AppState::structures_layer_place`]); `None` too for a layer
    /// outside the project folder, which is never read or written.
    pub fn structures_layer_file(&self) -> Option<PathBuf> {
        self.structures_layer_place().ok().flatten()
    }

    /// The file of a model the layer names (`path` from the layer file's folder). `None` for a
    /// model outside the project folder, which is never read.
    pub fn structures_model_file(&self, path: &str) -> Option<PathBuf> {
        let layer = self.structures_layer_file()?;
        let file = normal_path(&layer.parent().unwrap_or(Path::new("")).join(path));
        self.in_project(&file).then_some(file)
    }

    /// Each model the attached layer names (its path as written) and its file.
    pub fn structures_model_files(&self) -> Vec<(String, PathBuf)> {
        let Some(l) = self.session.structures_layer() else {
            return Vec::new();
        };
        l.structures
            .iter()
            .filter_map(|st| st.model.as_ref())
            .filter_map(|m| Some((m.path.clone(), self.structures_model_file(&m.path)?)))
            .collect()
    }

    /// Refuse a layer at `file` that names a model outside the project folder.
    fn check_structure_models(
        &self,
        layer: &owd_format::design::structures_layer::Layer,
        file: &Path,
    ) -> Result<(), String> {
        let folder = file.parent().unwrap_or(Path::new(""));
        for m in layer.structures.iter().filter_map(|st| st.model.as_ref()) {
            if !self.in_project(&folder.join(&m.path)) {
                return Err(format!(
                    "the structures layer names the model `{}`, outside the project folder: keep \
                     each model in the project's models/ folder",
                    m.path
                ));
            }
        }
        Ok(())
    }

    fn drop_structures_warnings(&mut self) {
        let Some(path) = self.session.structures_layer_path().map(str::to_string) else {
            return;
        };
        let tag = format!("`{path}`");
        self.warnings.retain(|w| !w.contains(&tag));
    }

    /// Reference the structures layer `file` (spec 0030), read and checked against the standard. A
    /// refusal changes nothing. No step goes stale.
    pub fn load_structures_layer(&mut self, file: &Path, bytes: &[u8]) -> Result<(), String> {
        self.refuse_while_running()?;
        let base = self.path.as_deref().and_then(Path::parent);
        let rel = match base {
            Some(b) => relative_to(b, file),
            None => file.to_string_lossy().into_owned(),
        };
        if !self.in_project(file) {
            return Err(format!(
                "the structures layer `{}` is outside the project folder: load a layer from inside \
                 the project",
                file.to_string_lossy()
            ));
        }
        let mut s = self.session.clone();
        s.set_structures_layer(&rel, bytes).map_err(message)?;
        self.check_structure_models(s.structures_layer().expect("just set"), file)?;
        self.drop_structures_warnings();
        self.session = s;
        self.structures_file = Some(file.to_path_buf());
        self.dirty = true;
        Ok(())
    }

    /// Attach the structures layer the design names, found by the host (at `file`). A layer edited
    /// since the design last saw it is read too: the design says "the structures changed" and must
    /// be saved to keep the new hash. A file that breaks the standard is refused.
    pub fn attach_structures_layer(
        &mut self,
        file: Option<&Path>,
        bytes: &[u8],
    ) -> Result<(), String> {
        let place = match file {
            Some(f) if self.in_project(f) => f.to_path_buf(),
            Some(f) => {
                return Err(format!(
                    "the structures layer `{}` is outside the project folder: OWD does not read it",
                    f.to_string_lossy()
                ));
            }
            None => self.structures_layer_place()?.unwrap_or_default(),
        };
        let mut s = self.session.clone();
        let note = s.attach_structures_layer(bytes).map_err(message)?;
        self.check_structure_models(s.structures_layer().expect("just attached"), &place)?;
        self.drop_structures_warnings();
        self.session = s;
        if let Some(f) = file {
            self.structures_file = Some(f.to_path_buf());
        }
        if let Some(n) = note {
            self.open_notes
                .retain(|o| !o.text.starts_with("The structures changed"));
            self.open_notes.push(OpenNote::info(n));
            self.dirty = true;
        }
        Ok(())
    }

    /// Remove the structures layer from the design (the file stays where it is).
    pub fn clear_structures_layer(&mut self) -> Result<(), String> {
        self.refuse_while_running()?;
        if self.session.structures_layer_record().is_none() {
            return Ok(());
        }
        self.drop_structures_warnings();
        self.session.clear_structures_layer();
        self.structures_file = None;
        self.dirty = true;
        Ok(())
    }

    /// Add a structure (spec 0030): `structure` is a GeoJSON Feature to the standard, positions in
    /// WGS84. With a model (`model`: its file name and bytes), the model goes into the project's
    /// `models/` folder, and the structure names it from the layer's folder. Returns what the host
    /// must write; nothing changes until the host says it wrote both
    /// ([`AppState::structure_written`]). A layer or a model outside the project folder is refused.
    pub fn add_structure(
        &self,
        structure: &Value,
        model: Option<(&str, &[u8])>,
    ) -> Result<StructureWrite, String> {
        use owd_format::design::structures_layer::{MODELS, read_layer};
        self.refuse_while_running()?;
        let layer_file = self.structures_layer_place()?.ok_or(
            "save the design first: the structures layer is written in the project's structures/ \
             folder",
        )?;
        let mut f = structure.clone();
        let mut model_file = None;
        if let Some((name, bytes)) = model {
            let name = Path::new(name)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .ok_or("the model has no file name")?;
            let lower = name.to_ascii_lowercase();
            if !(lower.ends_with(".glb") || lower.ends_with(".gltf")) {
                return Err(format!(
                    "the model `{name}` is not a glTF file: give a .glb or a .gltf"
                ));
            }
            let models = self
                .project_dir()
                .ok_or(
                    "save the design first: the model is written in the project's models/ folder",
                )?
                .join(MODELS);
            let sha256 = owd_format::design::hash::sha256_hex(bytes);
            let file = self.free_model_file(&models, &name, &sha256, &layer_file);
            let rel = path_from(layer_file.parent().unwrap_or(Path::new("")), &file)
                .ok_or("the model's path from the structures layer cannot be said")?;
            let props = f["properties"]
                .as_object_mut()
                .ok_or("a structure needs its properties")?;
            let mut m = props.get("model").cloned().unwrap_or_else(|| json!({}));
            m["path"] = json!(rel);
            m["sha256"] = json!(sha256);
            props.insert("model".into(), m);
            model_file = Some((normal_path(&file), bytes.to_vec()));
        }
        let layer_text = self.session.layer_text_with(&f).map_err(message)?;
        let layer = read_layer(&layer_text)?;
        self.check_structure_models(&layer, &layer_file)?;
        Ok(StructureWrite {
            layer_file,
            layer_text,
            model: model_file,
        })
    }

    /// The file in `models` for a model named `name` with the hash `sha256`: `name` itself, unless
    /// another structure's model is there with other bytes; then the first free `name-2`,
    /// `name-3`, …, so no structure's recorded hash is broken. A model with the same bytes keeps
    /// its file.
    fn free_model_file(
        &self,
        models: &Path,
        name: &str,
        sha256: &str,
        layer_file: &Path,
    ) -> PathBuf {
        let folder = layer_file.parent().unwrap_or(Path::new(""));
        // Each model file the layer names, and the hash it records (`None`: none recorded).
        let taken: Vec<(PathBuf, Option<&str>)> = self
            .session
            .structures_layer()
            .into_iter()
            .flat_map(|l| l.structures.iter())
            .filter_map(|st| {
                let m = st.model.as_ref()?;
                let hash = st.props.get("model").and_then(|v| v["sha256"].as_str());
                Some((normal_path(&folder.join(&m.path)), hash))
            })
            .collect();
        let (stem, ext) = match name.rfind('.') {
            Some(i) if i > 0 => name.split_at(i),
            _ => (name, ""),
        };
        (1..)
            .map(|n| {
                let candidate = if n == 1 {
                    name.to_string()
                } else {
                    format!("{stem}-{n}{ext}")
                };
                normal_path(&models.join(candidate))
            })
            .find(|file| {
                taken
                    .iter()
                    .filter(|(f, _)| f == file)
                    .all(|(_, hash)| *hash == Some(sha256))
            })
            .expect("a free name")
    }

    /// The host wrote what [`AppState::add_structure`] returned: the design records the new layer.
    /// Not refused while a stage runs: the file is written, so the design must follow it, and no
    /// stage reads the layer. A layer outside the project folder, or one that names a model
    /// outside it, is refused, as [`AppState::add_structure`] refuses it.
    pub fn structure_written(&mut self, w: &StructureWrite) -> Result<(), String> {
        if !self.in_project(&w.layer_file) {
            return Err(format!(
                "the structures layer `{}` is outside the project folder: OWD writes the layer \
                 only inside the project, in its structures/ folder",
                w.layer_file.to_string_lossy()
            ));
        }
        let base = self.path.as_deref().and_then(Path::parent);
        let rel = match base {
            Some(b) => relative_to(b, &w.layer_file),
            None => w.layer_file.to_string_lossy().into_owned(),
        };
        let mut s = self.session.clone();
        s.set_structures_layer(&rel, w.layer_text.as_bytes())
            .map_err(message)?;
        self.check_structure_models(s.structures_layer().expect("just set"), &w.layer_file)?;
        self.drop_structures_warnings();
        self.session = s;
        self.structures_file = Some(w.layer_file.clone());
        self.dirty = true;
        Ok(())
    }

    /// Set the building filters (confidence, area, distance from the cut).
    pub fn set_building_filters(&mut self, f: BuildingFilters) -> Result<(), String> {
        self.refuse_while_running()?;
        self.session.set_building_filters(f).map_err(message)?;
        self.dirty = true;
        Ok(())
    }

    /// A feature file as the map draws it: WGS84 GeoJSON text, each feature numbered `fid` as the
    /// session numbers it. `None` when the design has none attached.
    pub fn feature_map(&self, input: FeatureInput) -> Option<Arc<String>> {
        self.session.features(input)?;
        self.feature_maps[input as usize].clone()
    }

    pub fn features(
        &self,
        input: FeatureInput,
    ) -> Option<&Arc<owd_format::design::features::FeatureSet>> {
        self.session.features(input)
    }

    /// [`AppState::set_building_filters`] from JSON: the keys given change, the others stay.
    pub fn set_building_filters_json(&mut self, v: &Value) -> Result<(), String> {
        let mut f = self.session.building_filters();
        for (k, slot) in [
            ("min_confidence", &mut f.min_confidence),
            ("min_area_m2", &mut f.min_area_m2),
            ("near_cut_m", &mut f.near_cut_m),
        ] {
            match &v[k] {
                Value::Null => {}
                x => {
                    *slot = x
                        .as_f64()
                        .ok_or_else(|| format!("`{k}` must be a number"))?
                }
            }
        }
        self.set_building_filters(f)
    }

    fn drop_feature_warnings(&mut self, input: FeatureInput) {
        let Some(path) = self.session.features_path(input).map(str::to_string) else {
            return;
        };
        let tag = format!("`{path}`");
        self.warnings.retain(|w| !w.contains(&tag));
    }

    /// The text to write at `path`: the design with its DEM path said from that folder.
    pub fn save_text_for(&mut self, path: &Path) -> String {
        self.point_dem_from(path);
        self.session.to_text()
    }

    /// The `.owd` text as it stands (the save command uses [`AppState::save_text_for`]).
    #[cfg(test)]
    pub fn save_text(&self) -> String {
        self.session.to_text()
    }

    /// Record that the design was written to `path`.
    pub fn saved(&mut self, path: &Path) {
        self.path = Some(path.to_path_buf());
        self.point_dem_from(path);
        self.dirty = false;
        self.warnings.clear();
        self.open_notes.clear();
    }

    pub fn file_name(&self) -> String {
        self.path
            .as_deref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".into())
    }

    /// The window title: unsaved marker, file name, the study's title.
    pub fn title(&self) -> String {
        let marker = if self.dirty { "\u{25cf} " } else { "" };
        format!(
            "{marker}{} \u{2014} {} \u{2014} Open Waterway Designer",
            self.file_name(),
            self.session.document()["project"]["title"]
                .as_str()
                .unwrap_or("")
        )
    }

    pub(crate) fn session(&self) -> &Session {
        &self.session
    }

    pub(crate) fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    /// Take a new session made from this one (a reach step): bank edits before it are not undone.
    pub(crate) fn replace_session(&mut self, session: Session) {
        self.session = session;
        self.bank_undo.clear();
    }

    pub(crate) fn reach_memo(&self) -> &crate::reach::ReachMemo {
        &self.reach
    }

    pub(crate) fn reach_memo_mut(&mut self) -> &mut crate::reach::ReachMemo {
        &mut self.reach
    }

    pub(crate) fn set_dirty(&mut self) {
        self.dirty = true;
    }

    pub(crate) fn usable_dem_for_reach(&self) -> Option<TerrainRef> {
        self.usable_dem()
    }

    /// What the front end shows: the document as the session holds it, and each stage's status.
    pub fn snapshot(&self) -> Value {
        let status: Vec<Value> = self
            .session
            .status_with_dem(self.dem_src.as_ref())
            .stages
            .iter()
            .map(|(stage, st)| {
                json!({
                    "name": stage.name(),
                    "status": match st {
                        StageStatus::NotRun => "not_run",
                        StageStatus::Fresh => "fresh",
                        StageStatus::Stale => "stale",
                    },
                })
            })
            .collect();
        let mut snap = json!({
            "engine_version": owd_format::design::session::ENGINE_VERSION,
            "document": self.session.document(),
            "stages": status,
            "file_name": self.file_name(),
            "path": self.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            "dirty": self.dirty,
            "title": self.title(),
            "warnings": self.warnings,
            "open_notes": self.open_notes,
            "can_undo_bank_edit": !self.bank_undo.is_empty(),
            "terrain_limit_bytes": self.terrain_limit,
            "downstream_lon_lat": self.downstream,
            "running": self.running.as_ref().map(|(s, _)| s.name()),
            "notices": self.session.notices(),
            "fits_status": match self.session.fits_status() {
                StageStatus::NotRun => "not_run",
                StageStatus::Fresh => "fresh",
                StageStatus::Stale => "stale",
            },
            "reach_view": self.reach_view(),
        });
        // The largest vessel (spec 0016): like `fits`, it never reruns by itself. Set outside the
        // `json!` above, whose frame is already large, and the strip from a function of its own:
        // the web worker's stack is small (#391).
        snap["envelope_status"] = json!(match self.session.envelope_status() {
            StageStatus::NotRun => "not_run",
            StageStatus::Fresh => "fresh",
            StageStatus::Stale => "stale",
        });
        snap["reach_view"]["envelope_strip"] = self.envelope_strip();
        // Why the design's Rule Sets cannot be confirmed now (ticket #499): the core's message, for
        // the app to show where the Rule Sets are chosen, never "sizing is stale".
        snap["rule_set_problem"] = json!(self.session.rule_set_problem().map(message));
        // The stages "Run stale" would run now, in order: the surfaces step through these and
        // never work the list out from the statuses (one run loop).
        // The buildings, points of interest and settlements the design names (BLD-1).
        snap["feature_inputs"] = self.session.feature_inputs();
        // The structures layer (spec 0030): its record and, when attached, one row per structure.
        snap["structures_layer"] = self.session.structures_layer_view();
        snap["due"] = json!(self.due_names());
        // The refine stage (spec 0034): not one of the four, so beside them, like `fits`.
        snap["refine_status"] = json!(match self.session.refine_status() {
            StageStatus::NotRun => "not_run",
            StageStatus::Fresh => "fresh",
            StageStatus::Stale => "stale",
        });
        // The active option and the preferred one (format 0.6), each with its id and name: what the
        // app names in step 7's heading. No option preferred: null.
        snap["active_option"] = self.option_ref(Some(self.session.active_option()));
        snap["preferred_option"] = self.option_ref(self.session.preferred_option());
        // Every option, in file order, for the app's option picker.
        snap["options"] = json!(
            self.session
                .option_list()
                .into_iter()
                .map(|(id, name)| json!({ "id": id, "name": name }))
                .collect::<Vec<_>>()
        );
        snap
    }

    /// An option of the session as `{id, name}`, or null for none.
    fn option_ref(&self, id: Option<&str>) -> Value {
        match id.and_then(|id| Some((id, self.session.option_name(id)?))) {
            Some((id, name)) => json!({ "id": id, "name": name }),
            None => Value::Null,
        }
    }
}

/// The buildings, points of interest and settlements against the design (BLD-1): what a click on
/// one reads, and the channel's stations they are measured against.
impl AppState {
    /// The channel of the design line with its stations, as the cut test reads it: the volumes
    /// stage's own stations and daylight lines when they are fresh on the DEM held.
    pub fn channel_stations(&self) -> Result<owd_format::design::channel::Channel, String> {
        let dem = self.usable_dem();
        let sampler = match dem.as_deref() {
            Some(d) => owd_format::design::terrain::dem_sampler(d, self.project_epsg()).ok(),
            None => None,
        };
        let terrain: Option<owd_format::types::TerrainSampler> = sampler
            .as_ref()
            .map(|s| s as owd_format::types::TerrainSampler);
        self.session.channel(terrain).map_err(message)
    }

    /// The ground at points in the project CRS, from the DEM held (NaN off it, or with none).
    pub fn ground_at(&self, pts: &[[f64; 2]]) -> Vec<f64> {
        let dem = self.usable_dem();
        let sampler = dem
            .as_deref()
            .and_then(|d| owd_format::design::terrain::dem_sampler(d, self.project_epsg()).ok());
        match sampler {
            Some(s) => {
                let (xs, ys): (Vec<f64>, Vec<f64>) = pts.iter().map(|p| (p[0], p[1])).unzip();
                s(&xs, &ys)
            }
            None => vec![f64::NAN; pts.len()],
        }
    }

    /// What a click on feature `fid` of `input` reads, as JSON: its id, name, kind and other
    /// properties, area and confidence (and whether it is counted), the ground there, its distance
    /// to the design line and the chainage of the nearest point, and its place across the cut
    /// (`channel`, when the caller has it). The water there is the caller's to add.
    pub fn feature_card(
        &self,
        input: FeatureInput,
        fid: usize,
        channel: Option<&owd_format::design::channel::Channel>,
    ) -> Result<Value, String> {
        use owd_format::design::feature_place::{CutIndex, cut_relation, line_distance};
        let set = self
            .session
            .features(input)
            .ok_or_else(|| format!("no {} file is loaded", input.label().to_lowercase()))?;
        let f = set
            .features
            .get(fid)
            .ok_or_else(|| format!("there is no feature {fid}"))?;
        let num = |v: f64| if v.is_finite() { json!(v) } else { Value::Null };
        let mut card = json!({
            "input": input.key(),
            "fid": fid,
            "id": f.id,
            "name": f.name,
            "kind": f.kind,
            "properties": f.props,
            "lon_lat": f.lon_lat,
            "area_m2": num(f.area_m2),
            "confidence": num(f.confidence),
            "ground_m": num(self.ground_at(&[f.at])[0]),
        });
        if input == FeatureInput::Buildings {
            let filters = self.session.building_filters();
            card["below_confidence"] = json!(filters.below_confidence(f));
            card["below_area"] = json!(filters.below_area(f));
        }
        if input == FeatureInput::Settlements {
            card["area_ha"] = num(f.area_m2 / 10_000.0);
        }
        if let Some(b) = self.bridge_of(input, fid) {
            card["bridge"] = b;
        }
        if let Some(line) = owd_format::design::final_line_of(self.session.document()) {
            let (d, ch) = line_distance(&line.line.0, f.at);
            card["line_distance_m"] = num(d);
            card["line_chainage_m"] = num(ch);
        }
        if let Some(ch) = channel {
            let near = self.session.building_filters().near_cut_m;
            let index = CutIndex::new(ch);
            card["cut"] = match index.locate(f.at, near.max(500.0)) {
                Some(p) => json!({
                    "chainage_m": p.chainage_m,
                    "offset_m": p.offset_m,
                    "outside_m": p.outside_m,
                    "daylight": p.daylight,
                    "from_volumes": ch.from_volumes,
                    "relation": match cut_relation(&p, f.area_m2, near) {
                        Some(owd_format::design::feature_place::CutRelation::Taken) => "taken",
                        Some(owd_format::design::feature_place::CutRelation::Near) => "near",
                        None => "clear",
                    },
                }),
                None => Value::Null,
            };
        }
        Ok(card)
    }

    /// The bridges the roads make, as the map draws them: `[{fid, part, name, line,
    /// deck_level_m, ends_ground_m, length_m, width_m}]`, the line in WGS84 and the deck level from
    /// the ground at the road's ends (null where there is no terrain). Empty with no roads.
    pub fn road_bridges(&self) -> Value {
        let num = |v: f64| if v.is_finite() { json!(v) } else { Value::Null };
        let list: Vec<Value> = self
            .bridges_of_roads()
            .iter()
            .map(|b| {
                json!({
                    "fid": b.fid,
                    "part": b.part,
                    "name": b.name,
                    "line": b.lon_lat,
                    "deck_level_m": num(b.deck_level_m),
                    "ends_ground_m": [num(b.ends_ground_m[0]), num(b.ends_ground_m[1])],
                    "length_m": b.length_m,
                    "width_m": b.width_m,
                })
            })
            .collect();
        Value::Array(list)
    }

    fn bridges_of_roads(&self) -> Vec<owd_format::design::bridges::RoadBridge> {
        let Some(roads) = self.session.features(FeatureInput::Roads) else {
            return Vec::new();
        };
        let river = self.session.river_polygon_list();
        owd_format::design::bridges::road_bridges(roads, &river, &|pts| self.ground_at(pts))
    }

    /// The bridge block of a card: the deck level, where it came from, and the clearance over the
    /// pool water when the design has pools. `None` when feature `fid` of `input` is no bridge: a
    /// place of another kind, or a road with no `bridge` tag or none across the river.
    fn bridge_of(&self, input: FeatureInput, fid: usize) -> Option<Value> {
        let f = self.session.features(input)?.features.get(fid)?;
        let (deck, from, at) = match input {
            FeatureInput::PointsOfInterest => {
                if !f.kind.trim().eq_ignore_ascii_case("bridge") {
                    return None;
                }
                let deck = f.props.get("deck_level_m").and_then(Value::as_f64);
                (
                    deck.unwrap_or(f64::NAN),
                    if deck.is_some() {
                        "the places file"
                    } else {
                        "the places file gives no deck_level_m"
                    },
                    f.at,
                )
            }
            FeatureInput::Roads => {
                let b = self.bridges_of_roads().into_iter().find(|b| b.fid == fid)?;
                (
                    b.deck_level_m,
                    if b.deck_level_m.is_finite() {
                        "the ground at the road's two ends"
                    } else {
                        "no terrain under the road's ends"
                    },
                    b.middle(),
                )
            }
            _ => return None,
        };
        let num = |v: f64| if v.is_finite() { json!(v) } else { Value::Null };
        let c = self.session.bridge_clearance(deck, at);
        Some(json!({
            "deck_level_m": num(deck),
            "deck_from": from,
            "underside_m": num(deck - owd_format::design::bridges::DECK_THICKNESS_M),
            "pool": c.map(|c| c.pool),
            "water_level_m": c.map(|c| c.water_level_m),
            "clearance_m": c.map(|c| c.clearance_m),
        }))
    }

    /// Points spread evenly over settlement `fid` (about `n`, on a square grid), in WGS84: what the
    /// share of it the pool water covers is counted on.
    pub fn settlement_samples(&self, fid: usize, n: usize) -> Vec<[f64; 2]> {
        use owd_format::design::features::polygon_contains;
        let Some(f) = self
            .session
            .features(FeatureInput::Settlements)
            .and_then(|s| s.features.get(fid))
        else {
            return Vec::new();
        };
        let area: f64 = f.area_m2.max(1.0);
        let step = (area / n.max(1) as f64).sqrt().max(1.0);
        let mut pts = Vec::new();
        for poly in &f.polygons {
            let (mut x0, mut y0, mut x1, mut y1) = (
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            );
            for p in &poly.exterior {
                x0 = x0.min(p[0]);
                y0 = y0.min(p[1]);
                x1 = x1.max(p[0]);
                y1 = y1.max(p[1]);
            }
            let mut y = y0 + step / 2.0;
            while y < y1 {
                let mut x = x0 + step / 2.0;
                while x < x1 {
                    if polygon_contains(poly, [x, y]) {
                        pts.push([x, y]);
                    }
                    x += step;
                }
                y += step;
            }
        }
        let Some(utm) = self
            .project_epsg()
            .and_then(|e| owd_format::design::crs::Crs::from_epsg(e).ok())
        else {
            return Vec::new();
        };
        match utm {
            owd_format::design::crs::Crs::Utm(u) => u.inverse_all(&pts).unwrap_or_default(),
            owd_format::design::crs::Crs::Wgs84 => pts,
        }
    }

    /// The buildings and the channel (BLD-1): in the cut, near it, severed. `None` with no
    /// buildings loaded or no channel yet.
    pub fn building_conflicts(&self) -> Option<Value> {
        self.session.features(FeatureInput::Buildings)?;
        let channel = self.channel_stations().ok()?;
        self.session.building_conflicts(&channel)
    }

    /// [`AppState::building_conflicts`] on a channel the caller holds.
    pub fn building_conflicts_on(
        &self,
        channel: &owd_format::design::channel::Channel,
    ) -> Option<Value> {
        self.session.building_conflicts(channel)
    }

    /// Whether each feature of `input` is counted (for buildings: passes the confidence and area
    /// filters; every place and settlement is), by `fid`.
    pub fn features_counted(&self, input: FeatureInput) -> Vec<bool> {
        let f = self.session.building_filters();
        self.session
            .features(input)
            .map(|s| {
                s.features
                    .iter()
                    .map(|b| input != FeatureInput::Buildings || f.counts(b))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The representative point of every feature of `input` in WGS84, by `fid`; empty with none.
    pub fn feature_points(&self, input: FeatureInput) -> Vec<[f64; 2]> {
        self.session
            .features(input)
            .map(|s| s.features.iter().map(|f| f.lon_lat).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    //! Label: property
    use super::*;

    fn worked_example() -> String {
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/synthetic-river.owd"),
        )
        .expect("examples/synthetic-river.owd")
    }

    fn stage_status(state: &AppState, name: &str) -> String {
        state.snapshot()["stages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == name)
            .unwrap()["status"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn a_typed_draught_is_empty_or_a_number() {
        assert_eq!(AppState::parse_draught("  "), Ok(None));
        assert_eq!(AppState::parse_draught("2.5"), Ok(Some(2.5)));
        assert!(
            AppState::parse_draught("abc")
                .unwrap_err()
                .contains("`abc`")
        );
        // A number the session refuses is refused by the session, not here.
        assert_eq!(AppState::parse_draught("-1"), Ok(Some(-1.0)));
    }

    #[test]
    fn a_new_design_is_the_session_s_empty_design_and_is_not_unsaved() {
        let s = AppState::new_design("Study", "2026-10-16");
        assert_eq!(
            s.snapshot()["document"],
            *Session::new("Study", "2026-10-16").document()
        );
        assert_eq!(s.file_name(), "Untitled");
        assert!(!s.is_dirty());
    }

    #[test]
    fn the_title_shows_the_file_the_study_and_the_unsaved_marker() {
        let mut s = AppState::open(Path::new("/x/river.owd"), &worked_example(), None).unwrap();
        assert_eq!(
            s.title(),
            "river.owd \u{2014} Synthetic river \u{2014} Open Waterway Designer"
        );
        s.set_rule_sets(&["pianc-wg141"], &[("se_quality", "B")])
            .unwrap();
        s.set_vessel("CEMT_Va", Some(2.5)).unwrap();
        assert!(s.title().starts_with("\u{25cf} river.owd"));
        s.saved(Path::new("/x/other.owd"));
        assert_eq!(
            s.title(),
            "other.owd \u{2014} Synthetic river \u{2014} Open Waterway Designer"
        );
    }

    #[test]
    fn changing_the_vessel_sizes_at_once_and_marks_the_design_unsaved() {
        let mut s = AppState::open(Path::new("a.owd"), &worked_example(), None).unwrap();
        let before = s.snapshot()["document"]["stages"]["sizing"]["results"].clone();
        s.set_rule_sets(&["pianc-wg141"], &[("se_quality", "B")])
            .unwrap();
        s.set_vessel("CEMT_Va", Some(2.5)).unwrap();
        let after = s.snapshot()["document"]["stages"]["sizing"]["results"].clone();
        assert_ne!(before["min_bend_radius_m"], after["min_bend_radius_m"]);
        // An older id is saved as its catalogue id (spec 0015 T0).
        assert_eq!(after["vessel_standard_id"], "CEMT-Va");
        assert_eq!(stage_status(&s, "sizing"), "fresh");
        assert!(s.is_dirty());
    }

    #[test]
    fn choosing_a_rule_set_or_an_input_sizes_at_once_and_marks_the_typed_choice() {
        let mut s = AppState::open(Path::new("a.owd"), &worked_example(), None).unwrap();
        let before = s.snapshot()["document"]["stages"]["sizing"]["results"].clone();
        s.set_rule_sets(&["pianc-wg141", "gb50139"], &[("range_end", "strict")])
            .unwrap();
        let doc = s.snapshot()["document"].clone();
        let after = &doc["stages"]["sizing"]["results"];
        assert_ne!(before["rule_sets"], after["rule_sets"]);
        assert!(
            after["rule_sets"]
                .as_str()
                .unwrap()
                .contains("gb50139@0.3.0"),
            "{}",
            after["rule_sets"]
        );
        let settings = &doc["stages"]["sizing"]["settings"];
        let sources: Vec<(String, String)> = settings["rule_sets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| {
                (
                    x["id"].as_str().unwrap().into(),
                    x["source"].as_str().unwrap().into(),
                )
            })
            .collect();
        assert!(
            sources.contains(&("gb50139".into(), "typed".into())),
            "{sources:?}"
        );
        assert_eq!(stage_status(&s, "sizing"), "fresh");
        assert!(s.is_dirty());
    }

    #[test]
    fn a_new_design_keeps_a_rule_set_choice_without_a_vessel_and_sizes_nothing() {
        let mut s = AppState::new_design("t", "2026-10-21");
        s.set_rule_sets(&["pianc-wg141"], &[("se_quality", "A")])
            .unwrap();
        let doc = s.snapshot()["document"].clone();
        assert_eq!(
            doc["stages"]["sizing"]["settings"]["set_inputs"][0]["value"],
            "A"
        );
        assert!(doc["stages"]["sizing"]["results"].is_null());
        assert_eq!(stage_status(&s, "sizing"), "not_run");
    }

    #[test]
    fn a_refused_choice_changes_nothing_and_leaves_the_design_saved() {
        let mut s = AppState::open(Path::new("a.owd"), &worked_example(), None).unwrap();
        let before = s.snapshot();
        let e = s.set_vessel("NOPE", None).unwrap_err();
        assert!(e.contains("unknown vessel standard"), "{e}");
        assert!(s.set_vessel("CEMT_IV", Some(-1.0)).is_err());
        let e = s.set_rule_sets(&["gb50139"], &[]).unwrap_err();
        assert!(e.contains("range_end"), "{e}");
        assert!(s.set_rule_sets(&["nope"], &[]).is_err());
        assert_eq!(s.snapshot(), before);
        assert!(!s.is_dirty());
    }

    #[test]
    fn a_saved_file_reopens_unchanged_and_runs_to_the_same_results() {
        let mut s = AppState::open(Path::new("a.owd"), &worked_example(), None).unwrap();
        s.set_rule_sets(&["pianc-wg141"], &[("se_quality", "B")])
            .unwrap();
        s.set_vessel("CEMT_Va", Some(2.4)).unwrap();
        let text = s.save_text();
        // `owd validate`: the session's own validation, which the command runs.
        assert!(Session::open(&text).unwrap().validate().is_empty());
        // `owd run` on the saved file changes nothing: every stage is fresh.
        let mut again = Session::open(&text).unwrap();
        assert_eq!(again.run_stale_with(None).unwrap(), vec![]);
        assert_eq!(again.to_text(), text);
        let reopened = AppState::open(Path::new("a.owd"), &text, None).unwrap();
        assert_eq!(reopened.save_text(), text);
        assert_eq!(stage_status(&reopened, "sizing"), "fresh");
    }

    #[test]
    fn a_stale_sizing_in_an_opened_file_is_shown_and_run_reruns_it() {
        let text = worked_example().replacen(
            // The settings come before the results in the sizing record.
            "\"vessel_standard_id\": \"CEMT-IV\"",
            "\"vessel_standard_id\": \"CEMT-Va\"",
            1,
        );
        let mut s = AppState::open(Path::new("a.owd"), &text, None).unwrap();
        assert_eq!(stage_status(&s, "sizing"), "stale");
        assert_eq!(s.run_stale().unwrap(), vec!["sizing"]);
        assert_eq!(stage_status(&s, "sizing"), "fresh");
        assert!(s.is_dirty());
    }

    #[test]
    fn a_file_that_is_not_a_channel_design_is_refused_with_the_reason() {
        assert!(
            AppState::open(Path::new("a"), "{", None)
                .unwrap_err()
                .contains("not valid JSON")
        );
        assert!(
            AppState::open(Path::new("a"), "{}", None)
                .unwrap_err()
                .contains("missing")
        );
    }

    #[test]
    fn a_missing_or_changed_dem_is_a_warning_on_open_and_saving_clears_it() {
        let mut doc: Value = serde_json::from_str(&worked_example()).unwrap();
        doc["inputs"]["dem"] = json!({
            "path": "dem.tif", "sha256": owd_format::design::hash::sha256_hex(b"abc"),
            "crs": "EPSG:4326", "nodata": -32768
        });
        let text = serde_json::to_string_pretty(&doc).unwrap();
        assert_eq!(AppState::dem_path(&text).as_deref(), Some("dem.tif"));
        let ok = AppState::open(Path::new("a"), &text, Some(b"abc")).unwrap();
        assert_eq!(ok.snapshot()["warnings"], json!([]));
        let mut missing = AppState::open(Path::new("a"), &text, None).unwrap();
        assert!(
            missing.snapshot()["warnings"][0]
                .as_str()
                .unwrap()
                .contains("missing")
        );
        let changed = AppState::open(Path::new("a"), &text, Some(b"abd")).unwrap();
        assert!(
            changed.snapshot()["warnings"][0]
                .as_str()
                .unwrap()
                .contains("changed")
        );
        missing.saved(Path::new("b"));
        assert_eq!(missing.snapshot()["warnings"], json!([]));
    }

    /// Format 0.6 opens no older file (spec 0033, answer 1): the app is told in one plain line
    /// that names the format, and there is nothing to open.
    #[test]
    fn an_older_format_file_is_refused_in_one_plain_line() {
        let old = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../owd-format/tests/data/format-0.4-lattice-only.owd"),
        )
        .unwrap();
        let Err(m) = AppState::open(Path::new("a.owd"), &old, None) else {
            panic!("a format 0.4 file opened")
        };
        assert!(m.contains("format 0.4") && m.contains("no upgrade"), "{m}");
        assert!(!m.contains('\n'), "{m}");
        assert_eq!(
            AppState::new_design("t", "2026-01-01").snapshot()["open_notes"],
            json!([])
        );
    }

    #[test]
    fn the_dem_next_to_the_document_is_kept_for_the_hillshade_when_it_reads() {
        let tif = std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../crates/owd-format/tests/fixtures/dem/f32_geographic.tif"),
        )
        .unwrap();
        let with = AppState::open(Path::new("a"), &worked_example(), Some(&tif)).unwrap();
        let dem = with.dem().expect("a DEM that reads is kept");
        let shade = owd_format::design::hillshade::hillshade(&dem).unwrap();
        assert!(shade.png.starts_with(b"\x89PNG"));
        // No file, or a file that is not a GeoTIFF: no DEM, and no error.
        assert!(
            AppState::open(Path::new("a"), &worked_example(), None)
                .unwrap()
                .dem()
                .is_none()
        );
        assert!(
            AppState::open(Path::new("a"), &worked_example(), Some(b"not a tiff"))
                .unwrap()
                .dem()
                .is_none()
        );
    }

    // --- running stages (ticket 70) --------------------------------------------------------

    /// A gently rolling DEM over the worked example's river, as GeoTIFF bytes (WGS 84 / UTM 30N).
    fn dem_bytes() -> Vec<u8> {
        let (w, h) = (80usize, 12usize);
        let data = (0..w * h)
            .map(|i| 40.0 + 6.0 * ((i % w) as f64 / 6.0).sin() + 4.0 * ((i / w) as f64 / 2.0).cos())
            .collect();
        let dem = owd_format::geotiff::Dem {
            width: w,
            height: h,
            data,
            geotransform: [100.0, 0.0, 499_800.0, 0.0, -100.0, 600_600.0],
            nodata: Some(-9999.0),
            epsg: Some(32630),
        };
        owd_format::design::dem_source::write_geotiff(&dem).unwrap()
    }

    /// The worked example with a DEM and a water level, opened from a folder that holds the DEM.
    fn ready() -> (AppState, tempdir::Dir) {
        let dir = tempdir::Dir::new();
        let file = dir.path().join("dem.tif");
        std::fs::write(&file, dem_bytes()).unwrap();
        let mut s = AppState::open(&dir.path().join("river.owd"), &worked_example(), None).unwrap();
        s.load_dem(&file, dem_bytes(), "2026-10-21").unwrap();
        s.set_water(38.0, None).unwrap();
        (s, dir)
    }

    /// Run a stage to the end on this thread, as the worker does.
    fn run(s: &mut AppState, stage: &str, method: Option<&str>) -> Result<&'static str, String> {
        let (job, _) = s.begin_run(stage, method)?;
        let outcome = job.execute(&|_| {});
        s.finish_run(outcome)
    }

    #[test]
    fn alignment_then_volumes_turn_fresh() {
        let (mut s, _dir) = ready();
        assert_eq!(stage_status(&s, "alignment"), "not_run");
        assert_eq!(run(&mut s, "alignment", Some("rolling_circle")), Ok("done"));
        assert_eq!(stage_status(&s, "alignment"), "fresh");
        assert_eq!(run(&mut s, "volumes", None), Ok("done"));
        assert_eq!(stage_status(&s, "volumes"), "fresh");
        assert!(s.is_dirty());
        assert!(s.snapshot()["running"].is_null());
        // The constraint stretches for the map: the session's export in WGS84, one line each.
        let fc = s.stretches_geojson().unwrap();
        let doc = s.snapshot()["document"].clone();
        let count: usize = owd_format::design::volume_rows_of(&doc)
            .iter()
            .map(|o| {
                o["screening"]["constraint_stretches"]
                    .as_array()
                    .map_or(0, Vec::len)
            })
            .sum();
        let features = fc["features"].as_array().unwrap();
        assert_eq!(features.len(), count);
        for f in features {
            assert_eq!(f["geometry"]["type"], "LineString");
            for p in f["geometry"]["coordinates"].as_array().unwrap() {
                assert!(p[0].as_f64().unwrap().abs() <= 180.0, "{p}");
                assert!(p[1].as_f64().unwrap().abs() <= 90.0, "{p}");
            }
        }
    }

    #[test]
    fn editing_the_vessel_after_a_run_marks_the_later_stages_stale() {
        let (mut s, _dir) = ready();
        run(&mut s, "alignment", Some("rolling_circle")).unwrap();
        run(&mut s, "volumes", None).unwrap();
        s.set_rule_sets(&["pianc-wg141"], &[("se_quality", "B")])
            .unwrap();
        s.set_vessel("CEMT_Va", Some(2.5)).unwrap();
        assert_eq!(stage_status(&s, "sizing"), "fresh");
        assert_eq!(stage_status(&s, "alignment"), "stale");
        assert_eq!(stage_status(&s, "volumes"), "stale");
    }

    #[test]
    fn a_cancelled_run_leaves_the_design_exactly_as_it_was() {
        let (mut s, _dir) = ready();
        run(&mut s, "alignment", Some("rolling_circle")).unwrap();
        let before = s.snapshot();
        let (job, control) = s.begin_run("volumes", None).unwrap();
        // Cancel before the first terrain read: the stage stops at its first look at the DEM.
        assert!(s.cancel_run());
        assert!(control.cancel.load(Ordering::Relaxed));
        assert_eq!(s.finish_run(job.execute(&|_| {})), Ok("cancelled"));
        let mut after = s.snapshot();
        after["running"] = before["running"].clone();
        assert_eq!(after, before);
        assert_eq!(stage_status(&s, "volumes"), "not_run");
    }

    #[test]
    fn cancel_pressed_mid_run_stops_it_after_it_started() {
        let (mut s, _dir) = ready();
        run(&mut s, "alignment", Some("rolling_circle")).unwrap();
        let before = s.snapshot();
        let (job, control) = s.begin_run("volumes", None).unwrap();
        // The user presses Cancel while the stage is already reading the DEM.
        let c = control.clone();
        let outcome = job.execute(&move |p| {
            if p.read > 500 {
                c.cancel.store(true, Ordering::Relaxed);
            }
        });
        assert!(
            control.samples.load(Ordering::Relaxed) > 500,
            "it had started"
        );
        assert_eq!(s.finish_run(outcome), Ok("cancelled"));
        let mut after = s.snapshot();
        after["running"] = before["running"].clone();
        assert_eq!(after, before);
    }

    // --- the terrain kept between runs (spec 0034, part 3) -------------------------------------

    /// The gently rolling DEM of [`dem_bytes`], `lift` metres higher, as a tiled GeoTIFF that the
    /// sectioned reader can open (blocks of 16 cells).
    fn tiled_dem_bytes(lift: f64) -> Vec<u8> {
        use owd_format::sectioned::layout::SampleType;
        use owd_format::sectioned::write::{Compression, Spec, write_to_vec};
        let spec = Spec {
            width: 80,
            height: 12,
            tile: 16,
            sample: SampleType::F64,
            compression: Compression::None,
            predictor: 1,
            big: None,
            overviews: Some(0),
            nodata: Some(-9999.0),
            geotransform: [100.0, 0.0, 499_800.0, 0.0, -100.0, 600_600.0],
            epsg: Some(32630),
            gap: 0,
        };
        write_to_vec(&spec, |r, c| {
            lift + 40.0 + 6.0 * (c as f64 / 6.0).sin() + 4.0 * (r as f64 / 2.0).cos()
        })
        .unwrap()
    }

    /// The worked example with the tiled DEM, aligned, opened from a folder that holds the DEM.
    fn aligned_on_tiled() -> (AppState, tempdir::Dir) {
        let dir = tempdir::Dir::new();
        let file = dir.path().join("dem.tif");
        std::fs::write(&file, tiled_dem_bytes(0.0)).unwrap();
        let mut s = AppState::open(&dir.path().join("river.owd"), &worked_example(), None).unwrap();
        s.load_dem(&file, tiled_dem_bytes(0.0), "2026-11-28")
            .unwrap();
        s.set_water(38.0, None).unwrap();
        run(&mut s, "alignment", Some("rolling_circle")).unwrap();
        (s, dir)
    }

    /// Run a stage to the end; the DEM it reads is `dem` when given (a counting reader), else the
    /// shell's. Returns how it ended, the last progress it gave and the volumes it stored.
    fn run_counted(
        s: &mut AppState,
        stage: &str,
        dem: Option<TerrainRef>,
    ) -> (Result<&'static str, String>, crate::run::Progress, Value) {
        let (mut job, _) = s.begin_run(stage, None).unwrap();
        if dem.is_some() {
            job.dem = dem;
        }
        let last = std::sync::Mutex::new(crate::run::Progress::default());
        let outcome = job.execute(&|p| *last.lock().unwrap() = p);
        let ended = s.finish_run(outcome);
        let results = s.snapshot()["document"]["stages"][stage]["results"].clone();
        (ended, last.into_inner().unwrap(), results)
    }

    /// The tiled DEM through a reader that counts the bytes it reads, with a cache of decoded
    /// blocks so small that every block asked for is read from the file. The count starts after
    /// the file's header is read, when it opens.
    fn counting_dem(
        bytes: Vec<u8>,
    ) -> (
        TerrainRef,
        Arc<owd_format::sectioned::source::CountingSource<Vec<u8>>>,
    ) {
        let src = Arc::new(owd_format::sectioned::source::CountingSource::new(bytes));
        let dem = owd_format::sectioned::SectionedDem::open(src.clone(), 1).unwrap();
        src.bytes.store(0, Ordering::Relaxed);
        (Arc::new(dem), src)
    }

    #[test]
    fn a_second_run_on_the_same_dem_reads_no_dem_bytes_and_says_so() {
        let (mut s, _dir) = aligned_on_tiled();
        let (dem, src) = counting_dem(tiled_dem_bytes(0.0));
        let (ended, first, volumes) = run_counted(&mut s, "volumes", Some(dem));
        assert_eq!(ended, Ok("done"));
        let first_bytes = src.bytes.load(Ordering::Relaxed);
        assert!(
            first.read > 0 && first_bytes > 0,
            "the first run reads the DEM"
        );
        assert!(
            first.line().ends_with(" DEM points read"),
            "{}",
            first.line()
        );

        let (dem, src) = counting_dem(tiled_dem_bytes(0.0));
        let (ended, second, again) = run_counted(&mut s, "volumes", Some(dem));
        assert_eq!(ended, Ok("done"));
        assert_eq!(src.bytes.load(Ordering::Relaxed), 0, "no DEM bytes read");
        assert_eq!(second.read, 0, "no DEM points read");
        assert_eq!(second.kept, first.read, "every point from the kept terrain");
        assert_eq!(second.line(), "using the terrain already read");
        assert_eq!(
            again, volumes,
            "the same numbers as the run that read the DEM"
        );
    }

    #[test]
    fn a_changed_dem_is_read_again() {
        let (mut s, dir) = aligned_on_tiled();
        let (_, first, _) = run_counted(&mut s, "volumes", None);
        // Another file in the same place: a new hash, so a new fingerprint.
        let file = dir.path().join("dem.tif");
        std::fs::write(&file, tiled_dem_bytes(1.5)).unwrap();
        s.load_dem(&file, tiled_dem_bytes(1.5), "2026-11-28")
            .unwrap();
        run(&mut s, "alignment", Some("rolling_circle")).unwrap();
        let (dem, src) = counting_dem(tiled_dem_bytes(1.5));
        let (ended, after, _) = run_counted(&mut s, "volumes", Some(dem));
        assert_eq!(ended, Ok("done"));
        assert!(after.read > 0, "{after:?}: the new DEM is read");
        assert!(src.bytes.load(Ordering::Relaxed) > 0);
        assert!(first.read > 0);
    }

    #[test]
    fn the_kept_terrain_stays_within_the_limit_and_a_new_limit_reads_again() {
        let (mut s, _dir) = aligned_on_tiled();
        // What a whole run keeps, with room to spare.
        let (_, first, _) = run_counted(&mut s, "volumes", None);
        let all = s.kept_terrain().stats().bytes;
        // A limit with room beside the DEM's grid (80 x 12 x 8 bytes) for half of it.
        let grid = 80 * 12 * 8;
        s.set_terrain_limit_bytes(Some(grid + all / 2)).unwrap();
        assert_eq!(
            s.kept_terrain().stats().bytes,
            0,
            "a new limit forgets the kept terrain"
        );
        let (_, read, _) = run_counted(&mut s, "volumes", None);
        assert_eq!(read.read, first.read, "a new limit reads again");
        assert_eq!(s.kept_terrain().budget(), all / 2);
        // The oldest go when a newer batch would pass the limit, and are read again when needed.
        let (_, second, _) = run_counted(&mut s, "volumes", None);
        assert!(second.read > 0, "{second:?}");
        let stats = s.kept_terrain().stats();
        assert!(stats.evictions > 0, "{stats:?}");
        assert!(stats.peak_bytes <= all / 2, "{stats:?}: within the limit");
        // A new limit: the terrain kept under the old one is read again.
        s.set_terrain_limit_bytes(None).unwrap();
        let (_, third, _) = run_counted(&mut s, "volumes", None);
        assert_eq!(third.read, first.read, "{third:?}");
        let (_, fourth, _) = run_counted(&mut s, "volumes", None);
        assert_eq!((fourth.read, fourth.kept), (0, first.read));
    }

    #[test]
    fn a_design_opened_after_on_the_same_dem_uses_the_terrain_already_read() {
        let (mut s, dir) = aligned_on_tiled();
        let (_, first, _) = run_counted(&mut s, "volumes", None);
        let path = dir.path().join("river.owd");
        let text = s.save_text_for(&path);
        let mut next = AppState::open(&path, &text, Some(&tiled_dem_bytes(0.0)))
            .unwrap()
            .with_machine_settings_of(&s);
        let (ended, again, _) = run_counted(&mut next, "volumes", None);
        assert_eq!(ended, Ok("done"));
        assert_eq!((again.read, again.kept), (0, first.read));
    }

    // --- a sectioned DEM kept between runs too --------------------------------------------------

    /// The tiled DEM in sections through a counting reader, its blocks within `limit` bytes, held
    /// by the shell as it holds a large file.
    fn hold_sectioned(
        s: &mut AppState,
        bytes: Vec<u8>,
        limit: u64,
    ) -> Arc<owd_format::sectioned::source::CountingSource<Vec<u8>>> {
        let (dem, src) = counting_dem(bytes);
        dem.sectioned().unwrap().set_cache_budget(limit);
        s.dem = Some(dem);
        src
    }

    #[test]
    fn a_sectioned_dem_shares_the_limit_and_a_second_run_reads_no_blocks() {
        let (mut s, dir) = aligned_on_tiled();
        // A run keeps 25,062,472 bytes: 10,240 of blocks and the heights of 3,128,201 points (the
        // 25 walks of the volume totals). 32 MiB holds it with room; 1 MiB held the run before the
        // walks.
        let limit = 1 << 25;
        s.set_terrain_limit_bytes(Some(limit)).unwrap();
        let src = hold_sectioned(&mut s, tiled_dem_bytes(0.0), limit);
        let (ended, first, volumes) = run_counted(&mut s, "volumes", None);
        assert_eq!(ended, Ok("done"));
        assert!(first.read > 0 && src.bytes.load(Ordering::Relaxed) > 0);
        assert_eq!(s.kept_terrain().budget(), limit, "the whole limit, shared");
        let stats = s.kept_terrain().stats();
        assert!(stats.bytes > 0 && stats.peak_bytes <= limit, "{stats:?}");
        assert_eq!(
            stats.evictions, 0,
            "{stats:?}: the limit holds all a run reads"
        );
        let held = s.kept_terrain().held();
        assert!(held.blocks > 0 && held.heights > 0, "{held:?}: one memory");

        // The same file again, opened afresh: no block is read.
        let src = hold_sectioned(&mut s, tiled_dem_bytes(0.0), limit);
        let (ended, second, again) = run_counted(&mut s, "volumes", None);
        assert_eq!(ended, Ok("done"));
        assert_eq!(src.bytes.load(Ordering::Relaxed), 0, "no DEM blocks read");
        assert_eq!((second.read, second.kept), (0, first.read));
        assert_eq!(second.line(), "using the terrain already read");
        assert_eq!(again, volumes);

        // A changed DEM is read again.
        let file = dir.path().join("dem.tif");
        std::fs::write(&file, tiled_dem_bytes(1.5)).unwrap();
        s.load_dem(&file, tiled_dem_bytes(1.5), "2026-11-28")
            .unwrap();
        run(&mut s, "alignment", Some("rolling_circle")).unwrap();
        let src = hold_sectioned(&mut s, tiled_dem_bytes(1.5), limit);
        let (ended, changed, _) = run_counted(&mut s, "volumes", None);
        assert_eq!(ended, Ok("done"));
        assert!(changed.read > 0 && src.bytes.load(Ordering::Relaxed) > 0);
        assert!(s.kept_terrain().stats().peak_bytes <= limit);
    }

    #[test]
    fn when_memory_runs_short_the_oldest_go_and_the_run_still_finishes() {
        let (mut s, _dir) = aligned_on_tiled();
        // What a run keeps with room to spare, and the same numbers to check against.
        let roomy = 1 << 20;
        s.set_terrain_limit_bytes(Some(roomy)).unwrap();
        hold_sectioned(&mut s, tiled_dem_bytes(0.0), roomy);
        let (_, first, volumes) = run_counted(&mut s, "volumes", None);
        let all = s.kept_terrain().stats().bytes;
        // A limit with room for about half of it: blocks and heights take turns.
        let limit = all / 2;
        s.set_terrain_limit_bytes(Some(limit)).unwrap();
        hold_sectioned(&mut s, tiled_dem_bytes(0.0), limit);
        let (ended, tight, again) = run_counted(&mut s, "volumes", None);
        assert_eq!(ended, Ok("done"));
        assert_eq!(again, volumes, "the same numbers");
        assert_eq!(tight.read, first.read, "a new limit reads again");
        let src = hold_sectioned(&mut s, tiled_dem_bytes(0.0), limit);
        let (ended, next, again) = run_counted(&mut s, "volumes", None);
        assert_eq!(ended, Ok("done"));
        assert_eq!(again, volumes, "the same numbers");
        assert_eq!(next.read + next.kept, first.read, "{next:?}");
        assert!(next.read > 0 && src.bytes.load(Ordering::Relaxed) > 0);
        let stats = s.kept_terrain().stats();
        assert!(stats.bytes > 0 && stats.evictions > 0, "{stats:?}");
        assert!(stats.peak_bytes <= limit, "{stats:?}: within the one limit");
    }

    #[test]
    fn a_failed_run_says_why_and_changes_nothing() {
        let (mut s, _dir) = ready();
        let before = s.snapshot();
        // Volumes before alignment: the session refuses, with its own reason.
        let e = run(&mut s, "volumes", None).unwrap_err();
        assert!(!e.is_empty());
        assert_eq!(s.snapshot(), before);
    }

    #[test]
    fn nothing_else_runs_or_changes_while_a_stage_runs() {
        let (mut s, _dir) = ready();
        let (_job, _) = s.begin_run("alignment", None).unwrap();
        assert!(
            s.begin_run("alignment", None)
                .unwrap_err()
                .contains("is running")
        );
        assert!(
            s.set_vessel("CEMT_Va", None)
                .unwrap_err()
                .contains("is running")
        );
        assert!(
            s.set_rule_sets(&["gb50139"], &[("range_end", "strict")])
                .unwrap_err()
                .contains("is running")
        );
        assert!(s.set_water(1.0, None).unwrap_err().contains("is running"));
        assert_eq!(s.snapshot()["running"], "alignment");
    }

    #[test]
    fn loading_wgs84_banks_moves_them_to_a_utm_zone_and_a_refusal_changes_nothing() {
        let mut s = AppState::new_design("Study", "2026-10-16");
        let line = |pts: &str| format!(r#"{{"type":"LineString","coordinates":{pts}}}"#);
        s.load_inputs(
            &[
                (Role::LeftBank, line("[[-3.0,5.40],[-2.99,5.41]]")),
                (Role::RightBank, line("[[-3.0,5.401],[-2.99,5.411]]")),
            ],
            "2026-10-21",
        )
        .unwrap();
        let doc = &s.snapshot()["document"];
        assert_eq!(doc["project"]["crs"]["name"], "WGS 84 / UTM zone 30N");
        assert_eq!(doc["project"]["source_crs"]["left_bank"], "EPSG:4326");
        let before = s.snapshot();
        assert!(
            s.load_inputs(&[(Role::Centreline, "{".into())], "2026-10-21")
                .is_err()
        );
        assert_eq!(s.snapshot(), before);
    }

    /// Two straight WGS84 banks about 220 m apart, 11 vertices each.
    fn two_banks() -> AppState {
        let mut s = AppState::new_design("Study", "2026-10-16");
        let bank = |lat: f64| {
            let pts: Vec<String> = (0..=10)
                .map(|i| format!("[{},{lat}]", -3.0 + i as f64 * 0.001))
                .collect();
            format!(
                r#"{{"type":"LineString","coordinates":[{}]}}"#,
                pts.join(",")
            )
        };
        s.load_inputs(
            &[
                (Role::LeftBank, bank(5.402)),
                (Role::RightBank, bank(5.400)),
            ],
            "2026-10-21",
        )
        .unwrap();
        s
    }

    fn mark(s: &AppState, input: &str) -> String {
        s.snapshot()["document"]["provenance"][input]["mark"]
            .as_str()
            .unwrap_or("")
            .to_string()
    }

    /// Every position of a map geometry value is a longitude and a latitude near the fixture.
    fn assert_lon_lat(g: &Value, what: &str) {
        let pts = owd_format::design::geojson::all_positions(g);
        assert!(pts.len() >= 2, "{what}: {} positions", pts.len());
        for p in pts {
            assert!(
                (-3.01..=-2.98).contains(&p[0]),
                "{what}: longitude {}",
                p[0]
            );
            assert!((5.39..=5.41).contains(&p[1]), "{what}: latitude {}", p[1]);
        }
    }

    #[test]
    fn the_map_geometry_carries_the_polygon_centreline_and_banks_in_lon_lat() {
        // MAP-1. The design keeps them in the project CRS (a UTM zone, in metres).
        let s = two_banks();
        let doc = s.snapshot()["document"].clone();
        assert_ne!(doc["project"]["crs"]["epsg"], 4326);
        let stored = doc["inputs"]["river_polygon"]["coordinates"][0][0][0]
            .as_f64()
            .unwrap();
        assert!(stored.abs() > 1000.0, "stored in metres: {stored}");
        let g = s.map_geometry().unwrap();
        assert_eq!(g["crs"], "EPSG:4326");
        assert_eq!(g["river_polygon"]["type"], "Polygon");
        assert_lon_lat(&g["river_polygon"], "river polygon");
        // The polygon goes whole: one position on the map for each one in the design.
        let ring = |v: &Value| v["coordinates"][0].as_array().unwrap().len();
        assert_eq!(
            ring(&g["river_polygon"]),
            ring(&doc["inputs"]["river_polygon"])
        );
        assert_eq!(g["centreline"]["type"], "LineString");
        assert_lon_lat(&g["centreline"], "centreline");
        let banks = g["banks"].as_array().unwrap();
        let sides: Vec<&str> = banks.iter().map(|b| b["side"].as_str().unwrap()).collect();
        assert_eq!(sides, ["left", "right"]);
        for b in banks {
            assert_eq!(b["line"]["type"], "LineString");
            assert_lon_lat(&b["line"], "bank");
        }
        // The box the map opens on holds the polygon.
        let bbox: Vec<f64> = g["bbox"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        for p in owd_format::design::geojson::all_positions(&g["river_polygon"]) {
            assert!(bbox[0] <= p[0] && p[0] <= bbox[2] && bbox[1] <= p[1] && p[1] <= bbox[3]);
        }
    }

    #[test]
    fn the_map_geometry_has_no_polygon_and_no_banks_when_the_design_has_none() {
        let mut s = AppState::new_design("Study", "2026-10-16");
        s.load_inputs(
            &[(
                Role::Centreline,
                r#"{"type":"LineString","coordinates":[[-3.0,5.40],[-2.995,5.401],[-2.99,5.40]]}"#
                    .into(),
            )],
            "2026-10-21",
        )
        .unwrap();
        let g = s.map_geometry().unwrap();
        assert!(g["river_polygon"].is_null());
        assert_eq!(g["banks"].as_array().unwrap().len(), 0);
        assert_lon_lat(&g["centreline"], "centreline");
        // A design with only a polygon opens the map on it.
        let mut p = AppState::new_design("Study", "2026-10-16");
        p.load_inputs(
            &[(
                Role::RiverPolygon,
                r#"{"type":"Polygon","coordinates":[[[-3.0,5.40],[-2.99,5.40],[-2.99,5.402],[-3.0,5.402],[-3.0,5.40]]]}"#
                    .into(),
            )],
            "2026-10-21",
        )
        .unwrap();
        let g = p.map_geometry().unwrap();
        assert_lon_lat(&g["river_polygon"], "river polygon");
        assert!(g["centreline"].is_null());
        assert!(!g["bbox"].is_null(), "the map opens on the polygon");
    }

    #[test]
    fn loaded_banks_are_marked_user_and_an_edit_marks_them_and_what_is_rebuilt_edited() {
        let mut s = two_banks();
        assert_eq!(
            (
                mark(&s, "left_bank").as_str(),
                mark(&s, "river_polygon").as_str()
            ),
            ("user", "")
        );
        s.edit_bank(
            Role::LeftBank,
            BankEdit::Move {
                index: 5,
                to: [-2.995, 5.4015],
            },
            "2026-10-21",
        )
        .unwrap();
        for input in ["left_bank", "river_polygon", "centreline"] {
            assert_eq!(mark(&s, input), "edited", "{input}");
        }
        assert_eq!(mark(&s, "right_bank"), "user");
        let doc = &s.snapshot()["document"]["inputs"];
        assert_eq!(doc["river_polygon"]["type"], "Polygon");
        assert_eq!(doc["centreline"]["type"], "LineString");
        assert_eq!(s.snapshot()["can_undo_bank_edit"], true);
        assert!(s.is_dirty());
    }

    #[test]
    fn a_refused_edit_changes_nothing_and_undo_brings_back_each_edit() {
        let mut s = two_banks();
        let start = s.snapshot();
        let e = s
            .edit_bank(
                Role::LeftBank,
                BankEdit::Move {
                    index: 5,
                    to: [-2.995, 5.399],
                },
                "2026-10-21",
            )
            .unwrap_err();
        assert!(e.contains("other bank"), "{e}");
        assert_eq!(s.snapshot(), start);
        s.edit_bank(Role::LeftBank, BankEdit::Delete { index: 3 }, "2026-10-21")
            .unwrap();
        s.edit_bank(
            Role::LeftBank,
            BankEdit::Add {
                after: 0,
                at: [-2.9995, 5.4021],
            },
            "2026-10-21",
        )
        .unwrap();
        s.undo_bank_edit().unwrap();
        s.undo_bank_edit().unwrap();
        assert_eq!(s.snapshot()["document"], start["document"]);
        assert_eq!(s.snapshot()["can_undo_bank_edit"], false);
        assert!(s.undo_bank_edit().unwrap_err().contains("no bank edit"));
    }

    #[test]
    fn a_bank_edit_makes_the_stages_after_the_inputs_stale() {
        let (mut s, _dir) = ready();
        assert_eq!(run(&mut s, "alignment", Some("rolling_circle")), Ok("done"));
        assert_eq!(stage_status(&s, "alignment"), "fresh");
        let bank = s.snapshot()["document"]["inputs"]["left_bank"]["coordinates"].clone();
        assert!(bank.as_array().unwrap().len() > 2);
        // Move the middle vertex a little in the project CRS's own metres, through its WGS84 place.
        let g = s.map_geometry().unwrap();
        let left = g["banks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["side"] == "left")
            .unwrap();
        let pts = left["line"]["coordinates"].as_array().unwrap();
        let mid = pts.len() / 2;
        let p = [
            pts[mid][0].as_f64().unwrap() + 1e-5,
            pts[mid][1].as_f64().unwrap() + 1e-5,
        ];
        s.edit_bank(
            Role::LeftBank,
            BankEdit::Move { index: mid, to: p },
            "2026-10-21",
        )
        .unwrap();
        assert_eq!(stage_status(&s, "alignment"), "stale");
    }

    #[test]
    fn a_design_of_a_project_names_its_dem_from_its_own_folder_with_no_disk_to_ask() {
        // The browser has no disk: the paths are compared by their names (PROJ-1).
        assert_eq!(
            lexical_relative(Path::new("design"), Path::new("terrain/d.tif")).as_deref(),
            Some("../terrain/d.tif")
        );
        assert_eq!(
            lexical_relative(Path::new("design"), Path::new("design/../terrain/d.tif")).as_deref(),
            Some("../terrain/d.tif")
        );
        assert_eq!(
            lexical_relative(Path::new(""), Path::new("d.tif")).as_deref(),
            Some("d.tif")
        );
        assert_eq!(lexical_relative(Path::new("/a"), Path::new("d.tif")), None);
        assert_eq!(
            lexical_relative(Path::new("a"), Path::new("../../d.tif")),
            None
        );

        let design = Path::new("no-such-project/design/reach-a.owd");
        let dem = Path::new("no-such-project/terrain/reach-a-dem.tif");
        // A design with no DEM takes the project's, named from the design's own folder.
        let empty = AppState::new_design("T", "2026-11-20").save_text();
        let (mut s, note) = AppState::open_in_project(
            design,
            &empty,
            Some((dem, DemFile::from_bytes(dem_bytes()))),
            "2026-11-20",
        )
        .unwrap();
        assert_eq!(
            s.snapshot()["document"]["inputs"]["dem"]["path"],
            "../terrain/reach-a-dem.tif"
        );
        assert!(s.is_dirty());
        assert!(note.unwrap().contains("../terrain/reach-a-dem.tif"));
        assert!(s.dem().is_some(), "the DEM is held for the stages");
        let saved = s.save_text_for(design);
        assert!(
            !saved.contains("no-such-project"),
            "no folder in the design"
        );

        // A design that names the same DEM beside itself is pointed at the project's, unsaved.
        let mut beside = AppState::new_design("T", "2026-11-20");
        beside
            .load_dem(Path::new("reach-a-dem.tif"), dem_bytes(), "2026-11-20")
            .unwrap();
        let text = beside.save_text();
        assert_eq!(
            AppState::dem_path(&text).as_deref(),
            Some("reach-a-dem.tif")
        );
        let (s, note) = AppState::open_in_project(
            design,
            &text,
            Some((dem, DemFile::from_bytes(dem_bytes()))),
            "2026-11-20",
        )
        .unwrap();
        assert_eq!(
            s.snapshot()["document"]["inputs"]["dem"]["path"],
            "../terrain/reach-a-dem.tif"
        );
        assert!(s.is_dirty());
        assert!(note.unwrap().contains("Save"));
        assert!(s.snapshot()["warnings"].as_array().unwrap().is_empty());

        // The relation already right: nothing changes, nothing to save.
        let right = s.save_text();
        let (s, note) = AppState::open_in_project(
            design,
            &right,
            Some((dem, DemFile::from_bytes(dem_bytes()))),
            "2026-11-20",
        )
        .unwrap();
        assert!(!s.is_dirty());
        assert_eq!(note, None);

        // Another DEM than the one recorded: the usual warning, and the design is left alone.
        let mut other = dem_bytes();
        let n = other.len();
        other[n - 1] ^= 0xff;
        let (s, note) = AppState::open_in_project(
            design,
            &text,
            Some((dem, DemFile::from_bytes(other))),
            "2026-11-20",
        )
        .unwrap();
        assert_eq!(note, None);
        assert!(!s.is_dirty());
        assert_eq!(
            s.snapshot()["document"]["inputs"]["dem"]["path"],
            "reach-a-dem.tif"
        );
        let warnings = s.snapshot()["warnings"].to_string();
        assert!(
            warnings.contains("has changed since its hash was recorded"),
            "{warnings}"
        );

        // No DEM in the project: the design opens as Open opens it.
        let (s, note) = AppState::open_in_project(design, &text, None, "2026-11-20").unwrap();
        assert_eq!(note, None);
        assert!(s.snapshot()["warnings"].to_string().contains("is missing"));
    }

    #[test]
    fn a_dem_is_referenced_by_a_path_relative_to_the_document_and_follows_a_save_as() {
        let (mut s, dir) = ready();
        assert_eq!(s.snapshot()["document"]["inputs"]["dem"]["path"], "dem.tif");
        let sub = dir.path().join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        s.saved(&sub.join("moved.owd"));
        assert_eq!(
            s.snapshot()["document"]["inputs"]["dem"]["path"],
            "../dem.tif"
        );
    }

    #[test]
    fn fetching_a_dem_needs_a_saved_design() {
        let (mut s, _dir) = ready();
        assert!(
            s.refuse_unsaved_fetch()
                .unwrap_err()
                .contains("save the design first")
        );
        s.saved(Path::new("/nonexistent/x.owd"));
        assert!(s.refuse_unsaved_fetch().is_ok());
    }

    #[test]
    fn the_sections_come_from_the_stored_stations_and_are_kept_until_the_design_changes() {
        let (mut s, _dir) = ready();
        run(&mut s, "alignment", Some("rolling_circle")).unwrap();
        // Before volumes have run there is no walk to draw.
        assert!(s.begin_walk("rolling-circle").run().is_err());
        run(&mut s, "volumes", None).unwrap();
        let first = s.begin_walk("rolling-circle").run().unwrap();
        let ls = first
            .session
            .long_section("rolling-circle", &first.walk)
            .unwrap();
        let row = &s.snapshot()["document"]["stages"]["volumes"]["results"];
        assert_eq!(
            ls["chainage_m"].as_array().unwrap().len() as u64,
            row["stations"].as_u64().unwrap()
        );
        // The app reads the volumes stage's stored stations, through the drawings' door: nothing
        // is walked again (spec 0017 ticket 10).
        use owd_format::design::sections::{COMPUTED_FOR_PROFILE, StationSource};
        assert_eq!(first.walk.source, StationSource::Stored);
        // A station with no stored profile has its one section cut again, never drawn from a
        // neighbour.
        let n = first.walk.walk.stations.len();
        // The example's line is long enough that most stations keep no profile: one must exist,
        // or this check proves nothing (QA on PR 568, finding 3).
        let bare = (0..n)
            .find(|&i| !first.walk.has_profile(i))
            .expect("a station with no stored profile");
        {
            let at = first.walk.walk.stations[bare].chainage_m;
            assert!(first.session.cross_section(&first.walk, at).is_err());
            let again = s
                .begin_walk("rolling-circle")
                .with_profiles_at(&[at])
                .run()
                .unwrap();
            assert_eq!(
                again.walk.source,
                StationSource::Computed {
                    reason: COMPUTED_FOR_PROFILE
                }
            );
            assert!(again.session.cross_section(&again.walk, at).is_ok());
        }
        s.keep_walk(&first);
        // Kept: the next job already holds it. A new water level changes the volumes' inputs: it is dropped.
        assert!(s.begin_walk("rolling-circle").cached.is_some());
        assert!(s.begin_walk("other").cached.is_none());
        s.set_water(37.0, None).unwrap();
        assert!(s.begin_walk("rolling-circle").cached.is_none());
        // And volumes are stale now, so there is no walk to make.
        assert!(
            s.begin_walk("rolling-circle")
                .run()
                .unwrap_err()
                .contains("stale")
        );
    }

    #[test]
    fn the_app_s_exports_equal_owd_export_on_the_saved_file() {
        let (mut s, dir) = ready();
        run(&mut s, "alignment", Some("rolling_circle")).unwrap();
        run(&mut s, "volumes", None).unwrap();
        let doc = dir.path().join("river.owd");
        std::fs::write(&doc, s.save_text()).unwrap();
        let (gj, csv) = (dir.path().join("o.geojson"), dir.path().join("o.csv"));
        let d = doc.to_string_lossy().into_owned();
        owd_cli::commands::export(&d, true, false, true, false, Some(&gj.to_string_lossy()))
            .unwrap_or_else(|f| panic!("{}", f.message));
        owd_cli::commands::export(&d, false, true, false, false, Some(&csv.to_string_lossy()))
            .unwrap_or_else(|f| panic!("{}", f.message));
        assert_eq!(
            s.export_geojson().unwrap(),
            std::fs::read_to_string(gj).unwrap()
        );
        assert_eq!(s.export_csv(), std::fs::read_to_string(csv).unwrap());
        // Both carry the label, and a table that has volumes carries them.
        assert!(
            s.export_csv()
                .starts_with("# Screening \u{2014} not for construction\n")
        );
        assert!(
            s.export_geojson()
                .unwrap()
                .contains("\"screening\": \"Screening \u{2014} not for construction\"")
        );
    }

    #[test]
    fn an_export_with_no_options_says_so_and_the_csv_is_just_the_label_and_header() {
        let s = AppState::new_design("Study", "2026-10-16");
        assert!(
            s.export_geojson()
                .unwrap_err()
                .contains("run the alignment stage")
        );
        assert_eq!(s.export_csv().lines().count(), 2);
    }

    #[test]
    fn saving_to_another_folder_keeps_the_run_stages_fresh() {
        let (mut s, dir) = ready();
        run(&mut s, "alignment", Some("rolling_circle")).unwrap();
        run(&mut s, "volumes", None).unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        s.saved(&sub.join("moved.owd"));
        assert_eq!(
            s.snapshot()["document"]["inputs"]["dem"]["path"],
            "../dem.tif"
        );
        assert_eq!(stage_status(&s, "volumes"), "fresh");
        // And the saved file reopens fresh, with the DEM found at the new relative path.
        let text = s.save_text();
        let dem = std::fs::read(dir.path().join("dem.tif")).unwrap();
        let again = AppState::open(&sub.join("moved.owd"), &text, Some(&dem)).unwrap();
        assert_eq!(stage_status(&again, "volumes"), "fresh");
    }

    /// A temporary folder that goes away with the test.
    mod tempdir {
        pub struct Dir(std::path::PathBuf);
        impl Dir {
            pub fn new() -> Dir {
                let n = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos();
                let p = std::env::temp_dir().join(
                    format!("owd-app-test-{n}-{:?}", std::thread::current().id())
                        .replace(['(', ')'], ""),
                );
                std::fs::create_dir_all(&p).unwrap();
                Dir(p)
            }
            pub fn path(&self) -> &std::path::Path {
                &self.0
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }
}
