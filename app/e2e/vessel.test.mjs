// The vessel in the bends (spec 0024): the hull, its swept band and the rule's lines, no browser.
// Run: node --test e2e/vessel.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { bandFeatures, hullFeature, outsideText, plane, ruleFeatures, vesselModel } from "../src/lib/vessel.ts";

const ORIGIN = [10, 45];
const pl = plane(ORIGIN);
const metres = (a, b) => {
  const [p, q] = [pl.xy(a), pl.xy(b)];
  return Math.hypot(p[0] - q[0], p[1] - q[1]);
};

/** `run` m east, an arc of `r` turning `turnDeg` left, `run` m on; a point every 2 m, in degrees. */
function bend(r, turnDeg, run = 600) {
  const pts = [];
  for (let d = 0; d < run; d += 2) pts.push([d, 0]);
  const sweep = (turnDeg * Math.PI) / 180;
  const n = Math.ceil((r * sweep) / 2);
  for (let i = 0; i <= n; i++) pts.push([run + r * Math.sin((sweep * i) / n), r - r * Math.cos((sweep * i) / n)]);
  const end = pts[pts.length - 1];
  for (let d = 2; d <= run; d += 2) pts.push([end[0] + d * Math.cos(sweep), end[1] + d * Math.sin(sweep)]);
  return pts.map(pl.lonLat);
}
const length = (line) => line.slice(1).reduce((a, p, i) => a + metres(line[i], p), 0);
/** A vessel 85 m by 9.5 m, a channel 30.4 m wide on a straight (22.3 m half-width in a bend), the rule c L² / R. */
function path(line, bendFrom, bendTo, r) {
  const total = length(line);
  const stations = [];
  for (let c = 0; c <= total; c += 25) {
    const inBend = c > bendFrom && c < bendTo;
    stations.push({ chainage_m: c, position: line[0], radius_m: inBend ? r : null, half_width_m: inBend ? 22.28 : 15.2, water_level_m: 10, rule_width_m: 30.4 + (inBend ? Math.min((0.5 * 85 * 85) / r, 85) : 0) });
  }
  return { length_m: 85, beam_m: 9.5, draught_m: 2.5, rule_sets: "pianc-wg141", min_bend_radius_m: 255, stations };
}

describe("the vessel in the bends (spec 0024), no browser", () => {
  it("the hull is drawn to the vessel's length and beam, bow and stern on the line", () => {
    const line = bend(300, 90);
    const m = vesselModel(path(line, 600, 600 + 300 * (Math.PI / 2), 300), line, length(line));
    for (const c of [m.min, 600 + 150 * Math.PI / 2, m.max]) {
      const h = hullFeature(m, c).geometry.coordinates[0];
      const stern = [(h[0][0] + h[1][0]) / 2, (h[0][1] + h[1][1]) / 2];
      assert.ok(Math.abs(metres(stern, h[3]) - 85) < 0.05, `length at ${c}`);
      assert.ok(Math.abs(metres(h[0], h[1]) - 9.5) < 0.05, `beam at ${c}`);
    }
    assert.ok(metres(hullFeature(m, m.min).geometry.coordinates[0][0], line[0]) < 5, "the stern at the start");
  });

  it("on a circular bend the band is B + L²/(8R) wide, to within 5 %; the rule's lines are its width apart", () => {
    for (const r of [200, 300, 600]) {
      const line = bend(r, 90);
      const m = vesselModel(path(line, 600, 600 + r * (Math.PI / 2), r), line, length(line));
      const at = 600 + (r * Math.PI) / 4;
      const band = bandFeatures(m, m.min, m.max);
      const q = band.reduce((best, f) => (Math.abs(f.properties.s - at) < Math.abs(best.properties.s - at) ? f : best));
      const ring = q.geometry.coordinates[0];
      const want = 9.5 + (85 * 85) / (8 * r);
      const width = metres(ring[0], ring[3]);
      assert.ok(Math.abs(width - want) / want < 0.05, `R ${r}: ${width} vs ${want}`);
      const [left, right] = ruleFeatures(m, m.min, m.max).map((f) => f.geometry.coordinates);
      const k = Math.round(at / 25);
      assert.ok(Math.abs(metres(left[k], right[k]) - (30.4 + (0.5 * 85 * 85) / r)) < 0.5, `rule at R ${r}`);
      assert.equal(band.filter((f) => f.properties.outside).length, 0, `R ${r} stays inside`);
      assert.equal(outsideText(m), "0 places");
    }
  });

  it("a hairpin tighter than R_min leaves the channel bottom at the bend; a straight does not", () => {
    const r = 45;
    const line = bend(r, 180);
    const m = vesselModel(path(line, 600, 600 + r * Math.PI, r), line, length(line));
    const red = bandFeatures(m, m.min, m.max).filter((f) => f.properties.outside);
    assert.ok(red.length > 0);
    for (const f of red) assert.ok(f.properties.s > 600 - 85 && f.properties.s < 600 + r * Math.PI + 85, `${f.properties.s}`);
    assert.match(outsideText(m), /^\d+ places?, longest \d+ m$/);
    const straight = [];
    for (let d = 0; d <= 1800; d += 2) straight.push(pl.lonLat([d, 0]));
    const s = vesselModel(path(straight, -1, -1, 0), straight, length(straight));
    assert.equal(bandFeatures(s, s.min, s.max).filter((f) => f.properties.outside).length, 0);
  });
});
