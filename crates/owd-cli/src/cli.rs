//! `owd`: the owd command-line tool. A thin layer over the design session in
//! `owd-format` (spec 0002): every command reads a channel design, does one thing and writes the
//! richer document back. All file, stdin and clock access is here; the session has none.
//!
//! Exit codes: 0 success; 1 a failed check or a stale-stage refusal; 2 a usage or input error.

use crate::commands;

use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use std::process::ExitCode;

/// The help of a flag of `owd align`, with the default of `method`'s setting `key`, read from
/// `AlignmentSettings::default()` so the help never holds a copy of it. `after` follows the value.
fn align_help(method: &str, key: &str, text: &str, after: &str) -> String {
    let d = owd_format::design::AlignmentSettings::default().to_value();
    let one = |v: &serde_json::Value| v.as_f64().map_or_else(|| v.to_string(), |x| format!("{x}"));
    let shown = match &d[method][key] {
        serde_json::Value::Array(a) => a.iter().map(one).collect::<Vec<_>>().join(","),
        v => one(v),
    };
    format!("{text} (default {shown}{after}).")
}

/// Screening-level design of navigation channels in inland rivers.
#[derive(Parser)]
#[command(
    name = "owd",
    bin_name = "owd",
    version,
    about,
    long_about = None,
    after_help = "Every command that takes a channel design also takes a project folder in its place: a folder with an owd-project.json that names the design (`owd project init FOLDER`)."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// The memory a terrain file's grid may take, in GiB (default 6). Raise it to open a larger
    /// terrain model on a machine with the memory for it. A setting of the machine, not of the
    /// design: it is never written to the document.
    #[arg(
        long,
        global = true,
        value_name = "GIB",
        env = "OWD_TERRAIN_LIMIT_GIB",
        allow_hyphen_values = true
    )]
    terrain_limit_gib: Option<String>,
    /// Make a failed check on the design line the command made or re-ran an error: exit code 1, after
    /// the design is saved. Without it, a saved design exits 0 and the failed checks are a warning.
    #[arg(long, global = true)]
    strict: bool,
    /// Load a Rule Set file at run time (repeatable), for every command that opens a design: select
    /// it with `owd size --rule-set ID@VERSION`, and give it again to every later command of a
    /// design sized with it.
    #[arg(long = "rule-set-file", global = true, value_name = "FILE")]
    rule_set_file: Vec<String>,
}

/// The terrain limit from `--terrain-limit-gib` or `OWD_TERRAIN_LIMIT_GIB`, in bytes. A value that
/// is not a positive number is refused, named as the user gave it.
fn terrain_limit(raw: Option<&str>, from_env: bool) -> Result<Option<u64>, commands::Failure> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let name = if from_env {
        "OWD_TERRAIN_LIMIT_GIB"
    } else {
        "--terrain-limit-gib"
    };
    let gib = raw
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|g| g.is_finite() && *g > 0.0)
        .ok_or_else(|| {
            commands::input_error(format!(
                "{name} must be a positive number of GiB, not `{raw}`"
            ))
        })?;
    let bytes = (gib * f64::from(1u32 << 30)).ceil();
    Ok(Some(bytes.min(u64::MAX as f64).max(1.0) as u64))
}

/// Options every command that writes a document takes.
#[derive(Args)]
struct Out {
    /// Write the document here instead of back to the input file. `-` is stdout.
    #[arg(short = 'o', long = "output", value_name = "FILE", value_parser = crate::remote::output_arg)]
    output: Option<String>,
    /// Print a machine-readable result as JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Subcommand)]
enum WaterwaySub {
    /// Mark a reach. Reaches may not overlap; chainage not marked is a free-flowing river.
    Add {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// Where the reach starts, metres of river chainage.
        #[arg(long, value_name = "M")]
        from: f64,
        /// Where it ends (default: the end of the river).
        #[arg(long, value_name = "M")]
        to: Option<f64>,
        /// canal, impounded-river or free-flowing-river.
        #[arg(long)]
        waterway: String,
        /// Claim the reduced GB 50139 radius on this canal reach (WG 141 A.3.2). Recorded as typed.
        #[arg(long)]
        claim_reduced_radius: bool,
        #[command(flatten)]
        out: Out,
    },
    /// List the marked reaches.
    List {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Remove the reach that starts at a chainage.
    Remove {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The chainage the reach starts at, metres.
        #[arg(long, value_name = "M")]
        from: f64,
        #[command(flatten)]
        out: Out,
    },
}

#[derive(Subcommand)]
enum OptionSub {
    /// List the options in file order, with the active and the preferred one and their status.
    List {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Make a new option, a copy of the active one (or of `--from`), and as fresh.
    New {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The new option's name, used by no other option.
        name: String,
        /// The option to copy, by id or name (default: the active one).
        #[arg(long)]
        from: Option<String>,
        #[command(flatten)]
        out: Out,
    },
    /// Make a new option, a copy of the option FROM.
    Copy {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The option to copy, by id or name.
        from: String,
        /// The new option's name, used by no other option.
        name: String,
        #[command(flatten)]
        out: Out,
    },
    /// Rename an option. Its id does not change; nothing goes stale.
    Rename {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The option, by id or name.
        option: String,
        /// Its new name.
        name: String,
        #[command(flatten)]
        out: Out,
    },
    /// Delete an option. The last one cannot be deleted.
    Delete {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The option, by id or name.
        option: String,
        #[command(flatten)]
        out: Out,
    },
    /// Make an option the active one: the one the app shows and its Run runs.
    Activate {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The option, by id or name.
        option: String,
        #[command(flatten)]
        out: Out,
    },
    /// Mark an option as preferred, the one the drawings and the report show in full; or none.
    Prefer {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The option, by id or name.
        #[arg(required_unless_present = "none", conflicts_with = "none")]
        option: Option<String>,
        /// Mark no option as preferred.
        #[arg(long)]
        none: bool,
        #[command(flatten)]
        out: Out,
    },
}

#[derive(Subcommand)]
enum ProjectSub {
    /// Make a project folder: `owd-project.json` and the folders `design/`, `terrain/`, `inputs/`
    /// and `exports/`. A text file that is there is never overwritten. A design and a DEM already
    /// in the standard places are named in the new text file.
    Init {
        /// The project folder (made if it is not there).
        #[arg(value_parser = crate::remote::output_arg)]
        folder: String,
        /// The project's title (default: the folder's name).
        #[arg(long)]
        title: Option<String>,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// List what `owd-project.json` names and whether each file is there, and check the DEM
    /// against the hash the design recorded. Exits 1 when a named file is missing or the DEM
    /// is another file.
    Status {
        /// The project folder.
        folder: String,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
        /// Also hash every byte of the DEM (SHA-256), read a piece at a time with progress: the
        /// check that catches what the quick check of a large sectioned DEM cannot.
        #[arg(long)]
        full: bool,
    },
}

#[derive(Subcommand)]
enum DrawSub {
    /// Run one drawing document through the drawing crate and print the result (clause 17.3).
    Run {
        /// The drawing document.
        document: String,
    },
}

#[derive(Subcommand)]
enum Command {
    /// Start a channel design: one file for one study.
    New {
        /// The `.owd` file to create. `-` is stdout.
        #[arg(value_parser = crate::remote::output_arg)]
        file: String,
        /// The study's title.
        #[arg(long)]
        title: String,
        /// Created date, YYYY-MM-DD (default: today, UTC).
        #[arg(long, value_name = "DATE")]
        date: Option<String>,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Import bank lines, a river centreline or a river polygon from GeoJSON or a GeoPackage (WGS84 or
    /// WGS84 / UTM). Name a GeoPackage layer as FILE#LAYER.
    Import {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The left bank, as a GeoJSON line. `-` is stdin.
        #[arg(long, value_name = "FILE")]
        left_bank: Option<String>,
        /// The right bank, as a GeoJSON line.
        #[arg(long, value_name = "FILE")]
        right_bank: Option<String>,
        /// The river centreline, as a GeoJSON line.
        #[arg(long, value_name = "FILE")]
        centreline: Option<String>,
        /// The river polygon, as a GeoJSON polygon.
        #[arg(long, value_name = "FILE")]
        polygon: Option<String>,
        /// A GeoTIFF DEM, referenced by relative path and SHA-256 (never copied into the file).
        #[arg(long, value_name = "FILE")]
        dem: Option<String>,
        /// With --dem: the DEM holds the river bed below the water level (surveyed bathymetry).
        /// With a water level, `owd fits` then reads the depth from the DEM, with no bed model.
        /// OWD does not check it, and every output that reads it says so. A new DEM clears it.
        #[arg(long, requires = "dem")]
        holds_bathymetry: bool,
        /// The water level in metres: a constant, or with --water-slope the level at chainage 0 (the
        /// river's start, or its mouth when one is stated).
        #[arg(long, value_name = "METRES")]
        water_level: Option<f64>,
        /// The fall of the water per metre of river chainage (with --water-level). With a mouth,
        /// chainage 0 is the mouth and --water-level is the level there, so a river that falls
        /// towards its mouth has a negative slope: the level rises upstream.
        #[arg(long, value_name = "M_PER_M", allow_hyphen_values = true)]
        water_slope: Option<f64>,
        /// The water level as a table: lines of `chainage_m,level_m` along the river centreline.
        /// Two lines at one chainage make a step (a weir).
        #[arg(long, value_name = "FILE")]
        water_table: Option<String>,
        /// The water level as pools: one line per pool, `chainage_m,level_m`, the chainage where
        /// the pool starts. Its level holds to the next line; nothing is read between two levels.
        #[arg(long, value_name = "FILE")]
        water_pools: Option<String>,
        /// The engineer's weir sites (spec 0029): a GeoJSON of points with properties `id` and
        /// `use` (`fixed` or `candidate`), put on the river centreline, or a CSV of
        /// `id,river_km,use`. A missing `use` is `candidate`. They replace any sites the design
        /// had. `owd optimise` searches these sites only; with none, it chooses no weirs.
        #[arg(long, value_name = "FILE")]
        weir_sites: Option<String>,
        /// With --weir-sites: a point further than this from the river centreline is refused,
        /// metres (default 200).
        #[arg(long, value_name = "METRES", requires = "weir_sites")]
        site_snap: Option<f64>,
        /// Building footprints (GeoJSON Polygons or Points, or a GeoPackage; WGS84 or the project
        /// CRS), with `area_m2` and `confidence` when the source gives them. Referenced by
        /// relative path and SHA-256, never copied into the design. Needs the river first.
        #[arg(long, value_name = "FILE")]
        buildings: Option<String>,
        /// Points of interest (GeoJSON Points, or Polygons and LineStrings labelled at a point),
        /// with `name` and `kind`. Referenced like --buildings.
        #[arg(long, value_name = "FILE")]
        points_of_interest: Option<String>,
        /// Settlement polygons (GeoJSON Polygons). Referenced like --buildings.
        #[arg(long, value_name = "FILE")]
        settlements: Option<String>,
        /// Roads (GeoJSON LineStrings, with OpenStreetMap-like `highway`, `name`, `ref` and
        /// `bridge`). A road tagged `bridge` that crosses the river makes a bridge on the map.
        /// Referenced like --buildings.
        #[arg(long, value_name = "FILE")]
        roads: Option<String>,
        /// A building with a confidence below this (0 to 1) is counted apart and never costed
        /// (default 0.7).
        #[arg(long, value_name = "0..1")]
        building_min_confidence: Option<f64>,
        /// A building smaller than this, m2, is counted apart and never costed (default 0).
        #[arg(long, value_name = "M2")]
        building_min_area: Option<f64>,
        /// Buildings within this distance of the cut are reported as near it, metres (default 50).
        #[arg(long, value_name = "METRES")]
        building_near_cut: Option<f64>,
        /// The point the river flows towards, as longitude and latitude (WGS84). Both banks are run
        /// towards it and named left and right looking downstream, whatever way they were drawn
        /// or named. Each bank imported records it in its provenance.
        #[arg(long, value_name = "LON,LAT", allow_hyphen_values = true)]
        downstream: Option<String>,
        /// The river mouth, where chainage 0 is (spec 0017): `downstream` (the lower end, by the
        /// water level or the DEM), or a point as longitude and latitude (WGS84). The river is
        /// stored running from it, and every chainage OWD writes counts from it. Set before any
        /// water level given in the same import, so that level's chainage counts from the mouth.
        #[arg(long, value_name = "downstream|LON,LAT", allow_hyphen_values = true)]
        mouth: Option<String>,
        /// A bank dataset file: both banks, the river polygon and what the source says about them
        /// (its accuracy, its low-confidence stretches), in one GeoJSON FeatureCollection.
        /// It is imported on its own: give the centreline, the DEM or the water level in another
        /// `owd import`.
        #[arg(
            long,
            value_name = "FILE",
            conflicts_with_all = ["left_bank", "right_bank", "polygon", "centreline", "dem", "water_level", "water_slope", "water_table", "water_pools", "downstream", "mouth"]

        )]
        banks: Option<String>,
        #[command(flatten)]
        out: Out,
    },
    /// Choose the Rule Sets, a vessel class and a draught, and size the channel.
    Size {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// A Rule Set to size to, by id or id@version (repeat for more than one; see `owd rules`).
        /// Every selected Rule applies and the strictest governs. `owd` is always selected.
        #[arg(long = "rule-set", value_name = "ID")]
        rule_set: Vec<String>,
        /// A set input, such as se_quality=B, range_end=strict or gb_class=IV (repeatable).
        #[arg(long = "set-input", value_name = "NAME=VALUE")]
        set_input: Vec<String>,
        /// The vessel class: any class of the shared vessel catalogue with a length, a beam and a
        /// draught, by id, for example CEMT-IV or CEMT-VIb-motor (an older id such as CEMT_IV also
        /// works). Default: the one the design has.
        #[arg(long, conflicts_with = "custom_vessel")]
        vessel: Option<String>,
        /// The design draught in metres (default: the vessel class's). With --custom-vessel, the
        /// custom vessel's draught (required).
        #[arg(long, value_name = "METRES")]
        draught: Option<f64>,
        /// A custom vessel of your own, by name (spec 0015): give --loa, --beam, --draught and
        /// --formation; --abreast and --in-line for a convoy; --gb-class, --air-draught and
        /// --deadweight as options. It replaces the class; `--vessel ID` replaces it again.
        #[arg(long = "custom-vessel", value_name = "NAME")]
        custom_vessel: Option<String>,
        /// Custom vessel: the length overall in metres (of the whole convoy, for a convoy).
        #[arg(long, value_name = "METRES", requires = "custom_vessel")]
        loa: Option<f64>,
        /// Custom vessel: the beam in metres (of the whole convoy, for a convoy).
        #[arg(long, value_name = "METRES", requires = "custom_vessel")]
        beam: Option<f64>,
        /// Custom vessel: motor or convoy.
        #[arg(long, value_name = "FORMATION", requires = "custom_vessel")]
        formation: Option<String>,
        /// Custom convoy: the number of barges abreast.
        #[arg(long, value_name = "N", requires = "custom_vessel")]
        abreast: Option<u32>,
        /// Custom convoy: the number of barges in line.
        #[arg(long = "in-line", value_name = "N", requires = "custom_vessel")]
        in_line: Option<u32>,
        /// Custom vessel: its GB 50139 channel class, I to VII (GB 50139 reads it; without one its
        /// width and depth are not evaluated).
        #[arg(long = "gb-class", value_name = "CLASS", requires = "custom_vessel")]
        gb_class: Option<String>,
        /// Custom vessel: the air draught in metres (stored only).
        #[arg(
            long = "air-draught",
            value_name = "METRES",
            requires = "custom_vessel"
        )]
        air_draught: Option<f64>,
        /// Custom vessel: the deadweight in tonnes (stored only).
        #[arg(long, value_name = "TONNES", requires = "custom_vessel")]
        deadweight: Option<f64>,
        #[command(flatten)]
        out: Out,
    },
    /// Make the design line by the rolling circle, the least-cost re-route, the river-following line
    /// or the river centreline.
    /// A design has one design line: it replaces the one any method made before.
    Align {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The method: rolling-circle, reroute (from the river centreline), river-following (arcs
        /// and straights that follow the river at R_min, meander cut-throughs as a costed choice,
        /// a sideways shift to cut less), or centreline (the river centreline as it is, with no
        /// repair). It is stored as the alignment's method, and
        /// `owd run` runs it again.
        #[arg(long, value_name = "METHOD")]
        method: String,
        #[arg(long, value_name = "METRES", help = align_help("rolling_circle", "step_m", "Rolling circle: the sampling step in metres", ""))]
        step: Option<f64>,
        #[arg(long, help = align_help("rolling_circle", "passes", "Rolling circle: the number of passes", ""))]
        passes: Option<u32>,
        /// Read the minimum radius on this chord, in metres (default: a third of R_min, for every
        /// method).
        #[arg(long, value_name = "METRES")]
        chord: Option<f64>,
        /// Re-route and river-following: a GeoTIFF DEM (WGS84 or the project's UTM zone) for the
        /// terrain. The river-following line runs without one, on plan area.
        #[arg(long, value_name = "FILE")]
        dem: Option<String>,
        /// Re-route: set the water level (the level at the river's start), in metres.
        #[arg(long, value_name = "METRES")]
        water_level: Option<f64>,
        /// Re-route: the fall of the water per metre of river chainage (with --water-level). With a
        /// mouth, chainage 0 is the mouth: a river that falls towards it has a negative slope.
        #[arg(long, value_name = "M_PER_M", allow_hyphen_values = true)]
        water_slope: Option<f64>,
        #[arg(long, value_name = "LIST", help = align_help("reroute", "corridor_sweep_m", "Re-route: the half-widths of the corridors to try, in metres, comma separated", ""))]
        corridors: Option<String>,
        #[arg(long, value_name = "WEIGHT", help = align_help("reroute", "fairness_weight", "Re-route: the fairness weight, on the squared change of heading between stations", ": off. Prefers the smoother of two lines that cut the same"))]
        fairness_weight: Option<f64>,
        /// Rolling circle: keep the line in the river polygon, true or false. Stored in the
        /// design's alignment settings (default: on when the design has a river polygon).
        #[arg(long, value_name = "BOOL")]
        use_water: Option<String>,
        /// River-following: the largest gap of the seed from the river centreline outside the
        /// bends tighter than R_min, in metres. Unset, it is five metres, or an eighth of the
        /// bottom width when that is more: one arc per bend. Stored in the design.
        #[arg(long, value_name = "METRES")]
        seed_tolerance: Option<f64>,
        /// River-following: force a cut-through on or off by its id, `ID=on` or `ID=off`, or give
        /// it back to the rule, `ID=rule`. Repeat for more. Stored in the design.
        #[arg(long, value_name = "ID=on|off|rule")]
        force_cut: Vec<String>,
        /// River-following: run the sideways shift, true or false (default true). Stored in the
        /// design.
        #[arg(long, value_name = "BOOL")]
        shift: Option<String>,
        #[command(flatten)]
        out: Out,
    },
    /// Choose weir sites and pool levels, and refine the design line through the pools (the lattice).
    /// The refined line is the one the volumes then read.
    Optimise {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// A GeoTIFF DEM to record as the document's DEM and use.
        #[arg(long, value_name = "FILE")]
        dem: Option<String>,
        /// The water level below the first weir, in metres (default: the water level at the line's start).
        #[arg(long, value_name = "METRES")]
        base_level: Option<f64>,
        #[arg(long, value_name = "LIST", help = optimise_sites_help())]
        sites: Option<String>,
        #[arg(long, value_name = "LIST", help = optimise_help("lifts_m", "The lifts a weir may have, in metres, comma separated"))]
        lifts: Option<String>,
        #[arg(long, help = optimise_help("wet_weight", "The weight of dredging in the cost"))]
        wet_weight: Option<f64>,
        #[arg(long, help = optimise_help("dry_weight", "The weight of dry cut in the cost"))]
        dry_weight: Option<f64>,
        #[arg(long, value_name = "COST_PER_M", help = optimise_length_weight_help())]
        length_weight: Option<f64>,
        #[arg(long, value_name = "M3_PER_M2", help = optimise_land_weight_help())]
        land_weight: Option<f64>,
        /// Hold the pool search inside the corridor: no point of the lattice's line may lie
        /// further than `corridor_half_m` from the baseline. A pool with no line inside it keeps
        /// the baseline and says so. `--corridor-limit` turns it on; `--corridor-limit false`
        /// turns it off again in a design that holds it (off unless the design says otherwise).
        #[arg(long, value_name = "BOOL", num_args = 0..=1, default_missing_value = "true")]
        corridor_limit: Option<bool>,
        /// Put the seams of a long pool (it is searched in pieces of 6 km) where the baseline is
        /// straightest and inside the river polygon, within `--seam-window` of the even split.
        /// `--seams-on-straights` turns it on; `--seams-on-straights false` turns it off again
        /// (off unless the design says otherwise).
        #[arg(long, value_name = "BOOL", num_args = 0..=1, default_missing_value = "true")]
        seams_on_straights: Option<bool>,
        /// Do not pin the line to the baseline's point and heading at a seam or at a weir site
        /// between two pools: the line passes a gate on the cross-line there (inside the river,
        /// within the heading tolerance) and the next search starts where it ended. At a weir
        /// site the line is straight for `--weir-straight` through the gate. A seam or weir site
        /// that cannot be freed is pinned as before and says why. `--free-seams false` turns it
        /// off again (off unless the design says otherwise).
        #[arg(long, value_name = "BOOL", num_args = 0..=1, default_missing_value = "true")]
        free_seams: Option<bool>,
        #[arg(long, value_name = "METRES", help = optimise_join_help("seam_window_m", "How far a seam may move from the even split to find a straight, in metres (with --seams-on-straights)"))]
        seam_window: Option<f64>,
        /// The room of a gate either side of the baseline, in metres (with --free-seams). Default:
        /// the river's width on the cross-line, no further than half the corridor's half-width.
        #[arg(long, value_name = "METRES")]
        seam_offset: Option<f64>,
        #[arg(long, value_name = "DEGREES", help = optimise_join_help("seam_heading_tol_deg", "How far the line's heading at a gate may be from the baseline's, in degrees (with --free-seams)"))]
        seam_heading_tol: Option<f64>,
        #[arg(long, value_name = "METRES", help = optimise_join_help("min_straight_m", "The straight the line must have between a left curve and a right curve, in metres; 0 is off"))]
        min_straight: Option<f64>,
        /// The straight the line must have through a weir site between two pools, in metres (with
        /// --free-seams): half upstream of the weir and half downstream. Default: two lengths of
        /// the vessel the design is sized for.
        #[arg(long, value_name = "METRES")]
        weir_straight: Option<f64>,
        #[arg(long, value_name = "COST_PER_HA", help = optimise_flood_cost_help())]
        flood_cost_per_ha: Option<f64>,
        #[arg(long, value_name = "METRES", help = optimise_max_above_bank_help())]
        max_above_bank: Option<f64>,
        #[arg(long, value_name = "METRES", help = optimise_flood_distance_help())]
        flood_distance: Option<f64>,
        #[arg(long, value_name = "COST", help = optimise_building_cost_help())]
        building_cost: Option<f64>,
        #[arg(long, value_name = "METRES", help = optimise_building_depth_help())]
        building_min_depth: Option<f64>,
        /// Report what each pool floods and how far it stands above bank-full, with no flood cost
        /// and no limit: the search is unchanged. The flood cost and the limit report it too.
        #[arg(long)]
        flood_report: bool,
        /// The cut model: a or b (default a).
        #[arg(long, value_name = "MODEL")]
        model: Option<String>,
        /// Gone (spec 0034): the stage is always the weir cascade and the pool lattice. `windows`
        /// is refused with the way to `owd refine`.
        #[arg(long, value_name = "METHOD", hide = true)]
        method: Option<String>,
        /// Gone (spec 0034): a flag of `owd refine`.
        #[arg(long, value_name = "METRES", hide = true)]
        window_length: Option<f64>,
        /// Gone (spec 0034): a flag of `owd refine`.
        #[arg(long, value_name = "N", hide = true)]
        threads: Option<i64>,
        #[command(flatten)]
        out: Out,
    },
    /// Refine the design line with the window optimiser, after `owd optimise` (spec 0034), and
    /// switch the refine stage on. It starts from the optimise stage's line: the weirs stay where
    /// they are and the pool levels do not change. Switched on, its line is the one the volumes
    /// read. The optimise stage is not changed.
    Refine {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// A GeoTIFF DEM to record as the document's DEM and use.
        #[arg(long, value_name = "FILE")]
        dem: Option<String>,
        /// Switch the refine stage off and run nothing: the volumes then read the optimise stage's
        /// line. Its result is kept, so switching it on again does not run it if nothing changed.
        #[arg(long)]
        off: bool,
        #[arg(long, value_name = "METRES", help = refine_window_length_help())]
        window_length: Option<f64>,
        /// How many windows to search at once (default: every core). Stored in the design.
        #[arg(long, value_name = "N")]
        threads: Option<i64>,
        #[command(flatten)]
        out: Out,
    },
    /// Work out dredge, dry cut and tallest face of the design line, on the DEM.
    Volumes {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// A GeoTIFF DEM to record as the document's DEM and use. Needed the first time, or to
        /// accept a DEM file that has changed.
        #[arg(long, value_name = "FILE")]
        dem: Option<String>,
        /// The cut model: a or b (default a).
        #[arg(long, value_name = "MODEL")]
        model: Option<String>,
        /// Set the water level (the level at the river's start), in metres.
        #[arg(long, value_name = "METRES")]
        water_level: Option<f64>,
        /// The fall of the water per metre of river chainage (with --water-level).
        #[arg(long, value_name = "M_PER_M")]
        water_slope: Option<f64>,
        #[arg(long, value_name = "METRES", help = volumes_help("station_m", "The station spacing in metres"))]
        station: Option<f64>,
        #[arg(long, value_name = "METRES", help = volumes_help("maxw_m", "The half-width of each cross-section in metres"))]
        maxw: Option<f64>,
        #[command(flatten)]
        out: Out,
    },
    /// Download the Copernicus GLO-30 DEM tiles that cover the river, write them next to the
    /// document with their licence notice, and record them as the DEM. With `owd reach`, one of the
    /// two commands that use the network.
    FetchDem {
        /// The channel design. `-` is not allowed: files are written next to it.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// Metres to add around the river on every side (default 1000).
        #[arg(long, value_name = "METRES", default_value_t = 1000.0)]
        margin: f64,
        /// Fetch for this box instead of the river's extent: `west,south,east,north` in degrees.
        /// A study started from a river reach (`owd reach`) with no banks yet uses its reach.
        #[arg(long, value_name = "W,S,E,N", allow_hyphen_values = true)]
        bbox: Option<String>,
        /// Where the tiles come from: an http(s) URL laid out as `<url>/<tile>/<tile>.tif`, or a
        /// folder with the same layout (default: the public Copernicus open-data bucket).
        #[arg(long, value_name = "URL_OR_FOLDER")]
        mirror: Option<String>,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Start a study from a river reach (spec 0012): search a river by name and give a start and an
    /// end (and via points), or give a rough trace. The route is found on the OSM waterway graph and
    /// kept as way ids. Writes a new document. Uses the network (Overpass). With --search, lists the
    /// rivers whose name starts with or matches a text, and writes nothing.
    Reach {
        /// The `.owd` file to create. `-` is stdout. Not needed with --search.
        #[arg(required_unless_present = "search", value_parser = crate::remote::output_arg)]
        file: Option<String>,
        /// List the rivers and canals whose name starts with or matches this text (at least 3
        /// letters), each with its region, country and OSM id. Writes no file. Uses the network
        /// (Photon, OSM data).
        #[arg(long, value_name = "TEXT", conflicts_with_all = ["start", "trace", "banks"])]
        search: Option<String>,
        /// With --search: only rivers in this country, as a two-letter code (for example GH).
        #[arg(long, value_name = "CC", requires = "search")]
        country: Option<String>,
        /// With --search: ask Nominatim once instead of Photon, for when Photon is not answering.
        #[arg(long, requires = "search")]
        nominatim: bool,
        /// With --search: another search server (default: photon.komoot.io, or
        /// nominatim.openstreetmap.org with --nominatim), for example a Photon of your own.
        #[arg(long, value_name = "URL", requires = "search", env = "OWD_PHOTON_URL")]
        search_endpoint: Option<String>,
        /// The river's name, searched in OSM. The route may leave this river.
        #[arg(long, conflicts_with = "osm_id")]
        river: Option<String>,
        /// A whole river from OSM, as --search lists it (for example relation/3328713): the route
        /// runs from its mouth to its upstream end. --start, --end and --via cut a reach out of it.
        #[arg(long, value_name = "OSM_ID", conflicts_with = "trace")]
        osm_id: Option<String>,
        /// The start of the reach, as `lon,lat`.
        #[arg(
            long,
            value_name = "LON,LAT",
            requires = "end",
            conflicts_with = "trace",
            allow_hyphen_values = true
        )]
        start: Option<String>,
        /// The end of the reach, as `lon,lat`.
        #[arg(
            long,
            value_name = "LON,LAT",
            requires = "start",
            allow_hyphen_values = true
        )]
        end: Option<String>,
        /// A point the route must pass, as `lon,lat`: put one on the branch you want at a split.
        /// Repeat it for more.
        #[arg(
            long,
            value_name = "LON,LAT",
            requires = "start",
            allow_hyphen_values = true
        )]
        via: Vec<String>,
        /// A rough trace of the river, as a GeoJSON line (WGS84). It snaps to the waterways it
        /// follows; a stretch with none near it stays as drawn.
        #[arg(long, value_name = "FILE")]
        trace: Option<String>,
        /// Also make bank lines, a river polygon and a centreline. By default from the water seen in
        /// dry-season Sentinel-2 scenes (Earth Search; small windows of a few scenes are read), with the
        /// JRC water mask where no scene sees the river and as a cross-check; or from the JRC mask
        /// alone with --seed jrc. The JRC tile is read over the network, or from the files you give
        /// with --jrc-tile.
        #[arg(long)]
        banks: bool,
        /// What the banks are traced on: `s2` (the default) or `jrc`. Needs --banks.
        #[arg(long, value_name = "SEED", requires = "banks")]
        seed: Option<String>,
        /// A JRC occurrence tile you downloaded (for example occurrence_10W_10Nv1_4_2021.tif), by its
        /// own file name. Repeat for more tiles. Needs --banks.
        #[arg(long, value_name = "FILE", requires = "banks")]
        jrc_tile: Vec<String>,
        /// The JRC occurrence, in percent, from which a pixel is water (default 75, provisional): the
        /// seed with --seed jrc, else the fallback and the cross-check.
        #[arg(long, value_name = "PERCENT", requires = "banks")]
        mask_threshold: Option<f64>,
        /// Then move the mask banks onto the water edge in a dry-season, low-cloud Sentinel-2 scene
        /// (Earth Search STAC; a few small windows of the scene are read). Needs --banks.
        #[arg(long, requires = "banks")]
        edge_fit: bool,
        /// The most cloud, in percent of the scene, for a scene to be used (default 20, provisional).
        #[arg(long, value_name = "PERCENT", requires = "banks")]
        max_cloud: Option<f64>,
        /// Another STAC search endpoint for the Sentinel-2 scenes (default: Earth Search).
        #[arg(long, value_name = "URL", requires = "banks")]
        stac: Option<String>,
        /// The study's title (default: the river's name).
        #[arg(long)]
        title: Option<String>,
        /// Other Overpass servers, separated by commas, asked in that order when one fails (default:
        /// overpass-api.de, then the public mirrors overpass.kumi.systems and overpass.private.coffee).
        #[arg(long, value_name = "URLS", env = "OWD_OVERPASS_URLS")]
        overpass: Option<String>,
        /// Created date, YYYY-MM-DD (default: today, UTC).
        #[arg(long, value_name = "DATE")]
        date: Option<String>,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Export the design line as GeoJSON, or the quantity table as CSV. Every export says
    /// "Screening — not for construction", and a design line that fails a check says so.
    #[command(group(clap::ArgGroup::new("wgs84_target").args(["geojson", "banks"]).multiple(false)))]
    Export {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// GeoJSON: the design line, in the project CRS (or WGS84 with --wgs84).
        #[arg(long, conflicts_with = "csv")]
        geojson: bool,
        /// CSV: one row for the design line, with dredge, dry cut, tallest face and failed checks.
        #[arg(long)]
        csv: bool,
        /// With --geojson or --banks: write longitude and latitude instead of the project CRS.
        #[arg(long, requires = "wgs84_target")]
        wgs84: bool,
        /// Write the bank dataset file of the design here: both banks, the river polygon and what
        /// the source says about them, in one GeoJSON FeatureCollection.
        #[arg(long, value_name = "FILE", conflicts_with_all = ["csv", "stretches", "limits"], value_parser = crate::remote::output_arg)]
        banks: Option<String>,
        /// Export the constraint stretches (spec 0007) instead of the design line: as GeoJSON lines or
        /// as CSV, whose head holds the design basis and the verdicts.
        #[arg(long)]
        stretches: bool,
        /// With --geojson: export the channel limits (the edges of the channel bottom, wider in
        /// bends) of the design line instead of the line.
        #[arg(long, requires = "geojson", conflicts_with_all = ["csv", "stretches"])]
        limits: bool,
        /// Write the export here instead of stdout.
        #[arg(short = 'o', long = "output", value_name = "FILE", value_parser = crate::remote::output_arg)]
        output: Option<String>,
    },
    /// Draw sheets of the design line: cross sections, the typical section, the setting-out table, plan sheets and the long section. Writes, for
    /// each sheet, its drawing document, normalised content, SVG, PDF and DXF. `owd draw run FILE`
    /// reads one drawing document with the drawing crate and prints the result of clause 17.3.
    #[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
    Draw {
        #[command(subcommand)]
        sub: Option<DrawSub>,
        /// The channel design (after the volumes stage). `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: Option<String>,
        /// Write the drawings into this folder.
        #[arg(long, value_name = "DIR", required_unless_present = "document", value_parser = crate::remote::output_arg)]
        out: Option<String>,
        /// Print the drawing documents only, as one JSON object keyed by drawing number.
        #[arg(long, conflicts_with = "out")]
        document: bool,
        /// The option to draw, by id or name (default: the preferred option, else the active one).
        #[arg(long, value_name = "NAME")]
        option: Option<String>,
        /// The kinds of sheet, comma separated: xs (cross sections), ts (typical section), so (setting-out table and CSV), pl (plan sheets), ls (long section). Default: all.
        #[arg(long, value_name = "KINDS")]
        sheets: Option<String>,
        /// The revision letter in the title block (default A).
        #[arg(long, value_name = "REV")]
        revision: Option<String>,
        /// The date in the title block, YYYY-MM-DD (default: the date the design was created).
        #[arg(long, value_name = "DATE")]
        date: Option<String>,
        /// A sheet style file (JSON): the members it holds are laid over the built-in default. Its hash
        /// is printed on every sheet.
        #[arg(long, value_name = "FILE")]
        style: Option<String>,
        /// Override the style: a section every this many metres of chainage.
        #[arg(long, value_name = "METRES")]
        section_spacing: Option<f64>,
        /// Override the style: the sheet size of the cross sections (A0 to A4).
        #[arg(long, value_name = "SIZE")]
        sheet_size: Option<String>,
        /// Override the style: draw the cross sections at this one scale (the denominator, for example 1000).
        #[arg(long, value_name = "N")]
        scale: Option<u32>,
        /// Override the style: the long section's vertical exaggeration, a whole number of 2 or more,
        /// or `auto` (the default: the largest allowed factor whose levels fit the sheet).
        #[arg(long, value_name = "N")]
        vertical_exaggeration: Option<String>,
        /// Draw the plan sheets over this orthophoto (an 8 bit RGB GeoTIFF in WGS84 or the design's UTM
        /// zone) instead of shaded relief.
        #[arg(long, value_name = "GEOTIFF", conflicts_with = "imagery")]
        orthophoto: Option<String>,
        /// Draw the plan sheets over fetched imagery. The one source is `eox-cloudless-2016`
        /// (EOxCloudless 2016, CC BY 4.0; later years need a paid licence for commercial use, so none is
        /// offered). Each sheet prints its attribution. A failed fetch falls back to shaded relief.
        #[arg(long, value_name = "SOURCE")]
        imagery: Option<String>,
        /// Where fetched imagery tiles are kept (default: `$XDG_CACHE_HOME/owd/imagery`, or
        /// `~/.cache/owd/imagery`). Tiles are never written next to the drawings.
        #[arg(long, value_name = "DIR", value_parser = crate::remote::output_arg)]
        imagery_cache: Option<String>,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Make the reports of a design (spec 0014): the screening report, the quantity schedule, the
    /// section pack and the run report, as PDF, HTML and Word, through the Open Report Designer. Each report has document control, the screening notice on every page
    /// and a "Data and limits" box. Files are named after the document number, in lower case.
    Report {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The kind of report: `screening`, `quantities`, `sections`, `run`, or `all`.
        #[arg(long, value_name = "KIND", default_value = "screening")]
        kind: String,
        /// The format: `pdf`, `html`, `docx` or `all`.
        #[arg(long, value_name = "FORMAT", default_value = "pdf")]
        format: String,
        /// The option to report on, by id or name (default: the preferred option, else the active
        /// one).
        #[arg(long, value_name = "NAME")]
        option: Option<String>,
        /// Write the reports into this folder (default: beside the design).
        #[arg(short = 'o', long = "out", value_name = "DIR", value_parser = crate::remote::output_arg)]
        out: Option<String>,
        /// The revision (default A).
        #[arg(long, value_name = "REV")]
        revision: Option<String>,
        /// The date, YYYY-MM-DD (default: today).
        #[arg(long, value_name = "DATE")]
        date: Option<String>,
        /// The status: draft (the default), for-checking, for-approval, approved, issued or
        /// superseded. A status needs its sign-offs.
        #[arg(long, value_name = "STATUS")]
        status: Option<String>,
        /// Who prepared the report (a name or a role).
        #[arg(long, value_name = "NAME")]
        prepared: Option<String>,
        /// Who checked it.
        #[arg(long, value_name = "NAME")]
        checked: Option<String>,
        /// Who approved it.
        #[arg(long, value_name = "NAME")]
        approved: Option<String>,
        /// The organisation on the cover and in the footer.
        #[arg(long, value_name = "NAME")]
        organisation: Option<String>,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Give the depth of a river that has no survey: one depth, or a table of depths along the
    /// river centreline. Inside the water the volumes then read the bed as the water level less the
    /// depth, shaped as a parabola across the water. The depth is assumed, not measured, and every
    /// output says so. Nothing else in the document changes.
    Bed {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// One depth in metres, for the whole river.
        #[arg(long, value_name = "METRES")]
        depth: Option<f64>,
        /// Depths as lines of `chainage_m,depth_m` along the river centreline, read linearly between
        /// lines and held flat beyond the first and last.
        #[arg(long, value_name = "FILE")]
        table: Option<String>,
        /// The season the depths hold for, for example `dry`.
        #[arg(long)]
        season: Option<String>,
        /// Remove the bed model, as a survey does when it replaces it.
        #[arg(long)]
        clear: bool,
        #[command(flatten)]
        out: Out,
    },
    /// Check a document's bank lines (spec 0013): each bank on its own side, no outward jump (an
    /// inlet or a spike), a width plausible against its neighbours, no crossing. Prints what fails and
    /// exits 1 if anything does; changes nothing.
    CheckBanks {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Draw the banks, the centreline and the low-confidence stretches over the Sentinel-2 true-colour
    /// image of the scenes the banks came from, as a PNG (with a legend) and a KMZ, to check a reach
    /// by eye (spec 0013). Needs the network. At most 30 km across: draw a long reach in parts.
    QaOverlay {
        /// The channel design.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The PNG to write.
        #[arg(long, value_name = "FILE", value_parser = crate::remote::output_arg)]
        png: String,
        /// Also write a KMZ for Google Earth.
        #[arg(long, value_name = "FILE", value_parser = crate::remote::output_arg)]
        kmz: Option<String>,
        /// Start at this chainage of the centreline, in km.
        #[arg(long, value_name = "KM")]
        from_km: Option<f64>,
        /// End at this chainage of the centreline, in km.
        #[arg(long, value_name = "KM")]
        to_km: Option<f64>,
        /// Draw on this scene (a Sentinel-2 L2A id) instead of the ones the document names. Repeat
        /// for more: later scenes fill where earlier ones have no data.
        #[arg(long, value_name = "ID")]
        scene: Vec<String>,
        /// The STAC search endpoint (default: Earth Search).
        #[arg(long, value_name = "URL")]
        stac: Option<String>,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Say what vessel class fits the river as it is: for every class, under each ruleset, whether
    /// it fits by width and radius, and the stretches that stop it. Width and radius only, no depth.
    /// The answer is kept in the document and shows as stale when the banks change; it never
    /// reruns by itself.
    Fits {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// A Rule Set to answer under, as `owd size` names it: pianc-wg141 or gb50139, with its
        /// --set-input (se_quality=A|B|C, range_end=permissive|strict). Repeat for more answers
        /// (default: the ones the document holds, else PIANC-B).
        #[arg(long = "rule-set", value_name = "ID")]
        rule_set: Vec<String>,
        /// The set input of a --rule-set, such as se_quality=C or range_end=strict (repeatable).
        #[arg(long = "set-input", value_name = "NAME=VALUE")]
        set_input: Vec<String>,
        /// An answer under an old ruleset name, for example PIANC-B or CN-reduced (repeatable).
        /// These answers come first, then those of --rule-set.
        #[arg(long, value_name = "RULESET")]
        ruleset: Vec<String>,
        /// Print the answer the document holds, and say if it is stale, without running.
        #[arg(long)]
        show: bool,
        /// The line the answer reads the river on: `reference` (the default), one smooth line in
        /// the water made from the banks, on which width, radius, depth and the reaches are read
        /// (spec 0016); `fairway`, each class's fairway fit (ADR 0007), on which the full answer
        /// reads the radius; or `centreline`. When a line cannot be made (no banks; a plan-only
        /// answer for `fairway`; a fit that cannot run), the centreline is read and the answer
        /// says so.
        #[arg(long, value_name = "LINE")]
        plan_line: Option<String>,
        /// Check every class in the shared vessel catalogue a channel can be sized for (default:
        /// the 12 classes OWD has always checked).
        #[arg(long)]
        all: bool,
        /// Size every class at this draught in metres, such as a laden draught (default: each
        /// class's own). A custom vessel keeps its own draught.
        #[arg(long, value_name = "M")]
        draught: Option<f64>,
        #[command(flatten)]
        out: Out,
    },
    /// The largest vessel the river allows (spec 0016): a sweep of single-hull motor vessels, each
    /// with its own fairway fit seeded from the reference line, read for width and radius. Gives
    /// the largest size that passes the whole reach and each kilometre. Kept in the document;
    /// stale when the banks change; never reruns by itself.
    Envelope {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The series, as `LENGTHxBEAM` in metres (default: 10x2,20x4,30x6,40x8,50x10).
        #[arg(long, value_name = "SIZES")]
        sizes: Option<String>,
        /// The draught of every size, in metres (default 2).
        #[arg(long, value_name = "M")]
        draught: Option<f64>,
        /// The ruleset, for example PIANC-B (default PIANC-C).
        #[arg(long, value_name = "RULESET")]
        rule_set: Option<String>,
        /// The beams to find the longest vessel for, in metres, such as `4,6,8`.
        #[arg(long, value_name = "BEAMS")]
        beams: Option<String>,
        /// The lengths the search tries, `MIN:MAX:STEP` in metres (default: from 10 to 200 by 1).
        #[arg(long, value_name = "MIN:MAX:STEP", requires = "beams")]
        length_search: Option<String>,
        /// Print the sweep the document holds, and say if it is stale, without running.
        #[arg(long)]
        show: bool,
        /// Print the per-kilometre strip as CSV instead of the table.
        #[arg(long)]
        csv: bool,
        /// Also write a PNG chart: each size along the river, and the per-kilometre strip.
        #[arg(long, value_name = "FILE", value_parser = crate::remote::output_arg)]
        png: Option<String>,
        #[command(flatten)]
        out: Out,
    },
    /// The plan cut of the design line: the fairway at the water surface, less the river
    /// polygon. Plan only: it needs no terrain and no water level. Kept in the document.
    PlanCut {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The smallest piece that counts as a cut, in square metres (the document's, or the
        /// stage's own default when absent).
        #[arg(long, value_name = "M2")]
        min_piece_m2: Option<f64>,
        /// Also write the cut polygons as GeoJSON to this file.
        #[arg(long, value_name = "FILE", value_parser = crate::remote::output_arg)]
        geojson: Option<String>,
        /// With --geojson: write longitude and latitude instead of the project CRS.
        #[arg(long, requires = "geojson")]
        wgs84: bool,
        /// A proxy volume: the plan area times this stated height, in metres. Not a terrain
        /// volume, and never summed with one.
        #[arg(long, value_name = "M")]
        proxy_height_m: Option<f64>,
        #[command(flatten)]
        out: Out,
    },
    /// Make a line you already have (an earlier study, or drawn by hand) the design line. It gets the
    /// radius check every design line gets; a line under the minimum radius is kept and reported.
    DesignLine {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The line: GeoJSON, or a GeoPackage layer as `FILE#LAYER`.
        #[arg(long, value_name = "FILE")]
        line: String,
        /// The line's name; its id is `given-` and the name in lower case.
        #[arg(long, value_name = "NAME")]
        name: String,
        #[command(flatten)]
        out: Out,
    },
    /// Mark reaches of the river as canal, impounded river or free-flowing river (spec 0007), so
    /// Rules written for one kind apply only there. Chainage is along the river centreline.
    Waterway {
        #[command(subcommand)]
        action: WaterwaySub,
    },
    /// The cost of the design (spec 0017): the rates times the volumes stage's stored volumes, by
    /// reach and in total, in the rates table's currency. `--rates FILE` stores a rates table first
    /// (JSON: `dredge_per_m3`, `dry_cut_per_m3`, `disposal_per_m3` and `haul_per_m3_km`, each
    /// `{"amount", "currency"}`; `haul_km`; and optional `haul_by_reach`). Prints; stores no cost.
    Cost {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// A rates table to store in the design before the cost is worked out.
        #[arg(long, value_name = "FILE")]
        rates: Option<String>,
        #[command(flatten)]
        out: Out,
    },
    /// Set the run's constraints (spec 0017): no-go areas the re-route goes round, and a cut-rate
    /// multiplier raster whose cell value multiplies the cut rate there. Each flag given replaces
    /// that part; a part not named is kept. With no flag, print them and change nothing. The stages
    /// that read them go stale.
    Constraints {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// No-go areas: a GeoJSON FeatureCollection of Polygons in the project CRS, each with the
        /// properties `name` (unique) and `kind`. They replace the stored ones.
        #[arg(long, value_name = "FILE")]
        no_go: Option<String>,
        /// Remove every no-go area.
        #[arg(long, conflicts_with = "no_go")]
        no_no_go: bool,
        /// A cut-rate multiplier raster: a GeoTIFF in WGS84 or the project CRS, every cell zero or
        /// more; no data means 1, and a cell at or above 1e6 is impassable to the re-route. It is
        /// referenced by path and hash, like the DEM.
        #[arg(long, value_name = "FILE")]
        multiplier: Option<String>,
        /// Remove the cut-rate multiplier.
        #[arg(long, conflicts_with = "multiplier")]
        no_multiplier: bool,
        #[command(flatten)]
        out: Out,
    },
    /// Set what the run aims at and must stay within, and the output level it aims to reach (spec
    /// 0017). Each flag given replaces that part; a part not named is kept. With no flag, print them
    /// and change nothing. Nothing optimises on them yet, so no stage goes stale.
    RunInputs {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The objective: `SENSE:MEASURE`, for example `minimise:cost` or `minimise:total_cut`.
        /// `none` (or empty) states none. Measures: cost, total_cut, dredge, dry_cut, land_take,
        /// line_length, structure_count, capacity.
        #[arg(long, value_name = "SENSE:MEASURE")]
        objective: Option<String>,
        /// A limit (repeatable; together they replace the limits): `MEASURE<=VALUE` or
        /// `MEASURE>=VALUE`, in the measure's unit (m³ for the cuts, m² for land take, m for line
        /// length). A bound on cost names its currency: `cost<=2000000 USD`.
        #[arg(long = "limit", value_name = "MEASURE<=VALUE")]
        limits: Vec<String>,
        /// Remove every limit.
        #[arg(long, conflicts_with = "limits")]
        no_limits: bool,
        /// The output level the run aims at: `concept`, `pre-feasibility` or `feasibility`. Empty
        /// states none (the run then aims at concept).
        #[arg(long, value_name = "LEVEL")]
        target_level: Option<String>,
        #[command(flatten)]
        out: Out,
    },
    /// List the Rule Sets, show one with its Rules and their status, or list the Measures.
    Rules {
        /// `show` to print one set.
        action: Option<String>,
        /// The set to show, by id or id@version.
        id: Option<String>,
        /// List the Measures a Rule may test.
        #[arg(long)]
        measures: bool,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Set the river's default low-water level: the 10th percentile of each SWORD reach's SWOT levels
    /// (Hydrocron), and the DEM water surface, never rising downstream, where SWOT has too little or
    /// the river is under 100 m wide. Reads the SWORD reaches near the river from Zenodo.
    WaterLevel {
        /// The channel design (with its river centreline or banks, and a DEM for the fallback).
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// Another percentile of the SWOT levels (default 10, provisional). The level is then yours.
        #[arg(long, value_name = "P")]
        percentile: Option<f64>,
        /// A SWORD reach narrower than this takes the DEM (default 100 m, provisional).
        #[arg(long, value_name = "METRES")]
        min_swot_width: Option<f64>,
        /// The first date of the SWOT levels, YYYY-MM-DD (default: the start of SWOT's science orbit).
        #[arg(long, value_name = "DATE")]
        from: Option<String>,
        /// The last date, YYYY-MM-DD (default: today).
        #[arg(long, value_name = "DATE")]
        to: Option<String>,
        /// The vertical datum of a DEM that is not Copernicus GLO-30: `egm2008` (default) or `ellipsoid`.
        #[arg(long, value_name = "DATUM")]
        dem_datum: Option<String>,
        #[command(flatten)]
        out: Out,
    },
    /// Print the full Rule Trace of a design (spec 0007): every Rule of every selected set at every
    /// object, with value, limit, margin, outcome, governing flag and status. Rebuilt from the
    /// document, never stored; refused when a stored set hash differs from the engine's.
    Trace {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// The option, by id or name: read the station Rules at the stations of its design line.
        /// Default: the active option, one station per reach.
        #[arg(long, value_name = "NAME")]
        option: Option<String>,
        /// With --option: the station spacing, metres.
        #[arg(long, value_name = "M", default_value_t = 10.0)]
        station_m: f64,
        /// Print the rows as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Rerun every stale stage, in order. With no `--option`, every option with a stage due runs,
    /// one after another, in file order (the app's Run runs the active option only). A failing
    /// option stops the run: what ran before it is saved, and the error names it.
    Run {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// Run this option only, by its id or name.
        #[arg(long)]
        option: Option<String>,
        #[command(flatten)]
        out: Out,
    },
    /// Check a channel design against the schema and its own rules.
    Validate {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Show each stage of each option as not run, fresh or stale.
    Status {
        /// The channel design. `-` is stdin.
        #[arg(value_parser = crate::project::design_arg)]
        doc: String,
        /// Show this option only, by its id or name.
        #[arg(long)]
        option: Option<String>,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// The design's options (spec 0028): each a full run of steps 2 to 6 over the shared project
    /// data. An option is named by its id or its name.
    Option {
        #[command(subcommand)]
        sub: OptionSub,
    },
    /// Print the JSON Schema of the `.owd` format.
    Schema,
    /// A standard project folder: the design, its DEM, the source data and the exports in one
    /// place, listed in a small text file, `owd-project.json` (docs/project-folder.md).
    Project {
        #[command(subcommand)]
        sub: ProjectSub,
    },
    /// A DEM file: what it holds, and a sectioned copy that OWD reads a block at a time, whatever
    /// its size (a cloud-optimised GeoTIFF).
    Dem {
        #[command(subcommand)]
        sub: DemSub,
    },
}

#[derive(Subcommand)]
enum DemSub {
    /// Print what a GeoTIFF holds: size, cells, cell size, CRS, layout (strips or tiles), tile
    /// size, compression, sample type, overviews, nodata, and whether OWD reads it in sections.
    Info {
        /// The GeoTIFF.
        file: String,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Write a sectioned copy of a DEM: 512 x 512 tiles, DEFLATE with the predictor that suits the
    /// sample type, 32-bit floats, overviews by averaging at each factor of two down to about
    /// 256 cells, nodata kept, BigTIFF when it needs it, directories and overviews first. Written
    /// a band of rows at a time, so the raster is never all in memory. A file that is already
    /// sectioned with overviews is left alone unless `--force`.
    Prepare {
        /// The GeoTIFF to copy.
        input: String,
        /// The sectioned copy to write.
        #[arg(short = 'o', long = "output", value_parser = crate::remote::output_arg)]
        output: String,
        /// Keep the input's sample type instead of 32-bit floats.
        #[arg(long)]
        keep_type: bool,
        /// Write a copy even when the input is already sectioned with overviews.
        #[arg(long)]
        force: bool,
        /// Print a machine-readable result as JSON.
        #[arg(long)]
        json: bool,
    },
}

/// Parse the arguments, run the command and give the exit code. The `owd` binary calls this.
pub fn main() -> ExitCode {
    // Every argument that holds an address is noted before anything parses it: from here on each
    // error, report and log line shows it as `shown` gives it, hidden whole to the end of the
    // argument, whatever its token holds.
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    owd_format::remote::note_args(args.iter().cloned());
    if let Some(why) = args.iter().find_map(|a| spaced_address(a)) {
        eprintln!("owd: {}", owd_format::remote::redact(&why));
        return ExitCode::from(2);
    }
    let matches = match Cli::command().try_get_matches() {
        Ok(m) => m,
        Err(e) => return usage_error(e),
    };
    let from_env =
        matches.value_source("terrain_limit_gib") == Some(clap::parser::ValueSource::EnvVariable);
    let cli = match Cli::from_arg_matches(&matches) {
        Ok(c) => c,
        Err(e) => e.exit(),
    };
    match terrain_limit(cli.terrain_limit_gib.as_deref(), from_env) {
        Ok(limit) => owd_format::geotiff::set_grid_limit(limit),
        Err(e) => {
            eprintln!("owd: {}", owd_format::remote::redact(&e.message));
            return ExitCode::from(e.code);
        }
    }
    commands::set_strict(cli.strict);
    commands::use_rule_set_files(cli.rule_set_file);
    let result = match cli.command {
        Command::New {
            file,
            title,
            date,
            json,
        } => commands::new(&file, &title, date.as_deref(), json),
        Command::Import {
            doc,
            banks: Some(file),
            out,
            ..
        } => commands::import_banks(&doc, &file, &out.output, out.json),
        Command::Import {
            doc,
            left_bank,
            right_bank,
            centreline,
            polygon,
            dem,
            holds_bathymetry,
            water_level,
            water_slope,
            water_table,
            water_pools,
            weir_sites,
            site_snap,
            buildings,
            points_of_interest,
            settlements,
            roads,
            building_min_confidence,
            building_min_area,
            building_near_cut,
            downstream,
            mouth,
            banks: None,
            out,
        } => commands::import_toward(
            &doc,
            [
                ("left_bank", left_bank),
                ("right_bank", right_bank),
                ("centreline", centreline),
                ("river_polygon", polygon),
            ],
            downstream.as_deref(),
            mouth.as_deref(),
            dem,
            commands::WaterFlags {
                level: water_level,
                slope: water_slope,
                table: water_table,
                pools: water_pools,
                holds_bathymetry,
            },
            commands::SiteFlags {
                file: weir_sites,
                snap_m: site_snap,
            },
            commands::FeatureFlags {
                files: [buildings, points_of_interest, settlements, roads],
                min_confidence: building_min_confidence,
                min_area_m2: building_min_area,
                near_cut_m: building_near_cut,
            },
            &out.output,
            out.json,
        ),
        Command::Bed {
            doc,
            depth,
            table,
            season,
            clear,
            out,
        } => crate::bed::bed(
            &doc,
            depth,
            table.as_deref(),
            season.as_deref(),
            clear,
            &out.output,
            out.json,
        ),
        Command::WaterLevel {
            doc,
            percentile,
            min_swot_width,
            from,
            to,
            dem_datum,
            out,
        } => crate::level::water_level(crate::level::LevelFlags {
            doc,
            percentile,
            min_swot_width,
            from,
            to,
            dem_datum,
            output: out.output,
            json: out.json,
        }),
        Command::Report {
            doc,
            kind,
            format,
            option,
            out,
            revision,
            date,
            status,
            prepared,
            checked,
            approved,
            organisation,
            json,
        } => crate::report::report(crate::report::ReportFlags {
            doc,
            kind,
            format,
            option,
            out,
            revision,
            date,
            status,
            prepared,
            checked,
            approved,
            organisation,
            json,
        }),
        Command::CheckBanks { doc, json } => crate::check_banks::check_banks(&doc, json),
        Command::QaOverlay {
            doc,
            png,
            kmz,
            from_km,
            to_km,
            scene,
            stac,
            json,
        } => crate::qa_overlay::qa_overlay(crate::qa_overlay::OverlayFlags {
            doc,
            png,
            kmz,
            from_km,
            to_km,
            scene,
            stac,
            json,
        }),
        Command::Fits {
            doc,
            rule_set,
            set_input,
            ruleset,
            show,
            plan_line,
            all,
            draught,
            out,
        } => crate::fits::choices(ruleset, &rule_set, &set_input).and_then(|choices| {
            crate::fits::fits(
                &doc,
                &choices,
                show,
                plan_line.as_deref(),
                all,
                draught,
                &out.output,
                out.json,
            )
        }),
        Command::Envelope {
            doc,
            sizes,
            draught,
            rule_set,
            beams,
            length_search,
            show,
            csv,
            png,
            out,
        } => crate::envelope::envelope(
            &doc,
            sizes.as_deref(),
            draught,
            rule_set.as_deref(),
            beams.as_deref(),
            length_search.as_deref(),
            show,
            csv,
            png.as_deref(),
            &out.output,
            out.json,
        ),
        Command::PlanCut {
            doc,
            min_piece_m2,
            geojson,
            wgs84,
            proxy_height_m,
            out,
        } => crate::plan_cut::plan_cut(
            &doc,
            crate::plan_cut::PlanCutFlags {
                min_piece_m2,
                geojson,
                wgs84,
                proxy_height_m,
            },
            &out.output,
            out.json,
        ),
        Command::DesignLine {
            doc,
            line,
            name,
            out,
        } => crate::design_line::design_line(&doc, &line, &name, &out.output, out.json),
        Command::Size {
            doc,
            rule_set,
            set_input,
            vessel,
            draught,
            custom_vessel,
            loa,
            beam,
            formation,
            abreast,
            in_line,
            gb_class,
            air_draught,
            deadweight,
            out,
        } => commands::size(
            &doc,
            commands::SizeFlags {
                rule_sets: rule_set,
                set_inputs: set_input,
                vessel,
                draught,
                custom: custom_vessel.map(|name| commands::CustomFlags {
                    name,
                    loa,
                    beam,
                    formation,
                    abreast,
                    in_line,
                    gb_class,
                    air_draught,
                    deadweight,
                }),
            },
            &out.output,
            out.json,
        ),
        Command::Cost { doc, rates, out } => {
            crate::cost::cost(&doc, rates.as_deref(), &out.output, out.json)
        }
        Command::Constraints {
            doc,
            no_go,
            no_no_go,
            multiplier,
            no_multiplier,
            out,
        } => crate::constraints::constraints(
            &doc,
            &crate::constraints::ConstraintFlags {
                no_go,
                no_no_go,
                multiplier,
                no_multiplier,
            },
            &out.output,
            out.json,
        ),
        Command::RunInputs {
            doc,
            objective,
            limits,
            no_limits,
            target_level,
            out,
        } => crate::run_inputs::run_inputs(
            &doc,
            &crate::run_inputs::RunFlags {
                objective,
                limits,
                no_limits,
                target_level,
            },
            &out.output,
            out.json,
        ),
        Command::Waterway { action } => match action {
            WaterwaySub::Add {
                doc,
                from,
                to,
                waterway,
                claim_reduced_radius,
                out,
            } => commands::waterway_add(
                &doc,
                from,
                to,
                &waterway,
                claim_reduced_radius,
                &out.output,
                out.json,
            ),
            WaterwaySub::List { doc, json } => commands::waterway_list(&doc, json),
            WaterwaySub::Remove { doc, from, out } => {
                commands::waterway_remove(&doc, from, &out.output, out.json)
            }
        },
        Command::Rules {
            action,
            id,
            measures,
            json,
        } => commands::rules(action.as_deref(), id.as_deref(), measures, json),
        Command::Align {
            doc,
            method,
            step,
            passes,
            chord,
            dem,
            water_level,
            water_slope,
            corridors,
            fairness_weight,
            use_water,
            seed_tolerance,
            force_cut,
            shift,
            out,
        } => commands::align(
            &doc,
            &method,
            commands::AlignFlags {
                step,
                passes,
                chord,
                dem,
                water_level,
                water_slope,
                corridors,
                fairness_weight,
                use_water,
                seed_tolerance,
                force_cut,
                shift,
            },
            &out.output,
            out.json,
        ),
        Command::Optimise {
            doc,
            dem,
            base_level,
            sites,
            lifts,
            wet_weight,
            dry_weight,
            length_weight,
            land_weight,
            corridor_limit,
            seams_on_straights,
            free_seams,
            seam_window,
            seam_offset,
            seam_heading_tol,
            min_straight,
            weir_straight,
            flood_cost_per_ha,
            max_above_bank,
            flood_distance,
            building_cost,
            building_min_depth,
            flood_report,
            model,
            method,
            window_length,
            threads,
            out,
        } => commands::optimise(
            &doc,
            commands::OptimiseFlags {
                dem,
                base_level,
                sites,
                lifts,
                wet_weight,
                dry_weight,
                length_weight,
                land_weight,
                corridor_limit,
                seams_on_straights,
                free_seams,
                seam_window,
                seam_offset,
                seam_heading_tol,
                min_straight,
                weir_straight,
                flood_cost_per_ha,
                max_above_bank,
                flood_distance,
                building_cost,
                building_min_depth,
                flood_report,
                model,
                method,
                window_length,
                threads,
            },
            &out.output,
            out.json,
        ),
        Command::Refine {
            doc,
            dem,
            off,
            window_length,
            threads,
            out,
        } => commands::refine(
            &doc,
            commands::RefineFlags {
                dem,
                off,
                window_length,
                threads,
            },
            &out.output,
            out.json,
        ),
        Command::Volumes {
            doc,
            dem,
            model,
            water_level,
            water_slope,
            station,
            maxw,
            out,
        } => commands::volumes(
            &doc,
            commands::VolumesFlags {
                dem,
                model,
                water_level,
                water_slope,
                station,
                maxw,
            },
            &out.output,
            out.json,
        ),
        Command::FetchDem {
            doc,
            margin,
            bbox,
            mirror,
            json,
        } => commands::fetch_dem(&doc, margin, mirror.as_deref(), bbox.as_deref(), json),
        Command::Reach {
            search: Some(text),
            country,
            nominatim,
            search_endpoint,
            json,
            ..
        } => commands::reach_search(
            &text,
            country.as_deref(),
            nominatim,
            search_endpoint.as_deref(),
            json,
        ),
        Command::Reach {
            file,
            river,
            osm_id,
            start,
            end,
            via,
            trace,
            banks,
            seed,
            jrc_tile,
            mask_threshold,
            edge_fit,
            max_cloud,
            stac,
            title,
            overpass,
            date,
            json,
            ..
        } => commands::reach(commands::ReachFlags {
            banks,
            seed,
            jrc_tile,
            mask_threshold,
            edge_fit,
            max_cloud,
            stac,
            file: file.unwrap_or_default(),
            river,
            osm_id,
            start,
            end,
            via,
            trace,
            title,
            overpass,
            date,
            json,
        }),
        Command::Export {
            doc,
            wgs84,
            banks: Some(file),
            ..
        } => commands::export_banks(&doc, wgs84, &file),
        Command::Export {
            doc,
            geojson,
            csv,
            wgs84,
            stretches,
            limits,
            banks: None,
            output,
        } => {
            if limits {
                commands::export_limits(&doc, wgs84, output.as_deref())
            } else {
                commands::export(&doc, geojson, csv, wgs84, stretches, output.as_deref())
            }
        }
        Command::Trace {
            doc,
            option,
            station_m,
            json,
        } => commands::trace(&doc, option.as_deref(), station_m, json),
        Command::Draw {
            sub: Some(DrawSub::Run { document }),
            ..
        } => commands::draw_run(&document),
        Command::Draw {
            doc,
            out,
            document,
            option,
            sheets,
            revision,
            date,
            style,
            section_spacing,
            sheet_size,
            scale,
            vertical_exaggeration,
            orthophoto,
            imagery,
            imagery_cache,
            json,
            ..
        } => commands::draw(
            &doc.unwrap_or_default(),
            commands::DrawFlags {
                out,
                documents_only: document,
                option,
                sheets,
                revision,
                date,
                style,
                section_spacing,
                sheet_size,
                scale,
                vertical_exaggeration,
                orthophoto,
                imagery,
                imagery_cache,
            },
            json,
        ),
        Command::Run { doc, option, out } => {
            commands::run(&doc, option.as_deref(), &out.output, out.json)
        }
        Command::Validate { doc, json } => commands::validate(&doc, json),
        Command::Status { doc, option, json } => commands::status(&doc, option.as_deref(), json),
        Command::Option { sub } => match sub {
            OptionSub::List { doc, json } => crate::option::list(&doc, json),
            OptionSub::New {
                doc,
                name,
                from,
                out,
            } => crate::option::new(&doc, &name, from.as_deref(), &out.output, out.json),
            OptionSub::Copy {
                doc,
                from,
                name,
                out,
            } => crate::option::new(&doc, &name, Some(&from), &out.output, out.json),
            OptionSub::Rename {
                doc,
                option,
                name,
                out,
            } => crate::option::rename(&doc, &option, &name, &out.output, out.json),
            OptionSub::Delete { doc, option, out } => {
                crate::option::delete(&doc, &option, &out.output, out.json)
            }
            OptionSub::Activate { doc, option, out } => {
                crate::option::activate(&doc, &option, &out.output, out.json)
            }
            OptionSub::Prefer {
                doc, option, out, ..
            } => crate::option::prefer(&doc, option.as_deref(), &out.output, out.json),
        },
        Command::Schema => commands::schema(),
        Command::Project { sub } => match sub {
            ProjectSub::Init {
                folder,
                title,
                json,
            } => crate::project::init(&folder, title.as_deref(), json),
            ProjectSub::Status { folder, json, full } => {
                crate::project::status(&folder, json, full)
            }
        },
        Command::Dem { sub } => match sub {
            DemSub::Info { file, json } => crate::dem::info(&file, json),
            DemSub::Prepare {
                input,
                output,
                keep_type,
                force,
                json,
            } => crate::dem::prepare(&input, &output, keep_type, force, json),
        },
    };
    // A project read over the web left its design in a folder of this run's: gone now.
    crate::remote::clean_up();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let mut message = e.message;
            // A terrain file over the limit: say how to raise it on the command line.
            if message.contains(owd_format::geotiff::TOO_LARGE) {
                message.push_str(
                    ". Raise the limit with `--terrain-limit-gib GIB`, or set OWD_TERRAIN_LIMIT_GIB",
                );
            }
            // Every address in it as shown: a token given in any argument never reaches stderr.
            eprintln!("owd: {}", owd_format::remote::redact(&message));
            ExitCode::from(e.code)
        }
    }
}

/// The refusal of an argument that is an address holding a space, a tab or a line break (given
/// alone or as `--flag=ADDRESS`): a bad address, refused before anything runs.
fn spaced_address(arg: &str) -> Option<String> {
    let value = match arg.split_once('=') {
        Some((flag, value)) if flag.starts_with('-') => value,
        _ => arg,
    };
    let spaced = value.chars().any(|c| c.is_whitespace() || c.is_control());
    (spaced && owd_format::remote::is_address(value))
        .then(|| owd_format::remote::check_address(value).err())
        .flatten()
}

/// The words of an argument clap refused, with no address token in them. A design argument given
/// as an address that could not be read (an expired token, a host that is down) is said in its
/// own plain line: clap's "invalid value '…'" would print the address, token and all.
fn usage_error(e: clap::Error) -> ExitCode {
    use clap::error::{ContextKind, ContextValue, ErrorKind};
    use std::error::Error;
    crate::remote::clean_up();
    if e.kind() == ErrorKind::ValueValidation
        && let Some(ContextValue::String(given)) = e.get(ContextKind::InvalidValue)
        && owd_format::remote::is_address(given)
        && let Some(why) = e.source()
    {
        eprintln!("owd: {}", owd_format::remote::redact(&why.to_string()));
        return ExitCode::from(2);
    }
    // Any other refusal that names an address (an unexpected argument, say): the address as shown.
    let text = e.render().to_string();
    if !text.contains("://") {
        e.exit()
    }
    let text = owd_format::remote::redact(&text);
    if e.use_stderr() {
        eprint!("{text}");
    } else {
        print!("{text}");
    }
    ExitCode::from(e.exit_code() as u8)
}

/// A setting's default as the help shows it: a number as Rust prints an `f64`, a list with commas.
fn shown_default(v: &serde_json::Value) -> String {
    let one = |v: &serde_json::Value| v.as_f64().map_or_else(|| v.to_string(), |x| format!("{x}"));
    match v {
        serde_json::Value::Array(a) => a.iter().map(one).collect::<Vec<_>>().join(","),
        v => one(v),
    }
}

/// The help of a flag of `owd volumes`, with the stage's own default for `key`, read from
/// `VolumesSettings::default()` so the help never holds a copy of it.
fn volumes_help(key: &str, text: &str) -> String {
    let d = owd_format::design::VolumesSettings::default().to_value();
    format!("{text} (default {}).", shown_default(&d[key]))
}

/// The help of a flag of `owd optimise`, with the stage's own default for `key`, read from
/// `OptimiseSettings::default()` so the help never holds a copy of it.
fn optimise_help(key: &str, text: &str) -> String {
    let d = owd_format::design::OptimiseSettings::default().to_value();
    format!("{text} (default {}).", shown_default(&d[key]))
}

/// The help of `owd optimise --length-weight`, with the stage's own default, read from
/// `OptimiseSettings::default()` (the setting is not written into a design while it is 0).
fn optimise_length_weight_help() -> String {
    let d = owd_format::design::OptimiseSettings::default().length_weight;
    format!(
        "The cost of one metre of design line (sailing distance), in the units of the cut cost: one \
         m3 of cut at weight 1 costs 1. The pool lattice pays it for every metre of line, so length \
         through deep water is no longer free; a high value trades cut for a shorter line (default \
         {}: off).",
        shown_default(&serde_json::json!(d))
    )
}

/// The help of a join flag of `owd optimise` (OPT-3), with the stage's own default for `key`, read
/// from `OptimiseSettings::default()` (these settings are not written into a design at their
/// defaults, so `optimise_help` cannot read them from the written settings).
fn optimise_join_help(key: &str, text: &str) -> String {
    let d = owd_format::design::OptimiseSettings::default();
    let v = match key {
        "seam_window_m" => d.seam_window_m,
        "seam_heading_tol_deg" => d.seam_heading_tol_deg,
        _ => d.min_straight_m,
    };
    format!("{text} (default {}).", shown_default(&serde_json::json!(v)))
}

/// The help of `owd refine --window-length`, with the window optimiser's own defaults.
fn refine_window_length_help() -> String {
    let w = owd_format::design::refine::WindowSettings::default();
    let n = |v: f64| shown_default(&serde_json::json!(v));
    format!(
        "The window length aimed for, in metres (default {}; the band is {} to {} m, widened to \
         take it). Stored in the design.",
        n(w.window_target_m),
        n(w.window_min_m),
        n(w.window_max_m)
    )
}

/// The help of `owd optimise --land-weight`, with the stage's own default.
fn optimise_land_weight_help() -> String {
    let d = owd_format::design::OptimiseSettings::default().land_weight;
    format!(
        "The cost of one m2 of land taken, in m3 of cut per m2. The pool lattice pays it for every \
         m2 of the channel's footprint at the water surface that lies outside the river polygon, \
         cut or no cut, so a line over drowned land beside the river is no longer free. A value \
         equal to the channel depth prices land like a cut of the full depth (default {}: off).",
        shown_default(&serde_json::json!(d))
    )
}

/// The help of `owd optimise --flood-cost-per-ha`, with the stage's own default.
fn optimise_flood_cost_help() -> String {
    let d = owd_format::design::OptimiseSettings::default().flood_cost_per_ha;
    format!(
        "The cost of one hectare of land a pool floods outside the river polygon, in the units of \
         the cut cost (money, when the weights are prices per m3). The weir search adds it to each \
         pool, so it trades cut against flooded land and stops taking the largest lift everywhere. \
         A starting value is 3000; the right value is the engineer's to set. Needs a DEM (default \
         {}: off).",
        shown_default(&serde_json::json!(d))
    )
}

/// The help of `owd optimise --building-cost`, with the stage's own default (BLD-1).
fn optimise_building_cost_help() -> String {
    let d = owd_format::design::OptimiseSettings::default().building_cost;
    format!(
        "The cost of one building a pool floods, in the units of the cut cost: the engineer's price, \
         for example a resettlement cost, not a fact. The weir search adds it per building flooded \
         (centroid in flooded land, water at least --building-min-depth deep), so it moves weirs \
         and lowers pools to flood fewer. Needs a DEM and a buildings file (owd import --buildings) \
         (default {}: off).",
        shown_default(&serde_json::json!(d))
    )
}

/// The help of `owd optimise --building-min-depth`, with the stage's own default (BLD-1).
fn optimise_building_depth_help() -> String {
    let d = owd_format::design::OptimiseSettings::default().building_min_depth_m;
    format!(
        "A building counts as flooded only where the water at its centroid is at least this deep, \
         in metres, so a puddle does not count (default {}).",
        shown_default(&serde_json::json!(d))
    )
}

/// The help of `owd optimise --max-above-bank`.
fn optimise_max_above_bank_help() -> String {
    "No pool may stand more than this many metres above bank-full anywhere in its reach. \
     Bank-full is an estimate from the DEM: the 25th percentile of the ground beside the river \
     polygon, the lower of the two sides, in each 500 m of line. With no cascade inside the limit \
     the stage fails and says which reach blocks it. Needs a DEM (default: no limit)."
        .to_string()
}

/// The help of `owd optimise --flood-distance`, with the stage's own default.
fn optimise_flood_distance_help() -> String {
    let d = owd_format::design::OptimiseSettings::default().flood_distance_m;
    format!(
        "Flooded land is counted out to this distance from the design line, in metres. A pool \
         whose water reaches it is flagged: its flooded land is then a lower bound (default {}).",
        shown_default(&serde_json::json!(d))
    )
}

/// The help of `owd optimise --sites`: OWD makes no site (spec 0029).
fn optimise_sites_help() -> String {
    "Candidate weir chainages along the design line, in metres, comma separated, each a candidate \
     site. Default: the engineer's weir sites (`owd import --weir-sites FILE`); with none, no weirs."
        .to_string()
}
