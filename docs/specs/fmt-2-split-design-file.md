# FMT-2: the split design file (format 0.6)

Copied into the repository on 2026-11-27 as a source of spec 0033 (the format 0.6 plan). Since then, only the
words about internal process are made plain; no decision is changed.

Decided by the owner in a two-round grill on 2026-11-26. MUST, SHOULD and MAY are used as in the other specs.
No river names or results belong in this file or in the code.

## Why

A design of a long river (about 200 km) can be one file of about 80 MB. Two thirds of it is white space. Of the
content, 81 % is the volumes stage's stored stations, and half is cross-section profiles kept from -200 m to
+200 m at 1 m steps for one station in ten. A viewer who opens a project from a link must download all of it before the map shows.
The owner wants a project to open fast from a link, a design he can read and edit by hand, and no cost carried
for old formats while the product has no stable deployed version.

## Decisions (each is the owner's answer)

1. **Two files.** A small DESIGN file (inputs by reference, settings, the design line, totals, the per-reach
   table, checks, the record of each stage) and a RESULTS file beside it in the project folder (per-station
   results and cross-section profiles), loaded only when a view needs it.
2. **Profiles are trimmed.** A stored cross-section profile runs from the cut's edge (the daylight point, or the
   water-surface edge where there is no cut above water) plus a margin of about 20 m each side, not the full
   section reach. One station in N as today (N is a setting; default as today).
3. **Every station is kept**, as compact columns: one array per quantity, not one record per station.
4. **Precision at write.** Positions, lengths and levels to the millimetre; areas to 0.01 m2; volumes to 1 m3;
   angles to 1e-6 rad; longitudes and latitudes to 1e-7 degree. Totals are computed before rounding.
5. **How written.** The design file is spaced-out, readable JSON with stable key order (it diffs cleanly). The
   results file is compact and compressed.
6. **Inputs by reference.** The river polygon, the centreline, bank lines, the water-level or pool table, a given
   design line, buildings, places and settlements are files in the project folder, named in the design by
   relative path, fingerprint (SHA-256), count and CRS, exactly as the DEM is. Nothing geometric is embedded but
   the design line that the stages produced.
7. **Under 1 MB before the map shows.** Opening a project reads the project text file, the design file and the
   small inputs the first view needs; the results file and the rasters are read as each view needs them.
8. **A design always lives in a project folder.** The web app opens project folders and packed files only. There
   is no lone-design-file workflow: Open and Save as of a single design file, and drag and drop of one, go.
9. **The packed file** (one file to send a whole design): the design, the results and the small inputs. The DEM
   and imagery stay out, named with their fingerprints; the user may choose to add them.
10. **Results missing or not matching the design.** OWD says so in one plain line, shows the totals from the
    design file marked "results not loaded", and recomputes stations and sections when the DEM is present and
    the user presses Run. It never recomputes silently and never refuses to open.
11. **No backward compatibility.** Owner: "Delete them with no backward compatability needed until we have a
    stable deployed version." Format 0.6 replaces 0.5. OWD does NOT read 0.5 or earlier: it refuses them with
    one plain line that names the format and says to rebuild the design from its inputs. The migration code for
    0.3, 0.4 and 0.5, its fixtures and its tests are REMOVED. (Each existing design is rebuilt by hand from its
    inputs, not converted.)
12. **Hand edits are accepted.** The design file may be edited in a text editor (a setting, a pool level, a
    cut-through forced on). On open OWD validates it, works out which stages the edit touches, marks them stale,
    and says in plain words what changed. An invalid edit is refused with the line and the reason.
13. **No version history in OWD.** Save as with a new name keeps a version, as now.

## The design file (MUST)

- Name: `design/<name>.owd` in the project folder. Readable JSON, 2-space indent, stable key order, one
  short array per line where that helps reading (a coordinate pair on one line).
- Holds: format and engine version; project (title, date, CRS); `inputs` as references (path relative to the
  design, sha256, count, CRS, and for a raster its quick identity check); settings of every stage; for each
  stage its status record (dependency hash, engine version, when run), its SUMMARY results (sizing results in
  full; the design line as elements when the method records them, else as a simplified polyline with the
  tolerance stated; totals; the per-reach table; pools and weirs; the checks and their verdicts; constraint
  stretches as a count and a per-kind summary, the list itself in the results file) and a reference to the
  results file (path, sha256, the design hash it was computed for).
- Target size: under 300 kB for a 200 km river; a test MUST fail above a stated ceiling on a synthetic river of
  that size.
- The design line: where a stage produced a dense polyline, the design file holds a line a person can read
  (elements, or a polyline thinned to a stated tolerance of at most 0.05 m); the dense line lives in the results
  file. Say exactly which line every later stage computes from, and make that the one of record.

## The results file (MUST)

- Name: `design/<name>.owd-results` beside the design (one file per design). Compact JSON, gzip-compressed
  (the browser has a built-in decompressor; no new dependency). MAY be laid out so one reach can be read without
  the rest; say whether that is worth it at the sizes measured.
- Holds, per stage that has them: stations as columns (chainage, x, y, heading, half width, water level, invert,
  depth, bed, each cut area, face height, flags, tags); trimmed profiles with their offsets; the dense design
  line; the water profile; the constraint stretches; the per-window records of the window optimiser; anything
  else that grows with river length.
- Carries the hash of the design state it was computed for. A mismatch is decision 10.
- Target: under 3 MB compressed for a 200 km river at 25 m stations; measure and report.

## Staleness and identity (MUST)

- The dependency hashes of the stages MUST NOT change meaning: an input by reference contributes its fingerprint.
- An input file that is missing or changed is said in the DEM's words, per input, and marks the stages that read
  it stale. A hand-edited input (for example the river polygon edited in a GIS) is the normal case: opening the
  project after such an edit MUST say "the river polygon changed" and mark the right stages stale.
- Rounding at write MUST NOT make a freshly computed design read as stale or changed when it is reopened: hash
  what is written, or hash before rounding and store the hash; say which, and test a save, reopen, save cycle is
  byte-identical.

## The project folder and the app (MUST)

- `owd-project.json` stays as it is (it names the design and the inputs). The design's own input references and
  the project file MUST NOT disagree silently: say which is of record (the design) and what the project panel
  shows when they differ.
- Web app: Open project (folder, packed file, and, when the remote-projects work is merged, a web address); Save
  writes the design and, when results changed, the results file; "Save as" asks for a new design name in the
  same project; Export keeps working. The toolbar's lone-file Open, Save as download and drag-and-drop of a
  design file are removed; "Open the example" opens a bundled example PROJECT.
- CLI: every command takes a project folder or a design path inside one; `owd new` creates a project folder;
  `owd import` copies or references input files into `inputs/` (say which, and never silently leave an input
  outside the folder: offer `--copy` and default to copying small files); `owd project pack <folder> -o file`
  and `owd project unpack`; `owd project status` reports the results file too.
- The packed file: a zip with a fixed layout and a manifest; name and extension to be proposed by the builder;
  it MUST open in the web app by Open project and by drag and drop.
- The examples in the repo, the fixtures, the docs, the method document under `docs/optimisation/` (its worked
  example and its tests), the JSON schema and the website are all moved to format 0.6 in the same change.

## Removal of old formats (MUST)

Delete the readers and migrations for 0.3, 0.4 and 0.5, their fixtures and tests, the "opened from an older
format" notes and their UI, and the mouth and one-design-line migration paths that exist only for old files.
Keep any behaviour those paths also give NEW designs. List what was deleted, with line counts.

## Tests (MUST)

Round trip on synthetic rivers: compute, save, reopen: every total and every station value equal within the
stated precision, and a second save byte-identical. Size ceilings on a synthetic 200 km river. A trimmed profile
draws the same cross-section inside the cut as the untrimmed one. Results missing; results for another design
state; an input changed; an input missing. Hand edits: a setting, a pool level, an invalid value. Pack and
unpack. Old-format refusal. The web app flows above. Everything that read `sections` before reads the results
file now and gives the same numbers (volumes, sections, the long section, the cut view, sheets, reports, CSV
and GeoJSON export, the window optimiser's records).

## Order of work (SHOULD)

1. The results file and the readers moved onto it, design file otherwise unchanged. 2. Inputs by reference.
3. Precision and the readable design file. 4. Removal of old formats and of the lone-file workflow. 5. Pack and
unpack. 6. Hand-edit detection. Each part its own commit with its tests; the whole suite green after each.
