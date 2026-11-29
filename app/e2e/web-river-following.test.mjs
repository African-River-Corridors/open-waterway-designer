// The river-following line in the web app (OPT-4): choose the method, change its setting, run, and see the
// line and its permitted stretches. The built web app in headless Chrome; run by e2e/run-web.sh. The river is
// the synthetic river of docs/optimisation (written from formulas), with no DEM, so the line is costed on plan
// area and the run takes a second.
import { after, afterEach, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { launch, pick } from "./browser.mjs";
import { applySettings, item, reveal } from "./menu.mjs";
import { serve } from "./web-server.mjs";

const here = import.meta.dirname;
const INPUTS = path.resolve(here, "../../docs/optimisation/example/inputs");
const DIST = path.resolve(here, "../dist-web-test");
const CLI = process.env.OWD_CLI;
assert.ok(CLI, "OWD_CLI must be set (run e2e/run-web.sh)");
const SHOTS = process.env.OWD_WEB_SHOTS;

let origin, server;
const sessions = [];
const dirs = [];
before(async () => {
  ({ server, origin } = await serve(DIST));
});
// Close each test's browser when the test ends, so a file never holds more than one.
afterEach(async () => {
  while (sessions.length) await sessions.pop().deleteSession().catch(() => {});
});
after(async () => {
  for (const b of sessions) await b.deleteSession().catch(() => {});
  server?.close();
  for (const d of dirs) fs.rmSync(d, { recursive: true, force: true });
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
const pageDoc = (b) => b.execute(async () => (await window.__owdPlatform.call("snapshot")).document);
const stageStatus = (b) => b.execute(async () => (await window.__owdPlatform.call("snapshot")).stages.map((s) => `${s.name}:${s.status}`).join(" "));
const owd = (args) => {
  try {
    return execFileSync(CLI, args, { encoding: "utf8", maxBuffer: 1 << 28 });
  } catch (e) {
    if (e.status !== 1) throw e; // exit 1: a check failed; the document is still written
    return e.stdout;
  }
};

/** A sized design of the synthetic river, with no alignment yet and no DEM. */
function sizedDesign() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-river-following-"));
  dirs.push(dir);
  const doc = path.join(dir, "synthetic-river.owd");
  owd(["new", doc, "--title", "Synthetic river", "--date", "2026-11-27"]);
  owd(["import", doc, "--centreline", path.join(INPUTS, "centreline.geojson"), "--polygon", path.join(INPUTS, "river-polygon.geojson"), "--water-level", "0.0", "--water-slope", "-0.001"]);
  owd(["size", doc, "--rule-set", "pianc-wg141", "--set-input", "se_quality=B", "--vessel", "CEMT_IV", "--draught", "2.5"]);
  return doc;
}

/** The active option's run view of a saved format 0.6 design (spec 0033): the shared data with the active option's inputs, stages and fits. */
const activeView = (file) => {
  const o = file.options.find((x) => x.id === file.active_option);
  return { ...file, inputs: { ...file.inputs, ...o.inputs }, stages: { ...(file.stages ?? {}), ...o.stages }, ...(o.fits ? { fits: o.fits } : {}) };
};

/** The same line by the command line, from a copy of `doc` as it stands. */
function nativeLine(doc, args) {
  const copy = doc.replace(/\.owd$/, "-native.owd");
  fs.copyFileSync(doc, copy);
  owd(["align", copy, "--method", "river-following", ...args]);
  return activeView(JSON.parse(fs.readFileSync(copy, "utf8"))).stages.alignment.results;
}

describe("the river-following line in the web app (OPT-4)", () => {
  it("is chosen, its seed tolerance is set and stored, it runs, and the line and its permitted stretches show as the command line gives them", async () => {
    const b = await start();
    const doc = sizedDesign();
    await pick(b, item(b, "open"), doc);
    await until(b, "the design", async () => (await text(b, "file-label")).includes("synthetic-river.owd"));
    await until(b, "sizing fresh", async () => (await stageStatus(b)).startsWith("sizing:fresh alignment:not_run"));

    // Choose the method in step 3 (spec 0021): the next run names it, and there is no record before a run.
    await reveal(b, "alignment-method");
    assert.equal(await exists(b, "rf-summary"), false, "no record before a run");
    await (await b.$('select[aria-label="Alignment method"]')).selectByAttribute("value", "river_following");
    await until(b, "the next run named", async () => (await text(b, "line-next-run")) === "Next run uses: River-following");

    // Its seed tolerance is in step 3's settings window (spec 0022): empty (the default), with its help.
    await (await item(b, "step-3-gear")).click();
    const panel = await b.$('[data-testid="settings-panel"]');
    await panel.waitForDisplayed({ timeout: 10000 });
    const tolerance = await b.$('[data-testid="settings-panel"] [data-testid="rf-tolerance"]');
    assert.equal(await tolerance.getValue(), "");
    assert.match(await panel.getText(), /How far the seed may stand from the river centreline outside the bends tighter than R_min\./);
    // Type it, as a user does, and Apply: the design stores it under the method's settings.
    await tolerance.setValue("8");
    await (await b.$('[data-testid="settings-apply"]')).click();
    await until(b, "the tolerance stored", async () => (await pageDoc(b)).stages.alignment.settings?.river_following?.seed_tolerance_m === 8);

    // Run it.
    await reveal(b, "run-alignment");
    await (await tid(b, "run-alignment")).click();
    await until(b, "alignment fresh", async () => (await stageStatus(b)).startsWith("sizing:fresh alignment:fresh"), 120000);
    assert.equal(await exists(b, "error"), false);
    const line = (await pageDoc(b)).stages.alignment.results;
    assert.equal(line.method, "river_following");
    assert.equal(line.river_following.derived.seed_tolerance_m, 8, "the run used the stored tolerance");
    assert.equal(line.river_following.costed_on, "plan_area");
    assert.equal(line.checks.radius_ok, true);

    // The line is on the map and named on screen.
    await until(b, "the line named", async () => /^Line on screen: River-following line/.test(await text(b, "line-on-screen")));
    const drawn = () =>
      b.execute(() => {
        const data = window.__owdMap.getSource("options").serialize().data;
        return (data?.features ?? []).map((f) => [f.properties.id, f.geometry.type, f.geometry.coordinates.length]);
      });
    await until(b, "the line on the map", async () => (await drawn()).some(([id, type, n]) => id === line.id && type === "LineString" && n > 100)).catch(async (e) => {
      throw new Error(`${e.message}: the map should draw the line ${line.id}; it draws ${JSON.stringify(await drawn())}`);
    });

    // The record shows: the seed, the costing, and one row per forced stretch. No candidate cut-through on
    // this river, so the table of cut-throughs is not shown.
    await until(b, "the record", () => exists(b, "rf-summary"));
    const rf = line.river_following;
    assert.match(await text(b, "rf-summary"), new RegExp(`^Seed: ${rf.seed.arc_count} arcs, ${rf.seed.element_count} elements, largest gap ${rf.seed.gap_m.toFixed(1)} m; costed on plan area \\(no DEM\\)`));
    assert.equal(await exists(b, "rf-cuts"), false);
    assert.equal(rf.cut_throughs.length, 0);

    // The permitted stretches: the window optimiser's reading of the line. Here each is a forced stretch, and
    // each has its row on screen, in order, with its chainage.
    const permitted = line.details.permitted_stretches;
    assert.equal(permitted.length, 5);
    assert.ok(permitted.every((p) => p.kind === "forced" && Math.abs(p.room_m - 15.2) < 1e-9), "forced, with a room of half a bottom width");
    // The forced stretches are in the results panel's Cut-throughs tab (spec 0023): open it to read them.
    await (await tid(b, "results-tab-cuts")).click();
    await until(b, "the forced-stretch rows shown", async () => (await (await b.$('[data-testid="rf-forced-stretch"]')).isDisplayed()));
    const rows = await b.$$('[data-testid="rf-forced-stretch"]');
    assert.equal(rows.length, rf.forced.length);
    const LABEL = { tight_bend: "River tighter than R_min", straight: "Moved to keep a straight", off_river: "Out of the river" };
    for (const [i, f] of rf.forced.entries()) {
      const p = permitted.find((q) => q.id === f.id);
      assert.ok(p, `${f.id} is a permitted stretch`);
      assert.equal(p.from, f.from);
      assert.equal(p.to, f.to);
      // A row of the Cut-throughs tab's table (spec 0023): why, from, to, then the river radius and the distance.
      const cells = await rows[i].$$("td");
      const got = [];
      for (let k = 0; k < 3; k++) got.push(await cells[k].getText());
      assert.deepEqual(got, [LABEL[f.kind], f.from.toFixed(0), f.to.toFixed(0)], `${f.id}: ${got.join(" | ")}`);
    }
    assert.deepEqual(rf.forced.map((f) => f.kind), ["straight", "straight", "tight_bend", "tight_bend", "off_river"]);
    if (SHOTS) await b.saveScreenshot(path.join(SHOTS, "web-river-following.png"));

    // The same line as the command line gives, with the same setting.
    const native = nativeLine(doc, ["--seed-tolerance", "8"]);
    assert.deepEqual(permitted.map((p) => [p.id, p.kind]), native.details.permitted_stretches.map((p) => [p.id, p.kind]));
    for (const [i, p] of permitted.entries()) {
      const q = native.details.permitted_stretches[i];
      assert.ok(Math.abs(p.from - q.from) < 0.01 && Math.abs(p.to - q.to) < 0.01, `${p.id}: ${p.from}-${p.to} against ${q.from}-${q.to}`);
    }

    // Back to the default in the settings window: the field empties, the setting is removed, and the line goes stale.
    await applySettings(b, "step-3-gear", { "rf-tolerance": "" });
    await until(b, "the tolerance removed", async () => (await pageDoc(b)).stages.alignment.settings?.river_following?.seed_tolerance_m == null);
    await until(b, "alignment stale", async () => (await stageStatus(b)).includes("alignment:stale"));
  });
});
