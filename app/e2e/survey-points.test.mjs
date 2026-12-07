// The survey points layer (spec 0035, issue 583): the pure helpers of app/src/lib/surveyPoints.ts, no browser.
// Written before the build: skipped until #583 lands. The builder removes the skip in pieces P6 and P7 and adds
// this file to the pure list in e2e/run-web.sh. Set OWD_UNSKIP_583=1 to run it anyway (the red check).
// Run: node --test e2e/survey-points.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

const UNTIL = process.env.OWD_UNSKIP_583 ? false : "until #583: app/src/lib/surveyPoints.ts (spec 0035, P6 and P7)";
// Imported inside each test, so this file loads before the module exists.
const helpers = () => import("../src/lib/surveyPoints.ts");
const layers = () => import("../src/lib/mapLayers.ts");

/** Relative luminance of "#rrggbb". */
function luminance(hex) {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** The fixtures' measured probe point (examples/survey-points/expected.json), as the worker gives it on a click. */
const probe = (over = {}) => ({
  easting: 500936.7,
  northing: 599816.805,
  level_m: -1.74,
  kind: "measured",
  file: "soundings.laz",
  crs: "EPSG:32630",
  kind_rule: "synthetic",
  kind_from: "auto",
  level_shift_m: 0,
  point_source_id: 1,
  class: 2,
  ...over,
});

describe("the survey points helpers (spec 0035)", { skip: UNTIL }, () => {
  it("adds a Survey points tick with three sub-ticks to the Layers list, in this order", async () => {
    const { MAP_LAYERS } = await layers();
    const rows = MAP_LAYERS.filter((l) => l.id.startsWith("survey-points")).map((l) => [l.id, l.label, l.sub ?? null]);
    assert.deepEqual(rows, [
      ["survey-points", "Survey points", null],
      ["survey-points-measured", "Measured", "survey-points"],
      ["survey-points-interpolated", "Interpolated", "survey-points"],
      ["survey-points-not-stated", "Kind not stated", "survey-points"],
    ]);
  });

  it("takes the colour range from the 2nd to the 98th percentile, so a few wild points do not wash out the rest", async () => {
    const { levelRange } = await helpers();
    const levels = Array.from({ length: 1000 }, (_, i) => -10 + i * 0.01); // -10.00 to -0.01
    levels[0] = -500; // a wild point at each end
    levels[999] = 300;
    const [lo, hi] = levelRange(levels);
    assert.ok(Math.abs(lo - -9.8) < 0.02, `lo ${lo}`);
    assert.ok(Math.abs(hi - -0.2) < 0.02, `hi ${hi}`);
    // NaN is ignored; one level gives a range of 1 m around it.
    assert.deepEqual(levelRange([NaN, -2, NaN]), [-2.5, -1.5]);
    // Works on the worker's Float32Array.
    assert.equal(levelRange(new Float32Array([1, 2, 3])).length, 2);
  });

  it("colours deep points dark and shallow points pale", async () => {
    const { levelRamp } = await helpers();
    const stops = levelRamp(-8, -1);
    assert.ok(stops.length >= 3);
    assert.equal(stops[0][0], -8);
    assert.equal(stops[stops.length - 1][0], -1);
    for (let i = 1; i < stops.length; i++) {
      assert.ok(stops[i][0] > stops[i - 1][0], "levels rise");
      assert.match(stops[i][1], /^#[0-9a-f]{6}$/);
      assert.ok(luminance(stops[i][1]) > luminance(stops[i - 1][1]), "each stop paler than the one below");
    }
  });

  it("says a clicked point in plain words: kind, level, position, file and how the kind was read", async () => {
    const { pointCard } = await helpers();
    assert.deepEqual(pointCard(probe()), {
      title: "Survey point, measured",
      lines: ["Level −1.740 m", "E 500936.700, N 599816.805 (EPSG:32630)", "From soundings.laz; kind from the Synthetic flag (automatic)", "Point source id 1, class 2"],
    });
    const i = pointCard(probe({ kind: "interpolated", kind_rule: "source-id:2", kind_from: "stated", point_source_id: 2 }));
    assert.equal(i.title, "Survey point, interpolated");
    assert.equal(i.lines[2], "From soundings.laz; kind from point source ids (stated)");
    const t = pointCard(probe({ file: "soundings.csv", kind_rule: "column", level_m: 0.25, level_shift_m: 0.3, point_source_id: null, class: null }));
    assert.equal(t.lines[0], "Level 0.250 m (with a level shift of +0.30 m)");
    assert.equal(t.lines[2], "From soundings.csv; kind from the kind column (automatic)");
    assert.equal(t.lines.length, 3, "a text point has no source id or class");
    const n = pointCard(probe({ kind: "not_stated", kind_rule: "not-stated" }));
    assert.equal(n.title, "Survey point, kind not stated");
    assert.equal(n.lines[2], "From soundings.laz; the file does not say which points were measured");
  });

  it("says what is loaded in step 1", async () => {
    const { stepOneRow } = await helpers();
    assert.equal(stepOneRow({ points: 4951, measured: 2047, interpolated: 2904, not_stated: 0 }), "4,951 points: 2,047 measured, 2,904 interpolated");
    assert.equal(stepOneRow({ points: 4951, measured: 0, interpolated: 0, not_stated: 4951 }), "4,951 points, kind not stated");
    assert.equal(stepOneRow({ points: 10, measured: 4, interpolated: 3, not_stated: 3 }), "10 points: 4 measured, 3 interpolated, 3 kind not stated");
  });

  it("gives the legend a level ramp and one entry per kind that is ticked and has points", async () => {
    const { legendEntries } = await helpers();
    const summary = { points: 4951, measured: 2047, interpolated: 2904, not_stated: 0, range: [-1.92, 14.33], level_shift_m: 0 };
    const all = { "survey-points": true, "survey-points-measured": true, "survey-points-interpolated": true, "survey-points-not-stated": true };
    const e = legendEntries(summary, all);
    assert.deepEqual(e.map((x) => [x.key, x.name, x.symbol.kind]), [
      ["survey-points-level", "Survey points: bed level", "ramp"],
      ["survey-points-measured", "Measured (filled)", "point"],
      ["survey-points-interpolated", "Interpolated (ring)", "point"],
    ]);
    assert.deepEqual([e[0].symbol.from, e[0].symbol.to], ["−1.92 m", "14.33 m"]);
    const off = legendEntries(summary, { ...all, "survey-points-interpolated": false });
    assert.deepEqual(off.map((x) => x.key), ["survey-points-level", "survey-points-measured"]);
    assert.deepEqual(legendEntries(summary, { ...all, "survey-points": false }), []);
    const shifted = legendEntries({ ...summary, level_shift_m: 0.3 }, all);
    assert.equal(shifted[0].name, "Survey points: bed level (level shift +0.30 m)");
  });

  it("reads the user's file in the browser only: the points worker has no network call (section 4.5)", () => {
    const src = fs.readFileSync(path.resolve(import.meta.dirname, "../src/lib/platform/pointsWorker.ts"), "utf8");
    // The worker may fetch its own wasm through the bundler's URL import, and nothing else.
    const calls = src.match(/\b(fetch|XMLHttpRequest|WebSocket|EventSource|sendBeacon|importScripts)\b/g) ?? [];
    assert.deepEqual(calls, [], "no network API in the points worker");
    assert.match(src, /FileReaderSync/, "the file is read in slices, in the worker");
  });
});
