// The steps panel (spec 0021) and the step settings windows (spec 0022): the built web app in headless
// Chrome, served like the live site. Run by e2e/run-web.sh. Each test is one acceptance check of a spec,
// named by its number. The data is the synthetic web example.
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
async function start(options) {
  const b = await launch(options);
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
const pageDoc = (b) => b.execute(async () => (await window.__owdPlatform.call("snapshot")).document);
/** The steps, in order: 4b sits between 4 and 5 (spec 0034). */
const STEP_IDS = ["1", "2", "3", "4", "4b", "5", "6", "7"];
/** Each step's status word, in the order of STEP_IDS. */
const statuses = (b) => b.execute(() => [...document.querySelectorAll("[data-testid=steps-panel] [data-step]")].map((s) => s.querySelector("[data-step-status]").textContent.trim()));
/** The status words of the steps named, from a list `statuses` gave. */
const at = (all, ...steps) => steps.map((n) => all[STEP_IDS.indexOf(String(n))]);
/** The step that is open (its number, or "4b"), or null. */
const openStep = (b) => b.execute(() => {
  const open = [...document.querySelectorAll("[data-testid=steps-panel] [data-step]")].filter((s) => s.querySelector("[data-step-body]") && !s.querySelector("[data-step-body]").hidden);
  const id = (s) => (/^\d+$/.test(s.getAttribute("data-step")) ? Number(s.getAttribute("data-step")) : s.getAttribute("data-step"));
  return open.length === 1 ? id(open[0]) : open.length === 0 ? null : open.map((s) => s.getAttribute("data-step"));
});
const openExample = async (b) => {
  await press(b, "open-example");
  await until(b, "the example", async () => (await text(b, "file-label")).includes("river-example.owd"));
};
const openFile = async (b, file) => {
  await pick(b, item(b, "open"), file);
  await until(b, "the design", async () => (await text(b, "file-label")).includes(path.basename(file)));
};
const loadDem = async (b) => {
  await pick(b, item(b, "load-dem"), path.join(FIXTURES, "river-dem.tif"));
  await until(b, "the DEM", async () => (await text(b, "data-dem")).includes("river-dem.tif"));
};
/** Open a step by its row (a click on an open step's row would close it). */
const step = async (b, n) => {
  if ((await openStep(b)) !== n) await (await tid(b, `step-${n}-button`)).click();
  await until(b, `step ${n} open`, async () => (await openStep(b)) === n);
};
/** Open a step's settings window by its gear. */
const gear = async (b, n) => {
  await step(b, n);
  await (await tid(b, `step-${n}-gear`)).click();
  await until(b, "the settings window", async () => shown(b, "settings-panel"));
};
/** Type into a field of the settings window, replacing what is there. */
const type = async (b, id, value) => {
  const el = await tid(b, id);
  await el.clearValue();
  await el.setValue(value);
};

/** A copy of the example with no design line: the alignment and the volumes never run. */
function noLine() {
  const doc = JSON.parse(fs.readFileSync(path.join(FIXTURES, "river-example.owd"), "utf8"));
  // A format 0.6 file (spec 0033): the stages are the active option's.
  const { stages } = doc.options.find((o) => o.id === doc.active_option);
  const empty = { settings: null, results: null, depends_on: null, engine_version: null };
  stages.alignment = { ...empty };
  stages.optimise = { ...empty };
  stages.volumes = { ...empty };
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-steps-"));
  const file = path.join(dir, "no-line.owd");
  fs.writeFileSync(file, JSON.stringify(doc, null, 2));
  return file;
}

const STEP_NAMES = ["Project and data", "Vessel and channel", "Design line", "Weirs and pools", "Refine the line", "Quantities", "Checks", "Drawings and report"];
/** Every optimise setting of the 0022 table, by its field's test id, and its value in a design that set none. Step 4
 * has no method and no window setting (spec 0034): those are step 4b's. */
const OPTIMISE_FIELDS = {
  "length-weight": "0",
  "land-weight": "0",
  "corridor-limit": false,
  "seams-on-straights": false,
  "free-seams": false,
  "seam-window": "1500",
  "min-straight": "0",
  "weir-straight": "",
  "flood-cost": "0",
  "building-cost": "0",
  "bank-limit": "",
};
/** Every setting of step 4b's window (spec 0034), and its value in a design that set none. */
const REFINE_FIELDS = { "window-length": "1500", "least-gain": "1", polish: true, "polish-max-shift": "", "polish-station": "20" };
/** A coarse weir search with a flood cost, and a coarse window optimiser: the real stages, quick in a browser. */
const COARSE_WEIRS = { n_heading: 16, pitch_m: 20, cell_m: 5, corridor_half_m: 180, rake_half_m: 80, rake_step_m: 5, ds_step_m: 10 };
const COARSE_WINDOWS = { n_heading: 16, pitch_m: 20, cell_m: 5, n_radii: 3, search_rake_step_m: 5, search_ds_m: 15, second_pass: false, polish_spacings_m: [150], polish_station_m: 30, max_expand: 50000, max_states: 200000, window_target_m: 1000, window_min_m: 600, window_max_m: 1500 };
const fieldValue = (b, id) => b.execute((i) => {
  const el = document.querySelector(`[data-testid=settings-panel] [data-testid="${i}"]`);
  return el ? (el.type === "checkbox" ? el.checked : el.value) : undefined;
}, id);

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

describe("OWD web: the steps panel (spec 0021)", () => {
  it("0021-1: the example shows eight steps in the order of work (4b among them), step 1 open", async () => {
    const b = await start();
    await openExample(b);
    await until(b, "the steps panel", async () => shown(b, "steps-panel"));
    const names = await b.execute(() => [...document.querySelectorAll("[data-testid=steps-panel] [data-step]")].map((s) => [s.getAttribute("data-step"), s.querySelector("[data-step-name]").textContent.trim()]));
    assert.deepEqual(names, STEP_NAMES.map((n, i) => [STEP_IDS[i], n]));
    assert.equal(await openStep(b), 1);
    // Each status is one of the four words; step 4b, off by default, says off.
    for (const s of await statuses(b)) assert.match(s, /^(not run|up to date|out of date|running|off)$/);
    assert.equal(at(await statuses(b), "4b")[0], "off");
    // It starts on the left edge of the map, full height, about 340 px wide.
    const panel = await rect(b, "[data-testid=steps-panel]");
    const map = await rect(b, "[data-testid=map-area]");
    assert.ok(Math.abs(panel.x - map.x) <= 2, `on the left edge: ${panel.x} vs ${map.x}`);
    assert.ok(Math.abs(panel.width - 340) <= 20, `about 340 px wide: ${panel.width}`);
    assert.ok(panel.height >= map.height - 4, `full height: ${panel.height} of ${map.height}`);
    // The option picker names the example's one option, with its gear for the run's objective and limits (spec 0028).
    assert.deepEqual(await b.execute(() => [...document.querySelectorAll("[data-testid=option-picker] option")].map((o) => o.textContent.trim())), ["Option 1"]);
    assert.equal(await exists(b, "option-gear"), true);
  });

  it("0021-2: every control of the old left panel is reachable from a step or its settings window", async () => {
    const b = await start();
    await openExample(b);
    // In a step: open the step, and the control shows.
    const inStep = {
      1: ["load-left_bank", "load-right_bank", "load-river_polygon", "load-centreline", "load-dem", "load-buildings", "load-points_of_interest", "load-settlements", "data-dem", "project-crs"],
      2: ["step-vessel"],
      3: ["alignment-method", "run-alignment"],
      4: ["run-optimise"],
      "4b": ["step-4b-switch", "run-refine", "step-4b-link-windows"],
      5: ["run-volumes"],
      6: ["option-row", "stretches-toggle", "step-6-link-checks"],
      7: ["step-sheets"],
    };
    const num = (n) => (n === "4b" ? n : Number(n));
    for (const [n, ids] of Object.entries(inStep)) {
      await step(b, num(n));
      for (const id of ids) assert.equal(await shown(b, id), true, `${id} in step ${n}`);
    }
    // In a settings window: the gear, and the control shows.
    const inWindow = {
      1: ["water-level", "water-fall", "river-mouth", "downstream-point", "terrain-limit"],
      2: ["rule-set-0", "load-rule-set", "vessel-search", "vessel-class", "draught"],
      3: ["use-water", "rf-tolerance"],
      4: Object.keys(OPTIMISE_FIELDS),
      "4b": Object.keys(REFINE_FIELDS),
    };
    for (const [n, ids] of Object.entries(inWindow)) {
      await gear(b, num(n));
      for (const id of ids) assert.equal(await shown(b, id), true, `${id} in the window of step ${n}`);
      await (await tid(b, "settings-cancel")).click();
      await until(b, "the window to close", async () => !(await exists(b, "settings-panel")));
    }
    // The run's objective, limits and target level: the gear beside the option picker (spec 0028).
    await (await tid(b, "option-gear")).click();
    await until(b, "the option's window", async () => shown(b, "settings-panel"));
    for (const id of ["run-objective", "run-limits", "run-target-level"]) assert.equal(await shown(b, id), true, `${id} in the option's window`);
    // Step 5 has no settings yet: no gear.
    await (await tid(b, "settings-cancel")).click();
    await step(b, 5);
    assert.equal(await exists(b, "step-5-gear"), false);
  });

  it("0021-3: open step 4, then step 3: step 4 closes, step 3 opens; nothing is locked", async () => {
    const b = await start();
    await openFile(b, noLine());
    await step(b, 4);
    await step(b, 3);
    assert.equal(await openStep(b), 3);
    const locked = await b.execute(() => [...document.querySelectorAll("[data-testid=steps-panel] [data-step] > [data-step-button]")].filter((x) => x.disabled).length);
    assert.equal(locked, 0, "no step button is disabled");
    // Back again: step 4 opens even with no design line.
    await step(b, 4);
  });

  it("0021-4 and 0021-5: Run in the menu bar runs steps 3, 4 and 5 in order; a vessel change runs step 2 and step 6 by themselves and marks 3 to 5 out of date", async () => {
    const b = await start();
    await openFile(b, path.join(FIXTURES, "river-rolling-circle.owd"));
    await loadDem(b);
    // A new DEM: the line, the weirs and the quantities wait for Run.
    await until(b, "steps 3 to 5 out of date", async () => at(await statuses(b), 3, 4, 5).every((s) => s === "out of date"));
    // Watch each step's status word as it changes.
    await b.execute(() => {
      window.__seen = [];
      const panel = document.querySelector("[data-testid=steps-panel]");
      const note = () => {
        for (const s of panel.querySelectorAll("[data-step]")) {
          const n = s.getAttribute("data-step");
          const w = s.querySelector("[data-step-status]").textContent.trim();
          const last = window.__seen.filter((x) => x[0] === n).pop();
          if (!last || last[1] !== w) window.__seen.push([n, w]);
        }
      };
      note();
      new MutationObserver(note).observe(panel, { subtree: true, childList: true, characterData: true, attributes: true });
    });
    // 0021-5: Run in the menu bar.
    await (await tid(b, "run-button")).click();
    await until(b, "steps 3 to 5 up to date", async () => at(await statuses(b), 3, 4, 5).every((s) => s === "up to date"), 540000);
    const all = await b.execute(() => window.__seen);
    assert.deepEqual(all.filter(([n]) => n === "4b").map(([, w]) => w), ["off"], "step 4b is off: it never runs");
    const seen = all.filter(([n]) => ["3", "4", "5"].includes(n));
    const running = seen.filter(([, w]) => w === "running").map(([n]) => n);
    assert.deepEqual(running, ["3", "4", "5"], `each runs once, in order: ${JSON.stringify(seen)}`);
    for (const n of ["3", "4", "5"]) {
      const mine = seen.filter(([k]) => k === n).map(([, w]) => w);
      assert.deepEqual(mine.slice(-2), ["running", "up to date"], `step ${n}: running then up to date: ${mine}`);
    }
    // 0021-4: change the vessel in step 2.
    await step(b, 2);
    const before = (await pageDoc(b)).stages.sizing.settings.vessel_standard_id;
    const other = await b.execute((v) => [...document.querySelectorAll("[data-testid=step-vessel] option")].map((o) => o.value).find((x) => x && x !== v && !x.startsWith("__")), before);
    await b.execute((v) => {
      const s = document.querySelector("[data-testid=step-vessel]");
      s.value = v;
      s.dispatchEvent(new Event("change", { bubbles: true }));
    }, other);
    await until(b, "the new vessel sized", async () => (await pageDoc(b)).stages.sizing.settings.vessel_standard_id === other);
    await until(b, "steps 3 to 5 out of date", async () => at(await statuses(b), 3, 4, 5).every((s) => s === "out of date"));
    const now = await statuses(b);
    assert.equal(at(now, 2)[0], "up to date", "step 2 ran by itself");
    assert.equal(at(now, 6)[0], "up to date", "step 6 updated by itself");
    assert.equal(await text(b, "run-button"), "Run");
  });

  it("0021-6: drag the panel to the right of the map and reload: it is still on the right", async () => {
    const b = await start();
    await openExample(b);
    await until(b, "the steps panel", async () => shown(b, "steps-panel"));
    await b.execute(() => {
      const bar = document.querySelector("[data-testid=steps-bar]");
      const r = bar.getBoundingClientRect();
      const fire = (type, x, y) => bar.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, pointerId: 1, button: 0, clientX: x, clientY: y }));
      fire("pointerdown", r.x + 60, r.y + 8);
      fire("pointermove", r.x + 60 + window.innerWidth, r.y + 8);
      fire("pointerup", r.x + 60 + window.innerWidth, r.y + 8);
    });
    const map = await rect(b, "[data-testid=map-area]");
    const moved = await rect(b, "[data-testid=steps-panel]");
    assert.ok(Math.abs(moved.right - map.right) <= 2, `against the right edge: ${moved.right} vs ${map.right}`);
    await b.refresh();
    await until(b, "the steps panel again", async () => shown(b, "steps-panel"));
    await until(b, "the panel placed", async () => (await rect(b, "[data-testid=steps-panel]")).width > 0);
    const back = await rect(b, "[data-testid=steps-panel]");
    assert.ok(Math.abs(back.x - moved.x) <= 2 && Math.abs(back.width - moved.width) <= 2, `still on the right: ${back.x} vs ${moved.x}`);
  });

  it("0021-7: minimise gives a strip of eight numbers (4b between 4 and 5) in status colours; click 4 opens the panel at step 4", async () => {
    const b = await start();
    await openExample(b);
    await (await tid(b, "steps-minimise")).click();
    await until(b, "the strip", async () => shown(b, "steps-strip"));
    assert.equal(await exists(b, "steps-panel"), false, "the panel is a strip now");
    const strip = await b.execute(() => [...document.querySelectorAll("[data-testid=steps-strip] [data-strip-step]")].map((e) => [e.textContent.trim(), e.getAttribute("data-status"), getComputedStyle(e).backgroundColor]));
    assert.deepEqual(strip.map(([n]) => n), STEP_IDS);
    for (const [n, status] of strip) assert.match(status, /^(not_run|fresh|stale|running|off)$/, `step ${n} has a status`);
    // A status has its own colour: up to date and not run differ.
    const fresh = strip.find(([, s]) => s === "fresh");
    const notRun = strip.find(([, s]) => s === "not_run");
    assert.ok(fresh && notRun && fresh[2] !== notRun[2], `colours differ by status: ${JSON.stringify(strip)}`);
    await (await tid(b, "strip-step-4")).click();
    await until(b, "the panel back", async () => shown(b, "steps-panel"));
    assert.equal(await openStep(b), 4);
  });

  it("0021-8: hide from the Panels menu: the map fills the window; tick it again: it comes back", async () => {
    const b = await start();
    await openExample(b);
    await until(b, "the steps panel", async () => shown(b, "steps-panel"));
    assert.equal(await (await item(b, "steps-toggle")).getAttribute("aria-checked"), "true");
    const first = await b.execute(() => document.querySelector("[data-testid=panels-menu] + [role=menu] > *")?.getAttribute("data-testid"));
    assert.equal(first, "steps-toggle", "Steps is first in the Panels menu");
    await press(b, "steps-toggle");
    await until(b, "the panel gone", async () => !(await exists(b, "steps-panel")) && !(await exists(b, "steps-strip")));
    const map = await rect(b, "[data-testid=map-area]");
    const width = await b.execute(() => window.innerWidth);
    assert.ok(map.x <= 1 && map.width >= width - 2, `the map fills the window: ${map.x}, ${map.width} of ${width}`);
    await press(b, "steps-toggle");
    await until(b, "the panel back", async () => shown(b, "steps-panel"));
    // The hide button on the panel does the same.
    await (await tid(b, "steps-hide")).click();
    await until(b, "the panel gone", async () => !(await exists(b, "steps-panel")));
    assert.equal(await (await item(b, "steps-toggle")).getAttribute("aria-checked"), "false");
  });

  it("0021-9: with no design line, step 4 says it needs one and its Run is greyed", async () => {
    const b = await start();
    await openFile(b, noLine());
    await step(b, 4);
    assert.equal(await text(b, "step-4-needs"), "Needs a design line: run step 3");
    assert.equal(await (await tid(b, "run-optimise")).getAttribute("disabled"), "true");
  });
});

describe("OWD web: the step settings windows (spec 0022)", () => {
  it("0022-1: step 4's gear opens a window that lists every optimise setting, with today's values", async () => {
    const b = await start();
    await openExample(b);
    await gear(b, 4);
    for (const [id, value] of Object.entries(OPTIMISE_FIELDS)) {
      assert.equal(await fieldValue(b, id), value, `${id} shows today's value`);
      assert.equal(await shown(b, `${id}-help`), true, `${id} has its help line`);
    }
    // The window floats over the map and can be moved.
    assert.equal(await exists(b, "settings-bar"), true);
  });

  it("0022-2: change the cost per metre of line and Cancel: nothing changes, no step goes out of date", async () => {
    const b = await start();
    await openFile(b, path.join(FIXTURES, "river-rolling-circle.owd"));
    const was = await statuses(b);
    await gear(b, 4);
    await type(b, "length-weight", "2.5");
    await until(b, "the held change marked", async () => exists(b, "length-weight-dot"));
    await (await tid(b, "settings-cancel")).click();
    await until(b, "the window to close", async () => !(await exists(b, "settings-panel")));
    assert.equal((await pageDoc(b)).stages.optimise.settings?.length_weight, undefined);
    assert.deepEqual(await statuses(b), was);
    assert.equal(await exists(b, "step-4-gear-dot"), false);
  });

  it("0022-3 and 0022-4: Apply stores the value, steps 4 and 5 go out of date, and dots show; Reset to defaults and Apply clears them", async () => {
    const b = await start();
    await openFile(b, path.join(FIXTURES, "river-rolling-circle.owd"));
    await loadDem(b);
    await until(b, "a step due", async () => (await text(b, "run-button")) === "Run");
    await (await tid(b, "run-button")).click();
    await until(b, "steps 3 to 5 up to date", async () => at(await statuses(b), 3, 4, 5).every((s) => s === "up to date"), 540000);
    await gear(b, 4);
    assert.equal(await exists(b, "length-weight-dot"), false, "no dot at the default");
    await type(b, "length-weight", "2.5");
    await (await tid(b, "settings-apply")).click();
    await until(b, "the value stored", async () => (await pageDoc(b)).stages.optimise.settings?.length_weight === 2.5);
    await until(b, "steps 4 and 5 out of date", async () => at(await statuses(b), 4, 5).every((s) => s === "out of date"));
    assert.equal(await exists(b, "step-4-gear-dot"), true, "the gear shows a dot");
    // The window shows the dot beside the setting.
    if (!(await exists(b, "settings-panel"))) await (await tid(b, "step-4-gear")).click();
    await until(b, "the setting's dot", async () => exists(b, "length-weight-dot"));
    // 0022-4: Reset to defaults, then Apply.
    await (await tid(b, "settings-reset")).click();
    assert.equal(await fieldValue(b, "length-weight"), "0");
    await (await tid(b, "settings-apply")).click();
    await until(b, "the default stored", async () => (await pageDoc(b)).stages.optimise.settings?.length_weight === undefined);
    if (!(await exists(b, "settings-panel"))) await (await tid(b, "step-4-gear")).click();
    await until(b, "the window", async () => exists(b, "settings-panel"));
    const dots = await b.execute(() => document.querySelectorAll("[data-testid=settings-panel] [data-dot]").length);
    assert.equal(dots, 0, "all dots go");
    assert.equal(await exists(b, "step-4-gear-dot"), false);
    const s = (await pageDoc(b)).stages.optimise.settings ?? {};
    const optional = ["length_weight", "land_weight", "corridor_limit", "flood_cost_per_ha", "max_above_bank_m", "building_cost", "seams_on_straights", "seam_window_m", "free_seams", "min_straight_m", "weir_straight_m", "method", "windows"];
    assert.deepEqual(optional.filter((k) => k in s), [], "the design holds no non-default optimise setting");
  });

  it("0022-5: -1 in a cost marks the field with the reason and greys Apply", async () => {
    const b = await start();
    await openExample(b);
    await gear(b, 4);
    await type(b, "flood-cost", "-1");
    await until(b, "the reason", async () => exists(b, "flood-cost-error"));
    assert.match(await text(b, "flood-cost-error"), /0 or more/);
    assert.equal(await (await tid(b, "flood-cost")).getAttribute("aria-invalid"), "true");
    assert.equal(await (await tid(b, "settings-apply")).getAttribute("disabled"), "true");
    await type(b, "flood-cost", "10");
    await until(b, "Apply on again", async () => (await (await tid(b, "settings-apply")).getAttribute("disabled")) === null);
  });

  it("0022-6: Escape closes the window without applying", async () => {
    const b = await start();
    await openExample(b);
    await gear(b, 4);
    await type(b, "land-weight", "3");
    await b.keys("Escape");
    await until(b, "the window to close", async () => !(await exists(b, "settings-panel")));
    assert.equal((await pageDoc(b)).stages.optimise.settings?.land_weight, undefined);
    // One window at a time: step 3's gear replaces step 4's.
    await gear(b, 4);
    await gear(b, 3);
    assert.equal(await b.execute(() => document.querySelectorAll("[data-testid=settings-panel]").length), 1);
    assert.equal(await exists(b, "use-water"), true);
  });
});

describe("OWD web: Reset to defaults keeps the method (spec 0034)", () => {
  /** Set a list in the settings window as a pick gives it. */
  const choose = (b, id, value) => b.execute((i, v) => {
    const f = document.querySelector(`[data-testid=settings-panel] [data-testid="${i}"]`);
    f.value = v;
    f.dispatchEvent(new Event("change", { bubbles: true }));
  }, id, value);
  const reopen = async (b, n) => {
    if (!(await exists(b, "settings-panel"))) await gear(b, n);
  };

  it("0034, step 4b: its window holds the window settings; Reset sets them back and leaves the switch as it is", async () => {
    const b = await start();
    await openExample(b);
    await gear(b, "4b");
    for (const [id, value] of Object.entries(REFINE_FIELDS)) {
      assert.equal(await fieldValue(b, id), value, `${id} shows today's value`);
      assert.equal(await shown(b, `${id}-help`), true, `${id} has its help line`);
    }
    await type(b, "window-length", "3000");
    await type(b, "least-gain", "2.5");
    await (await tid(b, "settings-apply")).click();
    await until(b, "the window settings stored", async () => (await pageDoc(b)).stages.refine?.settings?.window_target_m === 3000);
    const stored = (await pageDoc(b)).stages.refine.settings;
    assert.equal(stored.window_max_m, 3000, "the longest window widens to take the length");
    assert.equal(stored.adopt_threshold, 0.025);
    assert.equal(stored.enabled, false, "Apply never switches the step on");
    assert.equal(await exists(b, "step-4b-gear-dot"), true);
    // Switch it on, then Reset: the window settings go back and the switch stays on.
    await (await tid(b, "step-4b-switch")).click();
    await until(b, "4b on", async () => (await pageDoc(b)).stages.refine?.settings?.enabled === true);
    await gear(b, "4b");
    assert.equal(await text(b, "settings-reset"), "Reset the window optimiser's settings to defaults");
    await (await tid(b, "settings-reset")).click();
    assert.equal(await fieldValue(b, "window-length"), "1500");
    assert.equal(await fieldValue(b, "least-gain"), "1");
    await (await tid(b, "settings-apply")).click();
    await until(b, "the defaults stored", async () => (await pageDoc(b)).stages.refine?.settings?.window_target_m === 1500);
    assert.equal((await pageDoc(b)).stages.refine.settings.enabled, true, "the switch is as it was");
    assert.equal(await exists(b, "step-4b-gear-dot"), false);
  });

  it("0034-10, step 4: with the weir search, Reset sets back the weir and pool settings and nothing else", async () => {
    const b = await start();
    await openExample(b);
    await gear(b, 4);
    assert.equal(await text(b, "settings-reset"), "Reset the weir search's settings to defaults");
    await type(b, "flood-cost", "3000");
    await type(b, "seam-window", "900");
    await (await tid(b, "settings-reset")).click();
    assert.equal(await exists(b, "optimise-method"), false, "step 4 has no method to reset");
    assert.equal(await fieldValue(b, "flood-cost"), "0");
    assert.equal(await fieldValue(b, "seam-window"), "1500");
    const dots = await b.execute(() => document.querySelectorAll("[data-testid=settings-panel] [data-dot]").length);
    assert.equal(dots, 0);
  });

  it("0034-9, step 3: choose river-following, change its seed tolerance, Reset and Apply: the tolerance is back, the method stays", async () => {
    const b = await start();
    await openExample(b);
    await step(b, 3);
    await (await b.$('select[aria-label="Alignment method"]')).selectByAttribute("value", "river_following");
    await until(b, "the next run named", async () => (await text(b, "line-next-run")) === "Next run uses: River-following");
    await gear(b, 3);
    await type(b, "rf-tolerance", "2");
    await choose(b, "use-water", "false");
    await (await tid(b, "settings-apply")).click();
    await until(b, "the tolerance stored", async () => (await pageDoc(b)).stages.alignment.settings?.river_following?.seed_tolerance_m === 2);
    await reopen(b, 3);
    assert.equal(await text(b, "settings-reset"), "Reset the river-following settings to defaults");
    await (await tid(b, "settings-reset")).click();
    assert.equal(await fieldValue(b, "rf-tolerance"), "");
    assert.equal(await fieldValue(b, "use-water"), "false", "the rolling circle's setting is not the method in use's");
    await (await tid(b, "settings-apply")).click();
    await until(b, "the tolerance cleared", async () => (await pageDoc(b)).stages.alignment.settings?.river_following?.seed_tolerance_m == null);
    assert.equal(await text(b, "line-next-run"), "Next run uses: River-following");
    assert.equal((await pageDoc(b)).stages.alignment.settings?.rolling_circle?.use_water, false);
  });
});

describe("OWD web: step 4b, Refine the line (spec 0034)", () => {
  it("0034-1 to 0034-5: after a weir search with a flood cost, 4b runs on its own and leaves step 4 alone; Quantities follow the switch; on again it is up to date at once; a new vessel puts 3 to 5 out of date", async () => {
    const b = await start();
    await openExample(b);
    // Steps 2 to 4 with a flood cost: the cost in step 4's window, a coarse search through the platform (quick).
    await b.execute(async (s) => window.__owdPlatform.call("set_optimise_settings", { settings: s }), COARSE_WEIRS);
    await gear(b, 4);
    await type(b, "flood-cost", "3000");
    await (await tid(b, "settings-apply")).click();
    await until(b, "the flood cost stored", async () => (await pageDoc(b)).stages.optimise.settings?.flood_cost_per_ha === 3000);
    await (await item(b, "run-optimise")).click();
    await until(b, "step 4 up to date", async () => at(await statuses(b), 4)[0] === "up to date", 540000);
    await (await item(b, "run-volumes")).click();
    await until(b, "step 5 up to date", async () => at(await statuses(b), 5)[0] === "up to date", 540000);
    const weirSearch = (await pageDoc(b)).stages.optimise;
    // 0034-1: switch 4b on (its window settings coarse, through the platform) and press its Run.
    await b.execute(async (s) => window.__owdPlatform.call("set_refine_settings", { settings: s }), COARSE_WINDOWS);
    await step(b, "4b");
    assert.equal(await text(b, "step-4b-summary"), "off: Quantities measure the weir step's line");
    await (await tid(b, "step-4b-switch")).click();
    await until(b, "4b not run, 5 out of date", async () => (at(await statuses(b), "4b", 5)).join() === "not run,out of date");
    await (await item(b, "run-refine")).click();
    await until(b, "4b up to date", async () => at(await statuses(b), "4b")[0] === "up to date", 540000);
    assert.equal(await exists(b, "error"), false, "no refusal");
    assert.equal(at(await statuses(b), 4)[0], "up to date", "step 4 stays up to date");
    assert.deepEqual((await pageDoc(b)).stages.optimise, weirSearch, "step 4's weirs, pools and flood settings are unchanged");
    assert.match(await text(b, "step-4b-summary"), /^\d+ of \d+ windows changed, cut [−+]\d+\.\d %$/);
    // 0034-5: the refine stage held step 4's weirs and its pools, level for level.
    const refine = (await pageDoc(b)).stages.refine.results;
    assert.deepEqual(refine.pools, weirSearch.results.pools);
    assert.equal(refine.weirs_m.length, weirSearch.results.cascade.weirs.length);
    // 0034-2: step 5 measures the refined line: the screen draws it, the Windows tab has its records.
    await (await item(b, "run-volumes")).click();
    await until(b, "step 5 up to date", async () => at(await statuses(b), 5)[0] === "up to date", 540000);
    const refined = (await pageDoc(b)).stages.volumes.results;
    await step(b, 3);
    assert.match(await text(b, "line-on-screen"), /\(from Refine the line\)$/);
    await (await item(b, "step-4b-link-windows")).click();
    await until(b, "the window rows", async () => (await b.$$("[data-testid=results-panel] [data-testid=window]")).length > 0);
    // The map can show step 4's line beside it: the "Weir step line" tick has a line to draw.
    await (await tid(b, "layers-button")).click();
    await until(b, "the layers list", async () => shown(b, "layers-list"));
    assert.equal(await (await tid(b, "layer-weir-step-line")).getAttribute("disabled"), null);
    assert.equal(await (await tid(b, "layer-weir-step-line")).isSelected(), false, "off by default");
    // Switch 4b off: step 5 goes out of date and, after Run, measures step 4's line again.
    await step(b, "4b");
    await (await tid(b, "step-4b-switch")).click();
    await until(b, "4b off, 5 out of date", async () => (at(await statuses(b), "4b", 5)).join() === "off,out of date");
    await (await item(b, "run-volumes")).click();
    await until(b, "step 5 up to date", async () => at(await statuses(b), 5)[0] === "up to date", 540000);
    assert.notDeepEqual((await pageDoc(b)).stages.volumes.results, refined, "the volumes are step 4's line's again");
    await step(b, 3);
    assert.match(await text(b, "line-on-screen"), /\(from Optimise\)$/);
    // 0034-3: on again with nothing else changed: up to date at once, and Run does not run it.
    await step(b, "4b");
    await (await tid(b, "step-4b-switch")).click();
    await until(b, "4b up to date at once", async () => (at(await statuses(b), "4b", 5)).join() === "up to date,out of date");
    assert.deepEqual((await b.execute(async () => (await window.__owdPlatform.call("snapshot")).due)), ["volumes"]);
    // 0034-4: change the vessel: steps 3, 4, 4b and 5 go out of date.
    await step(b, 2);
    const before = (await pageDoc(b)).stages.sizing.settings.vessel_standard_id;
    const other = await b.execute((v) => [...document.querySelectorAll("[data-testid=step-vessel] option")].map((o) => o.value).find((x) => x && x !== v && !x.startsWith("__")), before);
    await b.execute((v) => {
      const s = document.querySelector("[data-testid=step-vessel]");
      s.value = v;
      s.dispatchEvent(new Event("change", { bubbles: true }));
    }, other);
    await until(b, "steps 3, 4, 4b and 5 out of date", async () => at(await statuses(b), 3, 4, "4b", 5).every((s) => s === "out of date"));
  });
});
