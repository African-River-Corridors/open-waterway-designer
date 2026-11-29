// The steps panel's rules (spec 0021) and the settings windows' rules (spec 0022), no browser.
// Run: node --test e2e/steps.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { STEPS, STATUS_WORD, stepNeeds, stepStatus, stepSummary } from "../src/lib/steps.ts";
import { ALIGNMENT_FIELDS, OPTIMISE_FIELDS, REFINE_FIELDS, RUN_FIELDS, alignmentValues, anyNotDefault, changed, defaults, methodInUse, notDefault, optimisePatch, optimiseValues, refinePatch, refineValues, refusals, resetWords } from "../src/lib/settings.ts";

const stages = (...s) => s.map((x) => ({ name: x.split(":")[0], status: x.split(":")[1] }));
/** A design whose optimise stage made a line, and its refine stage: `refine` is off, or its status when on. */
const snapOf = ({ line = true, river = true, weirs = true, refine = "off", windows = null, st = stages("sizing:fresh", "alignment:fresh", "optimise:not_run", "volumes:fresh") } = {}) => ({
  stages: st,
  refine_status: refine === "off" ? (windows ? "fresh" : "not_run") : refine,
  document: {
    inputs: { centreline: river ? { coordinates: [] } : null, river_polygon: null, left_bank: null, right_bank: null, dem: null, water_level: null },
    stages: {
      sizing: { settings: null, results: null },
      alignment: { settings: null, results: line ? { id: "a", method: "rolling_circle" } : null },
      optimise: { settings: null, results: weirs && line ? { design_line: { id: "p" }, cascade: { weirs: [{}, {}] } } : null },
      refine: { settings: { enabled: refine !== "off" }, results: windows ? { design_line: { details: windows } } : null },
      volumes: { settings: null, results: null },
    },
  },
});
const table = { rows: [{ id: "a", min_radius_m: 420, dredge_m3: 1200.4, dry_cut_m3: 50 }], checks: [{ passed: true }, { passed: false }] };
const S = (n) => STEPS.find((s) => s.n === n);
/** What the refine stage's line records: 12 of 31 windows changed, the cut 4.2 % lower. */
const WINDOWS = { n_windows: 31, n_adopted: 12, totals: { start: { total_m3: 100000, cost: 1 }, result: { total_m3: 95800, cost: 0.95 } } };

describe("the eight steps", () => {
  it("are in the order of work, 4b between the weirs and the quantities, and only the line, the weirs, the refining and the quantities wait for Run", () => {
    assert.deepEqual(STEPS.map((s) => s.name), ["Project and data", "Vessel and channel", "Design line", "Weirs and pools", "Refine the line", "Quantities", "Checks", "Drawings and report"]);
    assert.deepEqual(STEPS.map((s) => s.n), [1, 2, 3, 4, "4b", 5, 6, 7]);
    assert.deepEqual(STEPS.filter((s) => s.waits).map((s) => s.n), [3, 4, "4b", 5]);
  });
  it("say their status in the four words, running while their stage runs; 4b says off while it is off", () => {
    const snap = snapOf({ st: stages("sizing:fresh", "alignment:stale", "optimise:not_run", "volumes:stale") });
    assert.deepEqual(STEPS.map((s) => STATUS_WORD[stepStatus(s, snap, table, null)]), ["up to date", "up to date", "out of date", "not run", "off", "out of date", "up to date", "up to date"]);
    assert.equal(stepStatus(S(4), snap, table, "optimise"), "running");
    assert.equal(stepStatus(S(6), snap, null, null), "not_run");
  });
  it("say what they need in one line; steps never lock otherwise", () => {
    assert.equal(stepNeeds(S(4), snapOf({ line: false })), "Needs a design line: run step 3");
    assert.equal(stepNeeds(S(5), snapOf({ line: false })), "Needs a design line: run step 3");
    assert.equal(stepNeeds(S(3), snapOf({ river: false })), "Needs the river: load it in step 1");
    for (const s of STEPS) assert.equal(stepNeeds(s, snapOf()), null);
  });
  it("sum up their result in one line", () => {
    assert.equal(stepSummary(S(3), snapOf(), table), "Rolling circle, least radius 420 m");
    assert.equal(stepSummary(S(4), snapOf(), table), "Weirs and pool lattice, 2 weirs");
    assert.equal(stepSummary(S(5), snapOf(), table), "Dredge 1,200 m³, dry cut 50 m³");
    assert.equal(stepSummary(S(6), snapOf(), table), "1 of 2 checks fail");
    assert.equal(stepSummary(S(4), snapOf({ weirs: false }), table), "");
  });
});

describe("step 4b, Refine the line (spec 0034)", () => {
  it("is off by default: grey, and it says the quantities measure step 4's line", () => {
    assert.equal(stepStatus(S("4b"), snapOf(), table, null), "off");
    assert.equal(stepSummary(S("4b"), snapOf(), table), "off: Quantities measure the weir step's line");
    // Off with a result kept: still off, and still the same words.
    assert.equal(stepStatus(S("4b"), snapOf({ windows: WINDOWS }), table, null), "off");
  });
  it("switched on, it has the usual status, running while the refine stage runs", () => {
    for (const st of ["not_run", "fresh", "stale"]) assert.equal(stepStatus(S("4b"), snapOf({ refine: st }), table, null), st);
    assert.equal(stepStatus(S("4b"), snapOf({ refine: "stale" }), table, "refine"), "running");
  });
  it("sums up its windows: how many changed, and the cut against step 4's", () => {
    assert.equal(stepSummary(S("4b"), snapOf({ refine: "fresh", windows: WINDOWS }), table), "12 of 31 windows changed, cut −4.2 %");
    assert.equal(stepSummary(S("4b"), snapOf({ refine: "not_run" }), table), "");
    // On plan area (no DEM) there is no cut: the cost is said.
    const plan = { n_windows: 4, n_adopted: 1, totals: { start: { cost: 200 }, result: { cost: 190 } } };
    assert.equal(stepSummary(S("4b"), snapOf({ refine: "fresh", windows: plan }), table), "1 of 4 windows changed, cost −5.0 %");
  });
  it("needs step 4's weirs and pools; off, it needs nothing", () => {
    assert.equal(stepNeeds(S("4b"), snapOf({ refine: "not_run", weirs: false })), "Needs the weirs and pools: run step 4");
    assert.equal(stepNeeds(S("4b"), snapOf({ weirs: false })), null);
  });
});

describe("the settings of step 4", () => {
  const stored = optimiseValues(null);
  it("show the defaults for a design that set none, and no dot", () => {
    assert.equal(stored["length-weight"], "0");
    assert.equal(stored["bank-limit"], "");
    assert.equal(anyNotDefault(OPTIMISE_FIELDS, stored), false);
  });
  it("mark a value that is not its default, as a number", () => {
    const f = OPTIMISE_FIELDS.find((x) => x.id === "length-weight");
    assert.equal(notDefault(f, "0.0"), false);
    assert.equal(notDefault(f, "2.5"), true);
    assert.equal(anyNotDefault(OPTIMISE_FIELDS, optimiseValues({ length_weight: 2.5 })), true);
  });
  it("refuse a negative cost with the reason, and take an empty limit", () => {
    const why = refusals(OPTIMISE_FIELDS, { ...stored, "flood-cost": "-1", "bank-limit": "" });
    assert.deepEqual(Object.keys(why), ["flood-cost"]);
    assert.match(why["flood-cost"], /0 or more/);
  });
  it("send only what changed, all at once", () => {
    const held = { ...stored, "length-weight": "2.5", "bank-limit": "3", "corridor-limit": true };
    assert.deepEqual(changed(OPTIMISE_FIELDS, held, stored).map((f) => f.id), ["length-weight", "corridor-limit", "bank-limit"]);
    assert.deepEqual(optimisePatch(held, stored), { length_weight: 2.5, corridor_limit: true, max_above_bank_m: 3 });
    assert.deepEqual(optimisePatch(stored, stored), {});
  });
  it("have no method and no window setting: step 4 is always the weir search (spec 0034)", () => {
    assert.deepEqual(OPTIMISE_FIELDS.filter((f) => f.isMethod || f.methods || ["optimise-method", "window-length"].includes(f.id)).map((f) => f.id), []);
    assert.equal(methodInUse(OPTIMISE_FIELDS, stored), null);
    assert.equal("method" in optimiseValues({ length_weight: 1 }), false);
  });
  it("reset every weir and pool setting, and nothing else (0034 check 10)", () => {
    const now = optimiseValues({ length_weight: 2.5, max_above_bank_m: 3, flood_cost_per_ha: 3000, min_straight_m: 40 });
    const back = defaults(OPTIMISE_FIELDS, now);
    assert.deepEqual(back, stored);
    const patch = optimisePatch(back, now);
    assert.deepEqual(patch, { length_weight: 0, min_straight_m: 0, flood_cost_per_ha: 0, max_above_bank_m: null });
    assert.equal("method" in patch || "windows" in patch, false, "Apply sends no method and no window setting");
  });
  it("say which method's settings Reset sets back", () => {
    assert.equal(resetWords("windows"), "Reset the window optimiser's settings to defaults");
    assert.equal(resetWords("lattice"), "Reset the weir search's settings to defaults");
    assert.equal(resetWords("river_following"), "Reset the river-following settings to defaults");
    assert.equal(resetWords(null), "Reset to defaults");
  });
});

describe("the settings of step 4b (spec 0034)", () => {
  const stored = refineValues(null);
  it("are the window settings, at their defaults for a design that set none, and no dot", () => {
    assert.deepEqual(REFINE_FIELDS.map((f) => f.id), ["window-length", "least-gain", "polish", "polish-max-shift", "polish-station"]);
    assert.deepEqual(stored, { "window-length": "1500", "least-gain": "1", polish: true, "polish-max-shift": "", "polish-station": "20" });
    assert.equal(anyNotDefault(REFINE_FIELDS, stored), false);
    // As the design stores them after a run: every window setting, flat, with the switch.
    assert.deepEqual(refineValues({ enabled: true, window_target_m: 1500, adopt_threshold: 0.01, polish: true, polish_max_shift_m: null, polish_station_m: 20 }), stored);
  });
  it("refuse a window under 100 m and a gain outside 0 to 100 %", () => {
    assert.ok(refusals(REFINE_FIELDS, { ...stored, "window-length": "50" })["window-length"]);
    assert.ok(refusals(REFINE_FIELDS, { ...stored, "least-gain": "100" })["least-gain"]);
    assert.deepEqual(refusals(REFINE_FIELDS, { ...stored, "least-gain": "0", "polish-max-shift": "" }), {});
  });
  it("send only what changed: a window length with a band that takes it, the gain as a share", () => {
    const held = { ...stored, "window-length": "3000", "least-gain": "2.5", polish: false };
    assert.deepEqual(refinePatch(held, stored), { window_target_m: 3000, window_min_m: 800, window_max_m: 3000, adopt_threshold: 0.025, polish: false });
    assert.deepEqual(refinePatch({ ...stored, "polish-max-shift": "40" }, stored), { polish_max_shift_m: 40 });
    assert.deepEqual(refinePatch(stored, stored), {});
  });
  it("Reset sets every window setting back and never sends the switch", () => {
    const now = refineValues({ enabled: true, window_target_m: 3000, window_max_m: 3000, adopt_threshold: 0.05, polish: false });
    const back = defaults(REFINE_FIELDS, now, "windows");
    assert.deepEqual(back, stored);
    const patch = refinePatch(back, now);
    assert.equal("enabled" in patch, false, "the switch stays as it is");
    assert.deepEqual(patch, { window_target_m: 1500, window_min_m: 800, window_max_m: 2500, adopt_threshold: 0.01, polish: true });
    assert.equal(resetWords("windows"), "Reset the window optimiser's settings to defaults");
  });
});

describe("the settings of step 3", () => {
  it("reset only the settings of the line method in use; the method is the step's own choice (0034 check 9)", () => {
    const held = { "use-water": "false", "rf-tolerance": "2" };
    assert.equal(methodInUse(ALIGNMENT_FIELDS, held, "river_following"), "river_following");
    assert.deepEqual(defaults(ALIGNMENT_FIELDS, held, "river_following"), { "use-water": "false", "rf-tolerance": "" });
    assert.deepEqual(defaults(ALIGNMENT_FIELDS, held, "rolling_circle"), { "use-water": "default", "rf-tolerance": "2" });
    assert.deepEqual(alignmentValues(null), { "use-water": "default", "rf-tolerance": "" });
  });
  it("a window with no method resets every setting, as before", () => {
    assert.equal(methodInUse(RUN_FIELDS, {}), null);
    assert.deepEqual(defaults(RUN_FIELDS, { "run-objective": "minimise:cost", "run-limits": "cost<=1", "run-target-level": "concept" }), { "run-objective": "", "run-limits": "", "run-target-level": "" });
  });
});
