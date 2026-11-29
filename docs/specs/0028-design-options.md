# Spec 0028: Design options in one file

Status: **agreed with the maintainer, 2026-11-27** (design round 1, question 10: options are core;
round 2, questions 7 and 8; round 3, questions 1 to 6; round 5, questions 1 to 5, on the format
0.6 plan, spec 0033). Engine, document format and web app.
**Changes spec 0017 (stage contracts):** it said "one run, one design; an option study is a
script", and its part 06 removed `options[]` (format 0.5). This spec keeps the stage contracts and
adds options as a layer around them.

## Problem

An engineer compares options: river-following against rolling circle, two vessels, a lattice
against the window optimiser, least cut against no building flooded. Today a design file holds one
design line, so each option is a separate file, with its project data copied, and nothing in the
app compares them.

## Agreed behaviour

### What an option is

- The file holds the **shared project data once** (step 1, Project and data: the river, the DEM,
  buildings, places, settlements, the water level, the mouth).
- Each **option** is one full chain of steps 2 to 6: vessel and channel, design line, weirs and
  pools, quantities, checks, with its own settings and its own **objective and limits** (the run
  inputs of spec 0017). Each chain is one "run" as spec 0017 defines it: the stages, their contracts
  and their tests do not change.
- **Also per option** (design round 5, questions 3 and 4): the unit rates (the price list), the
  constraints (no-go areas), the waterway reaches, and the fits and envelope made from the option's
  vessel and Rule Set. A new option copies them from the active one. The Options tab's cost rows
  then rest on each option's own rates; a column whose rates differ from the active option's says
  so in its "what differs" row.
- ADR 0015's decision 8 ("one design per run; options are compared outside the program") is
  replaced by a new ADR: a design holds one or more options; each option is one run; no stage reads
  another option (design round 5, question 2).
- Each option has a **name** (for example "River-following, class IV") and a colour. The file
  stores the colour as a colour code (`#rrggbb`), not a place in the set, so a new colour set does
  not recolour old designs (design round 5, question 5).
- A change to the shared data makes every option out of date; a change inside an option makes only
  that option out of date.

### Making an option

**New option** (in the option picker and the File menu) asks first **what differs**, ticks of:

- vessel and channel;
- design line method and its settings;
- weirs and pools method and settings;
- the objective and limits of the run;
- the rates, the constraints and the waterway reaches.

It copies the active option, opens the settings of the ticked parts for the engineer to change,
and names the option from what differs (editable). **Delete option** and **Rename option** sit in
the picker. The last option cannot be deleted.

### Working on options

- **One active option.** A picker at the top of the steps panel (spec 0021) names it. The steps,
  their settings windows (spec 0022) and the results panel's other tabs (spec 0023) show the
  active option.
- **The map** draws every option's line in its own colour, from a set kept apart from the layer
  colours; the active one bold, the others thin. **Only the active option** draws its channel, cut,
  buildings in the cut and pools; the others draw their line only (design round 4, question 4). The
  Options tab can hide an option from the map.
- **Run** (spec 0019) runs the active option. Beside it, **Run all options** runs every option that
  is out of date, one after another.

### Comparing

The **Options** tab of the results panel:

- one column per option; rows are the design summary numbers (spec 0023);
- the best value in each row is marked (least cut, least land flooded, fewest buildings, and so on;
  a row with no "best", such as the vessel, is not marked);
- a first row says **what differs** (vessel, line method, weirs method, settings changed, objective);
- each column has **Make active** and **Mark as preferred**. One option at most is preferred.

### Drawings and report

The drawings and the report show the **preferred** option in full, plus **one table comparing all
options** (the Options tab's rows). With none preferred, the active option.

### Files and the command line

- The document format gains a list of options around the run; format 0.6.
- **Older files are refused** (design round 5, question 1, as FMT-2 says). The app and `owd` open
  0.6 files only. A 0.5 file is refused in one plain line. There is no upgrade command: an older
  design is rebuilt by hand.
- FMT-2 (the split design file) also moves the format to 0.6. **Spec 0033** (the format 0.6 plan)
  joins the two, and the structures layer of spec 0030, into one plan.
- `owd run <design> --option NAME` runs one option; with no `--option`, every option that is due.
  `owd measures --json` gives every option's measures.

## Acceptance checks

1. Open a 0.5 design: it is refused in one plain line that names the format; nothing is changed.
2. New option, tick "design line method": a copy is made; set it to river-following; Run: two lines
   on the map, the active one bold.
3. The Options tab has two columns; each number equals that option's Summary tab; the lesser cut is
   marked.
4. Change the vessel in option B: only option B goes out of date. Change the water level: both do.
5. Run all options: both run, one after the other.
6. Mark option B as preferred: the report and drawings show B in full, and the comparison table
   lists A and B.
7. Delete option A: one option left; Delete is then greyed.
8. Save and reopen: the options, their names, colours (as `#rrggbb`), the active and the preferred
   one are back.
9. Each option's stages give the same numbers as the same run in its own one-option file (the
   stage contracts hold).
10. `owd run --option B` runs only B.
11. Change a unit rate in option B: option B's cost changes; option A's cost and every option's
    stage status are untouched. (No stage reads the rates; only the cost does, and it is worked out
    from them, not stored.)
