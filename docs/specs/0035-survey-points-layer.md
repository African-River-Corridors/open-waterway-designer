# Spec 0035: Survey points, a layer of measured and interpolated soundings

Status: **draft for the maintainer, 2026-12-07** (issue 583). Not built. The open questions at the end
need his choice; each has a recommendation, and none blocks the first build pieces. Engine, a new
crate, the design format, the command line and the web app. The desktop app is paused (ROADMAP.md),
so it is out of scope.

## Problem

Today a study takes a survey only as part of the DEM. The DEM is a filled surface: the user cannot
see where the bed was measured and where it was interpolated between survey tracks. The fill can be
more than 1 m out, and it matters most where the dredging is.

Users are about to load real multibeam surveys: several million points at 0.5 m to 1 m spacing,
with interpolated points between the tracks. They need to see the points, tell measured from
interpolated, and judge the DEM against the measured points.

## What the user can do

1. **Load survey points** in step 1, Project and data: one or more files that make one layer. LAZ
   and LAS files, and text files of easting, northing and level. The CRS is read from the file, or
   the user states it.
2. **See the points** on the 2D map and in the 3D view, over the terrain and the imagery, coloured
   by level, with a legend.
3. **Switch measured and interpolated points on and off**, as two sub-layers. Points whose file does
   not say which they are form a third sub-layer, *kind not stated*. OWD never calls a point
   measured unless the file, or the user, says so.
4. **Click a point** and read its easting, northing, level, kind, file, and how the kind was read.
5. **See the points in the cross-section and long-section panels**, beside the DEM line, with the
   fit of the DEM to the measured points in numbers.
6. **On the command line**, read a file's summary, add the layer to a design, cut the points near a
   section, and compare the DEM with the points.

The points are for viewing and checking only. **They never change the DEM, a stage, or a
quantity.** Adding, changing or removing them makes no stage out of date.

## 1. The files OWD reads

### 1.1 LAS and LAZ

- **Crates:** `las` 0.11 (MIT) with its `laz` feature, which brings `laz` 0.13 (Apache-2.0). Both
  are pure Rust and compatible with the repository's Apache-2.0 licence. New crates in the lock
  file: `las`, `laz`, `byteorder`, `uuid` (`chrono`, `log`, `num-traits`, `thiserror` are there
  already).
- **They build for wasm32 and decode in the browser engine.** A throwaway spike on 7 December 2026
  (outside the repository, deleted) built them with the pinned toolchain (1.99.0) and
  wasm-bindgen 0.2.129, for `wasm32-unknown-unknown` with the `wasm` profile, and ran the result in
  Node 24 (V8, as in Chrome):

  | File | Native (release) | wasm, Node 24 |
  |---|---|---|
  | 5 000 000 points, LAZ 1.4, format 1, noisy coordinates, 34 MB | 5.9 s | 6.0 s |
  | 5 000 000 points, LAS uncompressed, 100 MB | 0.01 s | 0.16 s |

  Same point count, same sum of levels and same count of point source id 2 in both. The decoder
  adds 289 KB to the wasm (before compression). One thread. Memory in Node stayed under 160 MB
  for the LAZ file read in batches of 1 000 000 points.
- **The API used:** `las::Reader::new(R: Read + Seek)`, `Reader::fill_points(n, &mut PointData)` in
  batches, and the column readers of `PointData` (`x()`, `y()`, `z()`, `point_source_id()`,
  `classification()`, and the Synthetic flag). The reader takes any `Read + Seek`, so the browser
  reads the user's file in slices through the existing `FileReaderSync` reader
  (`app/src/lib/platform/worker.ts`); the whole file is never held in memory.
- **Versions:** LAS 1.0 to 1.4, point formats 0 to 10. Extra bytes are ignored. A file with
  zero points is refused: "the file holds no points".
- **COPC** (a LAZ 1.4 file with an octree inside) is read as plain LAZ. Using its octree to read
  only what is in view is later work.
- **Fallback**, if the maintainer does not want the crates: the browser reads LAZ with `laz-perf`
  compiled to wasm by Emscripten (Apache-2.0, a separate wasm module in the points worker), and
  the command line keeps `las`. This costs a second wasm tool chain in CI. A weaker fallback is
  LAS and text only, with users converting LAZ outside OWD (PDAL or LAStools).

### 1.2 Text rows

- Rows of **easting, northing, level**, and an optional fourth column, **kind**.
- Separators: comma, semicolon, tab or spaces, found from the first data row. A decimal comma is
  refused with the line number.
- Lines starting with `#` are skipped. Blank lines are skipped.
- **Header:** if the first row that is not a comment has a field that is not a number, it is a
  header. Columns are found by name, case ignored: `easting`, `x` or `e`; `northing`, `y` or `n`;
  `level`, `z`, `elevation` or `height`; `kind`. Without a header the columns are taken in that
  order.
- **Depths are refused** in this version: a column named `depth` gives "the file gives depths
  (positive down); OWD needs levels (positive up)". See open question 4.
- **Kind values:** `measured` or `m`, `interpolated` or `i`, case ignored. Another value is refused
  with its line number.
- A row with fewer than three numbers is refused with its line number. Nothing is skipped quietly.

### 1.3 The CRS and reprojection

- **From the file:** a LAS 1.4 WKT record (the EPSG code of the outermost `AUTHORITY`), else the
  GeoTIFF keys (projected CRS key 3072, else geographic key 2048).
- **Stated by the user:** a text file has no CRS, so the user states it as `EPSG:n`. A LAS file
  with none is the same.
- **Stated and read, and they differ:** refused, naming both. The user fixes the file or removes
  the stated CRS.
- **Accepted CRSs** follow ADR 0003 (pure-Rust geodata, WGS84 to UTM): WGS84 (EPSG:4326) and the
  WGS84 UTM zones (EPSG:32601 to 32660, 32701 to 32760). Points are moved to the design's CRS with
  `owd_format::design::crs` (the same code the DEM and the inputs use). Another CRS is refused:
  "EPSG:n is not read; give the points in WGS84 or a WGS84 UTM zone". See open question 3.

### 1.4 Levels

- A level is in metres, positive up, in the file's vertical datum. **OWD does not convert vertical
  datums.** A LAS vertical CRS key is shown in the summary, and not used.
- **Level shift:** the user may give one number in metres, added to every level of a file (0 by
  default). It is recorded with the file, and every display of a level says when a shift is in it.
  It is for a survey to chart datum against a DEM on another datum. See open question 5.

## 2. Measured and interpolated: how the kind is read

Each point has one **kind**: *measured*, *interpolated*, or *not stated*. Each file has one
**kind rule**:

| Rule | Meaning | For |
|---|---|---|
| `synthetic` | The LAS Synthetic flag set: interpolated. Not set: measured. | LAS, LAZ |
| `source-id:A,B` | These point source ids are interpolated; every other id is measured. | LAS, LAZ |
| `class:A,B` | These classes are interpolated; every other class is measured. | LAS, LAZ |
| `column` | The text file's `kind` column. | text |
| `measured`, `interpolated` | The whole file is one kind (for example two text files). | any |
| `not-stated` | No kind: every point is *not stated*. | any |

**The automatic rule** (when the user states none):

1. LAS or LAZ with **any point flagged Synthetic**: rule `synthetic`. The LAS 1.4 standard defines
   the flag as "created by a technique other than direct observation", which is what interpolated
   means here.
2. Text with a `kind` column: rule `column`.
3. **Otherwise: `not-stated`.** OWD does not guess from point source ids or classes. In the LAS
   standard a point source id names a flight line or a setup, so two ids may mean two survey days,
   not measured and interpolated. Some survey software writes 1 and 2 for measured and
   interpolated; the load card shows each id and class with its count, and the user picks the rule.

The rule used, and whether it was automatic or stated, is shown in the summary and in a point's
card, and recorded with the file.

## 3. Where the layer is kept

- **A reference, not a copy.** The design file names the files under `inputs.survey_points`, as it
  names the DEM and the structures layer. The points are never written into the design. All options
  of a design share the reference (it is a shared input, `Part::Shared`, spec 0033).
- **In no stage hash.** Adding, changing or removing the reference makes no stage out of date; no
  result changes.
- **The record** (schema `schema/owd.schema.json`, `inputs.survey_points`):

  ```json
  "survey_points": {
    "files": [
      {
        "path": "../survey/soundings.laz",
        "sha256": "…",
        "format": "laz",
        "crs": "EPSG:32630",
        "crs_from": "file",
        "kind_rule": "synthetic",
        "kind_from": "auto",
        "level_shift_m": 0.0,
        "points": 4951,
        "measured": 2047,
        "interpolated": 2904,
        "not_stated": 0
      }
    ]
  }
  ```

  A file of 64 MiB or more carries `quick_check` (`{method, length, sha256}`) instead of
  `sha256`, by the same rule and code as a large DEM (`docs/large-dems.md`). Paths are relative to
  the design file, as for the structures layer. `crs_from` is `file` or `stated`; `kind_from` is
  `auto` or `stated`.
- **Project folder:** the files go in `survey/` by convention (not required). `docs/project-folder.md`
  gains the folder.
- **In the web app** a picked file is recorded by its name, as the other inputs picked there are
  (`app/src/lib/platform/web.ts`, `loadInput`), and the `File` is kept for the session. After a
  reload, **Open project** gets it back when the file is at that path in the project folder.
- **On open:** the host reads each file from its path (the command line beside the design; the web
  app from the open project folder). A changed hash gives the note "the survey points changed" and
  the counts are read again; a missing file gives "survey points file not found: <path>" and the
  layer is shown greyed with that reason. The design opens either way.
- **View settings are not in the design:** the colour range, the point size, the band widths and the
  sub-layer ticks are kept in the browser (local storage, as the other layer settings).

## 4. In the browser

### 4.1 One worker of its own

The points are read and held in a **second worker**, the points worker, with its own instance of
the engine's wasm. The app worker keeps the design. So a 6 s read never holds up a terrain tile or a
stage run, and the design worker's memory does not grow. The page passes each request between the
two (for example the line of a section, in longitude and latitude).

### 4.2 Reading

The worker reads each file through the `FileReaderSync` slice reader, in batches of 1 000 000
points. For each point it keeps:

- position in the design CRS, as `f32` metres from the layer's origin (its south-west corner,
  rounded down to 1 km); `f32` keeps 2 mm over 30 km;
- level after the shift, `f32`;
- kind, one byte; file index, one byte;
- the raw point source id (two bytes) and class (one byte), for the card.

That is **17 bytes a point: 85 MB for 5 million points**. Progress is posted every 0.5 s: "read
2 100 000 of 5 000 000 points". Cancel stops the read and frees the memory.

### 4.3 Thinning by zoom

The worker builds a **quadtree of nested samples** (the method of Potree and similar viewers, on
two axes, because a river bed is flat compared with its width):

- The root covers the layer. Each node keeps at most one point per cell of a 128 x 128 grid over its
  square. A point that finds its cell taken goes down to the child that holds it.
- When 16 384 points or fewer reach a node, or it is at depth 14, it is a leaf and keeps them all.
- The points are reordered so each node is one run of the arrays: no index, no copy.
- To draw a view, the page asks for the nodes that cross it, from the root down, while a node's grid
  cell is wider than 2 screen pixels, until the **point budget** is reached: 1 000 000 points on
  the 2D map, 1 500 000 in 3D. The worker sends each node as transferable arrays the first time;
  the page keeps them on the GPU, the least used dropped first above 64 MB.
- Turning a sub-layer on or off changes only what the shader draws. Nothing is read again.

### 4.4 Budgets for 5 million points

Measured on the maintainer's laptop, in Chrome, by acceptance check 13 (section 9):

| What | Budget |
|---|---|
| LAZ of 5 000 000 points: pick the file to first points drawn | 15 s (6 s of it is the decode) |
| Text of 5 000 000 rows | 20 s |
| Points held, once loaded | 85 MB (17 bytes a point) |
| Points worker's wasm memory, at its peak while reading (wasm memory never shrinks, so this is what the test reads) | 300 MB |
| GPU buffers | 64 MB |
| Points drawn in one view | 1 000 000 (2D), 1 500 000 (3D) |
| A click, to the card | 100 ms |
| Cross-section band | 200 ms |
| Long-section band over 30 km | 1 s |

### 4.5 Nothing is uploaded

The file is read in the browser from the user's disk. No byte of it goes to a server: the read uses
`File.slice` and `FileReaderSync` only, and no request carries point data. Two tests check it: a
static one, that the points worker's source has no network call; and a browser one, that no request
from the page carries a body or leaves the app's own origin while points load.

## 5. Drawing

### 5.1 Layers list and colours

- A **Survey points** tick in the Layers list, with three sub-ticks: **Measured**, **Interpolated**,
  **Kind not stated** (`MAP_LAYERS` ids `survey-points`, `survey-points-measured`,
  `survey-points-interpolated`, `survey-points-not-stated`). A sub-tick with no points is disabled,
  with the reason "none in this file". The layer is on when it is loaded.
- **Colour by level:** a sequential ramp, deep dark blue to shallow pale yellow, colour-blind safe.
  The range is the 2nd to 98th percentile of the levels, so a few wild points do not wash out the
  rest; points beyond take the end colours. The user may type the range.
- **Kind by shape**, not by colour, so the level colour stays readable: measured points are filled
  discs; interpolated points are rings; points of no stated kind are small grey discs.
- **Point size** follows the zoom: the node's grid cell in pixels, from 2 to 8 px.
- Order: above the terrain, the hillshade and the imagery; below the design line, the structures
  and the labels.

### 5.2 Legend

One ramp entry, "Survey points: bed level", from the low end to the high end of the range in metres
(with "level shift +x m" when there is one), and one point entry for each kind that is ticked and
has points: "Measured (filled)", "Interpolated (ring)", "Kind not stated".

### 5.3 2D map and 3D view

- Both use one MapLibre custom layer with WebGL2 points, as the structures' glTF models do
  (`app/src/lib/MapStructuresLayer.svelte`). Positions go to the GPU as `f32` Mercator offsets
  from each node's centre, with one translation per node, so there is no jitter at high zoom.
- **3D:** a point stands at its level times the terrain exaggeration, as the terrain does. Points
  are depth-tested against the terrain, so points below the DEM surface hide. The layer's settings
  have **Show points through the terrain** (off by default) to draw them all.

### 5.4 A click

A click on the map finds the nearest point of a ticked kind within 8 px, among all the points, not
only the drawn ones. It shows a card (`data-testid="survey-point-card"`), as the other feature cards
do:

> **Survey point, measured**
> Level −1.740 m
> E 500 936.700, N 599 816.805 (EPSG:32630)
> From soundings.laz; kind from the Synthetic flag (automatic)
> Point source id 1, class 2

With a level shift: "Level −1.740 m (with a level shift of +0.30 m)". A text point has no source id
or class line. A point of no stated kind says "the file does not say which points were measured" in
place of where its kind came from. The words are pinned in `app/e2e/survey-points.test.mjs`.

### 5.5 Words and test hooks

- **Step 1 row** (`data-survey_points`): "4,951 points: 2,047 measured, 2,904 interpolated";
  "4,951 points, kind not stated"; with all three, "10 points: 4 measured, 3 interpolated, 3 kind
  not stated". Counts as `toLocaleString("en")`; a minus sign is U+2212, as elsewhere in the app.
- **Add button** `survey-points-add` opens the file picker (more than one file allowed). The **load
  card** `survey-points-card` shows each file's format, count, CRS ("no CRS in the file: state it"
  and the field `survey-crs`), the kind rule (`survey-kind`, with each point source id and class and
  its count), the level shift (`survey-level-shift`), the summary `survey-load-summary`, and the
  button `survey-load-ok`.
- **The layer's hook**, a hidden element `map-survey-points` (as `map-structures-layer` is), with
  `data-loaded` (points held), `data-drawn` (points drawn now), `data-in-view` (points held whose
  position is in view), `data-kinds` (kinds drawn, space-separated, in the order measured,
  interpolated, not_stated), `data-reads` (file reads so far), `data-budget` (the point budget now)
  and `data-memory` (the points worker's wasm memory in bytes).
- **Sections:** in the cross-section, a group `cs-survey-points` with `data-count`, its points
  `cs-survey-point` with `data-kind` and `data-distance`, the band field `cs-survey-band`, and the fit
  line `cs-survey-fit`. In the long section, `data-survey-points` (the count) on `long-section`, and
  the fit line `ls-survey-fit`: "DEM minus measured: mean +0.00 m, RMS 0.00 m, n = 212".

## 6. The section panels

- **Cross-section:** the points within a **band** either side of the section line are drawn at
  their offset along the line, beside the DEM line, as in the map: measured discs, interpolated
  rings, not-stated grey. The band is ±1.0 m by default; the user may set 0.1 m to 25 m in the
  panel. Up to 5 000 points are drawn; above that, every n-th point of each kind.
- **Long section:** the points within a band of the design line (±2.0 m by default) are drawn at
  their chainage. Above 4 000 chainage bins, each bin shows the lowest and highest level of each
  kind, so a long reach stays readable.
- **The fit:** each panel says, for the measured points in its band, "DEM minus measured: mean
  +0.02 m, RMS 0.11 m, n = 212"; and the same for interpolated points when there are any. The DEM
  is read at each point with the sampler the sections already use
  (`owd_format::design::terrain::dem_sampler`).
- The points worker cuts the band; the panel passes the line it already has (the section line, or
  the long section's positions).

## 7. The command line

A new command, `owd survey-points`. Each subcommand takes `--json`.

- `owd survey-points info FILE... [--crs EPSG:n] [--kind RULE] [--level-shift M]` prints what the
  files hold. JSON: `{points, measured, interpolated, not_stated, files: [{path, format, version,
  points, crs, crs_from, kind_rule, kind_from, measured, interpolated, not_stated, synthetic,
  point_source_ids: {"id": count}, classes: {"class": count}, bounds: [min_e, min_n, max_e, max_n],
  level_range: [min, max], level_shift_m}]}`. `version` is the LAS version, or null for text.
  `info` does not need a CRS: a file with none shows `crs: null` and `crs_from: "none"`, and its
  bounds are in the file's own units.
- `owd survey-points add DESIGN FILE... [--crs EPSG:n] [--kind RULE] [--level-shift M]` writes the
  reference (section 3), replacing any earlier one. It refuses what `info` refuses, and the design
  is not written.
- `owd survey-points remove DESIGN` removes the reference.
- `owd survey-points section DESIGN (--chainage M | --long) [--band M] [--option NAME]` gives the
  points in the band: JSON `{band_m, points: [{chainage_m, offset_m, distance_m, level_m, kind}],
  fit: {measured: {n, mean_m, rms_m}, interpolated: {…}}}`. For a cross-section `offset_m` is the
  position along the section (negative left); `distance_m` is the distance from the section line.
  For `--long`, `chainage_m` is along the design line and `offset_m` is the distance from it,
  negative left.
- `owd survey-points compare DESIGN [--option NAME]` compares the DEM with every point that has
  DEM under it: JSON `{measured: {n, mean_m, rms_m, max_abs_m}, interpolated: {…}, not_stated: {…},
  outside_dem: n}`, where each difference is DEM level minus point level.

`--kind` takes the rules of section 2. Given once, it applies to every file; given once per file,
the n-th `--kind` goes with the n-th file (`--kind measured --kind interpolated` for two text
files); any other count is refused. `--crs` and `--level-shift` work the same way. A command that
cannot run exits non-zero and says why on stderr, as every other command does. On open, the notes of
section 3 are printed as the structures layer's are: `owd: note: <design>: the survey points
changed`, and `owd: warning: survey points file not found: <path>`.

## 8. Shape of the code

- **A new crate, `owd-points`**, holds everything about points: reading (LAS, LAZ, text) from an
  `owd_format::sectioned::ByteSource`, the kind rules, the CRS, the quadtree, the nearest point and
  the band cut. Its interface is small:

  ```rust
  pub struct PointsLayer { /* columns, origin, tree, per-file summaries */ }
  impl PointsLayer {
      pub fn read(files: &[FileInput], design_epsg: u32, progress: &mut dyn FnMut(u64, u64)) -> Result<Self, PointsError>;
      pub fn summary(&self) -> Summary;
      pub fn select(&self, view: &ViewRequest) -> Vec<NodeId>;   // by zoom and budget
      pub fn node(&self, id: NodeId) -> NodeData;                // the arrays for the GPU
      pub fn nearest(&self, x: f64, y: f64, radius_m: f64, kinds: Kinds) -> Option<PointInfo>;
      pub fn band(&self, line: &[[f64; 2]], half_width_m: f64, kinds: Kinds) -> Band;
  }
  ```

  The `las` dependency stays in this crate, so `owd-format` and `owd-py` do not build it.
- **`owd-format`** gains `design/survey_points.rs`: the record of section 3, read and written as
  JSON, with the hash check. It does not read points.
- **`owd-web`** gains a `PointsSession` for the points worker: `read`, `summary`, `select`, `node`,
  `nearest`, `band`. **`owd-cli`** gains the command. **`owd-shell`** opens the reference on open,
  as it does the structures layer.
- **App:** `app/src/lib/surveyPoints.ts` (pure: layer ids, ramp, range, card words, legend entries),
  `app/src/lib/MapSurveyPoints.svelte` (the custom layer), the points worker
  `app/src/lib/platform/pointsWorker.ts`, and the panel additions in `CrossSection.svelte` and
  `LongSection.svelte`.

## 9. Acceptance checks

Each check has a test written now, marked to skip until the build lands (section 10).

1. `info` reads each LAS and LAZ fixture as laspy does (`examples/survey-points/expected.json`): the
   count, the LAS version, the Synthetic count, the point source ids, the classes, the bounds and the
   level range.
2. The automatic rule: the LAZ with Synthetic flags gives 2047 measured and 2904 interpolated; the
   LAZ with only point source ids 1 and 2 gives 4951 *not stated*, and shows ids 1 and 2 with their
   counts; `--kind source-id:2` then gives 2047 and 2904.
3. The CRS: read from WKT (LAS 1.4) and from GeoTIFF keys (LAS 1.2). A file with none, and no
   `--crs`, is refused, the message asking for the CRS. A stated CRS that differs from the file's is
   refused, naming both. A CRS outside ADR 0003 is refused.
4. Text: the CSV with a `kind` column gives the same counts as the LAZ; the two text files with
   whole-file rules together give the same; a depth column, a decimal comma and a bad kind value are
   refused with the line number.
5. `add` writes the reference with path, hash, CRS, rule and counts, and no point; every stage
   keeps its state (the status JSON is equal before and after); a second option sees the same
   reference.
6. A changed file says "the survey points changed" on open; a missing one says "not found" and the
   design still opens.
7. `section` at a chainage gives points all within the band, each with its kind; `--long` gives
   points sorted by chainage; a wider band gives more points.
8. `compare` on the example: measured mean within ±0.01 m of 0; interpolated mean within ±0.01 m of
   −0.50 m (the fixtures' known bias; the generator reads the DEM with the same pixel-centre
   bilinear rule as `owd_format::sectioned::terrain::bilinear`).
9. In the browser: load from a project folder; the step 1 row, the Layers list with three
   sub-ticks, the legend; a sub-tick off hides that kind with nothing read again; a click gives the
   card with the probe point's values.
10. In the browser: the cross-section panel shows points in the band with the fit line; the long
    section shows them by chainage.
11. In the browser: adding points through step 1 with a text file and a stated CRS; no request
    other than the app's own files while it loads.
12. Thinning: at the widest zoom the drawn count is at most the budget, and grows when zooming in.
13. By hand: the 5 000 000-point measurement meets the budgets of section 4.4.

## 10. Tests written now

All skip until the build; the builder removes the skip in the piece that makes each pass. Paths are
listed in `.done-test/583`. The red check: `cargo test -p owd-cli --test survey_points_cli --
--ignored`, and `OWD_UNSKIP_583=1` for the two JavaScript files.

- `crates/owd-cli/tests/survey_points_cli.rs`: checks 1 to 8, through the `owd` binary, each
  `#[ignore = "until #583: ..."]`.
- `app/e2e/survey-points.test.mjs`: the pure helpers of `surveyPoints.ts`, and a static check that
  the points worker has no network call (node:test, skipped).
- `app/e2e/web-survey-points.test.mjs`: checks 9 to 13 in headless Chrome (skipped; check 13 also
  needs `OWD_SURVEY_BIG` set to a large LAZ). The builder adds both files to `app/e2e/run-web.sh`.
- **Fixtures:** `examples/survey-points/`, made by `tools/make_survey_point_fixtures.py` with laspy
  and lazrs (a writer separate from the reader under test). 4951 points on the web example's
  synthetic river: measured cross tracks every 25 m, interpolated fill between them, interpolated
  levels 0.50 m above the example DEM. Six files: LAZ 1.4 with Synthetic flags and WKT; LAS 1.2
  with the Synthetic bit and GeoTIFF keys; LAZ 1.2 with point source ids only and no CRS; a CSV
  with a `kind` column; and two text files, one measured, one interpolated. `expected.json` holds
  what laspy reads, the probe points and the files' hashes. `--big N OUT` writes the large file for
  check 13; it is not committed.

## 11. Out of scope

- Making the DEM from the points inside the app (a later step, with its method and settings
  recorded in the design).
- Using a COPC file's octree to read only what is in view.
- Vertical datum conversion; CRSs outside ADR 0003.
- The desktop app.
- Editing points, or marking a point as bad.

## 12. Build plan

One builder, one branch, pieces of about half a day, in this order. Each piece removes the skip from
its tests.

1. **P1. Record and schema.** `owd-format/src/design/survey_points.rs`; `inputs.survey_points` in
   the schema; `Part::Shared` in the options table; the glossary terms (survey points, kind, kind
   rule); `docs/project-folder.md`. Tests: round trip; in no stage hash. [—]
2. **P2. `owd-points`: LAS and LAZ reading.** The crate, the `las` dependency, the reader over
   `ByteSource`, the kind rules and the automatic rule, the CRS from WKT and GeoTIFF keys, the
   summary. `owd survey-points info` for LAS and LAZ. Checks 1, 2, 3. [—]
3. **P3. Text reading.** Separators, header, columns, kind column, the refusals with line numbers.
   Checks 4 (and `info` on text). [P2]
4. **P4. `add`, `remove`, open.** The CLI writes the record; `owd-shell` checks it on open (changed,
   missing). Checks 5, 6. [P1, P3]
5. **P5. The quadtree and the band.** Build, `select`, `node`, `nearest`, `band`; unit tests on
   synthetic points (every point in exactly one node; the budget held; the band exact against a
   brute-force cut). `owd survey-points section` and `compare`. Checks 7, 8. [P2]
6. **P6. The points worker.** `PointsSession` in `owd-web`; `pointsWorker.ts`; progress and cancel;
   loading from a project folder and from step 1. The step 1 row and the load card. Part of checks 9
   and 11. [P4, P5]
7. **P7. The 2D layer.** `surveyPoints.ts`, `MapSurveyPoints.svelte` (custom layer, nodes on the GPU,
   kinds in the shader), the Layers list sub-ticks, the legend, the click card. Checks 9, 12. [P6]
8. **P8. 3D.** Levels with exaggeration, depth test, "Show points through the terrain". [P7]
9. **P9. The section panels.** The band in both panels, the bins on the long section, the fit
   lines, the band setting. Check 10. [P6]
10. **P10. The measurement.** Run check 13 by hand on the maintainer's laptop; write the numbers in
    `docs/survey-points.md` (a short user page: formats, the kind rules, the budgets). [P7, P9]

P5 can run beside P3 and P4. P8 and P9 can run side by side.

## 13. Open questions for the maintainer

1. **The two crates (`las`, MIT; `laz`, Apache-2.0)**, or the fallback of section 1.1?
   *Recommendation: the crates.* They build for the browser today, decode in 6 s per 5 million
   points, and keep one tool chain.
2. **Files that do not say which points are measured:** a third sub-layer, *kind not stated*, or
   treat them all as measured? *Recommendation: the third sub-layer.* Calling an interpolated point
   measured is the very mistake this layer exists to show.
3. **Survey points in a national grid** (a CRS outside ADR 0003)? *Recommendation: not now.* Refuse
   with a message, as for the DEM; widen ADR 0003 for every input at once if users need it.
4. **Depths (positive down) in text files:** refuse, or accept with a "levels are depths" switch?
   *Recommendation: refuse in this version.* A sign error is silent and does the most harm here.
   Add the switch if a real survey needs it.
5. **The level shift:** keep it, or leave datum work to the user before loading? *Recommendation:
   keep it.* Surveys to chart datum are common; one number, recorded and shown on every level, is
   safe enough.
6. **The command line `compare`:** build it now (P5) or later? *Recommendation: now.* It is half a
   day on top of the band cut, and it gives the DEM-against-soundings check as one number per kind.
7. **Point budgets** of 1 000 000 (2D) and 1 500 000 (3D): *Recommendation: keep them*, and lower
   them by setting if a laptop struggles in the measurement (P10).
