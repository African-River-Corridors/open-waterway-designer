# Open Waterway Designer (OWD)

Screening-level design of navigation channels in inland rivers: size a channel for a vessel to a
named standard, find a design line the vessel can sail, and measure the cut and dredge it needs.

## Language

### The product

**Open Waterway Designer (OWD)**:
The tool: this repository, its Python package, its command line and its desktop app. "Inland waterway" is
the term PIANC WG 141 uses for the rivers and canals a vessel navigates.
_Avoid_: Open Channel Designer ("open channel" means a canal or drain in hydraulics)

**Code names**:
The names of the parts match the product: repo `open-waterway-designer`, Python import `owd`, PyPI
`open-waterway-designer`, crates `owd-core`, `owd-format`, `owd-cli`, `owd-py` and `owd-app`, command
`owd`, file extension `.owd`.

**Former names**:
Formerly `channel_designer`, until 2026-10-21. The old names no longer work.
_Avoid_: using a former name in new text

### The design

**Channel design**:
One screening study of one river reach: its shared project data, one or more options, and the
results of each stage. The unit a user opens, saves (as a `.owd` file) and shares.
_Avoid_: project, scenario, run (a run is one pass of the stages over one option, below)

**Option**:
One alternative design inside a channel design: its own run inputs (vessel, design line method,
weirs, objective and limits, rates, constraints, waterway reaches) and its own stage results, on
the shared project data. Each option is one run, and no stage reads another option (spec 0028,
ADR 0019).
_Avoid_: scenario, variant, alternative

**Active option**:
The one option the app shows and works on now. It is saved in the file (spec 0028).

**Preferred option**:
The option, at most one, that the engineer marks to show in full in the drawings and the report.
With none marked, the active option is used (spec 0028).

**Run**:
One pass of the stages over one option of a channel design. It makes one design line and one set
of results (spec 0017, ADR 0019).

**Design measure**:
One quantity of the whole design: cost, total cut, dredge, dry cut, land take, line length,
structure count, capacity. Not the rules engine's Measure, which is per object and tested by a Rule.

**Objective**:
The one design measure a run aims to minimise or maximise.

**Limit**:
A design measure and a bound (at most or at least a value) the run must stay within. A bound on
cost is money and names its currency.

**Output level**:
How far a run's figures can be trusted, from the inputs it had: concept, pre-feasibility or
feasibility. The run states a **target level**; a stage reports the level each reach reached.

**Rates table**:
The engineer's unit rates for one run, in one currency: dredge and dry cut per m³, disposal per m³,
haul per m³ per km, with a haul distance for the run or for a reach. **Cost** is these rates times
OWD's volumes, by reach and in total.

**Constraint**:
Something on the ground the design line must respect. A **no-go area** is a named polygon the
line avoids (the re-route treats it as impassable; every design line reports the no-go areas its
**channel footprint**, the strip of the straight bottom width, enters). The **cut-rate multiplier**
is a raster whose cell value multiplies the cut rate in that cell: the re-route weighs its cut by
it, the volumes stage stores the **weighted volumes** beside the plain ones, and the cost prices
dredge and dry cut on them. A cell at or above 1e6 is a **hard exclusion**, as a no-go area is.

**Structures layer**:
One file of the structures a study shows: bridges, quays, existing control structures (weirs,
locks, barrages, culverts), navigation aids, transshipment points and others, each with a place, a
name, a level where it has one and an optional glTF model. It follows the published **OWD
Structures Layer standard** (version 1.0). The design names it by path and hash and every option
shares it. In 1.0 each structure is **shown, not checked**: no stage reads the layer. Not the weirs
and locks a run places or is given (`weirs_and_locks`), and not the map's Weirs and locks layer.

**Stage**:
One step of a channel design that turns earlier results into new ones: sizing, alignment,
optimisation, volumes, drawings. A stage is **stale** when anything it depends on has changed
since its results were made.
_Avoid_: step, phase, layer (in user-facing text)

### Lines

**River centreline**:
The natural line midway between the two banks of the river as it is today. An input, never designed.
_Avoid_: centerline, thalweg, natural line

**Design line**:
The axis of the navigation channel being designed. An option has one (spec 0017): the method that
makes it (rolling circle, least-cost re-route, river centreline, a given line) is a setting, and the
pool lattice refines it. The Options tab compares the options' lines (spec 0028).
_Avoid_: route, rolled line, sailing line, fairway (as a line)

**Alignment**:
The activity of finding a design line, and the stage that does it. Never a line itself.
_Avoid_: route (as a noun)

**Water level profile**:
The water level along the river centreline, as points of river chainage and level, read linearly between
points. A design line's station takes its level by projecting onto the river centreline (ADR 0006).

**Navigable water**:
The part of the water a design line may use: the water polygon shrunk by half the channel's
straight bottom width plus a clearance from the bank, then smoothed.
_Avoid_: fairway (as an area in code), wet area

**Fairway fit**:
The step that fits a smooth design line inside navigable water between fixed poses, never tighter
than R_min where the water allows: a minimum-curvature corridor solve (ADR 0007). It is a rung of
the water-aware rolling circle and the whole of a leg join, not a method of its own.

**Plan line**:
The line `fits` reads the river on: the reference line (the default, ADR 0014), each class's fairway
fit (ADR 0013) or the river centreline.
_Avoid_: radius line

**Reference line**:
One smooth line in the water that belongs to no vessel (spec 0016): the smoothed mid-line of the
banks, refitted in the water, held off the banks and pulled towards the mid-line. The default plan
line.
_Avoid_: mid-line (that is its seed), centreline

**Infeasible stretch**:
A stretch of a design line where no line that meets R_min fits inside navigable water. It is
reported with its chainage, position and reason, and the option carries a failed check.

**Seed leg**:
One of several input lines, in order, that are joined into one design line before alignment.

**Station**:
A point on a line at which a cross-section is taken, identified by its chainage.

**Chainage**:
Distance in metres along a line from its start. When the design states the **river mouth**, the
river's lines run from the mouth, so river chainage 0 is at the mouth (spec 0017).
_Avoid_: stationing, KP

### Channel sizing

**Rule Set**:
A named, versioned group of Rules from one source, as a data file with a content hash
(`pianc-wg141`, `gb50139`, `owd`, or a user's own file loaded at run time). A design selects one
set or more; every selected Rule applies and the strictest governs (spec 0007, ADR 0008).
_Avoid_: ruleset, standard (alone)

**Rule**:
One requirement from one source on one Measure: a limit, a citation (clause, table, page), an
origin, an applicability and a consequence, with a verification status (`unverified` until a
second reader checks it against its source).

**Measure**:
One quantity OWD computes for one object (the channel's bottom width, a station's radius), which a
Rule tests. A Measure is code; a Rule is data.

**Requirement**:
The Rules on one Measure of one object in one direction (all lower bounds on the bottom width, say).

**Governing Rule**:
The strictest Rule of a Requirement. Its limit sizes the channel.

**Rule Trace**:
Every Rule of every selected set at every object, with its value, limit, margin, outcome and
whether it governs. Rebuilt on demand (`owd trace`), never stored.

**Reach**:
A stretch of the river, by chainage on its centreline, marked as a canal, an impounded river or a
free-flowing river, with or without the reduced-radius claim. Stations take its inputs. (Not the
study reach of `owd reach`, spec 0012.)

**Design basis**:
Each quantity of the channel with the Rule that governs it, its citation and its status.

**Constraint stretch**:
A run of stations where the river as found falls short of a governing limit (width, depth or
radius), with the works that follow (bank cut, dredge, cut-through) and the design's own quantities
inside it. A radius within the R_min reading tolerance is not one. The quantities are part of the
design total, and stretches of different kinds overlap.

**Verdict**:
A design line's screening answer: navigable as it is, navigable with works, or not
navigable.

**Width method**:
A way of computing channel width from a vessel and a bend radius (`size_channel`). A design
assumption, not a verified rule: no document stage uses it.

**Vessel class**:
A named class of vessel with set dimensions, from a published classification (for example CEMT IV).

**Channel shape**:
The bottom width, minimum bend radius and design depth that the selected Rule Sets require for a
vessel class.

**Minimum bend radius** (R_min):
The tightest radius the design line may turn at: the largest governing radius of any reach.
_Avoid_: turning radius

### Earthworks

**Cut model**:
A named rule for the cross-section of the works: how the channel is cut below water and how the
bank face is cut above it (Cut Model A, Cut Model B).

**Dredge**:
Material removed from below the water level.

**Dry cut**:
Material removed from above the water level.
_Avoid_: excavation (when dredge is meant too)

**Pool**:
A reach of river held at one water level by the weir at its downstream end. Pools are numbered from
the mouth: pool 0 is the water below weir 1, and weir k stands between pool k − 1 and pool k.

**Weir cascade**:
The sequence of weirs, and the pool level each sets, along a channel design.

**Cut-through**:
A run of the design line outside the river that joins the river at both ends round a loop of
river. At a cut-through the lock stands in the cut and the weir on the loop (spec 0050).
_Avoid_: cut-off (for this case; a cut-off is any run of the line outside the river)

**Weir site**:
A place on the river, given by the engineer, where a weir may stand: `fixed` (a weir must stand
there) or `candidate` (the weir search may put one there). OWD never makes one up (spec 0029).
_Avoid_: candidate site (for any site), site step
