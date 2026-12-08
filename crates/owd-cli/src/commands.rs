//! The `owd` subcommands. File, stdin, stdout and clock access live here.

use owd_core::rules::custom::{CustomVessel, Formation};
use owd_format::design::alignment::WIDTH_ONLY;
use owd_format::design::export::{failed_checks, no_feasible_line, notes_of};
use owd_format::design::geopackage;
use owd_format::design::{AlignMethod, DesignError, Role, Session, Stage, StageStatus};
use owd_format::sectioned::{DemFile, TerrainRef};
use owd_format::types::TerrainSampler;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::Path;

/// With `--strict` (ticket A13): a failed check on an option the command made or re-ran exits 1.
static STRICT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Turn `--strict` on or off for this process.
pub fn set_strict(on: bool) {
    STRICT.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The one exit rule for an option's failed checks (ticket A13), after the document is saved.
/// `failed` names them (empty: none). Without `--strict` they are a warning on stderr and the
/// command succeeds; with it, the same words and exit code 1.
pub(crate) fn option_checks_outcome(failed: &str) -> Result {
    if failed.is_empty() {
        return Ok(());
    }
    let message = format!("the design line fails: {failed}");
    if STRICT.load(std::sync::atomic::Ordering::Relaxed) {
        Err(Failure { message, code: 1 })
    } else {
        say!("owd: {message}");
        Ok(())
    }
}

/// What a design line's channel footprint enters (spec 0017 ticket 13), one line each: the no-go
/// area or the hard-exclusion ground, with the chainage from and to and the area, and the footprint
/// tested. Empty when the line has no `no_go_clear` check.
pub(crate) fn touched_text(option: &Value) -> String {
    let check = &option["checks"]["no_go_clear"];
    if !check.is_object() {
        return String::new();
    }
    let width = check["footprint_width_m"].as_f64().unwrap_or(f64::NAN);
    let mut out = String::new();
    for t in option["constraints_touched"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let what = if t["kind"] == owd_format::design::constraints::HARD_EXCLUSION_KIND {
            format!(
                "hard-exclusion ground in `{}`",
                t["name"].as_str().unwrap_or("?")
            )
        } else {
            format!(
                "the no-go area `{}` ({})",
                t["name"].as_str().unwrap_or("?"),
                t["kind"].as_str().unwrap_or("?")
            )
        };
        out.push_str(&format!(
            "\nthe line enters {what} from {:.0} m to {:.0} m, {:.0} m2 of its footprint: FAILS no_go_clear",
            t["from"].as_f64().unwrap_or(f64::NAN),
            t["to"].as_f64().unwrap_or(f64::NAN),
            t["area_m2"].as_f64().unwrap_or(f64::NAN),
        ));
    }
    out.push_str(&format!(
        "\nno-go areas and hard exclusions ({width:.1} m footprint, the straight bottom width only; \
         cut slopes and bend widening not tested): {}",
        if check["ok"] == true { "clear" } else { "FAILS no_go_clear" }
    ));
    out
}

/// The design sanity warnings of an option or a volumes row (`owd_core::sanity`), one line each on
/// stderr. They never change the exit code.
fn print_sanity(name: &str, v: &Value) {
    for w in v["sanity"]["warnings"].as_array().into_iter().flatten() {
        if let Some(w) = w.as_str() {
            say!("owd: warning: {name}: {w}");
        }
    }
}

/// A failed command: its message and exit code (1 a stale-stage refusal, a failed check of a
/// checking command, or with `--strict` a failed option check; 2 a usage or input error).
#[derive(Debug)]
pub struct Failure {
    pub message: String,
    pub code: u8,
}

pub type Result = core::result::Result<(), Failure>;

pub(crate) fn input_error(message: impl Into<String>) -> Failure {
    Failure {
        message: message.into(),
        code: 2,
    }
}

/// The command that runs a stage.
fn command_for(stage: Stage) -> &'static str {
    match stage {
        Stage::Sizing => "size",
        Stage::Alignment => "align",
        Stage::Optimise => "optimise",
        Stage::Volumes => "volumes",
    }
}

pub(crate) fn from_design(e: DesignError) -> Failure {
    match e {
        DesignError::StaleUpstream { stage, run_first } => Failure {
            message: format!(
                "the {} stage cannot run: {} is stale. Run `owd {}` first (or `owd run`).",
                stage.name(),
                run_first.name(),
                command_for(run_first)
            ),
            code: 1,
        },
        other => Failure {
            message: other.to_string(),
            code: 2,
        },
    }
}

fn read(path: &str) -> core::result::Result<String, Failure> {
    if path == "-" {
        let mut s = String::new();
        std::io::stdin()
            .read_to_string(&mut s)
            .map_err(|e| input_error(format!("cannot read stdin: {e}")))?;
        Ok(s)
    } else {
        std::fs::read_to_string(path).map_err(|e| input_error(format!("cannot read {path}: {e}")))
    }
}

/// The text of one input: GeoJSON as it is, or a GeoPackage layer turned into GeoJSON. A GeoPackage
/// layer is named `FILE#LAYER`; a file with one feature layer needs no name.
pub(crate) fn read_vector(spec: &str) -> core::result::Result<String, Failure> {
    let (path, layer) = if spec == "-" || Path::new(spec).exists() {
        (spec, None)
    } else {
        match spec.rsplit_once('#') {
            Some((p, l)) if !l.is_empty() => (p, Some(l)),
            _ => (spec, None),
        }
    };
    let bytes = if path == "-" {
        let mut b = Vec::new();
        std::io::stdin()
            .read_to_end(&mut b)
            .map_err(|e| input_error(format!("cannot read stdin: {e}")))?;
        b
    } else {
        std::fs::read(path).map_err(|e| input_error(format!("cannot read {path}: {e}")))?
    };
    if geopackage::is_geopackage(&bytes) {
        geopackage::to_geojson(&bytes, layer).map_err(|e| input_error(format!("{path}: {e}")))
    } else if layer.is_some() {
        Err(input_error(format!(
            "{path}: only a GeoPackage has layers, but this is not one"
        )))
    } else {
        String::from_utf8(bytes)
            .map_err(|_| input_error(format!("{path}: not GeoJSON text or a GeoPackage")))
    }
}

pub(crate) fn write(path: &str, text: &str) -> Result {
    if path == "-" {
        std::io::stdout()
            .write_all(text.as_bytes())
            .map_err(|e| input_error(format!("cannot write stdout: {e}")))
    } else if let Some(no) =
        crate::remote::refuse_output(path).or_else(|| crate::remote::refuse_write(path))
    {
        Err(input_error(no))
    } else {
        std::fs::write(path, text).map_err(|e| input_error(format!("cannot write {path}: {e}")))
    }
}

thread_local! {
    /// The Rule Set files of this run of `owd` (`--rule-set-file`, a global option).
    static RULE_SET_FILES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Set the Rule Set files (`--rule-set-file`) every design opened from now on loads. `owd` calls
/// this once, before the command.
pub fn use_rule_set_files(files: Vec<String>) {
    RULE_SET_FILES.with(|f| *f.borrow_mut() = files);
}

/// Open a design: its Rule Set files loaded, and its Rule Sets confirmed (ticket #491). A set the
/// design names that no built-in set or loaded file supplies, or a file that changed since the
/// design was sized, is refused with what to give.
pub(crate) fn open(path: &str) -> core::result::Result<Session, Failure> {
    let session = open_unconfirmed(path)?;
    match session.rule_set_problem() {
        Some(e) => Err(from_design(e)),
        None => Ok(session),
    }
}

/// Open a design with its Rule Set files loaded, without confirming its Rule Sets: for `owd size`,
/// which may choose others, and `owd status`.
fn open_unconfirmed(path: &str) -> core::result::Result<Session, Failure> {
    owd_format::design::check_file_name(path).map_err(from_design)?;
    let mut session = Session::open(&read(path)?).map_err(from_design)?;
    // A file from format 0.4 records no mouth: with no water level to tell, its DEM tells, when the
    // file beside the document is the one whose hash was recorded.
    if session.old_mouth_pending() {
        let dem = session
            .dem_path()
            .and_then(|p| dem_file(&doc_dir(path).join(p)).ok())
            .and_then(|b| {
                let b = owd_format::design::stage_terrain(&session, Some(&b)).ok()?;
                owd_shell::state::open_dem(b, None).ok()
            });
        let sampler = dem
            .as_ref()
            .and_then(|d| owd_format::design::terrain::dem_sampler(d, project_epsg(&session)).ok());
        session.settle_old_mouth(sampler.as_ref().map(|s| s as TerrainSampler));
    }
    // A file from an older format says what opening it changed (spec 0017: one design line).
    if !QUIET.load(std::sync::atomic::Ordering::Relaxed) {
        for n in session.open_notes() {
            say!("owd: note: {path}: {n}");
        }
    }
    load_rule_set_files(&mut session)?;
    attach_multiplier(path, &mut session);
    attach_features(path, &mut session);
    attach_structures_layer(path, &mut session);
    Ok(session)
}

/// Attach the structures layer the design names (spec 0030), from beside the document. A layer
/// edited since the design last saw it is read too, and the note says the structures changed.
fn attach_structures_layer(doc: &str, session: &mut Session) {
    let Some(p) = session.structures_layer_path().map(str::to_string) else {
        return;
    };
    let quiet = QUIET.load(std::sync::atomic::Ordering::Relaxed);
    let bytes = std::fs::read(doc_dir(doc).join(&p)).ok();
    let said = match bytes {
        None => session
            .structures_layer_warning(None)
            .map(|w| format!("warning: {w}")),
        Some(b) => match session.attach_structures_layer(&b) {
            Ok(note) => note.map(|n| format!("note: {doc}: {n}")),
            Err(e) => Some(format!("warning: {e}")),
        },
    };
    if let Some(line) = said
        && !quiet
    {
        say!("owd: {line}");
    }
}

/// Attach the feature files the design names (BLD-1: buildings, points of interest, settlements;
/// and roads), from beside the document, when each is the file whose hash was recorded. Otherwise
/// say so on stderr, as for the DEM: what reads them then goes without them, or refuses by name.
fn attach_features(doc: &str, session: &mut Session) {
    use owd_format::design::features::FeatureInput;
    for input in FeatureInput::ALL {
        let Some(p) = session.features_path(input).map(str::to_string) else {
            continue;
        };
        let bytes = std::fs::read(doc_dir(doc).join(&p)).ok();
        let warning = session.features_warning(input, bytes.as_deref());
        if let (None, Some(b)) = (&warning, &bytes)
            && let Err(e) = session.attach_features(input, b)
        {
            if !QUIET.load(std::sync::atomic::Ordering::Relaxed) {
                say!("owd: warning: {e}");
            }
            continue;
        }
        if let Some(w) = warning
            && !QUIET.load(std::sync::atomic::Ordering::Relaxed)
        {
            say!("owd: warning: {w}");
        }
    }
}

/// Attach the cut-rate multiplier raster the design names (spec 0017 ticket 13), from beside the
/// document, when it is the file whose hash was recorded. Otherwise say so on stderr: the stages
/// that read it then refuse by name; none reads it as 1.
fn attach_multiplier(doc: &str, session: &mut Session) {
    let Some(p) = session.multiplier_path().map(str::to_string) else {
        return;
    };
    let warn = |w: String| {
        if !QUIET.load(std::sync::atomic::Ordering::Relaxed) {
            say!("owd: warning: {w}");
        }
    };
    let at = doc_dir(doc).join(&p);
    match crate::remote::file_for(&at).unwrap_or_else(|| std::fs::read(&at)) {
        Ok(bytes) => {
            if let Err(e) = session.attach_multiplier(&bytes) {
                warn(e.to_string());
            }
        }
        Err(_) => warn(format!(
            "the cut-rate multiplier raster `{p}` is missing: the re-route and the volumes will \
             not run without it"
        )),
    }
}

/// Where a document's relative paths start: its own folder (the working folder for stdin).
pub(crate) fn doc_dir(doc: &str) -> std::path::PathBuf {
    match Path::new(doc).parent() {
        Some(p) if doc != "-" && !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    }
}

/// A file's path as the document records it: relative to the document's folder, with `/`.
pub(crate) fn relative_path(doc: &str, file: &str) -> String {
    relative_dem_path(doc, file)
}

/// The DEM path as the document records it: relative to the document's folder, with `/`.
fn relative_dem_path(doc: &str, dem: &str) -> String {
    let base = std::fs::canonicalize(doc_dir(doc)).ok();
    let full = std::fs::canonicalize(dem).ok();
    match (base, full) {
        (Some(b), Some(f)) => match f.strip_prefix(&b) {
            Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
            Err(_) => pathdiff(&b, &f),
        },
        _ => dem.to_string(),
    }
}

/// `target` relative to `base` (both absolute), using `..` where it must climb.
fn pathdiff(base: &Path, target: &Path) -> String {
    let b: Vec<_> = base.components().collect();
    let t: Vec<_> = target.components().collect();
    let common = b.iter().zip(&t).take_while(|(x, y)| x == y).count();
    let mut parts: Vec<String> = vec!["..".to_string(); b.len() - common];
    parts.extend(
        t[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    parts.join("/")
}

/// Open a document, find its DEM file and warn on stderr when the DEM is missing or has changed.
/// Returns the session and the DEM file's bytes, if the file exists.
pub(crate) fn open_with_dem(
    doc: &str,
) -> core::result::Result<(Session, Option<DemFile>), Failure> {
    with_dem(doc, open(doc)?)
}

/// The DEM bytes of an opened design, with the warning of a changed or missing file.
fn with_dem(
    doc: &str,
    session: Session,
) -> core::result::Result<(Session, Option<DemFile>), Failure> {
    let at = session.dem_path().map(|p| doc_dir(doc).join(p));
    let bytes = at.as_ref().and_then(|p| dem_file(p).ok());
    // A DEM over the web that was refused is said as the server answered, not as missing.
    let refused = match (&bytes, &at) {
        (None, Some(p)) => crate::remote::dem_refusal(p),
        _ => None,
    };
    if let Some(why) = refused {
        say!("owd: warning: the DEM could not be read over the web: {why}");
    } else if let Some(w) = session.dem_warning(bytes.as_ref()) {
        say!("owd: warning: {w}");
    }
    Ok((session, bytes))
}

/// A DEM file, read by range: a large tiled file is never read whole (COG-1).
pub(crate) fn dem_file(path: &std::path::Path) -> std::io::Result<DemFile> {
    // A DEM of a project read over the web: read by range, never downloaded whole.
    if let Some(web) = crate::remote::dem_for(path) {
        return web;
    }
    owd_format::sectioned::source::FileSource::open(path)
        .map(|f| DemFile::new(std::sync::Arc::new(f)))
        .map_err(std::io::Error::other)
}

/// The DEM as a terrain, for the stages that need one: in sections when it is a large tiled file,
/// else read whole within the terrain limit.
pub(crate) fn read_dem(file: &DemFile, what: &str) -> core::result::Result<TerrainRef, Failure> {
    owd_shell::state::open_dem(file, None).map_err(|e| input_error(format!("{what}: {e}")))
}

fn project_epsg(session: &Session) -> Option<u32> {
    session.document()["project"]["crs"]["epsg"]
        .as_u64()
        .map(|c| c as u32)
}

static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Stop `say` from printing: for a caller that runs the commands in process and owns stdout.
pub fn set_quiet(quiet: bool) {
    QUIET.store(quiet, std::sync::atomic::Ordering::Relaxed);
}

/// Print a result. When the document itself goes to stdout the result goes to stderr, so the two
/// never mix.
pub(crate) fn say(doc_on_stdout: bool, json_mode: bool, human: &str, value: Value) {
    if QUIET.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let text = if json_mode {
        format!("{value}\n")
    } else {
        format!("{human}\n")
    };
    if doc_on_stdout {
        eprint!("{text}");
    } else {
        print!("{text}");
    }
}

/// Where a command that rewrites a document puts it: `-o`, else back where it came from
/// (stdout if it came from stdin).
pub(crate) fn destination(doc: &str, output: &Option<String>) -> String {
    output.clone().unwrap_or_else(|| doc.to_string())
}

/// Today's date in UTC, `YYYY-MM-DD`, from the system clock.
pub(crate) fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    owd_format::design::date_from_unix(secs)
}

pub fn new(file: &str, title: &str, date: Option<&str>, json_mode: bool) -> Result {
    let date = date.map_or_else(today, str::to_string);
    let ok = date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    if !ok {
        return Err(input_error(format!(
            "`{date}` is not a date: use YYYY-MM-DD"
        )));
    }
    if title.trim().is_empty() {
        return Err(input_error("the title must not be empty"));
    }
    owd_format::design::check_file_name(file).map_err(from_design)?;
    let s = Session::new(title, &date);
    write(file, &s.to_text())?;
    say(
        file == "-",
        json_mode,
        &format!("created {file}: \"{title}\""),
        json!({"ok": true, "file": file, "title": title, "created": date}),
    );
    Ok(())
}

pub fn import(
    doc: &str,
    inputs: [(&str, Option<String>); 4],
    dem: Option<String>,
    water: WaterFlags,
    output: &Option<String>,
    json_mode: bool,
) -> Result {
    import_toward(
        doc,
        inputs,
        None,
        None,
        dem,
        water,
        SiteFlags::default(),
        FeatureFlags::default(),
        output,
        json_mode,
    )
}

/// The feature files of `owd import` (BLD-1): `--buildings`, `--points-of-interest`,
/// `--settlements`, `--roads`, and the building filters.
#[derive(Default)]
pub struct FeatureFlags {
    /// By `FeatureInput` order.
    pub files: [Option<String>; 4],
    pub min_confidence: Option<f64>,
    pub min_area_m2: Option<f64>,
    pub near_cut_m: Option<f64>,
}

impl FeatureFlags {
    fn any(&self) -> bool {
        self.files.iter().any(Option::is_some)
            || self.min_confidence.is_some()
            || self.min_area_m2.is_some()
            || self.near_cut_m.is_some()
    }
}

/// Record and read each feature file given, then the building filters; the lines to say.
fn import_features(
    doc: &str,
    session: &mut Session,
    f: &FeatureFlags,
) -> core::result::Result<Vec<String>, Failure> {
    use owd_format::design::features::FeatureInput;
    let mut lines = Vec::new();
    for (input, file) in FeatureInput::ALL.into_iter().zip(&f.files) {
        let Some(file) = file else { continue };
        let bytes =
            std::fs::read(file).map_err(|e| input_error(format!("cannot read {file}: {e}")))?;
        let rel = relative_dem_path(doc, file);
        let set = session
            .set_features(input, &rel, &bytes)
            .map_err(from_design)?;
        let mut line = format!(
            "{}: {} features, from {}",
            input.key(),
            set.features.len(),
            set.crs
        );
        if set.skipped > 0 {
            line.push_str(&format!(" ({} with no geometry left out)", set.skipped));
        }
        lines.push(line);
    }
    if f.min_confidence.is_some() || f.min_area_m2.is_some() || f.near_cut_m.is_some() {
        let mut b = session.building_filters();
        if let Some(v) = f.min_confidence {
            b.min_confidence = v;
        }
        if let Some(v) = f.min_area_m2 {
            b.min_area_m2 = v;
        }
        if let Some(v) = f.near_cut_m {
            b.near_cut_m = v;
        }
        session.set_building_filters(b).map_err(from_design)?;
    }
    if let Some(b) = session.feature_inputs().get("buildings") {
        lines.push(format!(
            "buildings counted: {} (below the confidence threshold {}: {}; below the smallest area {} m2: {})",
            b["counted"], b["min_confidence"], b["below_confidence"], b["min_area_m2"], b["below_area"]
        ));
    }
    Ok(lines)
}

/// `owd import` with the point the river flows towards (`--downstream LON,LAT`) and the river mouth
/// (`--mouth downstream|LON,LAT`), if given.
#[allow(clippy::too_many_arguments)]
pub fn import_toward(
    doc: &str,
    inputs: [(&str, Option<String>); 4],
    downstream: Option<&str>,
    mouth: Option<&str>,
    dem: Option<String>,
    water: WaterFlags,
    sites: SiteFlags,
    features: FeatureFlags,
    output: &Option<String>,
    json_mode: bool,
) -> Result {
    let roles = [
        Role::LeftBank,
        Role::RightBank,
        Role::Centreline,
        Role::RiverPolygon,
    ];
    // Text that is not two numbers is refused here; the range, by the session, in the words the
    // app shows.
    let downstream = downstream
        .map(|s| {
            lon_lat(s).map_err(|_| {
                input_error(format!(
                    "--downstream: `{s}` is not `LON,LAT` (for example -6.08,4.95)"
                ))
            })
        })
        .transpose()?;
    let mut texts: Vec<(Role, String)> = Vec::new();
    let mut stdin_used = doc == "-";
    for (role, (_, path)) in roles.into_iter().zip(inputs) {
        if let Some(path) = path {
            if path == "-" {
                if stdin_used {
                    return Err(input_error("only one input can be read from stdin"));
                }
                stdin_used = true;
            }
            texts.push((role, read_vector(&path)?));
        }
    }
    let has_water = water.level.is_some()
        || water.slope.is_some()
        || water.table.is_some()
        || water.pools.is_some();
    if texts.is_empty()
        && dem.is_none()
        && !has_water
        && mouth.is_none()
        && !features.any()
        && sites.file.is_none()
    {
        return Err(input_error(
            "nothing to import: give --left-bank, --right-bank, --centreline, --polygon, --dem, a water level, --mouth, --weir-sites or --buildings",
        ));
    }
    // The document is read first when it is on stdin: stdin can be read once.
    let mut session = open(doc)?;
    let items: Vec<(Role, &str)> = texts.iter().map(|(r, t)| (*r, t.as_str())).collect();
    let bytes = match &dem {
        Some(path) => Some(
            dem_file(std::path::Path::new(path))
                .map_err(|e| input_error(format!("cannot read {path}: {e}")))?,
        ),
        None => None,
    };
    let dem_path = dem.as_deref().map(|p| relative_dem_path(doc, p));
    let terrain = match (&dem, &dem_path, &bytes) {
        (Some(name), Some(path), Some(file)) => Some(owd_shell::import::Terrain {
            path,
            name,
            file,
            limit_bytes: None,
        }),
        _ => None,
    };
    let (report, read_dem) = if items.is_empty() && terrain.is_none() {
        (
            owd_format::design::ImportReport {
                project_epsg: project_epsg(&session).unwrap_or(0),
                inputs: Vec::new(),
                warnings: Vec::new(),
            },
            None,
        )
    } else {
        let done =
            owd_shell::import::import_toward(&mut session, &items, terrain, &today(), downstream)
                .map_err(|e| match e {
                owd_shell::import::ImportError::Design(e) => from_design(e),
                owd_shell::import::ImportError::Terrain(m) => input_error(m),
            })?;
        (done.report, done.dem)
    };
    // The mouth before the water level of this import, so that level counts from the mouth.
    let mut mouth_note = None;
    if let Some(m) = mouth {
        // The DEM of this import, else the one the design names (when it is the recorded file).
        let dem = match read_dem {
            Some(d) => Some(d),
            None => session
                .dem_path()
                .and_then(|p| dem_file(&doc_dir(doc).join(p)).ok())
                .and_then(|b| {
                    let b = owd_format::design::stage_terrain(&session, Some(&b)).ok()?;
                    owd_shell::state::open_dem(b, None).ok()
                }),
        };
        let sampler = match &dem {
            Some(d) => Some(
                owd_format::design::terrain::dem_sampler(d, project_epsg(&session))
                    .map_err(from_design)?,
            ),
            None => None,
        };
        let r = owd_shell::import::set_mouth(
            &mut session,
            m,
            sampler.as_ref().map(|s| s as TerrainSampler),
        )
        .map_err(from_design)?;
        mouth_note = Some(r);
    }
    apply_water(&mut session, &water)?;
    // The weir sites after the mouth and the river, so they count from the mouth (spec 0029).
    let site_count = match &sites.file {
        Some(path) => Some(
            session
                .import_weir_sites(&read(path)?, sites.snap_m)
                .map_err(from_design)?,
        ),
        None => None,
    };
    let feature_lines = import_features(doc, &mut session, &features)?;
    if dem.is_some() && water.holds_bathymetry {
        session
            .set_dem_holds_bathymetry(true)
            .map_err(from_design)?;
    }
    let dest = destination(doc, output);
    write(&dest, &session.to_text())?;
    let human = {
        let mut lines = vec![format!("project CRS: EPSG:{}", report.project_epsg)];
        for (name, src, n) in &report.inputs {
            let unit = if name == "dem" { "pixels" } else { "positions" };
            lines.push(format!("{name}: {n} {unit}, from {src}"));
        }
        if let Some(m) = &mouth_note {
            lines.push(format!(
                "mouth: ({:.1}, {:.1}){}",
                m.point[0],
                m.point[1],
                if m.turned {
                    ": the river was turned to run from it; the later stages are stale"
                } else {
                    ""
                }
            ));
            lines.extend(m.notes.iter().map(|n| format!("note: {n}")));
        }
        if let Some(n) = site_count {
            let s = session.weir_sites();
            let fixed = s
                .iter()
                .filter(|x| x.site_use == owd_format::design::weir_sites::SiteUse::Fixed)
                .count();
            lines.push(format!(
                "weir sites: {n} ({fixed} fixed, {} candidate)",
                n - fixed
            ));
        }
        lines.extend(feature_lines.iter().cloned());
        // What the bank checks found, after the other lines.
        lines.extend(report.warnings.iter().map(|w| format!("warning: {w}")));
        lines.join("\n")
    };
    let inputs_json: Vec<Value> = report
        .inputs
        .iter()
        .map(|(n, c, k)| json!({"input": n, "source_crs": c, "positions": k}))
        .collect();
    say(
        dest == "-",
        json_mode,
        &human,
        json!({
            "ok": true, "project_epsg": report.project_epsg, "inputs": inputs_json,
            "warnings": report.warnings,
            "features": session.feature_inputs(),
            "weir_sites": site_count.map(|_| json!(session.weir_sites())),
            "mouth": mouth_note.as_ref().map(|m| json!({
                "point": m.point, "turned": m.turned, "notes": m.notes,
            })),
        }),
    );
    Ok(())
}

/// The weir sites the search went through and the weirs it chose, numbered from the mouth:
///
/// ```text
/// weir sites: 12 from the engineer (3 fixed, 9 candidate); 5 used
///   weir  site  use        river km  lift m  pool m
///   1     W03   fixed         4.200     2.0     2.0
/// ```
fn weir_site_table(cascade: &Value) -> String {
    let s = &cascade["sites"];
    let n = |k: &str| s[k].as_u64().unwrap_or(0);
    let mut lines = vec![format!(
        "weir sites: {} from the engineer ({} fixed, {} candidate); {} used",
        n("given"),
        n("fixed"),
        n("candidate"),
        n("used")
    )];
    let weirs = cascade["weirs"].as_array().cloned().unwrap_or_default();
    if !weirs.is_empty() {
        lines.push("  weir  site  use        river km  lift m  pool m".into());
    }
    let f = |w: &Value, k: &str| w[k].as_f64().unwrap_or(f64::NAN);
    for (i, w) in weirs.iter().enumerate() {
        lines.push(format!(
            "  {:<5} {:<5} {:<10} {:>8.3} {:>7.1} {:>7.1}",
            i + 1,
            w["site_id"].as_str().unwrap_or(""),
            w["use"].as_str().unwrap_or(""),
            f(w, "river_chainage_m") / 1000.0,
            f(w, "lift_m"),
            f(w, "pool_level_m")
        ));
    }
    lines.join("\n")
}

/// The choices of `owd size`.
pub struct SizeFlags {
    pub rule_sets: Vec<String>,
    pub set_inputs: Vec<String>,
    pub vessel: Option<String>,
    pub draught: Option<f64>,
    /// `--custom-vessel NAME` and its fields (spec 0015 T1).
    pub custom: Option<CustomFlags>,
}

/// The flags of a custom vessel; `--draught` is its draught.
pub struct CustomFlags {
    pub name: String,
    pub loa: Option<f64>,
    pub beam: Option<f64>,
    pub formation: Option<String>,
    pub abreast: Option<u32>,
    pub in_line: Option<u32>,
    pub gb_class: Option<String>,
    pub air_draught: Option<f64>,
    pub deadweight: Option<f64>,
}

impl CustomFlags {
    /// The custom vessel, or the flag it lacks.
    fn vessel(self, draught: Option<f64>) -> core::result::Result<CustomVessel, Failure> {
        let need = |x: Option<f64>, flag: &str| {
            x.ok_or_else(|| input_error(format!("--custom-vessel needs {flag}")))
        };
        let formation = self
            .formation
            .ok_or_else(|| input_error("--custom-vessel needs --formation (motor or convoy)"))?;
        Ok(CustomVessel {
            name: self.name,
            loa_m: need(self.loa, "--loa")?,
            beam_m: need(self.beam, "--beam")?,
            draught_m: need(draught, "--draught")?,
            formation: Formation::parse(&formation)
                .map_err(|e| input_error(format!("--formation: {}", e.raw_message())))?,
            n_abreast: self.abreast,
            n_in_line: self.in_line,
            gb_class: self.gb_class,
            air_draught_m: self.air_draught,
            deadweight_t: self.deadweight,
        })
    }
}

/// Load each Rule Set file of the run (`--rule-set-file`) into the session, through the loader the
/// built-in sets take. The one loader: every command reaches it through `open`.
fn load_rule_set_files(session: &mut Session) -> Result {
    let files = RULE_SET_FILES.with(|f| f.borrow().clone());
    for f in &files {
        let text = std::fs::read_to_string(f)
            .map_err(|e| input_error(format!("cannot read the Rule Set file `{f}`: {e}")))?;
        session
            .load_rule_set(&text)
            .map_err(|e| input_error(format!("{f}: {e}")))?;
    }
    Ok(())
}

pub fn size(doc: &str, flags: SizeFlags, output: &Option<String>, json_mode: bool) -> Result {
    // Opened first: when the document comes from stdin it must be read before anything else.
    let mut session = open_unconfirmed(doc)?;
    // With no set chosen here the design keeps its own: they must be there to size with.
    if flags.rule_sets.is_empty()
        && let Some(e) = session.rule_set_problem()
    {
        return Err(from_design(e));
    }
    let settings = &session.document()["stages"]["sizing"]["settings"];
    // The vessel: a new custom vessel, a class, or the one the design has (a class or a custom one).
    enum Choice {
        Class(String, Option<f64>),
        Custom(CustomVessel),
    }
    let choice = match (flags.custom, &flags.vessel) {
        (Some(c), _) => Choice::Custom(c.vessel(flags.draught)?),
        (None, Some(v)) => Choice::Class(v.clone(), flags.draught),
        (None, None) => match (
            session.custom_vessel(),
            settings["vessel_standard_id"].as_str(),
        ) {
            (Some(c), _) if flags.draught.is_none() => Choice::Custom(c),
            (Some(_), _) => {
                return Err(input_error(
                    "the design has a custom vessel: give its draught with --custom-vessel NAME \
                     --loa .. --beam .. --draught .. --formation ..",
                ));
            }
            (None, Some(v)) => Choice::Class(
                v.to_string(),
                flags.draught.or_else(|| settings["draught_m"].as_f64()),
            ),
            (None, None) => {
                return Err(input_error(
                    "choose a vessel class with --vessel, or a custom vessel with --custom-vessel",
                ));
            }
        },
    };
    let mut inputs = Vec::new();
    for kv in &flags.set_inputs {
        let (k, v) = kv
            .split_once('=')
            .ok_or_else(|| input_error(format!("--set-input `{kv}`: write it as NAME=VALUE")))?;
        inputs.push((k.trim(), v.trim()));
    }
    let ids: Vec<&str> = flags.rule_sets.iter().map(String::as_str).collect();
    session.set_rule_sets(&ids, &inputs).map_err(from_design)?;
    match &choice {
        Choice::Class(v, draught) => session.set_vessel(v, *draught).map_err(from_design)?,
        Choice::Custom(c) => {
            session.set_custom_vessel(c).map_err(from_design)?;
        }
    }
    session.run_stage(Stage::Sizing).map_err(from_design)?;
    let vessel = session.vessel_label().unwrap_or_default();
    let dest = destination(doc, output);
    write(&dest, &session.to_text())?;
    let shape = session.document()["stages"]["sizing"]["results"].clone();
    let f = |k: &str| shape[k].as_f64().unwrap_or(f64::NAN);
    let mut human = format!(
        "{} x {}: bottom width {:.1} m, R_min {:.0} m, design depth {:.2} m",
        shape["rule_sets"].as_str().unwrap_or(""),
        vessel,
        f("bottom_width_straight_m"),
        f("min_bend_radius_m"),
        f("design_depth_m")
    );
    for w in shape["warnings"].as_array().into_iter().flatten() {
        if let Some(w) = w.as_str() {
            human.push_str(&format!("\nwarning: {w}"));
        }
    }
    human
        .push_str("\nEvery Rule is unverified until a second reader checks it against its source.");
    say(
        dest == "-",
        json_mode,
        &human,
        json!({"ok": true, "sizing": shape}),
    );
    Ok(())
}

/// `owd trace`: the full Rule Trace, rebuilt from the document.
pub fn trace(doc: &str, option: Option<&str>, station_m: f64, json_mode: bool) -> Result {
    if !(station_m.is_finite() && station_m > 0.0) {
        return Err(input_error(
            "--station-m must be a positive number of metres",
        ));
    }
    // the active option, one station per reach; a named option, at the stations of its line
    let session = open(doc)?;
    let session = match option {
        Some(o) => session.with_option(o).map_err(from_design)?,
        None => session,
    };
    let name = session
        .option_name(session.active_option())
        .unwrap_or_default()
        .to_string();
    let line = match option {
        Some(_) => Some(
            session
                .design_lines()
                .first()
                .and_then(|l| l["id"].as_str())
                .map(str::to_string)
                .ok_or_else(|| {
                    input_error(format!(
                        "the option {name} has no design line to trace: run `owd align` first"
                    ))
                })?,
        ),
        None => None,
    };
    let t = session
        .rule_trace(line.as_deref(), station_m)
        .map_err(from_design)?;
    let mut human = format!(
        "# {}\n# {}\n# option: {name}\n# sets: {}\n# vessel: {}\n",
        t["notice"].as_str().unwrap_or(""),
        t["rules_notice"].as_str().unwrap_or(""),
        t["sets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        t["vessel"].as_str().unwrap_or("none")
    );
    human.push_str("rule\tobject\tvalue\tcompare\tlimit\tmargin\toutcome\tgoverning\tstatus\n");
    let cell = |v: &Value| match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    for r in t["rows"].as_array().into_iter().flatten() {
        human.push_str(
            &[
                cell(&r["rule"]),
                cell(&r["object"]),
                cell(&r["value"]),
                cell(&r["compare"]),
                cell(&r["limit"]),
                cell(&r["margin"]),
                cell(&r["outcome"]),
                if r["governing"] == true {
                    "governing".into()
                } else {
                    String::new()
                },
                cell(&r["status"]),
            ]
            .join("\t"),
        );
        human.push('\n');
    }
    say(false, json_mode, human.trim_end(), t);
    Ok(())
}

/// `owd waterway add`: mark a reach of the river.
pub fn waterway_add(
    doc: &str,
    from: f64,
    to: Option<f64>,
    waterway: &str,
    claim: bool,
    output: &Option<String>,
    json_mode: bool,
) -> Result {
    let mut session = open(doc)?;
    session
        .add_waterway_reach(from, to, waterway, claim)
        .map_err(from_design)?;
    let dest = destination(doc, output);
    write(&dest, &session.to_text())?;
    let human = format!(
        "marked {} m to {} as {waterway}{}; the sizing stage is now stale",
        from,
        to.map_or("the end of the river".to_string(), |t| format!("{t} m")),
        if claim {
            ", with the reduced-radius claim"
        } else {
            ""
        }
    );
    say(
        dest == "-",
        json_mode,
        &human,
        json!({"ok": true, "waterway_reaches": session.waterway_reaches()}),
    );
    Ok(())
}

/// `owd waterway list`.
pub fn waterway_list(doc: &str, json_mode: bool) -> Result {
    let session = open(doc)?;
    let reaches = session.waterway_reaches();
    let human = if reaches.is_empty() {
        "no reach marked: the whole river is a free-flowing river with no claim".to_string()
    } else {
        reaches
            .iter()
            .map(|r| {
                format!(
                    "{} m to {}: {}, reduced_radius_claim {}",
                    r["start_m"],
                    r["end_m"]
                        .as_f64()
                        .map_or("the end".to_string(), |e| format!("{e} m")),
                    r["waterway"].as_str().unwrap_or(""),
                    r["reduced_radius_claim"].as_str().unwrap_or("")
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    say(
        false,
        json_mode,
        &human,
        json!({"waterway_reaches": reaches}),
    );
    Ok(())
}

/// `owd waterway remove`.
pub fn waterway_remove(doc: &str, from: f64, output: &Option<String>, json_mode: bool) -> Result {
    let mut session = open(doc)?;
    session.remove_waterway_reach(from).map_err(from_design)?;
    let dest = destination(doc, output);
    write(&dest, &session.to_text())?;
    say(
        dest == "-",
        json_mode,
        &format!("removed the reach from {from} m"),
        json!({"ok": true, "waterway_reaches": session.waterway_reaches()}),
    );
    Ok(())
}

/// `owd rules`: the Rule Sets, one set with its Rules (`show ID`), or the Measures (`--measures`).
pub fn rules(action: Option<&str>, id: Option<&str>, measures: bool, json_mode: bool) -> Result {
    use owd_core::rules::engine;
    let mut session = Session::new("", "");
    load_rule_set_files(&mut session)?;
    let lib = session.rule_set_library();
    if measures {
        let human: Vec<String> = engine::MEASURES
            .iter()
            .map(|(m, what)| format!("{m} (m): {what}"))
            .collect();
        let js: Vec<Value> = engine::MEASURES
            .iter()
            .map(|(m, what)| json!({"id": m, "unit": "m", "object": engine::CHANNEL, "what": what}))
            .collect();
        say(false, json_mode, &human.join("\n"), json!({"measures": js}));
        return Ok(());
    }
    match (action, id) {
        (None, None) => {
            let human: Vec<String> = lib
                .sets()
                .iter()
                .map(|s| {
                    format!(
                        "{}  {}  ({} Rules, hash {})",
                        s.key(),
                        s.title,
                        s.rules.len(),
                        &s.hash[..12]
                    )
                })
                .collect();
            let js: Vec<Value> = lib
                .sets()
                .iter()
                .map(|s| json!({"id": s.id, "version": s.version, "title": s.title, "hash": s.hash, "rules": s.rules.len()}))
                .collect();
            say(
                false,
                json_mode,
                &human.join("\n"),
                json!({"rule_sets": js}),
            );
            Ok(())
        }
        (Some("show"), Some(id)) => {
            let set = lib
                .lookup(id)
                .ok_or_else(|| input_error(format!("unknown Rule Set `{id}`; see `owd rules`")))?;
            let rules: Vec<Value> = set
                .rules
                .iter()
                .map(|r| {
                    json!({
                        "id": r.id,
                        "title": r.title,
                        "origin": r.origin.key(),
                        "status": if r.verified.is_some() { "verified" } else { "unverified" },
                        "measure": r.measure.id,
                        "consequence": r.consequence.key(),
                        "sizes": r.sizes,
                        "evaluated": r.evaluated,
                        "finding": r.finding,
                    })
                })
                .collect();
            say(
                false,
                json_mode,
                arc_rules::load::describe(set).trim_end(),
                json!({"id": set.id, "version": set.version, "title": set.title, "hash": set.hash, "rules": rules}),
            );
            Ok(())
        }
        _ => Err(input_error(
            "use `owd rules`, `owd rules show ID` or `owd rules --measures`",
        )),
    }
}

/// The water level flags: a constant, a straight fall along the river chainage, or a table.
#[derive(Default, Debug, Clone)]
pub struct WaterFlags {
    pub level: Option<f64>,
    pub slope: Option<f64>,
    pub table: Option<String>,
    /// A pool table: one row per pool, `chainage_m,level_m` (ticket C24).
    pub pools: Option<String>,
    /// The DEM given holds the river bed (#363).
    pub holds_bathymetry: bool,
}

/// `owd import --weir-sites FILE [--site-snap METRES]` (spec 0029).
#[derive(Default)]
pub struct SiteFlags {
    pub file: Option<String>,
    pub snap_m: Option<f64>,
}

/// Set the document's water level profile from the flags, if any were given. A level alone is a
/// constant; with a slope it is the level at the river's start, falling that much per metre.
fn apply_water(session: &mut Session, w: &WaterFlags) -> Result {
    if let Some(path) = &w.pools {
        if w.level.is_some() || w.slope.is_some() || w.table.is_some() {
            return Err(input_error(
                "give the water level as a pool table or as a level, a slope or a table, not both",
            ));
        }
        let text = read(path)?;
        return session.set_water_pools_text(&text).map_err(from_design);
    }
    if let Some(path) = &w.table {
        if w.level.is_some() || w.slope.is_some() {
            return Err(input_error(
                "give the water level as a table or as a level and a slope, not both",
            ));
        }
        let text = read(path)?;
        let mut points = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = line.split(',').map(str::trim).collect();
            match (
                f.first().and_then(|x| x.parse::<f64>().ok()),
                f.get(1).and_then(|x| x.parse::<f64>().ok()),
            ) {
                (Some(c), Some(l)) if f.len() == 2 => points.push([c, l]),
                _ if n == 0 => {} // a header line
                _ => {
                    return Err(input_error(format!(
                        "{path}, line {}: expected `chainage_m,level_m`",
                        n + 1
                    )));
                }
            }
        }
        return session.set_water_profile(&points).map_err(from_design);
    }
    match (w.level, w.slope) {
        (None, None) => Ok(()),
        (Some(l), None) => session.set_water_profile(&[[0.0, l]]).map_err(from_design),
        (Some(l), Some(k)) => session.set_water_fall(l, k).map_err(from_design),
        (None, Some(_)) => Err(input_error(
            "--water-slope needs --water-level (the level at the start)",
        )),
    }
}

/// The flags of `owd align`.
#[derive(Default)]
pub struct AlignFlags {
    pub step: Option<f64>,
    pub passes: Option<u32>,
    pub chord: Option<f64>,
    pub dem: Option<String>,
    pub water_level: Option<f64>,
    pub water_slope: Option<f64>,
    pub corridors: Option<String>,
    pub fairness_weight: Option<f64>,
    /// `--use-water`: `true` or `false`, as typed.
    pub use_water: Option<String>,
    /// River-following: `--seed-tolerance`, `--force-cut ID=on|off|rule`, `--shift true|false`.
    pub seed_tolerance: Option<f64>,
    pub force_cut: Vec<String>,
    pub shift: Option<String>,
}

pub fn align(
    doc: &str,
    method: &str,
    flags: AlignFlags,
    output: &Option<String>,
    json_mode: bool,
) -> Result {
    // `given` runs the line the design keeps in its settings (`owd design-line` gives one).
    let method = AlignMethod::from_name(method).ok_or_else(|| {
        input_error(format!(
            "unknown method `{method}`: use rolling-circle, reroute, centreline, or given (the \
             line `owd design-line` gave), or river-following"
        ))
    })?;
    let use_water = match flags.use_water.as_deref().map(str::trim) {
        None => None,
        Some("true") => Some(true),
        Some("false") => Some(false),
        Some(other) => {
            return Err(input_error(format!(
                "--use-water must be true or false, not `{other}`"
            )));
        }
    };
    if use_water.is_some() && method != AlignMethod::RollingCircle {
        return Err(input_error("--use-water is for the rolling circle only"));
    }
    let rf_flags =
        flags.seed_tolerance.is_some() || !flags.force_cut.is_empty() || flags.shift.is_some();
    if rf_flags && method != AlignMethod::RiverFollowing {
        return Err(input_error(
            "--seed-tolerance, --force-cut and --shift are for the river-following line only",
        ));
    }
    let mut session = open(doc)?;
    // The river-following settings are stored in the design, as the app sets them.
    if rf_flags {
        let mut set = serde_json::Map::new();
        if let Some(t) = flags.seed_tolerance {
            set.insert("seed_tolerance_m".into(), json!(t));
        }
        if let Some(v) = flags.shift.as_deref().map(str::trim) {
            let on = match v {
                "true" => true,
                "false" => false,
                other => {
                    return Err(input_error(format!(
                        "--shift must be true or false, not `{other}`"
                    )));
                }
            };
            set.insert("shift".into(), json!(on));
        }
        if !flags.force_cut.is_empty() {
            let stored = session.alignment_settings().map_err(from_design)?;
            let mut force = stored.river_following.cut_force.clone();
            for f in &flags.force_cut {
                let (id, v) = f.split_once('=').ok_or_else(|| {
                    input_error(format!(
                        "--force-cut takes ID=on, ID=off or ID=rule, not `{f}`"
                    ))
                })?;
                match v.trim() {
                    "on" => {
                        force.insert(id.trim().to_string(), true);
                    }
                    "off" => {
                        force.insert(id.trim().to_string(), false);
                    }
                    "rule" => {
                        force.remove(id.trim());
                    }
                    other => {
                        return Err(input_error(format!(
                            "--force-cut takes on, off or rule after `=`, not `{other}`"
                        )));
                    }
                }
            }
            set.insert("cut_force".into(), json!(force));
        }
        session
            .set_alignment_settings(method, &Value::Object(set))
            .map_err(from_design)?;
    }
    // Stored in the design's settings, as the app shell sets it; the run then reads it there.
    if let Some(on) = use_water {
        session
            .set_alignment_settings(method, &json!({"use_water": on}))
            .map_err(from_design)?;
    }
    let mut overrides = serde_json::Map::new();
    let mut put = |k: &str, v: Value| {
        overrides.insert(k.to_string(), v);
    };
    match method {
        AlignMethod::RollingCircle => {
            if let Some(v) = flags.step {
                put("step_m", json!(v));
            }
            if let Some(v) = flags.passes {
                put("passes", json!(v));
            }
        }
        AlignMethod::Reroute => {
            if let Some(list) = &flags.corridors {
                let parsed: core::result::Result<Vec<f64>, _> =
                    list.split(',').map(|x| x.trim().parse::<f64>()).collect();
                let parsed = parsed
                    .map_err(|_| input_error(format!("--corridors must be numbers: `{list}`")))?;
                put("corridor_sweep_m", json!(parsed));
            }
            if let Some(v) = flags.fairness_weight {
                put("fairness_weight", json!(v));
            }
        }
        // The river centreline as it is, and a given line: no flag but `--chord` applies.
        AlignMethod::Centreline | AlignMethod::Given => {}
        AlignMethod::RiverFollowing => {}
    }
    if let Some(v) = flags.chord {
        put("check_chord_m", json!(v));
    }
    let overrides = Value::Object(overrides);
    if matches!(method, AlignMethod::Reroute | AlignMethod::RiverFollowing)
        && (method == AlignMethod::Reroute
            || flags.water_level.is_some()
            || flags.water_slope.is_some())
    {
        apply_water(
            &mut session,
            &WaterFlags {
                level: flags.water_level,
                slope: flags.water_slope,
                table: None,
                pools: None,
                holds_bathymetry: false,
            },
        )?;
    } else if flags.water_level.is_some() || flags.water_slope.is_some() {
        return Err(input_error(
            "--water-level and --water-slope are for the re-route and the river-following line only",
        ));
    }
    // The re-route samples a DEM, by the terrain rule the other stages follow: a DEM given here is
    // read and becomes the document's DEM reference; otherwise the one the document names, when it
    // is there with its recorded hash. A missing or changed file is refused by name.
    let dem = match method {
        // The river-following line reads the DEM when the design has one, and runs on plan area
        // when it has none.
        AlignMethod::RiverFollowing if flags.dem.is_some() || session.dem_path().is_some() => {
            let bytes = session
                .dem_path()
                .and_then(|p| dem_file(&doc_dir(doc).join(p)).ok());
            stage_dem(
                &mut session,
                doc,
                bytes.as_ref(),
                &flags.dem,
                "align --method river-following",
            )?
        }
        AlignMethod::Reroute => {
            let bytes = session
                .dem_path()
                .and_then(|p| dem_file(&doc_dir(doc).join(p)).ok());
            stage_dem(
                &mut session,
                doc,
                bytes.as_ref(),
                &flags.dem,
                "align --method reroute",
            )?
        }
        _ if flags.dem.is_some() => {
            return Err(input_error(
                "--dem is for the re-route and the river-following line only",
            ));
        }
        _ => None,
    };
    let sampler = match &dem {
        Some(d) => Some(
            owd_format::design::terrain::dem_sampler(d, project_epsg(&session))
                .map_err(from_design)?,
        ),
        None => None,
    };
    session
        .align(
            method,
            &overrides,
            sampler
                .as_ref()
                .map(|s| s as &dyn Fn(&[f64], &[f64]) -> Vec<f64>),
        )
        .map_err(from_design)?;
    let dest = destination(doc, output);
    write(&dest, &session.to_text())?;
    // The alignment's own line (a pool lattice from an earlier run is stale now).
    let option = owd_format::design::design_line::alignment_line_of(session.document())
        .map_or(Value::Null, |l| l.to_view());
    let c = &option["checks"];
    let failed = failed_checks(&option);
    let ok = failed.is_empty();
    print_sanity(option["name"].as_str().unwrap_or(method.name()), &option);
    let mut human = format!(
        "{}: minimum radius {:.0} m on a {:.0} m chord against R_min {:.0} m: {}",
        option["name"].as_str().unwrap_or(method.name()),
        c["measured_min_radius_m"].as_f64().unwrap_or(f64::NAN),
        c["radius_check_chord_m"].as_f64().unwrap_or(f64::NAN),
        c["r_min_m"].as_f64().unwrap_or(f64::NAN),
        if c["radius_ok"].as_bool() == Some(true) {
            "ok"
        } else {
            "FAILS R_min"
        }
    );
    if let Some(st) = c["fits_in_water"]["stretches"].as_array() {
        human.push_str(&format!(
            "\nfits in water ({}): {}",
            WIDTH_ONLY,
            if st.is_empty() {
                "ok".to_string()
            } else {
                format!("FAILS at {} stretch(es)", st.len())
            }
        ));
    }
    if c["join_guard"]["ok"].as_bool() == Some(false) {
        human.push_str("\njoin guard: FAILS");
    }
    if no_feasible_line(&option) {
        human.push_str("\nNO FEASIBLE LINE: every bend is infeasible; the line is not a design");
    }
    human.push_str(&touched_text(&option));
    // Issue #367: a failed design line is saved, marked failed, and the summary says so.
    if !ok {
        human.push_str(&format!(
            "\nthe design line is saved, marked failed: {}",
            failed.join(", ")
        ));
    }
    say(
        dest == "-",
        json_mode,
        &human,
        json!({"ok": ok, "failed_checks": failed, "design_line": option}),
    );
    option_checks_outcome(&failed.join(", "))
}

/// The DEM for a stage that needs one. A DEM given with `--dem` is read and recorded as the
/// document's reference. Otherwise the one the document names must be there and must be the file
/// whose hash was recorded (the terrain rule, [`owd_format::design::stage_terrain`]). `command` is
/// the stage's command as a user types it before `--dem`, for the messages.
fn stage_dem(
    session: &mut Session,
    doc: &str,
    bytes: Option<&DemFile>,
    flag: &Option<String>,
    command: &str,
) -> core::result::Result<Option<TerrainRef>, Failure> {
    use owd_format::design::NoTerrain;
    if let Some(path) = flag {
        let b = dem_file(std::path::Path::new(path))
            .map_err(|e| input_error(format!("cannot read {path}: {e}")))?;
        let d = read_dem(&b, path)?;
        session.set_dem(&relative_dem_path(doc, path), &b, &*d);
        return Ok(Some(d));
    }
    let stage = command.split_whitespace().next().unwrap_or(command);
    match owd_format::design::stage_terrain(session, bytes) {
        Ok(b) => Ok(Some(read_dem(b, session.dem_path().unwrap_or("DEM"))?)),
        Err(NoTerrain::Changed(p)) => Err(input_error(format!(
            "the DEM `{p}` has changed since its hash was recorded, so the {stage} stage will not run on it. \
             To accept the new file run `owd {command} --dem {p}`."
        ))),
        Err(NoTerrain::Missing(p))
            if let Some(why) = crate::remote::dem_refusal(&doc_dir(doc).join(&p)) =>
        {
            Err(input_error(format!(
                "the DEM `{p}` could not be read over the web, so the {stage} stage cannot run: {why}"
            )))
        }
        Err(NoTerrain::Missing(p)) => Err(input_error(format!(
            "the DEM `{p}` is missing: the {stage} stage cannot run without it. \
             Put the file back, or point to another with `owd {command} --dem FILE`."
        ))),
        Err(NoTerrain::NotNamed) => Ok(None),
    }
}

/// The flags of `owd optimise`.
pub struct OptimiseFlags {
    pub dem: Option<String>,
    pub base_level: Option<f64>,
    pub sites: Option<String>,
    pub lifts: Option<String>,
    pub wet_weight: Option<f64>,
    pub dry_weight: Option<f64>,
    pub length_weight: Option<f64>,
    pub land_weight: Option<f64>,
    pub corridor_limit: Option<bool>,
    pub flood_cost_per_ha: Option<f64>,
    pub max_above_bank: Option<f64>,
    pub flood_distance: Option<f64>,
    pub building_cost: Option<f64>,
    pub building_min_depth: Option<f64>,
    pub flood_report: bool,
    pub seams_on_straights: Option<bool>,
    pub free_seams: Option<bool>,
    pub seam_window: Option<f64>,
    pub seam_offset: Option<f64>,
    pub seam_heading_tol: Option<f64>,
    pub min_straight: Option<f64>,
    pub weir_straight: Option<f64>,
    pub model: Option<String>,
    pub method: Option<String>,
    pub window_length: Option<f64>,
    pub threads: Option<i64>,
}

fn number_list(flag: &str, list: &str) -> core::result::Result<Vec<f64>, Failure> {
    list.split(',')
        .map(|x| x.trim().parse::<f64>())
        .collect::<core::result::Result<Vec<f64>, _>>()
        .map_err(|_| input_error(format!("{flag} must be numbers, comma separated: `{list}`")))
}

pub fn optimise(
    doc: &str,
    flags: OptimiseFlags,
    output: &Option<String>,
    json_mode: bool,
) -> Result {
    let (mut session, bytes) = open_with_dem(doc)?;
    let mut overrides = serde_json::Map::new();
    for (k, v) in [
        ("base_level_m", flags.base_level),
        ("wet_weight", flags.wet_weight),
        ("dry_weight", flags.dry_weight),
        ("length_weight", flags.length_weight),
        ("land_weight", flags.land_weight),
        ("flood_cost_per_ha", flags.flood_cost_per_ha),
        ("max_above_bank_m", flags.max_above_bank),
        ("flood_distance_m", flags.flood_distance),
        ("building_cost", flags.building_cost),
        ("building_min_depth_m", flags.building_min_depth),
        ("seam_window_m", flags.seam_window),
        ("seam_offset_m", flags.seam_offset),
        ("seam_heading_tol_deg", flags.seam_heading_tol),
        ("min_straight_m", flags.min_straight),
        ("weir_straight_m", flags.weir_straight),
    ] {
        if let Some(v) = v {
            overrides.insert(k.into(), json!(v));
        }
    }
    for (k, on) in [
        ("corridor_limit", flags.corridor_limit),
        ("seams_on_straights", flags.seams_on_straights),
        ("free_seams", flags.free_seams),
    ] {
        if let Some(on) = on {
            overrides.insert(k.into(), json!(on));
        }
    }
    if flags.flood_report {
        overrides.insert("flood_report".into(), json!(true));
    }
    if let Some(m) = &flags.model {
        overrides.insert("cut_model".into(), json!(m));
    }
    // The window optimiser is the refine stage (spec 0034): its method and flags are refused here,
    // before any work, with the way to it. `--method lattice` names the only method.
    if flags.method.as_deref().is_some_and(|m| m != "lattice")
        || flags.window_length.is_some()
        || flags.threads.is_some()
    {
        return Err(input_error(owd_format::design::refine::USE_REFINE));
    }
    if let Some(l) = &flags.sites {
        overrides.insert(
            "candidate_sites_m".into(),
            json!(number_list("--sites", l)?),
        );
    }
    if let Some(l) = &flags.lifts {
        overrides.insert("lifts_m".into(), json!(number_list("--lifts", l)?));
    }
    let dem = stage_dem(&mut session, doc, bytes.as_ref(), &flags.dem, "optimise")?;
    let sampler = match &dem {
        Some(d) => Some(
            owd_format::design::terrain::dem_sampler(d, project_epsg(&session))
                .map_err(from_design)?,
        ),
        None => None,
    };
    session
        .run_optimise(
            &Value::Object(overrides),
            sampler.as_ref().map(|s| s as TerrainSampler),
        )
        .map_err(from_design)?;
    let dest = destination(doc, output);
    write(&dest, &session.to_text())?;
    let res = session.document()["stages"]["optimise"]["results"].clone();
    // The optimise stage's own line, also when a refined line is read after it.
    let option = res["design_line"].clone();
    // The sanity warnings, a pool join that breaks R_min among them (issue #6).
    print_sanity(option["name"].as_str().unwrap_or("Pool lattice"), &option);
    let weirs: Vec<String> = res["cascade"]["weirs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|w| {
            format!(
                "{:.0} m -> pool {:.1} m",
                w["chainage_m"].as_f64().unwrap_or(f64::NAN),
                w["pool_level_m"].as_f64().unwrap_or(f64::NAN)
            )
        })
        .collect();
    let c = &option["checks"];
    let radius = c["radius_ok"].as_bool().unwrap_or(false);
    // R_min, and a line that crosses itself (issue #569), are both failed checks.
    let failed: Vec<&str> = if radius {
        failed_checks(&option)
    } else {
        let mut f = failed_checks(&option);
        if !f.contains(&"R_min") {
            f.insert(0, "R_min");
        }
        f
    };
    let ok = failed.is_empty();
    // The engineer's weir sites (spec 0029): which were used, as a table; with none, says so.
    let weir_line = match (
        res["cascade"]["sites"].is_object(),
        res["cascade"]["note"].as_str(),
    ) {
        (_, Some(note)) => format!("weirs: none ({note})"),
        (true, None) => weir_site_table(&res["cascade"]),
        (false, None) if weirs.is_empty() => "weirs: none".to_string(),
        (false, None) => format!("weirs: {}", weirs.join(", ")),
    };
    // The locks and weirs lined up with the channel (spec 0050), after the weir list.
    let weir_line =
        match serde_json::from_value::<owd_format::design::lineup::Lineup>(res["lineup"].clone()) {
            Ok(l) => format!("{weir_line}\n{}", l.table().trim_end()),
            Err(_) => weir_line,
        };
    let mut human = format!(
        "{weir_line}\nPool lattice: {} pool(s) re-routed, minimum radius {:.0} m on a {:.0} m chord against R_min {:.0} m: {}",
        option["details"]["n_replaced"],
        c["measured_min_radius_m"].as_f64().unwrap_or(f64::NAN),
        c["radius_check_chord_m"].as_f64().unwrap_or(f64::NAN),
        c["r_min_m"].as_f64().unwrap_or(f64::NAN),
        if radius { "ok" } else { "FAILS R_min" }
    );
    if let Some(at) = c["no_self_crossing"]["first_crossing_m"].as_f64() {
        human.push_str(&format!(
            "\nthe line crosses itself near {at:.0} m along the line: FAILS no_self_crossing"
        ));
    }
    human.push_str(&flood_text(&res["cascade"]["flood"]));
    // With no DEM the stage ran on plan area: say so beside the result, not only in a warning.
    if option["details"]["optimised_on"] == "plan_area" {
        human.push_str(&format!(
            "\noptimised on plan area, not volume (no DEM): land weight {} m3 per m2{}",
            option["details"]["land_weight"],
            if option["details"]["land_weight_defaulted"] == true {
                " (the default with no DEM)"
            } else {
                ""
            }
        ));
    }
    human.push_str(&touched_text(&option));
    if !ok {
        human.push_str(&format!(
            "\nthe design line is saved, marked failed: {}",
            failed.join(", ")
        ));
    }
    say(
        dest == "-",
        json_mode,
        &human,
        json!({"ok": ok, "failed_checks": failed, "cascade": res["cascade"], "pools": res["pools"], "design_line": option}),
    );
    option_checks_outcome(&failed.join(", "))
}

/// What the pools flood, as `owd optimise` prints it: nothing when the flood terms are off.
fn flood_text(flood: &Value) -> String {
    let Some(pools) = flood["pools"].as_array() else {
        return String::new();
    };
    let n = |v: &Value, d: usize| match v.as_f64() {
        Some(x) => format!("{x:.d$}"),
        None => "-".to_string(),
    };
    let mut out = format!(
        "\nflooded land outside the river polygon: {} ha, flood cost {} at {} per ha (cut cost {})",
        n(&flood["flooded_ha"], 1),
        n(&flood["flood_cost"], 0),
        n(&flood["flood_cost_per_ha"], 0),
        n(&flood["cut_cost"], 0),
    );
    if let Some(limit) = flood["max_above_bank_m"].as_f64() {
        out.push_str(&format!("; no pool more than {limit} m above bank-full"));
    }
    out.push_str(&format!(
        "\nbank-full is {}",
        flood["bank_full"].as_str().unwrap_or("an estimate")
    ));
    out.push_str(
        "\n  pool (m along the line) | level m | lift m | flooded ha | above bank-full m, lower / upper end | over the DEM river level m, lower / upper end",
    );
    for p in pools {
        out.push_str(&format!(
            "\n  {} to {} | {} | {} | {}{} | {} / {} | {} / {}",
            n(&p["start_m"], 0),
            n(&p["end_m"], 0),
            n(&p["level_m"], 2),
            n(&p["lift_m"], 2),
            n(&p["flooded_ha"], 1),
            if p["reaches_limit"] == json!(true) {
                " or more (the water reaches the edge of the flood grid)"
            } else {
                ""
            },
            n(&p["above_bank_lower_m"], 2),
            n(&p["above_bank_upper_m"], 2),
            n(&p["depth_over_river_lower_m"], 2),
            n(&p["depth_over_river_upper_m"], 2),
        ));
    }
    out.push_str(&buildings_text(flood));
    out
}

/// The buildings and the settlement land the pools flood, as `owd optimise` prints them (BLD-1).
fn buildings_text(flood: &Value) -> String {
    let mut out = String::new();
    let b = &flood["buildings"];
    if b.is_object() {
        let n = |k: &str| b[k].as_u64().unwrap_or(0);
        out.push_str(&format!(
            "\nbuildings flooded (the weir search's rule, water at least {} m deep): {} of {} loaded, building cost {} at {} a building; counted apart: {} below the confidence threshold {}, {} below the smallest area",
            b["min_depth_m"], n("flooded"), n("loaded"),
            b["building_cost"].as_f64().map_or("-".into(), |x| format!("{x:.0}")),
            b["cost_per_building"], n("flooded_below_confidence"), b["min_confidence"], n("flooded_below_area"),
        ));
        if let Some(bands) = b["by_confidence"].as_object() {
            let parts: Vec<String> = bands
                .iter()
                .filter(|(_, v)| v.as_u64() != Some(0))
                .map(|(k, v)| format!("{k}: {v}"))
                .collect();
            if !parts.is_empty() {
                out.push_str(&format!("\n  flooded by confidence: {}", parts.join(", ")));
            }
        }
        if let Some(pools) = flood["pools"].as_array() {
            let per: Vec<String> = pools
                .iter()
                .enumerate()
                .map(|(i, p)| format!("pool {}: {}", i + 1, p["buildings_flooded"]))
                .collect();
            out.push_str(&format!("\n  by pool: {}", per.join(", ")));
        }
        for f in b["first"].as_array().into_iter().flatten() {
            out.push_str(&format!(
                "\n  building {} at {}, {} (pool {}, {} m along the line, {} m deep)",
                f["id"].as_str().unwrap_or("?"),
                f["lon_lat"][0],
                f["lon_lat"][1],
                f["pool"],
                f["chainage_m"],
                f["depth_m"]
            ));
        }
    }
    if let Some(ha) = flood["settlement_flooded_ha"].as_f64() {
        out.push_str(&format!(
            "\nsettlement land flooded (the weir search's rule): {ha:.1} ha; a report, not a cost"
        ));
    }
    out
}

/// The flags of `owd volumes`.
pub struct VolumesFlags {
    pub dem: Option<String>,
    pub model: Option<String>,
    pub water_level: Option<f64>,
    pub water_slope: Option<f64>,
    pub station: Option<f64>,
    pub maxw: Option<f64>,
}

pub fn volumes(doc: &str, flags: VolumesFlags, output: &Option<String>, json_mode: bool) -> Result {
    let (mut session, bytes) = open_with_dem(doc)?;
    let mut overrides = serde_json::Map::new();
    if let Some(m) = &flags.model {
        overrides.insert("cut_model".into(), json!(m));
    }
    for (k, v) in [("station_m", flags.station), ("maxw_m", flags.maxw)] {
        if let Some(v) = v {
            overrides.insert(k.into(), json!(v));
        }
    }
    apply_water(
        &mut session,
        &WaterFlags {
            level: flags.water_level,
            slope: flags.water_slope,
            table: None,
            pools: None,
            holds_bathymetry: false,
        },
    )?;
    let dem = stage_dem(&mut session, doc, bytes.as_ref(), &flags.dem, "volumes")?;
    let sampler = match &dem {
        Some(d) => Some(
            owd_format::design::terrain::dem_sampler(d, project_epsg(&session))
                .map_err(from_design)?,
        ),
        None => None,
    };
    session
        .run_volumes(
            &Value::Object(overrides),
            sampler.as_ref().map(|s| s as TerrainSampler),
        )
        .map_err(from_design)?;
    let dest = destination(doc, output);
    write(&dest, &session.to_text())?;
    let rows = owd_format::design::volume_rows_of(session.document());
    let mut human = Vec::new();
    let mut all_ok = true;
    // The design line's failed checks, as this command reads them: in the JSON and on stderr.
    let mut json_rows = Vec::new();
    let mut fails = Vec::new();
    for r in &rows {
        print_sanity(r["name"].as_str().unwrap_or("?"), r);
        // Issue #366: an option with no feasible line is not a design: flagged, whatever its radius.
        let nfl = r["no_feasible_line"] == true;
        let ok = r["radius_ok"].as_bool().unwrap_or(false) && !nfl;
        all_ok &= ok;
        let failed: Vec<&str> = [
            (nfl, "no_feasible_line"),
            (!r["radius_ok"].as_bool().unwrap_or(false), "R_min"),
        ]
        .into_iter()
        .filter_map(|(f, name)| f.then_some(name))
        .collect();
        if !failed.is_empty() {
            fails.push(format!(
                "{} ({})",
                r["name"].as_str().unwrap_or("?"),
                failed.join(", ")
            ));
        }
        let mut row = r.clone();
        row["failed_checks"] = json!(failed);
        json_rows.push(row);
        let f = |k: &str| r[k].as_f64().unwrap_or(f64::NAN);
        human.push(format!(
            "{}: dredge {:.0} m3, dry cut {:.0} m3, tallest face {:.1} m{}",
            r["name"].as_str().unwrap_or("?"),
            f("dredge_m3"),
            f("excav_m3"),
            f("max_face_h_m"),
            if nfl {
                "  [FAILS no_feasible_line: not a design]"
            } else if ok {
                ""
            } else {
                "  [FAILS R_min]"
            }
        ));
        // The sampling error beside the totals: the totals are the mean of the walks at every place.
        let s = &r["sampling"];
        if let (Some(walks), Some(band), Some(lo), Some(hi)) = (
            s["walks"].as_u64(),
            s["band_m3"].as_f64(),
            s["one_walk_min_m3"].as_f64(),
            s["one_walk_max_m3"].as_f64(),
        ) {
            human.push(format!(
                "  total cut {:.0} m3, +/- {band:.0} m3 by where the sections fall: the mean of \
                 {walks} walks of the {:.0} m stations, each moved on {:.1} m; one walk alone reads \
                 {lo:.0} to {hi:.0} m3",
                f("total_m3"),
                s["slice_m"].as_f64().unwrap_or(f64::NAN) * walks as f64,
                s["slice_m"].as_f64().unwrap_or(f64::NAN),
            ));
        }
    }
    // The buildings and the channel (BLD-1): a report, read from the volumes' own stations.
    let conflicts = session
        .channel(sampler.as_ref().map(|s| s as TerrainSampler))
        .ok()
        .and_then(|c| session.building_conflicts(&c));
    if let Some(c) = &conflicts {
        human.push(building_conflict_line(c));
    }
    say(
        dest == "-",
        json_mode,
        &human.join("\n"),
        json!({"ok": all_ok, "design_line": json_rows.first(), "buildings": conflicts}),
    );
    option_checks_outcome(&fails.join("; "))
}

/// The buildings and the channel (BLD-1) for a report: the channel read on the DEM the design
/// recorded, when it is there. `None` with no buildings loaded.
pub(crate) fn building_conflicts_of(session: &Session, dem: Option<&DemFile>) -> Option<Value> {
    session.features(owd_format::design::features::FeatureInput::Buildings)?;
    let terrain = dem.and_then(|b| {
        let b = owd_format::design::stage_terrain(session, Some(b)).ok()?;
        owd_shell::state::open_dem(b, None).ok()
    });
    let sampler = terrain
        .as_ref()
        .and_then(|d| owd_format::design::terrain::dem_sampler(d, project_epsg(session)).ok());
    let channel = session
        .channel(sampler.as_ref().map(|s| s as TerrainSampler))
        .ok()?;
    session.building_conflicts(&channel)
}

/// The buildings and the channel in one line (BLD-1).
pub(crate) fn building_conflict_line(c: &Value) -> String {
    let n = |k: &str| c[k].as_u64().unwrap_or(0);
    format!(
        "buildings: {} in the cut, {} within {} m of it, {} on land a cut-through severs (and {}, {}, {} below the confidence or area thresholds); a report, not a cost",
        n("taken"),
        n("near"),
        c["near_cut_m"],
        n("severed"),
        n("taken_apart"),
        n("near_apart"),
        n("severed_apart")
    )
}

/// Largest number of tiles one `fetch-dem` will take: a reach this wide wants a DEM of its own.
const MAX_TILES: usize = 16;

pub fn fetch_dem(
    doc: &str,
    margin: f64,
    mirror: Option<&str>,
    bbox: Option<&str>,
    json_mode: bool,
) -> Result {
    fetch_dem_with(doc, margin, mirror, bbox, json_mode, &crate::fetch::Mirror)
}

/// `--bbox west,south,east,north` in degrees.
fn parse_bbox(s: &str) -> core::result::Result<[f64; 4], Failure> {
    let bad = || {
        input_error(format!(
            "`{s}` is not `west,south,east,north` in degrees (for example -6.2,4.9,-5.9,5.2)"
        ))
    };
    let v: Vec<f64> = s
        .split(',')
        .map(|x| x.trim().parse::<f64>())
        .collect::<core::result::Result<_, _>>()
        .map_err(|_| bad())?;
    let [w, so, e, n] = v[..] else {
        return Err(bad());
    };
    if !(w < e
        && so < n
        && w.abs() <= 180.0
        && e.abs() <= 180.0
        && so.abs() <= 90.0
        && n.abs() <= 90.0)
    {
        return Err(bad());
    }
    Ok([w, so, e, n])
}

/// `fetch-dem` with the fetcher given, so a test can serve a recorded response. Progress prints on
/// stderr.
pub fn fetch_dem_with(
    doc: &str,
    margin: f64,
    mirror: Option<&str>,
    bbox: Option<&str>,
    json_mode: bool,
    fetcher: &dyn crate::fetch::Fetcher,
) -> Result {
    let report = crate::reach_fetch::stderr_reporter();
    fetch_dem_watched(
        doc,
        margin,
        mirror,
        bbox,
        json_mode,
        fetcher,
        &report,
        &|| false,
    )
}

/// `fetch-dem` reporting each tile to `report`, and stopping before the next tile once `stop` says
/// so (#320). The document is written only at the end, so a stopped fetch leaves it as it was.
#[allow(clippy::too_many_arguments)]
pub fn fetch_dem_watched(
    doc: &str,
    margin: f64,
    mirror: Option<&str>,
    bbox: Option<&str>,
    json_mode: bool,
    fetcher: &dyn crate::fetch::Fetcher,
    report: &dyn Fn(&owd_reach::Step),
    stop: &dyn Fn() -> bool,
) -> Result {
    use owd_format::design::dem_source::{
        COPERNICUS_NOTICE, DEFAULT_MIRROR, SOURCE_NAME, mosaic, tiles_for, write_geotiff,
    };
    if doc == "-" {
        return Err(input_error(
            "fetch-dem writes files next to the document: give a file, not `-`",
        ));
    }
    // A design read over the web: the DEM cannot go beside it, so nothing is downloaded.
    if let Some(no) = crate::remote::read_only(
        doc,
        "fetch-dem writes the DEM beside the design: copy the project folder to this computer and \
         run it there",
    ) {
        return Err(input_error(no));
    }
    if !(margin.is_finite() && margin >= 0.0) {
        return Err(input_error(
            "--margin must be a number of metres, 0 or more",
        ));
    }
    let mut session = open(doc)?;
    let mirror = mirror.unwrap_or(DEFAULT_MIRROR);
    // The box the DEM must cover: the one given, else the document's river, else its reach.
    let bbox = match bbox {
        Some(b) => {
            let b = owd_reach::dem::widen(parse_bbox(b)?, margin);
            (b[0], b[1], b[2], b[3])
        }
        None => session.extent_wgs84(margin).map_err(from_design)?,
    };
    let tiles = tiles_for(bbox);
    if tiles.len() > MAX_TILES {
        return Err(input_error(format!(
            "the reach needs {} tiles; fetch-dem takes at most {MAX_TILES}. Give a DEM of your own",
            tiles.len()
        )));
    }
    let dir = doc_dir(doc);
    let stem = Path::new(doc)
        .file_stem()
        .map_or("design".to_string(), |s| s.to_string_lossy().into_owned());
    let tiles_dir_name = format!("{stem}-dem");
    let tiles_dir = dir.join(&tiles_dir_name);
    let recorded = session.dem_source_tiles();

    // Look at every file first, so a refusal changes nothing.
    let mut plan = Vec::new();
    for t in &tiles {
        let rel = format!("{tiles_dir_name}/{}.tif", t.name());
        let path = dir.join(&rel);
        let found = match std::fs::read(&path) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(input_error(format!("cannot read {rel}: {e}"))),
        };
        if let Some(b) = &found {
            let have = owd_format::design::hash::sha256_hex(b);
            match recorded.iter().find(|r| r.name == t.name()) {
                Some(r) if r.sha256 == have => {}
                Some(r) => {
                    return Err(input_error(format!(
                        "{rel} exists and its hash ({have}) differs from the one recorded ({}). \
                         Refusing to overwrite it: move it away, or restore the file.",
                        r.sha256
                    )));
                }
                None => {
                    return Err(input_error(format!(
                        "{rel} exists but the channel design has no record of it. \
                         Refusing to overwrite it: move it away first."
                    )));
                }
            }
        }
        plan.push((*t, rel, path, found));
    }

    let mut records = Vec::new();
    let mut dems = Vec::new();
    let mut fetched = 0;
    let mut withheld: Vec<owd_format::design::dem_source::TileId> = Vec::new();
    let total = plan.len();
    for (i, (t, rel, path, found)) in plan.into_iter().enumerate() {
        if stop() {
            return Err(input_error("cancelled: the channel design is as it was"));
        }
        report(&owd_reach::Step::new(i + 1, total, "fetching DEM tile"));
        let bytes = match found {
            Some(b) => b,
            None => {
                let b = match fetcher.get(t, mirror) {
                    Ok(b) => b,
                    Err(crate::fetch::GetError::Withheld) => {
                        withheld.push(t);
                        continue;
                    }
                    Err(crate::fetch::GetError::Failed(m)) => return Err(input_error(m)),
                };
                std::fs::create_dir_all(&tiles_dir).map_err(|e| {
                    input_error(format!("cannot create {}: {e}", tiles_dir.display()))
                })?;
                std::fs::write(&path, &b)
                    .map_err(|e| input_error(format!("cannot write {rel}: {e}")))?;
                fetched += 1;
                b
            }
        };
        let tile = owd_format::geotiff::read_bytes(&bytes)
            .map_err(|e| input_error(format!("{rel}: {e}")))?;
        dems.push((tile, bytes.clone()));
        records.push(crate::fetch::record(t, mirror, &rel, &bytes));
    }

    if !withheld.is_empty() {
        // Named, never skipped: a DEM with a missing tile has a hole.
        return Err(input_error(owd_reach::dem::withheld_message(
            &withheld
                .iter()
                .map(|t| owd_reach::dem::DemTile(*t))
                .collect::<Vec<_>>(),
        )));
    }
    // One tile is the DEM as it is. Tiles on one grid are joined into one file, with no resampling.
    let (dem_rel, dem_bytes, dem) = if dems.len() == 1 {
        let (d, b) = dems.remove(0);
        (records[0].file.clone(), b, d)
    } else {
        let joined = mosaic(&dems.iter().map(|(d, _)| d.clone()).collect::<Vec<_>>())
            .map_err(input_error)?;
        let bytes = write_geotiff(&joined).map_err(input_error)?;
        let rel = format!("{stem}-dem.tif");
        let path = dir.join(&rel);
        if let Ok(existing) = std::fs::read(&path) {
            let have = owd_format::design::hash::sha256_hex(&existing);
            let want = session.document()["inputs"]["dem"]["sha256"].as_str();
            if have != owd_format::design::hash::sha256_hex(&bytes) && want != Some(have.as_str()) {
                return Err(input_error(format!(
                    "{rel} exists and is not the file this channel design recorded. \
                     Refusing to overwrite it: move it away first."
                )));
            }
        }
        std::fs::write(&path, &bytes)
            .map_err(|e| input_error(format!("cannot write {rel}: {e}")))?;
        (rel, bytes, joined)
    };
    session.set_dem(&dem_rel, &dem_bytes, &dem);
    session.set_dem_source(&records).map_err(from_design)?;
    // Every generated input says where it came from (spec 0012): a `default`, with the DEM notice.
    let made = today();
    let rec = owd_reach::provenance::provenance_record(
        "cop-dem-glo30",
        &made,
        owd_format::design::provenance::Mark::Default,
        false,
    )
    .map_err(input_error)?;
    session.set_provenance("dem", rec).map_err(from_design)?;

    let notice = format!(
        "{SOURCE_NAME}\n\n{COPERNICUS_NOTICE}\n\nTiles:\n{}\n",
        records
            .iter()
            .map(|r| format!(
                "  {}  sha256 {}  {} bytes  {}",
                r.file, r.sha256, r.bytes, r.url
            ))
            .collect::<Vec<_>>()
            .join("\n")
    );
    std::fs::create_dir_all(&tiles_dir)
        .map_err(|e| input_error(format!("cannot create {}: {e}", tiles_dir.display())))?;
    write(&tiles_dir.join("NOTICE.txt").to_string_lossy(), &notice)?;
    write(doc, &session.to_text())?;
    let human = format!(
        "{} tile(s) for the reach, {} downloaded; DEM: {dem_rel}\n{COPERNICUS_NOTICE}",
        records.len(),
        fetched
    );
    say(
        false,
        json_mode,
        &human,
        json!({
            "ok": true, "dem": dem_rel, "downloaded": fetched,
            "tiles": records.iter().map(|r| json!({
                "name": r.name, "file": r.file, "sha256": r.sha256, "bytes": r.bytes, "url": r.url,
            })).collect::<Vec<_>>(),
            "licence": COPERNICUS_NOTICE,
        }),
    );
    Ok(())
}

/// `owd export --geojson --limits`: the channel limits of each option, in the project CRS or with
/// `wgs84` in longitude and latitude, to `output` (or stdout).
pub fn export_limits(doc: &str, wgs84: bool, output: Option<&str>) -> Result {
    let session = open(doc)?;
    let text = session.export_limits_geojson(wgs84).map_err(from_design)?;
    write(output.unwrap_or("-"), &text)
}

/// `owd import --banks FILE`: the banks, the river polygon and what the source says about them,
/// from one bank dataset file, through the one import of the shell.
pub fn import_banks(doc: &str, file: &str, output: &Option<String>, json_mode: bool) -> Result {
    let text = std::fs::read_to_string(file)
        .map_err(|e| input_error(format!("cannot read {file}: {e}")))?;
    let mut session = open(doc)?;
    let report = owd_shell::import::import_bank_dataset(&mut session, &text, &today())
        .map_err(|e| match e {
            owd_shell::import::ImportError::Design(e) => from_design(e),
            owd_shell::import::ImportError::Terrain(m) => input_error(m),
        })?
        .report;
    let dest = destination(doc, output);
    write(&dest, &session.to_text())?;
    let mut lines = vec![format!("project CRS: EPSG:{}", report.project_epsg)];
    for (name, src, n) in &report.inputs {
        lines.push(format!("{name}: {n} positions, from {src}"));
    }
    lines.extend(report.warnings.iter().map(|w| format!("warning: {w}")));
    let inputs_json: Vec<Value> = report
        .inputs
        .iter()
        .map(|(n, c, k)| json!({"input": n, "source_crs": c, "positions": k}))
        .collect();
    say(
        dest == "-",
        json_mode,
        &lines.join("\n"),
        json!({"ok": true, "project_epsg": report.project_epsg, "inputs": inputs_json, "warnings": report.warnings}),
    );
    Ok(())
}

/// `owd export --banks FILE`: the bank dataset file of the design, in the project CRS or with
/// `wgs84` in longitude and latitude.
pub fn export_banks(doc: &str, wgs84: bool, file: &str) -> Result {
    let session = open(doc)?;
    let text = session.export_bank_dataset(wgs84).map_err(from_design)?;
    write(file, &text)
}

pub fn export(
    doc: &str,
    geojson: bool,
    csv: bool,
    wgs84: bool,
    stretches: bool,
    output: Option<&str>,
) -> Result {
    if !geojson && !csv {
        return Err(input_error("choose an export: --geojson or --csv"));
    }
    let (session, bytes) = open_with_dem(doc)?;
    // Volumes numbers that no longer hold are exported with their status, never as fresh.
    let text = match (geojson, stretches) {
        (true, false) => session
            .export_geojson(wgs84, bytes.as_ref())
            .map_err(from_design)?,
        (false, false) => session.export_csv(bytes.as_ref()),
        (true, true) => session
            .export_stretches_geojson(wgs84, bytes.as_ref())
            .map_err(from_design)?,
        (false, true) => session.export_stretches_csv(bytes.as_ref()),
    };
    write(output.unwrap_or("-"), &text)
}

/// The flags of `owd draw`.
pub struct DrawFlags {
    pub out: Option<String>,
    pub documents_only: bool,
    pub option: Option<String>,
    pub sheets: Option<String>,
    pub revision: Option<String>,
    pub date: Option<String>,
    pub style: Option<String>,
    pub section_spacing: Option<f64>,
    pub sheet_size: Option<String>,
    pub scale: Option<u32>,
    /// The long section's vertical exaggeration: a whole number, or `auto`.
    pub vertical_exaggeration: Option<String>,
    pub orthophoto: Option<String>,
    pub imagery: Option<String>,
    pub imagery_cache: Option<String>,
}

/// How long one imagery tile request may take before the fetch gives up (and the sheet falls back).
const IMAGERY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// The imagery tile cache: the flag, else `$XDG_CACHE_HOME/owd/imagery`, else `~/.cache/owd/imagery`.
fn imagery_cache(flag: Option<String>) -> std::path::PathBuf {
    flag.map(std::path::PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("XDG_CACHE_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".cache")))
            .unwrap_or_else(|| std::path::PathBuf::from(".cache"))
            .join("owd")
            .join("imagery")
    })
}

fn from_draw(e: owd_format::drawing::DrawError) -> Failure {
    use owd_format::drawing::DrawError;
    let code = match e {
        DrawError::Input(_) | DrawError::Missing(_) => 2,
        DrawError::Checks(_) | DrawError::Format { .. } | DrawError::Layout { .. } => 1,
    };
    Failure {
        message: e.to_string(),
        code,
    }
}

pub fn draw(doc: &str, flags: DrawFlags, json_mode: bool) -> Result {
    use owd_format::drawing::{self, DrawOptions, SheetKind};
    let (session, bytes) = open_with_dem(doc)?;
    let mut options = DrawOptions {
        option: flags.option,
        date: flags.date,
        ..DrawOptions::default()
    };
    if let Some(list) = &flags.sheets {
        options.sheets = SheetKind::parse_list(list).map_err(from_draw)?;
    }
    if let Some(r) = flags.revision {
        options.revision = r;
    }
    let mut style = match &flags.style {
        Some(path) => drawing::Style::from_text(&read(path)?)
            .map_err(|e| input_error(format!("{path}: {e}")))?,
        None => drawing::Style::builtin(),
    };
    let mut overrides: Vec<(String, Value)> = Vec::new();
    if let Some(m) = flags.section_spacing {
        overrides.push(("sections.spacing_m".into(), json!(m)));
    }
    if let Some(z) = flags.sheet_size {
        overrides.push(("sheets.xs.size".into(), json!(z)));
    }
    if let Some(n) = flags.scale {
        overrides.push(("gallery.scales".into(), json!([n])));
    }
    if let Some(e) = &flags.vertical_exaggeration {
        // a whole number goes in as a number; anything else as text, which the style's schema
        // refuses unless it is `auto`
        let v = e
            .trim()
            .parse::<u64>()
            .map_or_else(|_| json!(e.trim()), |n| json!(n));
        overrides.push(("long_section.vertical_exaggeration".into(), v));
    }
    style = style
        .with_overrides(&overrides)
        .map_err(|e| input_error(e.to_string()))?;
    options.style = style;
    let ortho = match &flags.orthophoto {
        Some(path) => {
            let data =
                std::fs::read(path).map_err(|e| input_error(format!("cannot read {path}: {e}")))?;
            Some(
                owd_format::geotiff::read_rgb_bytes(&data)
                    .map_err(|e| input_error(format!("{path}: {e}")))?,
            )
        }
        None => None,
    };
    let source = flags
        .imagery
        .as_deref()
        .map(otd_imagery::Source::parse)
        .transpose()
        .map_err(|e| input_error(e.to_string()))?;
    let tiles = otd_imagery::Cached {
        dir: imagery_cache(flags.imagery_cache),
        inner: otd_imagery::Http::new(IMAGERY_TIMEOUT),
    };
    let background = match (&ortho, source) {
        (Some(rgb), _) => drawing::Background::Orthophoto(rgb),
        (None, Some(_)) => drawing::Background::Imagery(&tiles),
        (None, None) => drawing::Background::Relief,
    };
    let sheets =
        drawing::sheets_from_text_with(&session.to_text(), bytes.as_ref(), &options, &background)
            .map_err(from_draw)?;
    if flags.documents_only {
        let text = serde_json::to_string_pretty(&drawing::documents_json(&sheets))
            .map_err(|e| input_error(e.to_string()))?;
        println!("{text}");
        return Ok(());
    }
    let out = flags.out.unwrap_or_default();
    std::fs::create_dir_all(&out).map_err(|e| input_error(format!("cannot create {out}: {e}")))?;
    let mut written = Vec::new();
    let mut listed = Vec::new();
    for sheet in &sheets {
        let output = drawing::render(sheet).map_err(from_draw)?;
        for w in &output.warnings {
            say!("owd: warning: sheet {}: {w}", output.number);
        }
        let mut names = Vec::new();
        for (name, data) in output.files() {
            let path = Path::new(&out).join(&name);
            std::fs::write(&path, data)
                .map_err(|e| input_error(format!("cannot write {}: {e}", path.display())))?;
            written.push(path.display().to_string());
            names.push(name);
        }
        listed.push(json!({"number": output.number, "files": names}));
    }
    say(
        false,
        json_mode,
        &written
            .iter()
            .map(|w| format!("wrote {w}"))
            .collect::<Vec<_>>()
            .join("\n"),
        json!({"ok": true, "sheets": listed}),
    );
    Ok(())
}

/// `owd draw run FILE`: one drawing document through the drawing crate; prints the result of clause
/// 17.3 as JSON. Used to compare the crate with the standard's Python reader.
pub fn draw_run(path: &str) -> Result {
    let text = read(path)?;
    // the files a document names (a plan's relief image) are next to it
    let folder = Path::new(path)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let result = owd_format::drawing::run_document_with(&text, &FolderFiles(folder));
    println!("{}", result);
    Ok(())
}

/// The files of a drawing document, read from its folder.
struct FolderFiles(std::path::PathBuf);

impl otd::Files for FolderFiles {
    fn read(&self, relative_path: &str) -> Option<String> {
        std::fs::read_to_string(self.0.join(relative_path)).ok()
    }

    fn read_bytes(&self, relative_path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.0.join(relative_path)).ok()
    }
}

/// `owd run`: the due stages of one option (`option`, its id or name), or with none of every due
/// option, one after another, in file order (spec 0033 section 6). A failing option stops the run:
/// what ran before it is saved, and the error names it.
pub fn run(doc: &str, option: Option<&str>, output: &Option<String>, json_mode: bool) -> Result {
    // A project read over the web is read only: refuse before the run, not after it.
    if output.is_none()
        && let Some(no) = crate::remote::refuse_write(doc)
    {
        return Err(input_error(no));
    }
    let (mut session, bytes) = open_with_dem(doc)?;
    // The DEM is used only when it is the file whose hash was recorded.
    let dem = match owd_format::design::stage_terrain(&session, bytes.as_ref()) {
        Ok(b) => Some(read_dem(b, session.dem_path().unwrap_or("DEM"))?),
        Err(_) => None,
    };
    let sampler = match &dem {
        Some(d) => Some(
            owd_format::design::terrain::dem_sampler(d, project_epsg(&session))
                .map_err(from_design)?,
        ),
        None => None,
    };
    let terrain = sampler.as_ref().map(|s| s as TerrainSampler);
    let (runs, failed) = match option {
        Some(o) => match session.run_option_with(o, terrain) {
            Ok(r) => (vec![r], None),
            Err(f) => (Vec::new(), Some(f)),
        },
        None => {
            let r = session.run_options_with(terrain);
            (r.ran, r.failed)
        }
    };
    let failure = failed.map(|f| {
        let e = from_design(f.error);
        Failure {
            message: format!("option {:?}: {}", f.name, e.message),
            code: e.code,
        }
    });
    if runs.is_empty()
        && let Some(f) = failure
    {
        return Err(f);
    }
    let dest = destination(doc, output);
    write(&dest, &session.to_text())?;
    // Each option's lines are named by it when the design holds more than one.
    let many = session.options().len() > 1;
    let mut human = Vec::new();
    let mut ran = Vec::new();
    let mut listed = Vec::new();
    let mut fails = Vec::new();
    let mut design_line = None;
    for r in &runs {
        let mut view = session.clone();
        view.activate_option(&r.id).map_err(from_design)?;
        let mut names: Vec<&str> = r.ran.iter().map(|s| s.name()).collect();
        // The refine stage runs before the volumes when it is on and due (spec 0034).
        if r.refined {
            let at = names
                .iter()
                .position(|n| *n == "volumes")
                .unwrap_or(names.len());
            names.insert(at, "refine");
        }
        let mut text = format!("ran: {}", names.join(", "));
        if many {
            text = format!("{}: {text}", r.name);
        }
        if r.ran.contains(&Stage::Volumes) {
            for row in owd_format::design::volume_rows_of(view.document()).iter() {
                print_sanity(row["name"].as_str().unwrap_or("?"), row);
            }
        }
        // The design line this run made again (the alignment or the optimise stage ran), with its
        // failed checks, as `owd align` and `owd optimise` report them.
        let remade = r
            .ran
            .iter()
            .any(|s| matches!(s, Stage::Alignment | Stage::Optimise));
        if remade {
            for o in view.design_lines().iter() {
                let failed = failed_checks(o);
                let name = o["name"].as_str().unwrap_or("?");
                print_sanity(name, o);
                text.push_str(&touched_text(o));
                if !failed.is_empty() {
                    fails.push(format!("{name} ({})", failed.join(", ")));
                    text.push_str(&format!(
                        "\n{name}: saved, marked failed: {}",
                        failed.join(", ")
                    ));
                }
                design_line
                    .get_or_insert(json!({"id": o["id"], "name": name, "failed_checks": failed}));
            }
        }
        human.push(text);
        ran.extend(names.iter().map(|n| n.to_string()));
        listed.push(json!({"id": r.id, "name": r.name, "ran": names}));
    }
    if human.is_empty() {
        human.push("nothing to run: every stage is fresh or not set up".to_string());
    }
    let mut res = json!({
        "ok": fails.is_empty() && failure.is_none(),
        "ran": ran,
        "options": listed,
    });
    if let Some(d) = design_line {
        res["design_line"] = d;
    }
    if let Some(f) = &failure {
        res["error"] = json!(f.message);
    }
    say(dest == "-", json_mode, &human.join("\n"), res);
    if let Some(f) = failure {
        return Err(f);
    }
    option_checks_outcome(&fails.join("; "))
}

pub fn validate(doc: &str, json_mode: bool) -> Result {
    owd_format::design::check_file_name(doc).map_err(from_design)?;
    let text = read(doc)?;
    let errors = match Session::open(&text) {
        Ok(_) => Vec::new(),
        Err(DesignError::Document(e)) => e,
        Err(other) => return Err(from_design(other)),
    };
    if errors.is_empty() {
        say(
            false,
            json_mode,
            "valid",
            json!({"valid": true, "errors": []}),
        );
        Ok(())
    } else {
        if json_mode {
            println!("{}", json!({"valid": false, "errors": errors}));
        } else {
            for e in &errors {
                println!("{e}");
            }
        }
        Err(Failure {
            message: format!("{} problem(s) found", errors.len()),
            code: 1,
        })
    }
}

/// `owd status`: each option's stages, named by option when the design holds more than one; or,
/// with `option`, that option's only. The top-level fields are those of the active option (or the
/// named one); `options` lists each.
pub fn status(doc: &str, option: Option<&str>, json_mode: bool) -> Result {
    let (session, bytes) = with_dem(doc, open_unconfirmed(doc)?)?;
    let ids: Vec<String> = match option {
        Some(o) => {
            let mut view = session.clone();
            view.activate_option(o).map_err(from_design)?;
            vec![view.active_option().to_string()]
        }
        None => session.options().into_iter().map(|o| o.id).collect(),
    };
    let mut human = Vec::new();
    let mut top = None;
    let mut options = Vec::new();
    for id in &ids {
        let mut view = session.clone();
        view.activate_option(id).map_err(from_design)?;
        let (lines, result) = option_status(&view, bytes.as_ref());
        let name = view.option_name(id).unwrap_or(id).to_string();
        let active = id == session.active_option();
        let preferred = session.preferred_option() == Some(id.as_str());
        if ids.len() > 1 {
            let marks: Vec<&str> = [(active, "active"), (preferred, "preferred")]
                .into_iter()
                .filter_map(|(on, m)| on.then_some(m))
                .collect();
            human.push(if marks.is_empty() {
                format!("option {name}:")
            } else {
                format!("option {name} ({}):", marks.join(", "))
            });
            human.extend(lines.iter().map(|l| format!("  {l}")));
        } else {
            human.extend(lines);
        }
        let due: Vec<&str> = view.due_stages().iter().map(|s| s.name()).collect();
        options.push(json!({
            "id": id,
            "name": name,
            "active": active,
            "preferred": preferred,
            "stages": result["stages"],
            "stale": result["stale"],
            "due": due,
        }));
        if active || option.is_some() {
            top = Some(result);
        }
    }
    let mut result = top.expect("the active option or the named one is listed");
    result["options"] = json!(options);
    say(false, json_mode, &human.join("\n"), result);
    Ok(())
}

/// The status lines and fields of the active option of `session`: its stages, the design line's
/// failed checks and notes, the DEM warning and the fits.
fn option_status(session: &Session, bytes: Option<&DemFile>) -> (Vec<String>, Value) {
    let st = session.status_with_dem(bytes);
    let mut human: Vec<String> = st
        .stages
        .iter()
        .map(|(s, status)| format!("{}: {}", s.name(), status.name()))
        .collect();
    let stale: Vec<&str> = st
        .stages
        .iter()
        .filter(|(_, s)| *s == StageStatus::Stale)
        .map(|(s, _)| s.name())
        .collect();
    if !stale.is_empty() {
        human.push(format!("stale: {}", stale.join(", ")));
    }
    // A stale pool lattice's line is not the design line (QA on PR 558): say which line is read.
    let line_note = session.stale_refined_line_note();
    if let Some(n) = &line_note {
        human.push(format!("note: {n}"));
    }
    // The design line's failed checks (spec 0002, spec 0005), and the water-aware note.
    let options: Vec<Value> = session
        .design_lines()
        .iter()
        .map(|o| {
            let failed = failed_checks(o);
            let note = notes_of(o, None);
            if !failed.is_empty() {
                human.push(format!(
                    "design line {}: FAILS {}",
                    o["id"].as_str().unwrap_or("?"),
                    failed.join(", ")
                ));
            }
            json!({"id": o["id"], "failed_checks": failed, "notes": note})
        })
        .collect();
    let mut stages = serde_json::Map::new();
    for (s, status) in &st.stages {
        stages.insert(
            s.name().into(),
            json!(match status {
                StageStatus::NotRun => "not_run",
                StageStatus::Fresh => "fresh",
                StageStatus::Stale => "stale",
            }),
        );
    }
    // The answer to "what fits" is not a stage: it shows only when the document holds one.
    let fits = session.fits_status();
    if fits != StageStatus::NotRun {
        human.push(format!("fits: {}", fits.name()));
    }
    let mut result = json!({
        "stages": Value::Object(stages),
        "stale": stale,
        "design_line": options.first(),
        "notes": line_note.into_iter().collect::<Vec<_>>(),
        "warnings": session.dem_warning(bytes).into_iter().collect::<Vec<_>>(),
    });
    if fits != StageStatus::NotRun {
        result["fits"] = json!(if fits == StageStatus::Stale {
            "stale"
        } else {
            "fresh"
        });
    }
    (human, result)
}

pub fn schema() -> Result {
    write("-", Session::schema_text())
}

// --- reach (spec 0012) -------------------------------------------------------------------

/// The arguments of `owd reach`.
pub struct ReachFlags {
    pub banks: bool,
    /// `s2` (the default) or `jrc`.
    pub seed: Option<String>,
    pub jrc_tile: Vec<String>,
    pub mask_threshold: Option<f64>,
    pub edge_fit: bool,
    pub max_cloud: Option<f64>,
    pub stac: Option<String>,
    pub file: String,
    pub river: Option<String>,
    pub osm_id: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub via: Vec<String>,
    pub trace: Option<String>,
    pub title: Option<String>,
    pub overpass: Option<String>,
    pub date: Option<String>,
    pub json: bool,
}

fn lon_lat(s: &str) -> core::result::Result<[f64; 2], Failure> {
    let bad = || input_error(format!("`{s}` is not `lon,lat` (for example -6.08,4.95)"));
    let (a, b) = s.split_once(',').ok_or_else(bad)?;
    let lon: f64 = a.trim().parse().map_err(|_| bad())?;
    let lat: f64 = b.trim().parse().map_err(|_| bad())?;
    // The range is checked below, in `owd-reach`, with the words the app shows.
    Ok([lon, lat])
}

/// The first line of a GeoJSON file (a LineString, or a Feature or collection holding one), as
/// longitude and latitude.
fn trace_line(text: &str, path: &str) -> core::result::Result<Vec<[f64; 2]>, Failure> {
    fn find(v: &Value) -> Option<&Value> {
        match v["type"].as_str()? {
            "LineString" => Some(&v["coordinates"]),
            "MultiLineString" => v["coordinates"].get(0),
            "Feature" => find(&v["geometry"]),
            "FeatureCollection" => v["features"].as_array()?.iter().find_map(find),
            _ => None,
        }
    }
    let v: Value = serde_json::from_str(text)
        .map_err(|e| input_error(format!("{path}: not valid JSON: {e}")))?;
    let coords = find(&v)
        .and_then(Value::as_array)
        .ok_or_else(|| input_error(format!("{path}: no LineString found")))?;
    coords
        .iter()
        .map(|p| Some([p[0].as_f64()?, p[1].as_f64()?]))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| {
            input_error(format!(
                "{path}: the line has a point that is not [lon, lat]"
            ))
        })
}

/// What the bank checks' final untangle moved (issue #410), for the reach's JSON: the pieces of
/// bank replaced, the farthest move and the length replaced, in metres, and the crossings left.
fn untangle_json(u: &owd_reach::bankcheck::UntangleReport) -> Value {
    json!({
        "pieces": u.pieces,
        "max_move_m": u.max_move_m,
        "moved_m": u.moved_m,
        "crossings_left": u.left_over,
    })
}

pub fn reach(flags: ReachFlags) -> Result {
    let mut dropped = owd_reach::DroppedFiles::new();
    for path in &flags.jrc_tile {
        let bytes =
            std::fs::read(path).map_err(|e| input_error(format!("cannot read {path}: {e}")))?;
        let name = Path::new(path)
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        dropped = dropped.with_file(&name, bytes);
    }
    let report = crate::reach_fetch::stderr_reporter();
    let never = || false;
    let http = owd_reach::Reporting::new(&crate::reach_fetch::HttpFetch, &report, &never);
    let jrc: &dyn owd_reach::Fetch = if flags.jrc_tile.is_empty() {
        &http
    } else {
        &dropped
    };
    reach_with(flags, &http, jrc)
}

/// `owd reach --search`: the rivers and canals for a text, one per line, best first.
pub fn reach_search(
    text: &str,
    country: Option<&str>,
    nominatim: bool,
    endpoint: Option<&str>,
    json: bool,
) -> Result {
    reach_search_with(
        text,
        country,
        nominatim,
        endpoint,
        json,
        &crate::reach_fetch::HttpFetch,
    )
}

/// `reach_search` with the fetcher given, so a test can serve a recorded answer.
pub fn reach_search_with(
    text: &str,
    country: Option<&str>,
    nominatim: bool,
    endpoint: Option<&str>,
    json: bool,
    fetch: &dyn owd_reach::Fetch,
) -> Result {
    use owd_reach::search::{MIN_CHARS, NOMINATIM_ENDPOINT, PHOTON_ENDPOINT, RiverSearch};
    if text.trim().chars().count() < MIN_CHARS {
        return Err(input_error(format!(
            "give at least {MIN_CHARS} letters of the river's name"
        )));
    }
    let (source, hits) = if nominatim {
        let s = RiverSearch::new(fetch);
        let hits = s.search_once(endpoint.unwrap_or(NOMINATIM_ENDPOINT), text, country);
        (
            "osm-nominatim",
            hits.map_err(|e| input_error(e.to_string()))?,
        )
    } else {
        let s = RiverSearch::with_endpoint(fetch, endpoint.unwrap_or(PHOTON_ENDPOINT));
        let hits = s.search(text, country).map_err(|e| {
            input_error(format!(
                "{e}\nThe river search (Photon) is not answering: try `--nominatim` (one request)."
            ))
        })?;
        ("osm-photon", hits)
    };
    let mut human = String::new();
    if hits.is_empty() {
        human.push_str(&format!("no river or canal found for \"{}\"", text.trim()));
    }
    for h in &hits {
        human.push_str(&format!("{:<18} {}\n", h.osm.to_string(), h.label()));
    }
    human.push_str(&format!(
        "\nMake a study of one with `owd reach FILE --osm-id ID`.\n\u{a9} OpenStreetMap contributors (ODbL); search by {}",
        if nominatim { "Nominatim" } else { "Photon" }
    ));
    let list: Vec<Value> = hits
        .iter()
        .map(|h| {
            json!({
                "osm_id": h.osm.to_string(), "label": h.label(), "name": h.name, "kind": h.kind,
                "region": h.region, "country": h.country, "country_code": h.country_code,
                "also": h.also.iter().map(ToString::to_string).collect::<Vec<_>>(), "bbox": h.bbox,
            })
        })
        .collect();
    say(
        false,
        json,
        human.trim_end(),
        json!({"ok": true, "source": source, "rivers": list}),
    );
    Ok(())
}

/// `reach` with the fetchers given (Overpass, and the JRC tiles), so a test can serve recorded answers.
pub fn reach_with(
    flags: ReachFlags,
    fetch: &dyn owd_reach::Fetch,
    jrc: &dyn owd_reach::Fetch,
) -> Result {
    use owd_reach::overpass::{Overpass, default_endpoints, host};
    use owd_reach::reach::{plan_points, plan_trace, record_reach};
    let date = flags.date.clone().unwrap_or_else(today);
    if flags.start.is_none() && flags.trace.is_none() && flags.osm_id.is_none() {
        return Err(input_error(
            "give --start and --end (and --river), --osm-id (from --search), or --trace FILE",
        ));
    }
    let servers = flags.overpass.clone().unwrap_or_else(default_endpoints);
    let ov = Overpass::with_endpoint(fetch, &servers);
    let river = flags.river.as_deref();
    let osm: Option<owd_reach::search::OsmRef> = flags
        .osm_id
        .as_deref()
        .map(str::parse)
        .transpose()
        .map_err(|e: owd_reach::ReachError| input_error(e.to_string()))?;
    let planned = if let Some(o) = osm {
        let whole =
            owd_reach::river::whole_river(&ov, o, &[]).map_err(|e| input_error(e.to_string()))?;
        match (&flags.start, &flags.end) {
            (Some(s), Some(e)) => {
                let via = flags
                    .via
                    .iter()
                    .map(|v| lon_lat(v))
                    .collect::<core::result::Result<Vec<_>, _>>()?;
                whole.cut(lon_lat(s)?, lon_lat(e)?, &via)
            }
            _ => Ok(whole.planned()),
        }
    } else if let Some(path) = &flags.trace {
        let line = trace_line(&read(path)?, path)?;
        plan_trace(&ov, river, &line)
    } else {
        let start = lon_lat(flags.start.as_deref().unwrap_or_default())?;
        let end = lon_lat(flags.end.as_deref().unwrap_or_default())?;
        let via = flags
            .via
            .iter()
            .map(|v| lon_lat(v))
            .collect::<core::result::Result<Vec<_>, _>>()?;
        plan_points(&ov, river, start, end, &via)
    }
    .map_err(|e| input_error(e.to_string()))?;
    let title = flags
        .title
        .clone()
        .or_else(|| flags.river.clone())
        .or_else(|| planned.spec.river.clone())
        .unwrap_or_else(|| "Reach study".to_string());
    if title.trim().is_empty() {
        return Err(input_error("the title must not be empty"));
    }
    let mut session = Session::new(&title, &date);
    match osm {
        Some(o) => owd_reach::river::record_river_reach(&mut session, &planned, o, None, &date),
        None => record_reach(&mut session, &planned, &date),
    }
    .map_err(|e| input_error(e.to_string()))?;
    // The scenes to look at: for the Sentinel-2 seed and for the edge fit.
    use owd_reach::edgefit::{SceneQuery, default_range};
    use owd_reach::sentinel2::{DEFAULT_MAX_CLOUD_PCT, SEARCH_ENDPOINT, default_dry_months};
    let max_cloud = flags.max_cloud.unwrap_or(DEFAULT_MAX_CLOUD_PCT);
    if !(0.0..=100.0).contains(&max_cloud) {
        return Err(input_error(
            "--max-cloud must be a percentage from 0 to 100",
        ));
    }
    let query = || -> core::result::Result<SceneQuery, Failure> {
        let (from, to) = default_range(&date).map_err(|e| input_error(e.to_string()))?;
        let line = planned.route.line();
        Ok(SceneQuery {
            endpoint: flags
                .stac
                .clone()
                .unwrap_or_else(|| SEARCH_ENDPOINT.to_string()),
            from,
            to,
            months: default_dry_months(line[line.len() / 2][1]),
            max_cloud_pct: max_cloud,
        })
    };
    let seed = flags.seed.as_deref().unwrap_or("s2");
    if !matches!(seed, "s2" | "jrc") {
        return Err(input_error(format!(
            "--seed is `s2` or `jrc`, not `{seed}`"
        )));
    }
    let mut seeded: Option<owd_reach::seed::S2Banks> = None;
    let banks = if flags.banks {
        use owd_reach::banks::{BankParams, banks_from_jrc, record_banks};
        let params = BankParams {
            threshold_pct: flags
                .mask_threshold
                .unwrap_or(BankParams::default().threshold_pct),
            ..BankParams::default()
        };
        if !(params.threshold_pct > 0.0 && params.threshold_pct <= 100.0) {
            return Err(input_error(
                "--mask-threshold must be a percentage above 0 and up to 100",
            ));
        }
        if seed == "s2" {
            use owd_reach::seed::{SeedParams, banks_from_s2, record_s2_banks};
            let b = banks_from_s2(
                fetch,
                Some(jrc),
                &planned.route.line(),
                &params,
                &query()?,
                &SeedParams::default(),
            )
            .map_err(|e| input_error(e.to_string()))?;
            record_s2_banks(&mut session, &b).map_err(|e| input_error(e.to_string()))?;
            let banks = b.banks.clone();
            seeded = Some(b);
            Some(banks)
        } else {
            let b = banks_from_jrc(jrc, &planned.route.line(), &params)
                .map_err(|e| input_error(e.to_string()))?;
            record_banks(&mut session, &b).map_err(|e| input_error(e.to_string()))?;
            Some(b)
        }
    } else {
        None
    };
    // A river too narrow for the edge fit keeps its mask banks, and says why (#361).
    let skipped = banks
        .as_ref()
        .filter(|_| flags.edge_fit)
        .and_then(owd_reach::edgefit::edge_fit_skip_reason);
    if let Some(why) = &skipped {
        say!("owd: note: {why}");
    }
    let fitted = match &banks {
        Some(b) if flags.edge_fit && skipped.is_none() => {
            use owd_reach::edgefit::{FitParams, fit_to_scene, record_edge_fit};
            let f = fit_to_scene(fetch, b, &FitParams::default(), &query()?)
                .map_err(|e| input_error(e.to_string()))?;
            record_edge_fit(&mut session, &f).map_err(|e| input_error(e.to_string()))?;
            Some(f)
        }
        _ => None,
    };
    write(&flags.file, &session.to_text())?;
    let route = &planned.route;
    let ways = route.way_ids().len();
    let drawn = route.as_drawn_count();
    let found = planned.candidates.first().map(|c| {
        format!(
            "{} {} way(s) named \"{}\"",
            planned
                .candidates
                .iter()
                .map(|c| c.way_ids.len())
                .sum::<usize>(),
            c.kind,
            c.name
        )
    });
    let mut human = format!(
        "wrote {}: route of {:.1} km over {ways} way(s)",
        flags.file,
        route.length_m / 1000.0
    );
    if osm.is_some() {
        human.push_str(&format!(
            "\nstart {:.5},{:.5}{}; end {:.5},{:.5}{}",
            planned.spec.start[0],
            planned.spec.start[1],
            if flags.start.is_none() {
                " (the mouth)"
            } else {
                ""
            },
            planned.spec.end[0],
            planned.spec.end[1],
            if flags.start.is_none() {
                " (the upstream end)"
            } else {
                ""
            },
        ));
    }
    if drawn > 0 {
        human.push_str(&format!(
            "; {drawn} stretch(es) kept as drawn, with no waterway near (check them)"
        ));
    }
    if let Some(s) = &seeded {
        let scenes: Vec<String> = s
            .scenes()
            .iter()
            .map(|c| format!("{} ({})", c.id, c.date))
            .collect();
        human.push_str(&format!(
            "\nbanks, polygon and centreline from Sentinel-2 water (MNDWI, split per scene, provisional) in {} scene(s): {}; {} station(s), {} low-confidence stretch(es) to check",
            scenes.len(),
            scenes.join(", "),
            s.banks.widths.len(),
            s.banks.stretches.len()
        ));
        match (s.jrc_agreement, &s.jrc_note) {
            (Some(a), _) => human.push_str(&format!(
                "\nthe JRC mask ({}%) agrees on the width within half at {:.0}% of the stations",
                s.banks.params.threshold_pct,
                a * 100.0
            )),
            (None, Some(n)) => human.push_str(&format!("\nno JRC fallback or cross-check: {n}")),
            _ => {}
        }
        let mut years: Vec<String> = s.scenes().iter().map(|c| c.date[..4].to_string()).collect();
        years.sort();
        years.dedup();
        for y in years {
            human.push_str(&format!("\nContains modified Copernicus Sentinel data {y}"));
        }
        if s.jrc_note.is_none() {
            human.push_str("\nSource: EC JRC/Google; Pekel et al. 2016, Nature 540, 418-422");
        }
    } else if let Some(b) = &banks {
        human.push_str(&format!(
            "\nbanks, polygon and centreline from the JRC water mask ({}% threshold, a provisional default): {} station(s), {} low-confidence stretch(es) to check",
            b.params.threshold_pct,
            b.widths.len(),
            b.stretches.len()
        ));
        human.push_str("\nSource: EC JRC/Google; Pekel et al. 2016, Nature 540, 418-422");
    }
    if let Some(f) = &fitted {
        let moved = f
            .fit
            .left_shift
            .iter()
            .chain(&f.fit.right_shift)
            .filter(|d| d.abs() > 0.5)
            .count();
        let all = f.fit.left_shift.len() + f.fit.right_shift.len();
        human.push_str(&format!(
            "\nbanks moved onto the water edge in Sentinel-2 scene {} ({}, {:.1}% cloud): {moved} of {all} bank station(s) moved, at most {} m (a provisional default); {} stretch(es) to check",
            f.scene.id, f.scene.date, f.scene.cloud_pct, f.fit.params.max_shift_m, f.fit.stretches.len()
        ));
        human.push_str(&format!(
            "\nContains modified Copernicus Sentinel data {}",
            &f.scene.date[..4]
        ));
    }
    if let Some(b) = &banks
        && b.stretches
            .iter()
            .any(|s| matches!(s.kind, owd_reach::banks::StretchKind::Repaired(k) if k.crossing))
    {
        human.push_str("\nwarning: the bank lines still cross in places after the repairs (flagged `crossing`): check them by eye with `owd qa-overlay`");
    }
    // Issue #360: banks and a centreline far from the route's length, or banks that cross, are
    // broken whatever the per-station checks found. The last banks written are the ones checked.
    let warnings: Vec<owd_reach::sanity::Warning> = match (&fitted, &banks) {
        (Some(f), _) => {
            owd_reach::sanity::check(route.length_m, &f.fit.left, &f.fit.right, &f.fit.centreline)
        }
        (None, Some(b)) => {
            owd_reach::sanity::check(route.length_m, &b.left, &b.right, &b.centreline)
        }
        (None, None) => vec![],
    };
    for w in &warnings {
        human.push_str(&format!(
            "\nwarning: {}: check the banks by eye with `owd qa-overlay`",
            w.message
        ));
    }
    if !planned.notes.is_empty() {
        human.push_str(&format!("\nOverpass: {}", planned.notes.join("; ")));
    }
    human.push_str("\n© OpenStreetMap contributors (ODbL)");
    // A bank the checks had to untangle is moved, and says how far (issue #410).
    for (what, u) in [
        ("banks", banks.as_ref().map(|b| b.untangle)),
        ("edge-fitted banks", fitted.as_ref().map(|f| f.fit.untangle)),
    ] {
        if let Some(u) = u.filter(|u| u.pieces > 0) {
            human.push_str(&format!(
                "\nthe {what} crossed: the checks untangled {} piece(s), {:.0} m of bank, moved up to {:.0} m (check them)",
                u.pieces, u.moved_m, u.max_move_m
            ));
        }
    }
    say(
        flags.file == "-",
        flags.json,
        &human,
        json!({
            "ok": warnings.is_empty(), "file": flags.file, "length_m": route.length_m,
            "warnings": warnings.iter().map(|w| json!({"check": w.check, "message": w.message})).collect::<Vec<_>>(),
            "ways": route.way_ids(), "as_drawn_stretches": drawn,
            "overpass": {"server": planned.server.as_deref().map(host), "notes": planned.notes},
            "osm_id": osm.map(|o| o.to_string()),
            "start": planned.spec.start, "end": planned.spec.end,
            "river_search": found,
            "banks": banks.as_ref().map(|b| json!({
                "seed": b.source,
                "mask_threshold_pct": b.params.threshold_pct,
                "stations": b.widths.len(),
                "low_confidence_stretches": b.stretches.len(),
                "scenes": seeded.as_ref().map(|s| s.scenes().iter().map(|c| c.id.clone()).collect::<Vec<_>>()),
                "jrc_agreement": seeded.as_ref().and_then(|s| s.jrc_agreement),
                "untangle": untangle_json(&b.untangle),
            })),
            "edge_fit": skipped.as_ref().map(|why| json!({"skipped": why})).or_else(|| fitted.as_ref().map(|f| json!({
                "scene_id": f.scene.id,
                "scene_date": f.scene.date,
                "scene_cloud_pct": f.scene.cloud_pct,
                "max_shift_m": f.fit.params.max_shift_m,
                "largest_shift_m": f.fit.left_shift.iter().chain(&f.fit.right_shift).fold(0.0f64, |a, d| a.max(d.abs())),
                "low_confidence_stretches": f.fit.stretches.len(),
                "untangle": untangle_json(&f.fit.untangle),
            }))),
        }),
    );
    // The study is written; broken banks are a failed check: exit code 1.
    if warnings.is_empty() {
        Ok(())
    } else {
        Err(Failure {
            message: format!(
                "the banks fail the reach checks: {}",
                warnings
                    .iter()
                    .map(|w| w.check)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            code: 1,
        })
    }
}

/// The flags of `owd refine`.
pub struct RefineFlags {
    pub dem: Option<String>,
    pub off: bool,
    pub window_length: Option<f64>,
    pub threads: Option<i64>,
}

/// `owd refine` (spec 0034): run the refine stage and switch it on, or with `--off` switch it off.
pub fn refine(doc: &str, flags: RefineFlags, output: &Option<String>, json_mode: bool) -> Result {
    let (mut session, bytes) = open_with_dem(doc)?;
    if flags.off {
        session.set_refine_enabled(false).map_err(from_design)?;
        let dest = destination(doc, output);
        write(&dest, &session.to_text())?;
        say(
            dest == "-",
            json_mode,
            "refine: off; the volumes read the optimise stage's line (the refined line is kept)",
            json!({"ok": true, "enabled": false}),
        );
        return Ok(());
    }
    // A window length widens the band to take it.
    let mut overrides = serde_json::Map::new();
    if let Some(l) = flags.window_length {
        overrides.insert("window_target_m".into(), json!(l));
        overrides.insert("window_min_m".into(), json!(l.min(800.0)));
        overrides.insert("window_max_m".into(), json!(l.max(2500.0)));
    }
    if let Some(t) = flags.threads {
        overrides.insert("threads".into(), json!(t));
    }
    let dem = stage_dem(&mut session, doc, bytes.as_ref(), &flags.dem, "refine")?;
    let sampler = match &dem {
        Some(d) => Some(
            owd_format::design::terrain::dem_sampler(d, project_epsg(&session))
                .map_err(from_design)?,
        ),
        None => None,
    };
    session
        .run_refine(
            &Value::Object(overrides),
            sampler.as_ref().map(|s| s as TerrainSampler),
        )
        .map_err(from_design)?;
    let dest = destination(doc, output);
    write(&dest, &session.to_text())?;
    let option = session.document()["stages"]["refine"]["results"]["design_line"].clone();
    print_sanity(
        option["name"].as_str().unwrap_or("Window optimiser"),
        &option,
    );
    let radius = option["checks"]["radius_ok"].as_bool().unwrap_or(false);
    let mut failed = failed_checks(&option);
    if !radius && !failed.contains(&"R_min") {
        failed.insert(0, "R_min");
    }
    let mut human = windows_text(&option, radius);
    if let Some(at) = option["checks"]["no_self_crossing"]["first_crossing_m"].as_f64() {
        human.push_str(&format!(
            "\nthe line crosses itself near {at:.0} m along the line: FAILS no_self_crossing"
        ));
    }
    human.push_str(&touched_text(&option));
    if !failed.is_empty() {
        human.push_str(&format!(
            "\nthe refined line is saved, marked failed: {}",
            failed.join(", ")
        ));
    }
    say(
        dest == "-",
        json_mode,
        &human,
        json!({"ok": failed.is_empty(), "failed_checks": failed, "design_line": option}),
    );
    option_checks_outcome(&failed.join(", "))
}

/// What `owd refine` says: the totals, then one line per window.
fn windows_text(option: &Value, radius: bool) -> String {
    let d = &option["details"];
    let c = &option["checks"];
    let t = &d["totals"];
    let f = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
    let mut out = format!(
        "Window optimiser: {} of {} window(s) adopted; cost {:.0} -> {:.0} ({:.1} % saved){}; \
         minimum radius {:.0} m on a {:.0} m chord against R_min {:.0} m: {}; {:.0} s",
        d["n_adopted"],
        d["n_windows"],
        f(&t["start"]["cost"]),
        f(&t["result"]["cost"]),
        f(&t["saving_pct"]),
        match (
            t["start"]["total_m3"].as_f64(),
            t["result"]["total_m3"].as_f64()
        ) {
            (Some(a), Some(b)) => format!(", plain cut {a:.0} -> {b:.0} m3"),
            _ => String::new(),
        },
        f(&c["measured_min_radius_m"]),
        f(&c["radius_check_chord_m"]),
        f(&c["r_min_m"]),
        if radius { "ok" } else { "FAILS R_min" },
        f(&d["seconds"]),
    );
    for w in d["windows"].as_array().into_iter().flatten() {
        out.push_str(&format!(
            "\n  window {} (pass {}) {:.0}-{:.0} m: {:.0} -> {} {} ({})",
            w["id"],
            w["pass"],
            f(&w["start_m"]),
            f(&w["end_m"]),
            f(&w["full_start"]["cost"]),
            w["full_found"]["cost"]
                .as_f64()
                .map_or("-".to_string(), |v| format!("{v:.0}")),
            w["adopted"].as_str().unwrap_or("?"),
            w["reason"].as_str().unwrap_or("?"),
        ));
    }
    out
}
