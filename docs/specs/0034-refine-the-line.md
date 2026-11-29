# Spec 0034: Refine the line, a step of its own

Status: **agreed with the maintainer, 2026-11-28** ("do both": the window optimiser as its own step,
and a terrain kept in memory). The detail follows the recommendations written with this spec; the
points the maintainer may still change are listed at the end. Engine, document format and web app.
Changes specs 0021 (the steps panel) and 0022 (step settings windows).

## Problem

What the maintainer hit: he changed the vessel and ran Weirs and pools. Then he chose the window
optimiser, and the app refused it: "the flood cost, the bank limit and the flood report belong to
the weir cascade, which the window method does not run: use `method` `lattice` for them". He pressed
Reset to defaults. That switched the method back to the pool lattice and ran the whole weir search
again, reading the DEM again.

The causes, in the code of 27 November:

1. The weir search (the weir cascade, then the pool lattice) and the window optimiser are two
   **methods of one stage**, the optimise stage (`crates/owd-format/src/design/optimise.rs`, the
   `method` setting). They share one settings object and one result. Choosing the window method
   refuses the cascade's flood settings, and running one method throws away the other's result.
2. **Reset to defaults** resets every setting of the step, the method included
   (`app/src/lib/SettingsWindow.svelte`, `OPTIMISE_FIELDS` in `app/src/lib/settings.ts`).
3. The web app **reads the terrain again on every stage run**, so a second run of the same step on
   the same DEM costs as much as the first.

## Agreed behaviour

### 1. Refine the line is its own step

- A new step, **4b Refine the line**, sits after step 4, Weirs and pools, and before step 5,
  Quantities. It is the window optimiser (OPT-5): it redesigns the design line window by window
  (1 to 2 km) and keeps a window's change only when that window is at least 1 % cheaper.
- **It starts from what step 4 made:** step 4's design line, its weirs and its pools. The weir
  sites are fixed seams; the pool levels are fixed. It moves the line inside each window only.
- **It is off by default.** The step has one switch: *Refine the line after the weirs*. Off: step 5
  measures step 4's line, as today. On: step 5 measures the refined line.
- **It never touches step 4.** Step 4 has no method setting any more: it is always the weir cascade
  and the pool lattice. Its flood cost, building cost, bank limit and flood report stay as they are
  when step 4b runs, and step 4's weirs, pools and line are kept. There is no refusal.
- **Its own result.** Step 4b keeps its own line and its window records. Step 4's line stays
  stored beside it. The map draws the refined line as the design line; the results panel's Windows
  tab (spec 0023) shows step 4b's records.
- **Its objective** is the option's objective (spec 0028): the same weights for wet cut, dry cut,
  land and length that step 4 uses. Its own settings are the window settings only (window length,
  the 1 % rule, the polish settings).
- **Staleness.** Step 4b goes out of date when step 4 changes, or when its own settings change.
  Turning the switch off makes step 5 out of date; step 4b's stored result is kept, so turning it
  on again does not re-run it if nothing else changed.
- Step 4b waits for Run, like steps 3, 4 and 5 (spec 0021). Run runs it only when it is switched on
  and out of date.
- **With no DEM** (plan area), step 4 chooses no weirs. Step 4b then uses the design's water level,
  as the window method does today.

### 2. The format and the stage

- A new stage, **`refine`**, with its own contract in `schema/stages/` (spec 0017). Its input: step
  4's line, weir sites and pool levels; the channel size; the volumes stage's section; the option's
  objective weights; its own window settings. Its output: the refined line and the window records.
  It is a pure function of these (ADR 0015).
- The **optimise stage loses** its `method` and `windows` settings and the window branch
  (`run_optimise_windows` moves to the refine stage). Its contract loses the window method.
- The **volumes stage** reads the refine stage's line when refine is on, else the optimise stage's.
  Its dependency hash names which one, so switching refine on or off makes volumes out of date.
- **Format 0.6** (spec 0033): `refine` is one more per-option stage, beside `sizing`, `alignment`,
  `optimise`, `volumes`, `water`, `plan_cut` and `envelope`. Its switch is in the option's
  `stages.refine.settings` (`enabled`, default false). It is in the shared/option table of spec
  0033, section 2, as "option". Spec 0033's rule "no stage contract changes" gains one named
  exception: this new stage, and the optimise stage losing its window method.
- **Until format 0.6 lands**, the 0.5 reader meets old files with `method: "windows"`. It opens them
  with step 4b switched on and its window settings moved over, and says so in one plain line:
  "The window optimiser is now its own step, Refine the line, and is switched on." Format 0.6 opens
  no 0.5 file (spec 0033, answer 1), so this lasts only until then.
- **Command line:** a new command, `owd refine <design>`, runs the refine stage and switches it on;
  `owd refine <design> --off` switches it off. It takes today's window flags of `owd optimise`
  (window length, how many windows at once). `owd optimise` loses `--method` and the window flags;
  `--method windows` is refused with "use `owd refine`". `owd run` runs refine after optimise when
  it is on and due.

### 3. The terrain is kept in memory

- The engine keeps the **open terrain** (the DEM sampler and the grid tiles it has read) between
  runs, keyed on the DEM's fingerprint (its path, size and hash, as the design records it).
- A run uses the kept terrain when the fingerprint is the same. It reads the DEM again only when
  the DEM changes (a new file, the same path with new contents) or when the engineer changes the
  terrain memory limit.
- Memory: the kept terrain counts against the terrain memory limit (step 1 settings). When the
  limit is passed, the oldest tiles are dropped and read again when needed, as a grid does today.
- This is in the shared engine session, so the web app and the desktop app both get it. The
  progress line says "using the terrain already read" on a run that reads nothing new.

### 4. Reset to defaults never changes a method

- **Reset to defaults** resets the settings **of the method in use** only. A method choice (the
  design line method in step 3; any later method choice) is never reset by it.
- The window says what it will reset: "Reset the rolling circle settings to their defaults". The
  method keeps its value and its dot (if not the default).
- To change a method, the engineer picks it in the step itself. Nothing changes a method silently.
- Step 4 no longer has a method (part 1), so its Reset touches only the weir and pool settings.

## What the screen shows

- **Steps panel (spec 0021):** eight rows: 1, 2, 3, 4, 4b, 5, 6, 7. Row 4b reads "4b Refine the
  line", with its switch in the closed row. Off: the row is grey and says "off: Quantities measure
  the weir step's line". On: the usual status (*not run*, *up to date*, *out of date*, *running*)
  and a one-line summary ("12 of 31 windows changed, cut −4.2 %"). The minimised strip shows 4b
  between 4 and 5.
- **Settings windows (spec 0022):** step 4's window loses "Method" and "window length". A new
  window for 4b: window length, the least gain to keep a change (1 %), the polish settings. Its
  Reset to defaults leaves the switch as it is.
- **Map:** when 4b is on and up to date, the design line drawn is the refined line; step 4's line
  can be shown thin and dashed with a Layers tick, *Weir step line*, off by default.
- **Messages:** the refusal "the flood cost … belong to the weir cascade …" is gone.

## Acceptance checks

1. Open the example, run steps 2 to 4 with a flood cost. Switch on 4b and press Run: it runs; no
   refusal; step 4's weirs, pools and flood settings are unchanged; step 4 stays *up to date*.
2. Step 5 measures the refined line; switch 4b off: step 5 goes *out of date* and, after Run,
   measures step 4's line, as before 4b was on.
3. Switch 4b on again with nothing else changed: it shows *up to date* at once and does not run.
4. Change the vessel: steps 3, 4, 4b and 5 go *out of date*.
5. The weir sites in the refined line are where step 4 put them, to 0.1 m; the pool levels are equal.
6. A 0.5 file with `method: "windows"` opens with 4b on, its window settings kept, and the one-line
   note; it runs to the same line as before the change.
7. Run step 4 twice on the same DEM in the web app: the second run reads no DEM bytes (the progress
   count of terrain reads stays at 0 for tiles already read), and says "using the terrain already
   read".
8. Replace the DEM file with another: the next run reads it.
9. In step 3, choose river-following, change its seed tolerance, press Reset to defaults and Apply:
   the seed tolerance is back to its default; the method is still river-following.
10. In step 4, Reset to defaults and Apply: every weir and pool setting is at its default; nothing
    else changes.

## Points the maintainer may change

These follow the recommendations written with this spec; none blocks a build.

1. **The step's place and name:** "4b Refine the line", so steps 5 to 7 keep their numbers (specs
   0021 and 0031 name step 7). The other way is to renumber to eight steps.
2. **Off by default.** The other way is on by default when a design has weirs.
3. **The starting line** is step 4's line, not step 3's. Today the window method starts from step
   3's line; starting from step 4's keeps the weirs where step 4 chose them.
