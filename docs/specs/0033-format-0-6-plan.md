# Spec 0033: One format 0.6 plan (options, the split file, the structures layer)

Status: **agreed with the maintainer, 2026-11-27** (design round 5, questions 1 to 5). A plan, not a new design. It joins three agreed
designs into one format 0.6:

- spec 0028, design options in one file: the project data once, and each option a full run of
  steps 2 to 6;
- FMT-2, the split design file ([fmt-2-split-design-file.md](fmt-2-split-design-file.md), the
  maintainer's answers of 26 November): a small design file and a results file beside it;
- spec 0030, the structures and models layer: one layer file in the project folder, referenced by
  the design by path and hash.

It keeps ADR 0015 (stages are pure functions) and spec 0017 (stage contracts). No stage contract
changes. The maintainer answered its five questions in design round 5 (see section 9, "Answers
from the maintainer").

## The idea in one paragraph

An option is a run, as spec 0017 defines a run. The design file holds the shared project data once,
and a list of options. Each option holds its own run inputs and its own stage records. To run or
read an option, OWD puts the shared part and that option's part together into one **run view**.
The run view has the same shape as a format 0.5 document. Every stage reads its typed input from the
run view as it does today, so the stages, their contracts, their tests and the dependency hashes
do not change. No stage ever sees two options. Comparing options reads each option's stored
outputs; it is a view, not a stage.

## 1. The files

```text
<project folder>/
  owd-project.json                 unchanged; may gain an optional `structures` key (section 4)
  design/<name>.owd                the design file: readable JSON, small (FMT-2)
  design/<name>.owd-results        the results file: compact, gzip (FMT-2); one per design
  inputs/                          the input files, each named by the design by reference (FMT-2)
  terrain/<name>.tif               the DEM
  structures/structures.geojson    the structures layer (spec 0030), when there is one
  models/*.glb | *.gltf            its 3D models (spec 0030)
  exports/                         unchanged
```

| File | Holds |
|---|---|
| Design file | Format and engine version; project; the **shared inputs**, as references; the shared stage records; the **options**, each with its run inputs, its stage records and its summary results; which option is active and which is preferred; the reference to the results file. |
| Results file | For each option, a section with that option's bulky outputs (stations as columns, trimmed profiles, the dense design line, the water profile, constraint stretches, window records), and the hash of the option's design state they were made for. |
| Structures layer | The structures, to the published standard of spec 0030. OWD writes to it only when the engineer adds a structure. |
| Packed file | The design file, the results file (all options), the small inputs, and the structures layer with its models. The DEM and imagery stay out, named with their fingerprints (FMT-2, decision 9). |

## 2. What is shared, and what belongs to an option

The rule: **shared** means step 1 (project and data), the river as it is. **Option** means steps 2
to 6, the choices an engineer compares (spec 0028).

| Part of today's 0.5 document | Goes to | Why |
|---|---|---|
| `project` | shared | One study. |
| `inputs`: banks, centreline, river polygon, DEM, bed model, water level, mouth, `banks` (what the source says), buildings, points of interest, settlements | shared | Step 1 data. Spec 0028 lists them as shared. |
| `inputs.roads` | shared | Step 1 data, by reference like the buildings (added on the integration branch after this plan was first written). |
| `inputs.waterway_reaches` | option (answer 3) | The maintainer's choice: an option can set its own reaches. |
| `inputs.rates`, `inputs.constraints` | option (answer 3) | The maintainer's choice: an option can have its own price list and no-go areas. The Options tab says when an option's rates differ from the active option's (section 3). |
| `inputs.run` (objective, limits, target level) | option | Spec 0028: each option has its own objective and limits. |
| `inputs.seed_legs`, `inputs.fixed` | option | Design line settings. |
| `reach`, `low_confidence_width`, `provenance` | shared | How the river data was made. |
| `stages.reference_line` | shared | It belongs to no vessel and reads only the river (spec 0016). |
| `stages.sizing`, `alignment`, `optimise`, `volumes`, `water`, `plan_cut` | option | Steps 2 to 6. |
| `fits`, `stages.envelope` | option (answer 4) | The code makes them from the option's Rule Sets and custom vessel. |
| New: `structures_layer` | shared | Spec 0030: all options share it. |

The option record:

```json
"options": [
  {
    "id": "opt-1",
    "name": "Rolling circle, class IV",
    "colour": "#1b6ca8",
    "inputs": {"run": {}, "seed_legs": [], "fixed": {}, "rates": {}, "constraints": [],
               "waterway_reaches": []},
    "stages": {"sizing": {}, "alignment": {}, "optimise": {}, "volumes": {},
               "water": {}, "plan_cut": {}, "envelope": {}},
    "fits": {},
    "results_state": "<hash of this option's design state>"
  }
],
"active_option": "opt-1",
"preferred_option": null
```

- `id` never changes. Lower case letters, digits and `-`. A rename changes `name` only.
- `name` is unique in the design. `--option` takes the name or the id.
- `colour` comes from the option colour set of spec 0028. It is stored as `#rrggbb`, not as a place
  in the set, so a new set does not recolour old designs (answer 5).
- At least one option. The last one cannot be deleted.
- `active_option` is saved, so it comes back on reopen (spec 0028, check 8). Changing it makes the
  design unsaved, but moves no hash.

## 3. How a stage reads its inputs for one option

1. **Build the run view.** Take the shared `inputs`, add the option's `inputs`; take the shared
   `stages`, add the option's `stages`; add the option's `fits`. The key sets do not overlap (a
   check on open refuses a file where they do). The view is a 0.5-shaped value.
2. **Run as today.** The session works on the view. Each stage builds its typed `StageIn` from the
   view, calls its pure function, and writes its output into the view. ADR 0015 holds as it is:
   the stage sees typed values, not the document and not other options.
3. **Write back.** On save, on a switch of option, or after a run, the view is split again by the
   same table: shared keys to the shared part, option keys to the option.

What follows from this:

- **Staleness is per option with no new rule.** An option's stage hash covers the shared inputs it
  reads and its own settings and earlier results. Change the water level: every option goes stale.
  Change the vessel in option B: only B (spec 0028, check 4).
- **A new option is a copy of the active one,** with its results. It is fresh at once, because its
  view is the same. It goes stale where the engineer then changes it.
- **Other options' status** is worked out on their own views, without making them active.
- **No hash reads** `id`, `name`, `colour`, `active_option`, `preferred_option`,
  `results_state` or `structures_layer`.
- **Comparison** (the Options tab, the report's table, `owd measures --json`) reads each option's
  stored measures. No stage reads across options.
- **Different rates** (answer 3): because rates are per option, costs in the comparison may rest on
  different price lists. The Options tab's "what differs" row says "rates differ" for an option whose
  rates are not equal to the active option's, and the report's comparison table carries the same
  note. Equality is a plain comparison of the two rates values; no stage reads it.

## 4. The structures layer reference

The design records the layer as it records the buildings (BLD-1) and every other input by
reference under FMT-2:

```json
"inputs": {
  "structures_layer": {
    "path": "../structures/structures.geojson",
    "sha256": "<64 hex>",
    "count": 4,
    "crs": "WGS 84",
    "standard_version": "1.0"
  }
}
```

- The path is from the design file's own folder, as for every reference.
- Only the layer file's hash is stored. A model file belongs to the layer; if the standard wants
  model hashes, it carries them per structure.
- In standard 1.0 no stage reads the layer (`checked` is always false). So the layer is in **no
  stage hash**. A changed layer gives one plain line, "the structures changed", and marks nothing
  stale. When a later check reads it (bridge clearance, given weirs), that stage adds the layer's
  fingerprint to its own hash.
- The host reads and attaches the layer, as it attaches the buildings today. No stage reads a file.
- `owd-project.json` may name it under an optional `structures` key, as buildings were added. The
  design is of record when the two differ (FMT-2). `owd project init` does not make `structures/`
  or `models/`; OWD makes them when the first structure is added.

## 5. Opening an older file

The maintainer chose FMT-2's rule (design round 5, answer 1). The open path reads format 0.6 only.
A 0.5, 0.4 or 0.3 file is refused in one plain line that names its format and says that 0.6 opens
no older file. There is **no upgrade command**: an older design is rebuilt by hand in 0.6. The old
readers (`design/migrate.rs`) are deleted. Spec 0028 is changed to match (its acceptance check 1).

## 6. The command line

- **`owd run <design> --option NAME`** runs the stages of that option that are due. With no
  `--option`, it runs every option that is due, one after another, in file order. It stops at the
  first option that fails, keeps what ran, and names the option. The app's **Run** runs the active
  option and **Run all options** runs every due one; the outputs are the same, only the default
  scope differs.
- **`owd measures <design> --json`** gives a list, always, even with one option:

  ```json
  {"options": [
    {"id": "opt-1", "name": "Rolling circle, class IV", "active": true, "preferred": false,
     "status": "fresh", "measures": {"values": {}, "objective": {}, "limits": [], "level": {}}}
  ]}
  ```

  `measures` is the stored output of the design measures stage (spec 0017), or `null` when it has
  not run. A stale option is listed with `"status": "stale"`, not hidden. `--option NAME` narrows
  the list to one. It reads the design file only: measures are summary results, so the results
  file is not needed.
- **`owd status`** shows each option's stages, and the results file per option (FMT-2).
- **`owd option list | new | rename | delete | activate | prefer`** manages options. `new` copies
  the active option (or `--from NAME`). The CLI and the app make options the same way.
- **`--option` on `owd draw`, `owd report` and `owd trace`** today means "the design line, by id or
  name". With one design line per option, it now picks the option. The default for drawings and
  the report is the preferred option, else the active one (spec 0028); for `trace`, the active one.
  An unknown name is refused, with the option names listed.

## 7. Schema changes

`schema/owd.schema.json`:

- `format_version`: the constant `"0.6"`.
- Required at the top: `format_version`, `engine_version`, `project`, `inputs`, `options`,
  `active_option`.
- `inputs`: the shared keys only. `run`, `seed_legs` and `fixed` leave it. Geometric inputs become
  references (FMT-2, decision 6). `structures_layer` is added.
- `stages` at the top: shared stages only (`reference_line`); not required.
- `fits` at the top moves into the option.
- New `$defs/option`; `options` is an array of it, at least one item.
- `active_option`: a string. `preferred_option`: a string or null.
- `results`: the reference to the results file (path, sha256).
- The stage record gains `when_run` (FMT-2). It is outside every hash.

The repository's validator has no `uniqueItems` and no `pattern`. So `Session::validate` checks:
ids unique and well formed; names unique; `active_option` and `preferred_option` name an option;
shared and option keys do not overlap.

Unchanged: every file in `schema/stages/`. The stage contracts do not change.

New: `schema/owd-results.schema.json` for the results file. The structures layer schema is spec
0030's own work.

## 8. Conflicts between the designs, and the choice made

| # | Conflict | Choice | Why |
|---|---|---|---|
| 1 | ADR 0015 (decision 8) and spec 0017 say one design per run, and "the document does not hold several alternative design lines"; options are compared outside the core. Spec 0028 puts options in one file and compares them in the app. | An option is one run. The file holds several runs. No stage chooses between options; comparison reads stored outputs. A new ADR replaces decision 8 (answer 2). | Keeps every stage pure and single-design, which is what decision 8 protected. Spec 0028 was agreed after the ADR. |
| 2 | Spec 0028: a 0.5 file opens as one option. FMT-2: 0.6 refuses 0.5, and the old readers are deleted. | Refuse every older file, with no upgrade command (answer 1). | The maintainer chose FMT-2's rule in round 5. |
| 3 | Spec 0028's title says "in one file". FMT-2 makes two files. | No real conflict. "One file" means the project data is held once, in one design. The design is a design file plus its results file. | Spec 0028's problem was project data copied across files. |
| 4 | FMT-2: one results file carries one design-state hash. With options, running B would mark A's results as not matching. | One results file per design (FMT-2, decision 1), with one section per option. Each section carries its own option's hash. | Running one option leaves the others' results good. |
| 5 | "Structures" means three things: spec 0017's run input (given or searched weirs and locks), spec 0030's layer (bridges, quays, existing works), and the code module that lists weirs and pools for the map. | The layer's key is `structures_layer` (shared). Spec 0017's input, when built, is `weirs_and_locks` (per option). No schema key is a bare `structures`. | One meaning per word. Spec 0017's input is not built yet, so nothing is renamed in a stored file. |
| 6 | Spec 0030: a changed layer makes the design say "structures changed". FMT-2: a changed input marks the stages that read it stale. | The layer is in no hash in standard 1.0. A change gives the note and marks nothing stale. | No stage reads it yet. Both rules then hold. |
| 7 | `--option` on draw, report and trace means "the design line". Spec 0028 makes `--option` the design option. | `--option` picks the option, and so its one design line. | A 0.5 design already has one line, so the old meaning is empty. |
| 8 | `owd run`: spec 0017 runs every due stage; spec 0028 runs every due option; the app's Run runs the active option. | The CLI with no `--option` runs every due option; the app has Run and Run all. | Same outputs on both surfaces; only the default scope differs, and the help says so. |
| 9 | `owd measures --json`: spec 0017 gives one run's measures; spec 0028 gives every option's. | Always a list of options. | One shape for scripts, one option or many. The command is not built yet, so nothing breaks. |
| 10 | Spec 0017 stores a stage as `{version, depends_on, settings, output}`. The code still writes `results` and `engine_version`. FMT-2 adds "when run". | `when_run` is added in 0.6. The rename is its own last task in the 0.6 window, before the first stable release. | The rename touches every reader. Kept apart, it cannot hide a fault in the option or split work. |
| 11 | Spec 0016 says the fits and the envelope belong to no vessel. The code makes them from the sizing stage's Rule Sets and custom vessel. Spec 0028 does not place them. | Per option (answer 4). | It changes no meaning and no hash. |
| 12 | The glossary says a channel design is "for one vessel", a design line's "options are separate runs, compared outside the design", and the rates table is "for one run". | The glossary is updated with the new ADR: Option, Channel design, Run, Design line, Structures layer, Results file. | Spec 0028 makes these untrue. |
| 13 | Spec 0030 adds `structures/` and `models/`. FMT-2 says `owd-project.json` stays as it is. | An optional `structures` key, added as the buildings key was. The file version stays 1. | The file already keeps keys it does not know; the change is additive. |

## 9. Answers from the maintainer

Design round 5, 2026-11-27. Two answers differ from what this plan first recommended (1 and 3).

1. **Older files: refused.** The open path reads 0.6 only. A 0.5 file is refused, as FMT-2 says, and
   there is no `owd upgrade` command. Each older design is rebuilt by hand. (The plan had
   recommended a separate upgrade command.)
2. **The new ADR: accepted.** A short ADR replaces ADR 0015's decision 8 with: "a design holds one or
   more options; each option is one run; no stage reads another option". The other eight decisions
   stand. The glossary is updated to match (conflict 12).
3. **Rates, constraints and waterway reaches: per option.** Each option holds its own. A new option
   copies them from the active one. The Options tab notes an option whose rates differ (section 3).
   (The plan had recommended shared.)
4. **Fits and the envelope: per option**, because they read the option's Rule Sets and vessel.
5. **Option colours: stored as `#rrggbb`**, not as a place in the set.

## 10. Check against the code

Read on the integration branch of 27 November.

| Code | What it does today | What changes | Task |
|---|---|---|---|
| `crates/owd-format/src/design/session.rs` | `Session` holds one 0.5 document; `open`, `to_text`, `validate`; `Stage` has four chain stages; `dependency_hash` hashes the inputs and the chain; `run_stale_with` is the one run loop | `Session` holds the active option's run view and the rest of the 0.6 document beside it. `open` and `to_text` split and merge. New option methods. `validate` gains the option checks. `dependency_hash` and `Stage` do not change; `structures_layer` joins the inputs it strips, as the buildings do | B3, B4 |
| new `design/options.rs` | — | The partition table (shared or option, per key) as data; `view` and `merge` as pure functions | B2 |
| `design/migrate.rs` | Moves 0.4 and 0.3 to 0.5 | Deleted (FMT-2, answer 1). No upgrade command | B10 |
| `design/schema.rs` | Holds the schema text; a test asserts `"0.5"` and four required stages | The test asserts `"0.6"` and the option shape | B3 |
| `design/features.rs` | Buildings, places, settlements by reference; attached by the host; in no hash unless optimise reads them | The pattern for `structures_layer` | B8 |
| `design/fits.rs`, `envelope.rs`, `plan_cut.rs`, `reference_line.rs`, `water_stage.rs`, `volumes_stage.rs`, `design_line.rs` | Read `doc["stages"]` and `doc["inputs"]` | No change: they read the run view | — |
| `design/structures.rs` | Weirs and pools for the map, made on demand | No change. Its name is the third "structures" (conflict 5) | — |
| `crates/owd-format/src/stage.rs`, `schema/stages/*` | Stage records and contracts | No change. `when_run` is added to the document's record only | B9 |
| `crates/owd-format/src/project.rs` | The project file; `INPUTS` and `FOLDERS` | `INPUTS` gains the optional `structures` key. `FOLDERS` does not change | B8 |
| `schema/owd.schema.json` | 0.5: `inputs`, `stages` (four required), top-level `fits` | Section 7 | B3 |
| `crates/owd-cli/src/cli.rs`, `commands.rs`, `report.rs` | `Run` has no option; `Draw`, `Report`, `Trace` take `--option` as a design line; no `measures` command | `run --option`; `option` subcommands; `--option` re-pointed; `measures` | B4, B5, B13 |
| `crates/owd-shell` | Holds one `Session`; its snapshot sends `session.document()` to the app; the sheets and report jobs get the design text and an `option` | `document()` returns the active option's view, so the app works unchanged until the picker comes. The jobs open the 0.6 text and use the named option's view. Runs by option id | B4, B5 |
| `crates/owd-report` (four places read `doc["stages"]`) | Reads the one design | Reads the preferred option's view, else the active one's | B5 |
| `app/src` (`api.ts`, `StageList.svelte` and others read `stages.*`) | Reads the 0.5 document | No change in this plan: it gets a 0.5-shaped view. The picker and the Options tab are spec 0028's UI work | — |
| `examples/*.owd`, `docs/optimisation/` example | 0.5 files | Moved to 0.6 projects (FMT-2) | B10 |
| `GLOSSARY.md`, `docs/adr/` | ADR 0015 decision 8; terms above | New ADR; glossary terms | B1 |

## 11. Build order

One builder each, one pull request each, test first. Blocked by the tasks in brackets. Tasks B6 to
B12 are FMT-2's own six parts, in its own order, with options in from the start.

1. **B1. The ADR and the glossary** (docs). The ADR of answer 2; the glossary terms of
   conflict 12. No code.
2. **B2. Options as data** (`options.rs`). The partition table; `view` and `merge`. Tests: on
   synthetic documents, `merge(view(d))` equals `d`; overlapping keys are refused; a copied option
   has the same view; `rates`, `constraints` and `waterway_reaches` go to the option (answer 3).
   No format change. [—]
3. **B3. The 0.6 design file with options** (session, schema). `format_version` 0.6; `options`,
   `active_option`, `preferred_option`; open, save, validate; new, copy, rename, delete (not the
   last), activate, prefer. Tests: save and reopen keeps options, names, colours, the active and the
   preferred one; check 4 of spec 0028 (shared change stales both, option change stales one); check 11
   of spec 0028 (a rate change in option B changes only B's cost; option A is untouched); each
   option's stages give the same numbers as the same run alone (spec 0028, check 9). [B2]
4. **B4. Running options** (session, shell, CLI). Status per option; `owd run --option`; run every
   due option; `owd status` per option; `owd option` subcommands; the shell runs by option id.
   Tests: spec 0028 checks 5 and 10; a failing option stops the run and is named. [B3]
5. **B5. `--option` on drawings, report and trace** (CLI, report). Default preferred, else active.
   Tests: a two-option design draws the preferred one; an unknown name lists the options. [B4]
6. **B6. The results file** (FMT-2 part 1). One file, one section per option, each with its own
   hash; every reader of the stations moved onto it. Tests: FMT-2's round trip; running B leaves
   A's section matching. [B3]
7. **B7. Inputs by reference** (FMT-2 part 2). [B6]
8. **B8. The structures layer reference** (format, project file). `inputs.structures_layer`; the
   host attaches it; the "structures changed" note; in no hash; the optional project key. Tests:
   spec 0030 checks 3, 4 and 6; a changed layer leaves every stage fresh. [B7]
9. **B9. Precision and the readable design file** (FMT-2 part 3), with `when_run`. [B6]
10. **B10. Old formats and the lone-file workflow removed** (FMT-2 part 4). Examples moved to 0.6
    projects, rebuilt by hand. Every older file is refused in one plain line; no upgrade command
    (answer 1). [B7, B9]
11. **B11. Pack and unpack** (FMT-2 part 5), all options and the structures layer. [B8, B10]
12. **B12. Hand-edit detection** (FMT-2 part 6): an edit names the option it touched, or "every
    option" for a shared input. [B10]
13. **B13. `owd measures --json` over options** (CLI). Blocked also by spec 0017 ticket 17, the
    design measures stage, which is not built yet. [B4]
14. **B14. Stage record keys to spec 0017's shape** (`output`, `version`), before the first stable
    release. [B12]

After B4, spec 0028's app work can start (the picker, the Options tab with its "rates differ"
note, Run all). After B8, spec
0030's app work can start (load, add, draw).

Format 0.6 is written from B3. Until the first stable release it may change without a migration,
as FMT-2 allows.
