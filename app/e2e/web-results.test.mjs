// The results panel and the design summary (spec 0023): the built web app in headless Chrome, served like
// the live site. Run by e2e/run-web.sh. Each test is one acceptance check of the spec, named by its
// number. The data is the synthetic web example.
import { after, afterEach, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { launch, pick } from "./browser.mjs";
import { serve } from "./web-server.mjs";
import { applySettings, item, press } from "./menu.mjs";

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
const rect = (b, sel) => b.execute((s) => JSON.parse(JSON.stringify(document.querySelector(s).getBoundingClientRect())), sel);
const session = (b, command, args) => b.execute(async (c, a) => window.__owdPlatform.call(c, a), command, args ?? {});
const pageDoc = async (b) => (await session(b, "snapshot")).document;
/** Each step's status word, steps 1 to 7 with 4b between 4 and 5 (spec 0034). */
const statuses = (b) => b.execute(() => [...document.querySelectorAll("[data-testid=steps-panel] [data-step]")].map((s) => s.querySelector("[data-step-status]").textContent.trim()));
const openExample = async (b) => {
  await press(b, "open-example");
  await until(b, "the example", async () => (await text(b, "file-label")).includes("river-example.owd"));
};
const openFile = async (b, file) => {
  await pick(b, () => press(b, "open"), file);
  await until(b, "the design", async () => (await text(b, "file-label")).includes(path.basename(file)));
};
/** The tab the results panel shows. */
const activeTab = (b) => b.execute(() => document.querySelector("[data-testid=results-panel] [role=tab][aria-selected=true]")?.getAttribute("data-tab") ?? null);
const tab = async (b, id) => {
  await (await tid(b, `results-tab-${id}`)).click();
  await until(b, `the ${id} tab`, async () => (await activeTab(b)) === id);
};
/** The summary as shown: each group's state and its numbers by key, in the order shown. */
const summary = async (b) =>
  Object.fromEntries(
    await b.execute(() =>
      [...document.querySelectorAll("[data-testid=results-panel] [data-group]")].map((g) => [
        g.getAttribute("data-group"),
        {
          stale: g.getAttribute("data-stale") === "true",
          staleWord: g.querySelector("[data-testid=group-stale]")?.textContent.trim() ?? null,
          greyed: g.querySelector("[data-testid=group-stale]") ? getComputedStyle(g.querySelector("[data-item]")).opacity : null,
          items: Object.fromEntries([...g.querySelectorAll("[data-item]")].map((i) => [i.getAttribute("data-item"), { value: i.getAttribute("data-value"), why: i.getAttribute("data-why") }])),
        },
      ]),
    ),
  );
/** The map's centre, [lon, lat]. */
const centre = (b) => b.execute(() => window.__owdMap.getCenter().toArray());
const inBox = (p, line, pad = 0.0005) => {
  const lons = line.map((q) => q[0]);
  const lats = line.map((q) => q[1]);
  return p[0] >= Math.min(...lons) - pad && p[0] <= Math.max(...lons) + pad && p[1] >= Math.min(...lats) - pad && p[1] <= Math.max(...lats) + pad;
};

/** An omega meander (the shape the Rust tests use): a straight, a turn, a turn back twice as long, a turn,
 * a straight; `r` the radius of each turn in metres. Points every metre or so, from (x0, y0) heading east. */
function omega(r, turnDeg, approach, x0, y0) {
  const out = [[x0, y0]];
  let [x, y, th] = [x0, y0, 0];
  const go = (k, len) => {
    const m = Math.max(Math.ceil(len), 1);
    const step = len / m;
    for (let i = 0; i < m; i++) {
      if (k === 0) [x, y] = [x + step * Math.cos(th), y + step * Math.sin(th)];
      else {
        const t = th + k * step;
        [x, y] = [x + (Math.sin(t) - Math.sin(th)) / k, y - (Math.cos(t) - Math.cos(th)) / k];
        th = t;
      }
      out.push([x, y]);
    }
  };
  const turn = (turnDeg * Math.PI) / 180;
  go(0, approach);
  go(-1 / r, turn * r);
  go(1 / r, 2 * turn * r);
  go(-1 / r, turn * r);
  go(0, approach);
  return out.filter((_, i) => i % 5 === 0 || i === out.length - 1);
}
/** A copy of the example on a synthetic meander with a neck, and no DEM: river-following lists cut-throughs. */
function meander() {
  const doc = JSON.parse(fs.readFileSync(path.join(FIXTURES, "river-example.owd"), "utf8"));
  // A format 0.6 file (spec 0033): the stages are the active option's.
  const { stages } = doc.options.find((o) => o.id === doc.active_option);
  const centre = omega(320, 115, 1500, 499000, 600000);
  const half = 30;
  const normal = (i) => {
    const [a, b] = [centre[Math.max(i - 1, 0)], centre[Math.min(i + 1, centre.length - 1)]];
    const d = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
    return [-(b[1] - a[1]) / d, (b[0] - a[0]) / d];
  };
  const left = centre.map((p, i) => [p[0] + half * normal(i)[0], p[1] + half * normal(i)[1]]);
  const right = centre.map((p, i) => [p[0] - half * normal(i)[0], p[1] - half * normal(i)[1]]);
  let length = 0;
  for (let i = 1; i < centre.length; i++) length += Math.hypot(centre[i][0] - centre[i - 1][0], centre[i][1] - centre[i - 1][1]);
  doc.project.title = "Synthetic river: a meander";
  doc.inputs.centreline = { type: "LineString", coordinates: centre };
  doc.inputs.river_polygon = { type: "Polygon", coordinates: [[...left, ...right.reverse(), left[0]]] };
  doc.inputs.dem = null;
  doc.inputs.water_level = { points: [[0, 0], [length, 0]] };
  delete doc.provenance.dem;
  const empty = { settings: null, results: null, depends_on: null, engine_version: null };
  for (const stage of ["alignment", "optimise", "volumes"]) stages[stage] = { ...empty };
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-results-"));
  const file = path.join(dir, "meander.owd");
  fs.writeFileSync(file, JSON.stringify(doc, null, 2));
  return file;
}

/** A copy of the example whose inputs carry two notices (synthetic words). */
function withNotices() {
  const doc = JSON.parse(fs.readFileSync(path.join(FIXTURES, "river-example.owd"), "utf8"));
  doc.provenance.centreline = { source: "synthetic", date: "2026-11-27", notice: "Synthetic centreline: low-confidence banks near the bend", mark: "default" };
  doc.provenance.dem = { source: "synthetic", date: "2026-11-27", notice: "Synthetic DEM: it does not cover the whole river", mark: "default" };
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-results-"));
  fs.copyFileSync(path.join(FIXTURES, "river-dem.tif"), path.join(dir, "river-dem.tif"));
  const file = path.join(dir, "notices.owd");
  fs.writeFileSync(file, JSON.stringify(doc, null, 2));
  return file;
}

/** A copy of the example with no weir sites (spec 0029): the weir search has nothing to search. The
 * sites are cut from the text, so every other byte stays and steps 1 to 3 stay up to date. */
function noSites() {
  const text = fs.readFileSync(path.join(FIXTURES, "river-example.owd"), "utf8");
  // A format 0.6 file (spec 0033): the sites are the one option's only input.
  const cut = text.replace(/\n {8}"weir_sites": \[[^\]]*\n {8}\]\n {6}/, "");
  assert.notEqual(cut, text, "the example has weir sites to cut");
  assert.deepEqual(JSON.parse(cut).options[0].inputs, {});
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-results-"));
  const file = path.join(dir, "no-sites.owd");
  fs.writeFileSync(file, cut);
  return file;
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

const TAB_NAMES = ["Summary", "Options", "Weirs and pools", "Stretches", "Windows", "Cut-throughs", "Checks", "Structures"];
/** The result tables that were in the steps, and the drawer, by their test ids. */
const MOVED = ["flood-pools", "pools-table", "windows", "rf-cuts", "rf-forced", "rf-bends", "stretch-table", "checks-list"];
const GROUPS = ["verdict", "line", "cut", "weirs", "land", "stretches", "limits"];

describe("OWD web: the results panel (spec 0023)", () => {
  it("0023-1, 0023-2, 0023-5 and 0023-3: run all steps of the example: Summary opens with every group filled and today's numbers; a pool row flies the map there; a new vessel greys five groups", async () => {
    const b = await start({ gl: true });
    await openExample(b);
    // A flood cost, so step 4 counts the flooded land; then run step 4, and Run for what follows.
    await applySettings(b, "step-4-gear", { "flood-cost": "3000" });
    await (await item(b, "run-optimise")).click();
    await until(b, "step 4 up to date", async () => (await statuses(b))[3] === "up to date", 540000);
    if ((await text(b, "run-button")) === "Run") await (await tid(b, "run-button")).click();
    // Steps 2 to 6; step 4b is off, so it is not among them.
    await until(b, "steps 2 to 6 up to date", async () => (await statuses(b)).filter((_, i) => i >= 1 && i <= 6 && i !== 4).every((s) => s === "up to date"), 540000);

    // 0023-1: the panel shows its seven tabs in order, open on Summary, every group filled.
    await until(b, "the results panel", async () => shown(b, "results-panel"));
    assert.deepEqual(await b.execute(() => [...document.querySelectorAll("[data-testid=results-panel] [role=tab]")].map((t) => t.getAttribute("data-name"))), TAB_NAMES);
    assert.equal(await activeTab(b), "summary");
    const panel = await rect(b, "[data-testid=results-panel]");
    const map = await rect(b, "[data-testid=map-area]");
    assert.ok(Math.abs(panel.bottom - map.bottom) <= 2, `along the bottom of the map: ${panel.bottom} vs ${map.bottom}`);
    assert.ok(panel.height > map.height * 0.25 && panel.height < map.height * 0.42, `about a third of its height: ${panel.height} of ${map.height}`);
    let sum;
    await until(b, "every group filled", async () => {
      sum = await summary(b);
      return GROUPS.every((g) => sum[g]) && Object.values(sum).every((g) => Object.values(g.items).every((i) => i.value !== null || !/^Run step/.test(i.why ?? "")));
    });
    assert.deepEqual(Object.keys(sum), GROUPS);
    for (const g of GROUPS) assert.equal(sum[g].stale, false, `${g} is up to date`);
    for (const key of ["verdict", "vessel", "rule-set", "length", "least-radius", "dredge", "dry-cut", "tallest-face", "weirs", "total-lift", "pools", "land-flooded", "widenings", "deepenings", "bend-cuts"]) {
      const found = Object.values(sum).find((g) => key in g.items)?.items[key];
      assert.ok(found?.value, `${key} has a number: ${JSON.stringify(found)}`);
    }

    // 0023-2: each number equals the same number elsewhere in today's app.
    const card = await b.execute(() => Object.fromEntries([...document.querySelectorAll("[data-testid=option-row] [data-col]")].map((c) => [c.getAttribute("data-col"), c.textContent.trim()])));
    const doc = await pageDoc(b);
    const at = (g, k) => sum[g].items[k].value;
    assert.equal(at("cut", "dredge"), `${card.dredge} m³`);
    assert.equal(at("cut", "dry-cut"), `${card["dry-cut"]} m³`);
    assert.equal(at("cut", "tallest-face"), `${card["tallest-face"]} m`);
    assert.equal(at("line", "least-radius"), `${card["min-radius"]} m`);
    assert.equal(at("verdict", "verdict"), doc.stages.volumes.results.screening.verdict.replace(/-/g, " "));
    const line = (await session(b, "map_geometry")).options[0];
    assert.equal(at("line", "length"), `${Math.round(line.length_m).toLocaleString("en")} m`);
    const flood = doc.stages.optimise.results.cascade.flood;
    assert.equal(at("land", "land-flooded"), `${flood.flooded_ha.toFixed(1)} ha`);
    const structures = await session(b, "map_structures");
    assert.equal(at("weirs", "weirs"), String(structures.weirs.length));
    assert.equal(at("weirs", "pools"), String(structures.pools.length));
    assert.equal(at("weirs", "total-lift"), `${structures.weirs.reduce((a, w) => a + w.lift_m, 0).toFixed(2)} m`);
    const stretches = doc.stages.volumes.results.screening.constraint_stretches;
    for (const [key, kind] of [["widenings", "width"], ["deepenings", "depth"], ["bend-cuts", "radius"]]) assert.equal(at("stretches", key), String(stretches.filter((c) => c.kind === kind).length), key);
    // The Checks tab lists every check of the design line, as the session gives them.
    const checks = (await session(b, "option_table")).checks;
    await tab(b, "checks");
    assert.equal((await b.$$("[data-testid=results-panel] [data-testid=check]")).length, checks.length);
    // The Weirs and pools tab: the totals above the table, one row per pool.
    await tab(b, "pools");
    assert.match(await text(b, "flood-total"), new RegExp(`^Flooded land: ${flood.flooded_ha.toFixed(1)} ha outside the river`));
    const rows = await b.$$("[data-testid=pool-row]");
    assert.equal(rows.length, structures.pools.length);
    assert.ok(rows.length >= 2, "the example has weirs and pools");

    // 0023-5: with the profile open, click a pool row: the map flies to the pool and marks it, and the station moves there.
    await press(b, "profile-toggle");
    await until(b, "the profile", async () => shown(b, "profile-panel"));
    const pool = structures.pools[1];
    await (await b.$(`[data-testid=pool-row][data-pool="${pool.number}"]`)).click();
    await until(b, "the map at the pool", async () => (await (await tid(b, "plan-map")).getAttribute("data-focus")) === `pool:${pool.number}`);
    assert.ok(inBox(await centre(b), pool.line), `the map is centred on pool ${pool.number}: ${await centre(b)}`);
    const mark = await b.execute(async () => (await window.__owdMap.getSource("focus").getData()).features.map((f) => f.geometry.coordinates));
    assert.equal(mark.length, 1, "the pool is marked");
    assert.ok(mark[0].every((p) => inBox(p, pool.line, 0.001)), "the mark lies on the pool");
    await until(b, "the station at the pool", async () => {
      const p = await b.execute(() => document.querySelector("[data-testid=station-marker]")?.dataset.position);
      return !!p && inBox(p.split(",").map(Number), pool.line, 0.001);
    });

    // 0023-3: change the vessel: Line, Cut, Weirs, Land and Stretches show greyed "out of date".
    await tab(b, "summary");
    const before = doc.stages.sizing.settings.vessel_standard_id;
    await item(b, "step-vessel");
    const other = await b.execute((v) => [...document.querySelectorAll("[data-testid=step-vessel] option")].map((o) => o.value).find((x) => x && x !== v && !x.startsWith("__")), before);
    await b.execute((v) => {
      const s = document.querySelector("[data-testid=step-vessel]");
      s.value = v;
      s.dispatchEvent(new Event("change", { bubbles: true }));
    }, other);
    await until(b, "the new vessel sized", async () => (await pageDoc(b)).stages.sizing.settings.vessel_standard_id === other);
    await until(b, "five groups out of date", async () => {
      sum = await summary(b);
      return ["line", "cut", "weirs", "land", "stretches"].every((g) => sum[g].stale);
    });
    for (const g of ["line", "cut", "weirs", "land", "stretches"]) {
      assert.equal(sum[g].staleWord, "out of date", `${g} says so`);
      assert.ok(Number(sum[g].greyed) < 1, `${g} is greyed: opacity ${sum[g].greyed}`);
    }
  });

  it("0023-4: before step 4 has run, Weirs and pools is greyed and says why", async () => {
    const b = await start();
    await openExample(b);
    assert.equal((await pageDoc(b)).stages.optimise.results, null, "the example has not run step 4");
    await until(b, "the results panel", async () => shown(b, "results-panel"));
    const t = await tid(b, "results-tab-pools");
    assert.equal(await t.getAttribute("data-empty"), "true");
    assert.ok(Number(await b.execute(() => getComputedStyle(document.querySelector("[data-testid=results-tab-pools]")).opacity)) < 1, "the tab is greyed");
    await tab(b, "pools");
    assert.equal(await text(b, "results-why-pools"), "Run step 4 to place the weirs and their pools.");
    // Options stays greyed until options are built (spec 0028).
    assert.equal(await (await tid(b, "results-tab-options")).getAttribute("data-empty"), "true");
    await tab(b, "options");
    assert.match(await text(b, "results-why-options"), /Design options come later/);
  });

  it("0029: a flood cost with no weir sites: step 4 refuses at once, and the message bar says why", async () => {
    const b = await start();
    await openFile(b, noSites());
    assert.equal((await pageDoc(b)).inputs.weir_sites, undefined, "the copy has no weir sites");
    await pick(b, item(b, "load-dem"), path.join(FIXTURES, "river-dem.tif"));
    await until(b, "steps 1 to 3 up to date", async () => (await statuses(b)).slice(0, 3).every((s) => s === "up to date"));
    await applySettings(b, "step-4-gear", { "flood-cost": "3000" });
    await (await item(b, "run-optimise")).click();
    await until(b, "the reason in the message bar", async () => (await exists(b, "error")) && /weir sites/.test(await text(b, "error")), 30000);
    assert.match(await text(b, "error"), /no weir sites/);
    assert.match(await text(b, "error"), /owd import --weir-sites/);
    // The run is over: step 4 is not running, and has not run.
    assert.notEqual(await (await tid(b, "step-4-status")).getAttribute("data-status"), "running");
    assert.equal((await pageDoc(b)).stages.optimise.results, null);
  });

  it("0023-6: change a cut-through's force choice in the Cut-throughs tab: step 3 goes out of date", async () => {
    const b = await start();
    await openFile(b, meander());
    await item(b, "alignment-method");
    await b.execute(() => {
      const s = document.querySelector("[data-testid=alignment-method]");
      s.value = "river_following";
      s.dispatchEvent(new Event("change", { bubbles: true }));
    });
    await (await item(b, "run-alignment")).click();
    await until(b, "a river-following line", async () => (await pageDoc(b)).stages.alignment.results?.river_following != null, 540000);
    await until(b, "step 3 up to date", async () => (await statuses(b))[2] === "up to date");
    const cuts = (await pageDoc(b)).stages.alignment.results.river_following.cut_throughs;
    assert.ok(cuts.length > 0, "the meander has a cut-through candidate");
    await tab(b, "cuts");
    await until(b, "the cut-through rows", async () => (await b.$$("[data-testid=rf-cut]")).length === cuts.length);
    const choice = cuts[0].accepted ? "off" : "on";
    await b.execute((v) => {
      const s = document.querySelector("[data-testid=results-panel] [data-testid=rf-force]");
      s.value = v;
      s.dispatchEvent(new Event("change", { bubbles: true }));
    }, choice);
    await until(b, "the force stored", async () => (await pageDoc(b)).stages.alignment.settings?.river_following?.cut_force?.[cuts[0].id] === (choice === "on"));
    await until(b, "step 3 out of date", async () => (await statuses(b))[2] === "out of date");
  });

  it("0023-7: minimise shows only the tab row; hide and show from the Panels menu keeps its place and size", async () => {
    const b = await start();
    await openExample(b);
    await until(b, "the results panel", async () => shown(b, "results-panel"));
    // Move it up and make it smaller, as a user would, by its tab row and its corner.
    await b.execute(() => {
      const drag = (el, dx, dy) => {
        const r = el.getBoundingClientRect();
        const fire = (type, x, y) => el.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, pointerId: 1, button: 0, clientX: x, clientY: y }));
        fire("pointerdown", r.right - 4, r.bottom - 4);
        fire("pointermove", r.right - 4 + dx, r.bottom - 4 + dy);
        fire("pointerup", r.right - 4 + dx, r.bottom - 4 + dy);
      };
      drag(document.querySelector("[data-testid=results-grip]"), -200, -60);
      drag(document.querySelector("[data-testid=results-bar-space]"), 0, -120);
    });
    const placed = await rect(b, "[data-testid=results-panel]");
    // Minimise: only the tab row shows.
    await (await tid(b, "results-minimise")).click();
    await until(b, "the panel minimised", async () => (await (await tid(b, "results-panel")).getAttribute("data-minimised")) === "true");
    const bar = await rect(b, "[data-testid=results-tabs]");
    const small = await rect(b, "[data-testid=results-panel]");
    assert.ok(small.height <= bar.height + 4, `only the tab row: ${small.height} vs ${bar.height}`);
    assert.equal(await shown(b, "results-body"), false, "no tab body shows");
    assert.equal(await shown(b, "results-tab-summary"), true, "the tabs show");
    await (await tid(b, "results-minimise")).click();
    await until(b, "the panel back", async () => (await (await tid(b, "results-panel")).getAttribute("data-minimised")) === "false");
    // The Panels menu lists Results after Steps; hide, then show: the same place and size.
    const names = await b.execute(() => [...document.querySelectorAll("[data-testid=panels-menu] + [role=menu] > *")].map((e) => e.getAttribute("data-testid")));
    assert.deepEqual(names.slice(0, 2), ["steps-toggle", "results-toggle"]);
    assert.equal(await (await item(b, "results-toggle")).getAttribute("aria-checked"), "true");
    await press(b, "results-toggle");
    await until(b, "the panel hidden", async () => !(await exists(b, "results-panel")));
    await press(b, "results-toggle");
    await until(b, "the panel shown", async () => shown(b, "results-panel"));
    const back = await rect(b, "[data-testid=results-panel]");
    for (const k of ["x", "y", "width", "height"]) assert.ok(Math.abs(back[k] - placed[k]) <= 2, `${k}: ${back[k]} vs ${placed[k]}`);
    // The hide button on the panel does the same as the menu.
    await (await tid(b, "results-hide")).click();
    await until(b, "the panel hidden", async () => !(await exists(b, "results-panel")));
    assert.equal(await (await item(b, "results-toggle")).getAttribute("aria-checked"), "false");
  });

  it("0023-8: no long table remains in the steps panel, and each step links to its table in the results panel", async () => {
    const b = await start();
    await openExample(b);
    for (const n of [1, 2, 3, 4, "4b", 5, 6, 7]) {
      if (!(await b.execute((k) => !document.querySelector(`[data-testid=step-${k}-body]`).hidden, n))) await (await tid(b, `step-${n}-button`)).click();
      await until(b, `step ${n} open`, async () => b.execute((k) => !document.querySelector(`[data-testid=step-${k}-body]`).hidden, n));
      // The result tables the spec names: pools and flooded land, windows, cut-throughs and bends, stretches, checks.
      // (Step 1's list of inputs and step 2's channel shape and design basis are the step's own inputs and short result.)
      const tables = await b.execute((ids) => ids.filter((id) => document.querySelector(`[data-testid=steps-panel] [data-testid="${id}"]`)), MOVED);
      assert.deepEqual(tables, [], `no result table in step ${n}`);
    }
    // Each table that was in a step: the step's link opens its tab.
    // The windows are step 4b's (spec 0034).
    const links = { 3: [["step-3-link-cuts", "cuts"]], 4: [["step-4-link-pools", "pools"]], "4b": [["step-4b-link-windows", "windows"]], 6: [["step-6-link-checks", "checks"], ["stretches-toggle", "stretches"]] };
    for (const [n, list] of Object.entries(links)) {
      for (const [id, to] of list) {
        await tab(b, "summary");
        await (await item(b, id)).click();
        await until(b, `${id} opens ${to}`, async () => (await activeTab(b)) === to);
      }
    }
    // The stretches drawer is gone: the Stretches tab has its table.
    assert.equal(await exists(b, "stretches-drawer"), false);
    await until(b, "the stretch rows", async () => (await b.$$("[data-testid=results-panel] [data-testid=stretch-row]")).length > 0);
    // A link opens the panel when it is hidden.
    await press(b, "results-toggle");
    await until(b, "the panel hidden", async () => !(await exists(b, "results-panel")));
    await (await item(b, "step-6-link-checks")).click();
    await until(b, "the panel at Checks", async () => (await shown(b, "results-panel")) && (await activeTab(b)) === "checks");
  });

  it("0023-9: a design with data notices lists them under Data and limits; the map's corner has none", async () => {
    const b = await start();
    await openFile(b, withNotices());
    await until(b, "the results panel", async () => shown(b, "results-panel"));
    const notices = (await session(b, "snapshot")).notices;
    assert.ok(notices.length >= 2, `the design has notices: ${notices}`);
    await until(b, "the notices listed", async () => (await b.$$("[data-testid=results-panel] [data-group=limits] [data-item]")).length === notices.length);
    const listed = await b.execute(() => [...document.querySelectorAll("[data-testid=results-panel] [data-group=limits] [data-item]")].map((e) => e.getAttribute("data-value")));
    assert.deepEqual(listed, notices);
    assert.equal(await exists(b, "map-notices"), false, "the map's corner has no notices list");
  });
});
