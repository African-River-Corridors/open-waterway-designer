// The vessel in the bends (spec 0024): the built web app in headless Chrome, served like the live site.
// Run by e2e/run-web.sh. Each test is one acceptance check of the spec, named by its number. The data
// is the synthetic web example, and copies of it whose design line is a synthetic bend.
import { after, afterEach, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { launch, pick } from "./browser.mjs";
import { serve } from "./web-server.mjs";
import { item, press } from "./menu.mjs";

const here = import.meta.dirname;
const FIXTURES = path.resolve(here, "../../examples/web");
const DIST = path.resolve(here, "../dist-web-test");

let origin, server;
const sessions = [];
/** Start Chrome on the app. The GPU is off unless `gl`: WebGL from SwiftShader, in software, for a test
 * that needs the map drawn. */
async function start({ gl = false, ...options } = {}) {
  const b = await launch({ ...options, webgl: gl });
  sessions.push(b);
  await b.url(`${origin}/owd/app`);
  await until(b, "the app", async () => (await exists(b, "file-label")) && (await exists(b, "web-label")));
  return b;
}
const until = (b, what, check, timeout = 60000) => b.waitUntil(check, { timeout, interval: 150, timeoutMsg: `timed out waiting for: ${what}` });
const tid = (b, id) => b.$(`[data-testid="${id}"]`);
const text = async (b, id) => (await tid(b, id)).getText();
const exists = async (b, id) => (await tid(b, id)).isExisting();
const shown = async (b, id) => (await exists(b, id)) && (await (await tid(b, id)).isDisplayed());
const session = (b, command, args) => b.execute(async (c, a) => window.__owdPlatform.call(c, a), command, args ?? {});
const pageDoc = async (b) => (await session(b, "snapshot")).document;
/** Each step's status word, steps 1 to 7. */
const statuses = (b) => b.execute(() => [...document.querySelectorAll("[data-testid=steps-panel] [data-step]")].map((s) => s.querySelector("[data-step-status]").textContent.trim()));
const openExample = async (b) => {
  await press(b, "open-example");
  await until(b, "the example", async () => (await text(b, "file-label")).includes("river-example.owd"));
};
const openFile = async (b, file) => {
  await pick(b, () => press(b, "open"), file);
  await until(b, "the design", async () => (await text(b, "file-label")).includes(path.basename(file)));
};

/** The vessel's chainage as the map draws it, or null. */
const drawnAt = async (b) => {
  const v = await (await tid(b, "plan-map")).getAttribute("data-vessel");
  return v ? Number(v) : null;
};
/** The features of a map source. */
const features = (b, id) => b.execute(async (s) => (await window.__owdMap.getSource(s)?.getData())?.features ?? [], id);
/** Open the vessel control from the Panels menu, if it is not open already. */
async function openVessel(b) {
  await until(b, "the vessel item enabled", async () => !(await (await item(b, "vessel-toggle")).getAttribute("disabled")));
  if ((await (await tid(b, "vessel-toggle")).getAttribute("aria-checked")) !== "true") await press(b, "vessel-toggle");
  await until(b, "the vessel control", async () => shown(b, "vessel-bar"));
  await until(b, "the vessel on the map", async () => (await drawnAt(b)) != null);
}
/** Move the vessel's slider to `value` (a chainage), as dragging it would. */
async function slideTo(b, value) {
  await b.execute((v) => {
    const s = document.querySelector("[data-testid=vessel-slider]");
    s.value = String(v);
    s.dispatchEvent(new Event("input", { bubbles: true }));
  }, value);
}
const sliderRange = (b) => b.execute(() => {
  const s = document.querySelector("[data-testid=vessel-slider]");
  return { min: Number(s.min), max: Number(s.max), value: Number(s.value) };
});

/** Metres between two points given in degrees (a local plane: enough for a few hundred metres). */
function metres(a, b) {
  const lat = ((a[1] + b[1]) / 2) * (Math.PI / 180);
  const kx = 111412.84 * Math.cos(lat) - 93.5 * Math.cos(3 * lat);
  const ky = 111132.92 - 559.82 * Math.cos(2 * lat) + 1.175 * Math.cos(4 * lat);
  return Math.hypot((a[0] - b[0]) * kx, (a[1] - b[1]) * ky);
}

/** The example's sizing: the vessel and the channel it was sized for. */
const sizingOf = (doc) => doc.stages.sizing.results;
/** The bend widening WG 141 gives at radius `r`: c L² / R, capped at L, with c read from the stored size at R_min. */
function ruleWidth(sizing, r) {
  const l = sizing.loa_m;
  const c = (sizing.bend_widening_at_rmin_m * sizing.min_bend_radius_m) / (l * l);
  return sizing.bottom_width_straight_m + Math.min((c * l * l) / r, l);
}

const X0 = 500200;
const Y0 = 600000;
/** A design line in UTM 30N: `run` m east, an arc of `r` turning `turnDeg` left, then `run` m on; a point every 2 m. */
function bendLine(r, turnDeg, run = 600) {
  const pts = [];
  for (let d = 0; d < run; d += 2) pts.push([X0 + d, Y0]);
  const sweep = (turnDeg * Math.PI) / 180;
  const n = Math.ceil((r * sweep) / 2);
  const [cx, cy] = [X0 + run, Y0 + r];
  for (let i = 0; i <= n; i++) {
    const a = (sweep * i) / n;
    pts.push([cx + r * Math.sin(a), cy - r * Math.cos(a)]);
  }
  const end = pts[pts.length - 1];
  for (let d = 2; d <= run; d += 2) pts.push([end[0] + d * Math.cos(sweep), end[1] + d * Math.sin(sweep)]);
  return pts;
}
/** A copy of the example whose design line is `line` (UTM 30N), with steps 4 and 5 not run: the design
 * line is a stored result, so step 3 stays up to date. */
function withLine(name, line) {
  const doc = JSON.parse(fs.readFileSync(path.join(FIXTURES, "river-example.owd"), "utf8"));
  // A format 0.6 file (spec 0033): the stages are the active option's.
  const { stages } = doc.options.find((o) => o.id === doc.active_option);
  doc.project.title = `Synthetic river: ${name}`;
  stages.alignment.results.line = { type: "LineString", coordinates: line };
  const empty = { settings: null, results: null, depends_on: null, engine_version: null };
  for (const stage of ["optimise", "volumes"]) stages[stage] = { ...empty };
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-vessel-"));
  fs.copyFileSync(path.join(FIXTURES, "river-dem.tif"), path.join(dir, "river-dem.tif"));
  const file = path.join(dir, `${name}.owd`);
  fs.writeFileSync(file, JSON.stringify(doc, null, 2));
  return file;
}
/** The arc's middle, in degrees, and its chainage, for a line from `bendLine`. */
const arcMiddle = (r, turnDeg, run = 600) => ({ chainage: run + (r * turnDeg * Math.PI) / 360, utm: [X0 + run + r * Math.sin((turnDeg * Math.PI) / 360), Y0 + r - r * Math.cos((turnDeg * Math.PI) / 360)] });

/** Open a design, open the vessel control and run the vessel to the end of the line: the swept path is drawn along all of it. */
async function sweepAll(b, file) {
  await openFile(b, file);
  await openVessel(b);
  const { max } = await sliderRange(b);
  await slideTo(b, max);
  await until(b, "the vessel at the end", async () => Math.abs((await drawnAt(b)) - max) < 0.5);
  await until(b, "the swept path drawn", async () => (await features(b, "vessel-band")).length > 10);
}
/** The band's quad whose start is nearest `p`. */
function nearestQuad(quads, p) {
  let best = null;
  for (const q of quads) {
    const ring = q.geometry.coordinates[0];
    const mid = [(ring[0][0] + ring[3][0]) / 2, (ring[0][1] + ring[3][1]) / 2];
    const d = metres(mid, p);
    if (!best || d < best.d) best = { q, d };
  }
  return best.q;
}
/** A point of `line` (UTM 30N) in degrees, as the app drew it: the map draws the stored line vertex for
 * vertex, so the drawn vertex of the stored vertex nearest the point (they are 2 m apart). */
async function toDegrees(b, utmPoint, line) {
  const drawn = (await session(b, "map_geometry")).options[0].line.coordinates;
  let k = 0;
  for (let i = 0; i < line.length; i++) if (Math.hypot(line[i][0] - utmPoint[0], line[i][1] - utmPoint[1]) < Math.hypot(line[k][0] - utmPoint[0], line[k][1] - utmPoint[1])) k = i;
  return drawn[k];
}

before(async () => {
  ({ server, origin } = await serve(DIST));
});
afterEach(async () => {
  while (sessions.length) await sessions.pop().deleteSession().catch(() => {});
});
after(async () => {
  for (const b of sessions) await b.deleteSession().catch(() => {});
  server?.close();
});

describe("OWD web: the vessel in the bends (spec 0024)", () => {
  it("0024-1 and 0024-2: in the example with steps 2 and 3 up to date, Play moves the hull from the start to the end of the line, Pause stops it, the slider moves it; the hull is the vessel's length and beam", async () => {
    const b = await start({ gl: true });
    await openExample(b);
    await until(b, "steps 2 and 3 up to date", async () => (await statuses(b)).slice(1, 3).every((s) => s === "up to date"));
    await openVessel(b);
    const sizing = sizingOf(await pageDoc(b));
    const { min, max, value } = await sliderRange(b);
    assert.ok(Math.abs(value - min) < 0.5, `the vessel starts at the start: ${value} vs ${min}`);
    // The bar shows Play, the slider, the chainage and the speed; the layer ticks are on.
    for (const id of ["vessel-play", "vessel-slider", "vessel-chainage", "vessel-speed"]) assert.ok(await shown(b, id), `${id} shows`);
    assert.deepEqual(await b.execute(() => [...document.querySelectorAll("[data-testid=vessel-speed] option")].map((o) => o.textContent.trim())), ["×1", "×10", "×50"]);
    assert.match(await (await tid(b, "vessel-speed")).getAttribute("title"), /10 km\/h/);

    // 0024-2: the hull to scale. Its outline: stern corners, then the bow's side corners and its tip.
    const hull = (await features(b, "vessel"))[0].geometry.coordinates[0];
    const sternMid = [(hull[0][0] + hull[1][0]) / 2, (hull[0][1] + hull[1][1]) / 2];
    assert.ok(Math.abs(metres(sternMid, hull[3]) - sizing.loa_m) <= 0.5, `length ${metres(sternMid, hull[3])} vs ${sizing.loa_m}`);
    assert.ok(Math.abs(metres(hull[0], hull[1]) - sizing.beam_m) <= 0.5, `beam ${metres(hull[0], hull[1])} vs ${sizing.beam_m}`);
    // Bow and stern on the line, at its start.
    const line = (await session(b, "map_geometry")).options[0].line.coordinates;
    assert.ok(metres(sternMid, line[0]) < 1, `the stern at the start of the line: ${metres(sternMid, line[0])} m`);

    // 0024-1: Play at ×50 moves the hull; Pause stops it.
    await b.execute(() => {
      const s = document.querySelector("[data-testid=vessel-speed]");
      s.value = "50";
      s.dispatchEvent(new Event("change", { bubbles: true }));
    });
    await (await tid(b, "vessel-play")).click();
    await until(b, "the hull moving", async () => (await drawnAt(b)) > min + 50);
    await (await tid(b, "vessel-play")).click();
    assert.equal(await (await tid(b, "vessel-play")).getAttribute("aria-pressed"), "false");
    const paused = await drawnAt(b);
    await b.pause(1000);
    assert.equal(await drawnAt(b), paused, "Pause stops it");
    // Play again: it runs on to the end of the line and stops there, bow at the line's end.
    await (await tid(b, "vessel-play")).click();
    await until(b, "the hull at the end", async () => Math.abs((await drawnAt(b)) - max) < 0.5, 120000);
    await until(b, "stopped at the end", async () => (await (await tid(b, "vessel-play")).getAttribute("aria-pressed")) === "false");
    const end = (await features(b, "vessel"))[0].geometry.coordinates[0];
    assert.ok(metres(end[3], line[line.length - 1]) < 1, `the bow at the end of the line: ${metres(end[3], line[line.length - 1])} m`);
    // The slider moves it.
    const mid = Math.round((min + max) / 2);
    await slideTo(b, mid);
    await until(b, "the hull at the slider", async () => Math.abs((await drawnAt(b)) - mid) < 0.5);
    assert.match(await text(b, "vessel-chainage"), /^\d+\+\d{3}$/);
  });

  it("0024-3: on a circular bend of radius R, the swept band's width is the hull's swept width, B + L²/(8R), to within 5 %", async () => {
    const b = await start({ gl: true });
    const r = 300;
    const line = bendLine(r, 90);
    await sweepAll(b, withLine("bend-300", line));
    const sizing = sizingOf(await pageDoc(b));
    const want = sizing.beam_m + sizing.loa_m ** 2 / (8 * r);
    const at = await toDegrees(b, arcMiddle(r, 90).utm, line);
    const quad = nearestQuad(await features(b, "vessel-band"), at);
    const ring = quad.geometry.coordinates[0];
    const width = metres(ring[0], ring[3]);
    assert.ok(Math.abs(width - want) / want <= 0.05, `swept width ${width.toFixed(2)} m vs ${want.toFixed(2)} m`);
  });

  it("0024-4: a synthetic bend tighter than R_min shows a red band there; a straight shows none", async () => {
    const b = await start({ gl: true });
    const r = 45;
    const line = bendLine(r, 180);
    await sweepAll(b, withLine("hairpin", line));
    const sizing = sizingOf(await pageDoc(b));
    assert.ok(r < sizing.min_bend_radius_m, "the bend is tighter than R_min");
    const red = (await features(b, "vessel-band")).filter((f) => f.properties.outside);
    assert.ok(red.length > 0, "some of the band is red");
    // The red is at the bend: within a hull's length of the arc.
    const arc = [600, 600 + Math.PI * r];
    for (const f of red) assert.ok(f.properties.s > arc[0] - sizing.loa_m && f.properties.s < arc[1] + sizing.loa_m, `red at chainage ${f.properties.s}`);
    // The red is drawn red; the rest a light tint.
    const colours = await b.execute(() => window.__owdMap.getPaintProperty("vessel-band", "fill-color"));
    assert.ok(JSON.stringify(colours).includes("outside"), "the colour follows the band's outside flag");
    // The summary says so, under Line.
    await until(b, "the summary line", async () => /^[1-9]\d* places?, longest \d+ m$/.test((await b.execute(() => document.querySelector("[data-testid=results-panel] [data-item=swept-outside]")?.getAttribute("data-value"))) ?? ""));

    // A straight: no red.
    const straight = [];
    for (let d = 0; d <= 1800; d += 2) straight.push([X0 + d, Y0]);
    await sweepAll(b, withLine("straight", straight));
    assert.equal((await features(b, "vessel-band")).filter((f) => f.properties.outside).length, 0, "no red on a straight");
    await until(b, "the summary says none", async () => (await b.execute(() => document.querySelector("[data-testid=results-panel] [data-item=swept-outside]")?.getAttribute("data-value"))) === "0 places");
  });

  it("0024-5: in 3D the box rides on the water surface", async () => {
    const b = await start({ gl: true });
    await openExample(b);
    await (await tid(b, "terrain-3d")).click();
    await until(b, "the 3D view", async () => (await (await tid(b, "plan-map")).getAttribute("data-terrain")) === "on");
    await openVessel(b);
    const { min, max } = await sliderRange(b);
    const at = Math.round((min + max) / 2);
    await slideTo(b, at);
    await until(b, "the box", async () => (await features(b, "vessel-3d")).length === 1, 60000);
    assert.equal(await b.execute(() => window.__owdMap.getLayoutProperty("vessel-3d", "visibility")), "visible");
    const sizing = sizingOf(await pageDoc(b));
    const stations = (await session(b, "channel_geometry")).geometry.vessel.stations;
    const k = stations.reduce((best, s, i) => (Math.abs(s.chainage_m - at) < Math.abs(stations[best].chainage_m - at) ? i : best), 0);
    const wl = stations[k].water_level_m;
    // The base at the water surface, the top a draught above it, both measured as the map measures them.
    await until(b, "the box on the water", async () => {
      const box = (await features(b, "vessel-3d"))[0];
      const check = await b.execute((ring) => {
        const m = window.__owdMap;
        const n = ring.length - 1;
        const centre = [ring.slice(0, n).reduce((a, p) => a + p[0], 0) / n, ring.slice(0, n).reduce((a, p) => a + p[1], 0) / n];
        return { ground: m.queryTerrainElevation(centre), exaggeration: m.getTerrain()?.exaggeration ?? 1 };
      }, box.geometry.coordinates[0]);
      if (check.ground == null) return false;
      const base = wl * check.exaggeration - check.ground;
      return Math.abs(box.properties.base - base) < 0.15 && Math.abs(box.properties.top - box.properties.base - sizing.draught_m * check.exaggeration) < 0.15;
    });
  });

  it("0024-6: on the same bend, the dashed lines are the PIANC WG 141 width at radius R apart, to 0.5 m", async () => {
    const b = await start({ gl: true });
    const r = 300;
    const line = bendLine(r, 90);
    await sweepAll(b, withLine("bend-300", line));
    const sizing = sizingOf(await pageDoc(b));
    const want = ruleWidth(sizing, r);
    const rule = await features(b, "vessel-rule");
    const left = rule.find((f) => f.properties.side === "left").geometry.coordinates;
    const right = rule.find((f) => f.properties.side === "right").geometry.coordinates;
    assert.equal(left.length, right.length);
    const at = await toDegrees(b, arcMiddle(r, 90).utm, line);
    let k = 0;
    const mid = (i) => [(left[i][0] + right[i][0]) / 2, (left[i][1] + right[i][1]) / 2];
    for (let i = 0; i < left.length; i++) if (metres(mid(i), at) < metres(mid(k), at)) k = i;
    const width = metres(left[k], right[k]);
    assert.ok(Math.abs(width - want) <= 0.5, `the rule's width ${width.toFixed(2)} m vs ${want.toFixed(2)} m`);
    assert.deepEqual(await b.execute(() => window.__owdMap.getPaintProperty("vessel-rule", "line-dasharray")), [3, 2]);
  });

  it("0024-7: moving the vessel's slider moves the profile's station, and the reverse", async () => {
    const b = await start({ gl: true });
    await openExample(b);
    await press(b, "profile-toggle");
    await press(b, "section-toggle");
    await until(b, "the long section", async () => Number(await (await tid(b, "long-section")).getAttribute("data-stations")) > 2);
    await openVessel(b);
    const { min, max } = await sliderRange(b);
    const stationAt = async () => Number(await (await tid(b, "long-section")).getAttribute("data-station"));
    // Vessel to profile: the station moves to the vessel's place (the nearest station of the profile).
    const to = Math.round(min + (max - min) * 0.3);
    await slideTo(b, to);
    await until(b, "the station at the vessel", async () => Math.abs((await stationAt()) - to) <= 13);
    // Profile to vessel: the station slider moves the vessel there.
    const n = Number(await (await tid(b, "station-slider")).getAttribute("max"));
    const k = Math.round(n * 0.7);
    await b.execute((v) => {
      const s = document.querySelector("[data-testid=station-slider]");
      s.value = String(v);
      s.dispatchEvent(new Event("input", { bubbles: true }));
    }, k);
    await until(b, "the station moved", async () => Math.abs((await stationAt()) - to) > 100);
    const station = await stationAt();
    await until(b, "the vessel at the station", async () => Math.abs((await drawnAt(b)) - Math.min(Math.max(station, min), max)) < 0.5);
  });
});
