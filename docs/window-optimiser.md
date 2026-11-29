# The window optimiser

The window optimiser is the refine stage (spec 0034), after the optimise stage: an option's
`stages.refine`, run with `owd refine`, switched off with `owd refine --off`. It makes a design
line cheaper to dig, one window of 800 to 2,500 m at a time (1,500 m aimed for), and it judges every change with the
same measure the volumes stage reports. It is off by default. Switched on and up to date, its line
is the one the volumes measure; off, they measure the optimise stage's line, and its result is
kept. It never changes the optimise stage.

In the app it is step 4b, Refine the line, between Weirs and pools and Quantities. The switch in its
row turns it on; it then waits for Run, like steps 3 to 5. Its settings window holds the window
length, the least gain to keep a change and the polish settings. The Windows tab of the results
panel lists its windows. The map draws its line as the design line, and the Layers tick *Weir step
line* shows step 4's line beside it, thin and dashed.

## What it does

1. **It takes a starting line.** The optimise stage's design line: the pool lattice's line, with
   its weirs and pools.
2. **It cuts the line into windows.** A seam (the point where two windows meet) is forced at each
   end of the line, at each weir site of the optimise stage, and at each end of a permitted
   stretch of a river-following line (a cut-through or a forced stretch). Between forced seams, free seams go every 800 to 2,500 m (1,500 m preferred) where
   the line is straight, inside the river and near its centreline. Of all the chains of seams that
   fit, the one whose worst seam is straightest is chosen, then the one nearest the preferred length.
   Where no seam can stand on such a straight, one is placed anyway and the record says so
   (`forced_off_river`).
3. **It searches each window.** A lattice search finds the cheapest line from the starting line's
   exact point and heading at one seam to its exact point and heading at the other. The line is made
   of arcs no tighter than R_min (12 radii from R_min to 8 R_min) and straights, with at least one
   vessel length of straight between a left and a right curve, also across the seams. Every move is
   priced with the volumes stage's own cross-section: its cut model, its slope, its bend widening at
   the arc's own radius, its ground with the bed model, and the weights of the optimise stage (wet,
   dry, land, length).
4. **It polishes.** The found line and the starting stretch are both slid sideways by a smooth
   offset that keeps their end points and headings, to whatever the full measure says is cheapest.
5. **It adopts only a real gain.** The window takes the found line when the full measure (the volumes
   stage's stations, over the window and the same stretch either side) says it is at least 1 %
   cheaper than the polished starting stretch, and it does not loop, break R_min or leave the
   permitted ground. Failing that, it takes the polished starting stretch on the same rule. Failing
   that, it keeps the starting line exactly as it was, and records why.
6. **It undoes a window that spoils the join.** After the windows are spliced in, a window is undone
   when the joined line crosses itself (`crosses_line`), breaks R_min (`radius`) or has a straight
   between opposite curves shorter than the minimum straight (`short_straight`) where the line
   before it did not. The undone window keeps the starting line, and the joined line is read again.
   A crossing, a tight radius or a short S-bend the starting line already had is kept and reported.
   A minimum straight of 0 turns the S-bend check off.
7. **A second pass** searches a window over each free seam, from the middle of the window before it
   to the middle of the window after it, so a seam does not lock in a poor join.
8. **It checks the whole line.** R_min on OWD's chord, no self-crossing, the minimum straight, and
   the cost measured end to end against the sum of the windows' savings.

## What it keeps

The weir cascade is not run again. The optimise stage's pools, pool levels and weirs are kept, and
each weir is a forced seam with a straight of two vessel lengths through it. With no weirs, the
design's own water level is used. With no DEM the windows are optimised on
plan area: the channel's footprint outside the river polygon, times the land weight (1 when not set),
plus the length cost.

**Permitted ground** (`stay_in_river`, `"auto"` by default). A river-following line
(`method: "river_following"`) and a given line may move only inside the river and inside the room of
their permitted stretches. For a river-following line these are its record's
`permitted_stretches` (`{id, kind: cut_through | forced, from, to, room_m}`, design-line chainage,
read from the alignment line's details and put on the starting line); the two ends of every permitted stretch, cut-through or forced, are
also forced seams. A given line has no
record: its own off-river stretches (the design line's `cut_offs`) are its permitted ground, with a
room of `cut_through_room_m` either side, and they are not seams. `"on"` holds any line the same
way; `"off"` frees it (the land weight then carries the preference for water).

Where the design's water level steps (pools given as a water level, more than 5 cm between two
points 2 m apart along the line), each step is a weir site: a forced seam with the weir straight.

## The record

The design line's details hold, for every window: its stretch, its two seams, the search's cost of
the starting stretch and of the found line, the full measure of the starting stretch, of the
polished starting stretch and of the found line (weighted cost, dredge, dry cut, land, length,
tallest face, share of ground unknown), the gain in per cent, what was adopted and why (`gain`,
`polished_start`, `under_threshold`, `dearer`, `loop`, `radius`, `left_river`, `not_closed`, `cap`,
`timeout`, `no_path`, `no_ground`, `too_short`, `crosses_line`,
`short_straight`), the search's expansions, states and
seconds, the polish of both lines, the loop test, the least radius, and the settings' hash. The
totals give the whole line's cost before and after, measured end to end.

## Settings

All in the refine stage's settings (`stages.refine.settings` of the option), beside the switch `enabled`. A setting left `null` takes its value from the sizing.

| Setting | Default | Meaning |
|---|---|---|
| `window_target_m` | 1,500 | Preferred window length (m) |
| `window_min_m`, `window_max_m` | 800, 2,500 | The band of window lengths (m) |
| `seam_step_m` | 20 | Seam candidates every this many metres |
| `seam_max_offset_m` | ¼ bottom width, ≥ 10 | A free seam is this close to the river centreline (m) |
| `seam_scales_m` | R_min × 1/6, 1/3, 2/3, 4/3 | Chords the straightness is read on (m) |
| `second_pass` | true | Search over the first pass's seams |
| `pitch_m`, `n_heading` | 12, 64 | Lattice pitch (m), heading bins |
| `radii_mode` | `geometric` | `geometric` (`n_radii` from R_min to `radius_max_factor` × R_min), `multiples` (`radius_multiples` × R_min) or `list` (`radii_m`) |
| `n_radii`, `radius_max_factor` | 12, 8 | |
| `nominal_arc_m` | 80 | Arcs turn the whole number of heading bins nearest this length |
| `straight_len_m` | 2 × pitch | The straight move |
| `min_straight_m` | one vessel length | Straight between a left and a right curve |
| `corridor_half_m`, `corridor_limit` | 350, true | The search stays within this of the starting line |
| `cell_m` | 2 | The search's ground grid |
| `stay_in_river` | `auto` | See above; `in_river_margin_m` 0, `cut_through_room_m` two bottom widths |
| `heuristic` | `c_min` | `c_min` (the length weight per metre: exact) or `none` |
| `max_expand`, `max_states` | 2,000,000, 2,000,000 | Caps per window (a state takes about 600 bytes with its grid and polish) |
| `window_time_s` | none | A wall-clock limit per window (s). Off by default: the caps `max_expand` and `max_states` bound a window, so a busy machine gives the same answer, later |
| `polish` | true | With `polish_spacings_m` (R_min / 3.6 … / 1.44), `polish_max_shift_m` (½ bottom width, ≥ 15), `polish_station_m` 20, `polish_radius_margin_m` (6 % of R_min, at least 20 m) |
| `adopt_threshold` | 0.01 | Adopt at 1 % cheaper |
| `turn_limit_deg`, `length_ratio_limit` | 1,080, 3 | The loop test |
| `search_rake_step_m`, `search_ds_m` | 2, 8 | The search's sampling across and along |
| `threads` | every core | Windows searched at once (one in the browser) |
| `memory_budget_mb` | 8,192 | Fewer windows run at once when `max_states` x 600 bytes each could pass this |

The section (cut model, station step, reach, sampling, slope, half-width) is the volumes stage's,
so a change to the volumes settings makes a window run stale.

## How long it takes

See the change log entry for the measured table (window length against states, expansions,
seconds and memory, on synthetic rivers).
