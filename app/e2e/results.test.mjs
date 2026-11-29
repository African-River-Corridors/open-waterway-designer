// The results panel's rules (spec 0023), no browser: the tabs, why a tab is empty, the design summary,
// and where a row is on the map.
// Run: node --test e2e/results.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { TABS, lineBetween, summary, tabEmpty, windowsOf } from "../src/lib/results.ts";

const stages = (...s) => s.map((x) => ({ name: x.split(":")[0], status: x.split(":")[1] }));
/** A design with a line and volumes; step 4 run or not. Synthetic numbers. */
const input = ({ optimised = false, st = stages("sizing:fresh", "alignment:fresh", `optimise:${optimised ? "fresh" : "not_run"}`, "volumes:fresh"), flood = null, notices = [], optimiseLine = undefined, refineWindows = null } = {}) => ({
  snap: {
    stages: st,
    notices,
    feature_inputs: {},
    document: {
      inputs: {},
      stages: {
        sizing: { settings: null, results: { vessel_standard_id: "class-iv", rule_sets: "pianc-wg141@0.3.0 (se_quality B)" } },
        alignment: { settings: null, results: { id: "a", method: "rolling_circle" } },
        optimise: { settings: null, results: optimised ? { cascade: { flood }, design_line: optimiseLine } : null },
        refine: { settings: { enabled: !!refineWindows }, results: refineWindows ? { design_line: { method: "windows", details: { windows: refineWindows } }, weirs_m: [], pools: [] } : null },
        volumes: {
          settings: null,
          results: { id: "a", name: "A", screening: { verdict: "navigable-with-works", constraint_stretches: [{ kind: "width" }, { kind: "width" }, { kind: "depth" }, { kind: "radius" }] } },
        },
      },
    },
  },
  table: { rows: [{ id: "a", min_radius_m: 420.4, dredge_m3: 12000.4, dry_cut_m3: 50.2, tallest_face_m: 2.04, verdict: "navigable-with-works", verdict_reason: "Two widenings." }], checks: [{ passed: true }] },
  line: { length_m: 2428.6 },
  structures: optimised ? { weirs: [{ lift_m: 1.5 }, { lift_m: 2.25 }], pools: [{}, {}, {}] } : null,
  conflicts: null,
});
const byKey = (groups) => Object.fromEntries(groups.flatMap((g) => g.items.map((i) => [i.key, i])));

describe("the Windows tab (spec 0034)", () => {
  const rows = [{ id: 0, pass: 1, start_m: 0, end_m: 1000, full_start: { cost: 10 }, full_found: { cost: 9 }, gain_pct: 10, adopted: "found", reason: "" }];
  it("reads step 4b's window records", () => {
    const x = input({ optimised: true, refineWindows: rows });
    assert.deepEqual(windowsOf(x.snap), rows);
    assert.equal(tabEmpty("windows", x), null);
  });
  it("never reads step 4's line, which is always the weir search's now", () => {
    const x = input({ optimised: true, optimiseLine: { method: "windows", details: { windows: rows } } });
    assert.equal(windowsOf(x.snap), null);
  });
});

describe("the results panel's tabs", () => {
  it("are seven, in the order of the spec", () => {
    assert.deepEqual(TABS.map((t) => t.name), ["Summary", "Options", "Weirs and pools", "Stretches", "Windows", "Cut-throughs", "Checks", "Structures"]);
  });
  it("say why they are empty", () => {
    const x = input();
    assert.equal(tabEmpty("summary", x), null);
    assert.match(tabEmpty("options", x), /Design options come later/);
    assert.equal(tabEmpty("pools", x), "Run step 4 to place the weirs and their pools.");
    assert.equal(tabEmpty("pools", input({ optimised: true })), null);
    assert.equal(tabEmpty("windows", x), "Switch on step 4b, Refine the line, and run it.");
    assert.equal(tabEmpty("cuts", x), "Run step 3 with the river-following method.");
    assert.equal(tabEmpty("stretches", x), null);
    assert.equal(tabEmpty("checks", x), null);
  });
});

describe("the design summary", () => {
  it("has its groups in order, each number with its unit", () => {
    const groups = summary(input({ optimised: true, flood: { flooded_ha: 12.34 } }));
    assert.deepEqual(groups.map((g) => g.title), ["Verdict", "Line", "Cut", "Weirs", "Land", "Stretches", "Data and limits"]);
    const k = byKey(groups);
    assert.equal(k.verdict.value, "navigable with works");
    assert.equal(k.vessel.value, "class-iv");
    assert.equal(k["rule-set"].value, "pianc-wg141@0.3.0 (se_quality B)");
    assert.equal(k.length.value, "2,429 m");
    assert.equal(k["least-radius"].value, "420 m");
    assert.equal(k.dredge.value, "12,000 m³");
    assert.equal(k["dry-cut"].value, "50 m³");
    assert.equal(k["tallest-face"].value, "2.0 m");
    assert.equal(k.weirs.value, "2");
    assert.equal(k["total-lift"].value, "3.75 m");
    assert.equal(k["highest-lift"].value, "2.25 m");
    assert.equal(k.pools.value, "3");
    assert.equal(k["land-flooded"].value, "12.3 ha");
    assert.deepEqual([k.widenings.value, k.deepenings.value, k["bend-cuts"].value], ["2", "1", "1"]);
  });
  it("shows – with the reason when a step has not run", () => {
    const k = byKey(summary(input()));
    assert.equal(k.weirs.value, null);
    assert.equal(k.weirs.why, "Run step 4");
    assert.equal(k["land-flooded"].why, "Run step 4");
    assert.equal(k["buildings-in-cut"].why, "No buildings loaded (step 1)");
  });
  it("marks a group out of date when its step is", () => {
    const groups = summary(input({ optimised: true, st: stages("sizing:fresh", "alignment:stale", "optimise:stale", "volumes:stale") }));
    const stale = Object.fromEntries(groups.map((g) => [g.id, g.stale]));
    assert.deepEqual(stale, { verdict: true, line: true, cut: true, weirs: true, land: true, stretches: true, limits: false });
  });
  it("lists the data notices under Data and limits", () => {
    const limits = summary(input({ notices: ["Synthetic notice one", "Synthetic notice two"] })).find((g) => g.id === "limits");
    assert.deepEqual(limits.items.map((i) => i.value), ["Synthetic notice one", "Synthetic notice two"]);
  });
});

describe("where a row is on the map", () => {
  it("cuts a line between two chainages, scaled to the line's own length", () => {
    // A line due east along the equator, about 1113 m long (0.01°).
    const line = [[0, 0], [0.005, 0], [0.01, 0]];
    const part = lineBetween(line, 250, 750, 1000);
    assert.equal(part.length, 3);
    assert.ok(Math.abs(part[0][0] - 0.0025) < 1e-9 && Math.abs(part[2][0] - 0.0075) < 1e-9, JSON.stringify(part));
    assert.deepEqual(part[1], [0.005, 0]);
    // Ends past the line stay on it.
    const all = lineBetween(line, -10, 5000, 1000);
    assert.deepEqual([all[0], all[all.length - 1]], [[0, 0], [0.01, 0]]);
  });
});
