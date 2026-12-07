// The survey points layer in the web app (spec 0035, issue 583): the built web app in headless Chrome. The
// spec's acceptance checks 9 to 13.
//
// Written before the build: skipped until #583 lands. The builder removes the skip in the piece that makes
// each test pass (P6, P7, P9, P10) and adds this file to e2e/run-web.sh. Set OWD_UNSKIP_583=1 to run it
// anyway (the red check). Check 13 also needs OWD_SURVEY_BIG, the path of a large LAZ made by
// `tools/make_survey_point_fixtures.py --big 5000000 <out.laz>`; it is a measurement, run by hand.
//
// The project folder is made in the Origin Private File System, as web-structures.test.mjs does: the
// synthetic web example, its DEM, and the survey fixtures of examples/survey-points.
import { after, afterEach, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { launch, pick } from "./browser.mjs";
import { item, press } from "./menu.mjs";
import { serve } from "./web-server.mjs";

const UNSKIP = !!process.env.OWD_UNSKIP_583;
const until583 = (piece) => (UNSKIP ? false : `until #583: ${piece} (spec 0035)`);
const BIG = process.env.OWD_SURVEY_BIG;

const here = import.meta.dirname;
const WEB = path.resolve(here, "../../examples/web");
const SURVEY = path.resolve(here, "../../examples/survey-points");
const DIST = path.resolve(here, "../dist-web-test");
const EXPECTED = JSON.parse(fs.readFileSync(path.join(SURVEY, "expected.json"), "utf8"));
const FOLDER = "zz-survey-points-project";
const LAZ = "survey/soundings.laz";
const SHOTS = process.env.OWD_WEB_SHOTS;

/** WGS84 / UTM north to longitude and latitude (Snyder's series): millimetres near the central meridian. */
function utmToLonLat(e, n, zone) {
  const a = 6378137, f = 1 / 298.257223563, k0 = 0.9996;
  const e2 = f * (2 - f), ep2 = e2 / (1 - e2);
  const x = e - 500000, mu = n / k0 / (a * (1 - e2 / 4 - (3 * e2 ** 2) / 64 - (5 * e2 ** 3) / 256));
  const e1 = (1 - Math.sqrt(1 - e2)) / (1 + Math.sqrt(1 - e2));
  const p = mu + ((3 * e1) / 2 - (27 * e1 ** 3) / 32) * Math.sin(2 * mu) + ((21 * e1 ** 2) / 16 - (55 * e1 ** 4) / 32) * Math.sin(4 * mu) + ((151 * e1 ** 3) / 96) * Math.sin(6 * mu) + ((1097 * e1 ** 4) / 512) * Math.sin(8 * mu);
  const C = ep2 * Math.cos(p) ** 2, T = Math.tan(p) ** 2, s2 = 1 - e2 * Math.sin(p) ** 2;
  const N = a / Math.sqrt(s2), R = (a * (1 - e2)) / s2 ** 1.5, D = x / (N * k0);
  const lat = p - ((N * Math.tan(p)) / R) * (D ** 2 / 2 - ((5 + 3 * T + 10 * C - 4 * C ** 2 - 9 * ep2) * D ** 4) / 24 + ((61 + 90 * T + 298 * C + 45 * T ** 2 - 252 * ep2 - 3 * C ** 2) * D ** 6) / 720);
  const lon = (D - ((1 + 2 * T + C) * D ** 3) / 6 + ((5 - 2 * C + 28 * T - 3 * C ** 2 + 8 * ep2 + 24 * T ** 2) * D ** 5) / 120) / Math.cos(p);
  return [(zone - 1) * 6 - 177 + (lon * 180) / Math.PI, (lat * 180) / Math.PI];
}

/** The web example's design naming the LAZ fixture, as `owd survey-points add` would write it (spec 0035, section 3). */
function designWithPoints() {
  const d = JSON.parse(fs.readFileSync(path.join(WEB, "river-example.owd"), "utf8"));
  const total = EXPECTED.measured + EXPECTED.interpolated;
  d.inputs.survey_points = {
    files: [
      {
        path: `../${LAZ}`,
        sha256: EXPECTED.sha256["soundings.laz"],
        format: "laz",
        crs: "EPSG:32630",
        crs_from: "file",
        kind_rule: "synthetic",
        kind_from: "auto",
        level_shift_m: 0,
        points: total,
        measured: EXPECTED.measured,
        interpolated: EXPECTED.interpolated,
        not_stated: 0,
      },
    ],
  };
  return JSON.stringify(d, null, 2);
}
const b64 = (p) => ({ base64: fs.readFileSync(p).toString("base64") });
const projectFiles = () => ({
  "owd-project.json": JSON.stringify({ owd_project: 1, title: "Survey points", design: "design/reach.owd", dem: "terrain/river-dem.tif", inputs: {} }, null, 2),
  "design/reach.owd": designWithPoints(),
  "terrain/river-dem.tif": b64(path.join(WEB, "river-dem.tif")),
  [LAZ]: b64(path.join(SURVEY, "soundings.laz")),
});

let origin, server;
const sessions = [];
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

async function start() {
  const b = await launch();
  sessions.push(b);
  await b.url(`${origin}/owd/app`);
  await until(b, "the app", async () => (await exists(b, "file-label")) && (await exists(b, "web-label")));
  await until(b, "the map", () => b.execute(() => !!window.__owdMap));
  return b;
}
const until = (b, what, check, timeout = 60000) => b.waitUntil(check, { timeout, interval: 150, timeoutMsg: `timed out waiting for: ${what}` });
const tid = (b, id) => b.$(`[data-testid="${id}"]`);
const text = async (b, id) => (await tid(b, id)).getText();
const exists = async (b, id) => (await tid(b, id)).isExisting();
const snapshot = (b) => b.execute(async () => await window.__owdPlatform.call("snapshot"));
/** The survey layer's test hook (spec 0035, section 5.5): what is loaded, drawn, and read. */
const layer = (b) =>
  b.execute(() => {
    const el = document.querySelector('[data-testid="map-survey-points"]');
    if (!el) return null;
    const d = el.dataset;
    return { loaded: Number(d.loaded), drawn: Number(d.drawn), kinds: d.kinds, reads: Number(d.reads), budget: Number(d.budget), memory: Number(d.memory) };
  });
const box = (b, id) =>
  b.execute((i) => {
    const c = document.querySelector(`[data-testid="layer-${i}"]`);
    return c ? { checked: c.checked, disabled: c.disabled, row: c.closest("label").textContent.replace(/\s+/g, " ").trim() } : null;
  }, id);

/** Make the folder in the Origin Private File System, and have the folder dialog answer with it. */
async function folder(b, files) {
  await b.execute(
    async (name, files) => {
      const root = await navigator.storage.getDirectory();
      await root.removeEntry(name, { recursive: true }).catch(() => {});
      const dir = await root.getDirectoryHandle(name, { create: true });
      for (const [p, data] of Object.entries(files)) {
        const names = p.split("/");
        const file = names.pop();
        let at = dir;
        for (const n of names) at = await at.getDirectoryHandle(n, { create: true });
        const w = await (await at.getFileHandle(file, { create: true })).createWritable();
        await w.write(typeof data === "string" ? data : Uint8Array.from(atob(data.base64), (c) => c.charCodeAt(0)));
        await w.close();
      }
      window.showDirectoryPicker = async () => dir;
    },
    FOLDER,
    files,
  );
}
async function openProject(b) {
  await press(b, "open-project");
  await until(b, "the project's design", async () => (await text(b, "file-label")).includes("reach.owd"));
  await until(b, "the survey points loaded", async () => (await layer(b))?.loaded === EXPECTED.measured + EXPECTED.interpolated, 120000);
}
/** Centre the map on a UTM 30N point at a zoom. */
const centreOn = (b, e, n, zoom) =>
  b.execute((c, z) => new Promise((done) => {
    window.__owdMap.once("idle", done);
    window.__owdMap.jumpTo({ center: c, zoom: z, pitch: 0, bearing: 0 });
  }), utmToLonLat(e, n, 30), zoom);

describe("the survey points layer in the web app (spec 0035)", () => {
  it("9. loads from the project folder: the step 1 row, three sub-ticks, the legend; a sub-tick hides its kind with nothing read again; a click reads the point", { skip: until583("P6 and P7") }, async () => {
    const b = await start();
    await folder(b, projectFiles());
    await openProject(b);
    assert.equal(await (await item(b, "data-survey_points")).getText(), "4,951 points: 2,047 measured, 2,904 interpolated");
    // The design holds the reference only.
    const doc = JSON.stringify((await snapshot(b)).document);
    assert.ok(doc.includes('"kind_rule":"synthetic"'));
    assert.equal(doc.includes(String(EXPECTED.probes[0].northing)), false, "no point in the design");

    // The Layers list.
    await (await tid(b, "layers-button")).click();
    assert.deepEqual(await box(b, "survey-points"), { checked: true, disabled: false, row: "Survey points" });
    assert.deepEqual(await box(b, "survey-points-measured"), { checked: true, disabled: false, row: "Measured" });
    assert.deepEqual(await box(b, "survey-points-interpolated"), { checked: true, disabled: false, row: "Interpolated" });
    const none = await box(b, "survey-points-not-stated");
    assert.equal(none.disabled, true, "no point of no stated kind");
    assert.match(none.row, /none in this file/);

    // Drawn, both kinds; untick Interpolated: fewer drawn, nothing read again.
    await centreOn(b, 500940, 600000, 15);
    await until(b, "points drawn", async () => (await layer(b)).drawn > 0 && (await layer(b)).kinds === "measured interpolated");
    const before = await layer(b);
    await (await tid(b, "layer-survey-points-interpolated")).click();
    await until(b, "interpolated hidden", async () => (await layer(b)).kinds === "measured");
    const after = await layer(b);
    assert.ok(after.drawn < before.drawn, `${after.drawn} < ${before.drawn}`);
    assert.equal(after.reads, before.reads, "a sub-tick reads nothing again");
    await (await tid(b, "layer-survey-points-interpolated")).click();
    await until(b, "interpolated back", async () => (await layer(b)).kinds === "measured interpolated");

    // The legend: the ramp and one entry per kind drawn.
    await (await tid(b, "legend-button")).click();
    await until(b, "the legend", () => exists(b, "map-legend"));
    assert.equal(await text(b, "legend-survey-points-level"), "Survey points: bed level");
    assert.ok(await exists(b, "legend-survey-points-measured"));
    assert.ok(await exists(b, "legend-survey-points-interpolated"));
    assert.equal(await exists(b, "legend-survey-points-not-stated"), false);
    await (await tid(b, "map-legend-close")).click();

    // A click on the probe point, at a zoom where the points are well apart.
    const p = EXPECTED.probes[0];
    await centreOn(b, p.easting, p.northing, 19);
    await (await b.$("canvas.maplibregl-canvas")).click();
    await until(b, "the point card", () => exists(b, "survey-point-card"));
    const card = await text(b, "survey-point-card");
    for (const line of ["Survey point, measured", "Level −1.740 m", "E 500936.700, N 599816.805 (EPSG:32630)", "From soundings.laz; kind from the Synthetic flag (automatic)"]) {
      assert.ok(card.includes(line), `the card says "${line}": ${card}`);
    }
    if (SHOTS) await b.saveScreenshot(path.join(SHOTS, "survey-points-card.png"));
  });

  it("10. the cross-section shows the points in its band with the fit; the long section shows them by chainage", { skip: until583("P9") }, async () => {
    const b = await start();
    await folder(b, projectFiles());
    await openProject(b);
    await press(b, "section-toggle");
    await until(b, "the cross-section", () => exists(b, "cs-chainage"), 120000);
    // Rows of points are 6.25 m apart along the river: a band of ±4 m always holds some.
    const band = await tid(b, "cs-survey-band");
    await band.setValue("4");
    await until(b, "points in the section", async () => Number(await (await tid(b, "cs-survey-points")).getAttribute("data-count")) > 0);
    const pts = await b.execute(() => [...document.querySelectorAll('[data-testid="cs-survey-point"]')].map((c) => ({ kind: c.dataset.kind, distance: Number(c.dataset.distance) })));
    assert.ok(pts.length > 0);
    for (const q of pts) {
      assert.ok(Math.abs(q.distance) <= 4 + 1e-9, `within the band: ${q.distance}`);
      assert.ok(q.kind === "measured" || q.kind === "interpolated");
    }
    await press(b, "profile-toggle");
    await until(b, "the long section", async () => Number(await (await tid(b, "long-section")).getAttribute("data-survey-points")) > 100, 120000);
    // The long section's fit: the fixtures' known answers (DEM minus measured 0, minus interpolated -0.50 m).
    const fit = await text(b, "ls-survey-fit");
    assert.match(fit, /DEM minus measured: mean [+−]0\.0[01] m/);
    assert.match(fit, /DEM minus interpolated: mean −0\.(49|50|51) m/);
    if (SHOTS) await b.saveScreenshot(path.join(SHOTS, "survey-points-sections.png"));
  });

  it("11. adds points through step 1 from a text file with a stated CRS, and no request but the app's own files while it loads", { skip: until583("P6") }, async () => {
    const b = await start();
    await press(b, "open-example");
    await until(b, "the example", async () => (await text(b, "file-label")).includes(".owd"));
    // Watch the page's requests from here on: none may carry a body, and none may go elsewhere.
    await b.execute(() => {
      window.__sent = [];
      const f = window.fetch;
      window.fetch = (u, o) => (window.__sent.push({ url: String(u?.url ?? u), body: !!o?.body }), f(u, o));
      const send = XMLHttpRequest.prototype.send;
      XMLHttpRequest.prototype.send = function (body) {
        window.__sent.push({ url: "xhr", body: body != null });
        return send.call(this, body);
      };
      navigator.sendBeacon = () => (window.__sent.push({ url: "beacon", body: true }), false);
      window.__resources = performance.getEntriesByType("resource").length;
    });
    await pick(b, tid(b, "survey-points-add"), path.join(SURVEY, "soundings.csv"));
    await until(b, "the load card", () => exists(b, "survey-points-card"));
    assert.match(await text(b, "survey-points-card"), /no CRS in the file/i);
    await (await tid(b, "survey-crs")).setValue("EPSG:32630");
    await until(b, "the summary", async () => (await text(b, "survey-load-summary")).includes("4,951 points: 2,047 measured, 2,904 interpolated"));
    await (await tid(b, "survey-load-ok")).click();
    await until(b, "the step 1 row", async () => (await (await item(b, "data-survey_points")).getText()) === "4,951 points: 2,047 measured, 2,904 interpolated");
    const rec = (await snapshot(b)).document.inputs.survey_points.files[0];
    assert.deepEqual([rec.path, rec.format, rec.crs, rec.crs_from, rec.kind_rule], ["soundings.csv", "text", "EPSG:32630", "stated", "column"]);
    const sent = await b.execute(() => ({
      sent: window.__sent,
      foreign: performance.getEntriesByType("resource").slice(window.__resources).map((r) => r.name).filter((u) => !u.startsWith(location.origin) && !u.startsWith("blob:") && !u.startsWith("data:")),
    }));
    assert.deepEqual(sent.sent.filter((s) => s.body), [], "no request carried a body");
    assert.deepEqual(sent.foreign, [], "no request left the app's own origin");
  });

  it("12. thinning: at the widest zoom no more than the budget is drawn, and zooming in draws more of the points in view", { skip: until583("P7") }, async () => {
    const b = await start();
    await folder(b, projectFiles());
    await openProject(b);
    await centreOn(b, 500940, 600000, 12);
    await until(b, "points drawn", async () => (await layer(b)).drawn > 0);
    const wide = await layer(b);
    assert.ok(wide.budget > 0 && wide.drawn <= wide.budget, `${wide.drawn} within the budget ${wide.budget}`);
    // At zoom 12 a 128 x 128 grid over the layer is about 14 m a cell: not every point is drawn.
    assert.ok(wide.drawn < wide.loaded, `thinned: ${wide.drawn} of ${wide.loaded}`);
    await centreOn(b, 500940, 600000, 17);
    await until(b, "more drawn near", async () => (await layer(b)).drawn > 0);
    const near = await layer(b);
    // Zoomed in, every point in view is drawn: the view holds fewer points, but none is left out.
    const inView = await b.execute(() => Number(document.querySelector('[data-testid="map-survey-points"]').dataset.inView));
    assert.equal(near.drawn, inView, "every point in view is drawn when the budget allows");
    assert.equal(near.reads, wide.reads, "zooming reads no file again");
  });

  it("13. by hand: 5 000 000 points within the budgets of section 4.4", { skip: until583("P10") || (BIG ? false : "set OWD_SURVEY_BIG to a large LAZ") }, async () => {
    const b = await start();
    await press(b, "open-example");
    await until(b, "the example", async () => (await text(b, "file-label")).includes(".owd"));
    const t0 = Date.now();
    await pick(b, tid(b, "survey-points-add"), path.resolve(BIG));
    await until(b, "the load card", () => exists(b, "survey-points-card"), 120000);
    await (await tid(b, "survey-load-ok")).click();
    await until(b, "points drawn", async () => (await layer(b))?.drawn > 0, 300000);
    const seconds = (Date.now() - t0) / 1000;
    const l = await layer(b);
    console.log(`survey points: ${l.loaded} points, first drawn after ${seconds.toFixed(1)} s, points worker memory ${(l.memory / 1e6).toFixed(0)} MB, ${l.drawn} drawn`);
    assert.ok(l.loaded >= 4_900_000);
    assert.ok(seconds <= 15, `first points within 15 s: ${seconds.toFixed(1)} s`);
    assert.ok(l.memory <= 300e6, `points worker memory within 300 MB: ${(l.memory / 1e6).toFixed(0)} MB`);
    assert.ok(l.drawn <= l.budget);
  });
});
