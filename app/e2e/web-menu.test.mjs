// The start card (spec 0018), the menu bar (spec 0019) and the one message bar (spec 0020): the built web
// app in headless Chrome, served like the live site. Run by e2e/run-web.sh. Each test is one acceptance
// check of a spec, named by its number. The data is the synthetic web example.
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
const stageStatus = (b) => b.execute(async () => (await window.__owdPlatform.call("snapshot")).stages.map((s) => `${s.name}:${s.status}`).join(" "));
const rect = (b, sel) => b.execute((s) => JSON.parse(JSON.stringify(document.querySelector(s).getBoundingClientRect())), sel);
/** No save dialog: Save and Save as download the file; Save as asks for the name with a prompt. */
const noSaveDialog = (b) =>
  b.execute(() => {
    Object.defineProperty(window, "showSaveFilePicker", { value: undefined, configurable: true });
    window.prompt = () => "renamed.owd";
  });
const openExample = async (b) => {
  await press(b, "open-example");
  await until(b, "the example", async () => (await text(b, "file-label")).includes("river-example.owd"));
};

/** A copy of the example that names a DEM and two feature files the browser will not have: three warnings on open. */
function threeWarnings() {
  const doc = JSON.parse(fs.readFileSync(path.join(FIXTURES, "river-example.owd"), "utf8"));
  const missing = (name) => ({ path: name, sha256: "0".repeat(64), count: 2, crs: "EPSG:4326" });
  doc.inputs.buildings = missing("houses.geojson");
  doc.inputs.settlements = missing("villages.geojson");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-menu-"));
  const file = path.join(dir, "three-warnings.owd");
  fs.writeFileSync(file, JSON.stringify(doc, null, 2));
  return file;
}
const openThreeWarnings = async (b) => {
  await pick(b, item(b, "open"), threeWarnings());
  await until(b, "the design", async () => (await text(b, "file-label")).includes("three-warnings.owd"));
  await until(b, "the message bar", async () => exists(b, "message-bar"));
};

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

describe("OWD web: the start card (spec 0018)", () => {
  it("0018-1: with nothing remembered the card shows three choices and no Reopen row, over the dimmed map", async () => {
    const b = await start();
    await until(b, "the card", async () => shown(b, "start-card"));
    assert.equal(await text(b, "start-title"), "Start a study");
    const choices = await b.execute(() => [...document.querySelectorAll("[data-testid=start-card] [data-choice]")].map((e) => e.getAttribute("data-choice")));
    assert.deepEqual(choices, ["project", "river", "example"]);
    assert.equal(await exists(b, "reopen-row"), false);
    assert.equal(await exists(b, "reopen-banner"), false, "the old Reopen bar is gone");
    assert.match(await text(b, "start-open-file"), /Or open a single design file/);
    // The card sits over the map, centred, about 420 px wide; the map behind it is dimmed.
    const card = await rect(b, "[data-testid=start-card]");
    const map = await rect(b, "[data-testid=map-area]");
    assert.ok(card.width >= 380 && card.width <= 460, `about 420 px wide: ${card.width}`);
    assert.ok(Math.abs(card.x + card.width / 2 - (map.x + map.width / 2)) < 4, "centred over the map");
    assert.equal(await exists(b, "start-dim"), true);
    // The step panel shows only its step names, all not started (4b Refine the line is spec 0034).
    assert.match(await text(b, "steps-only"), /^1 Project and data\s+not started\s+2 Vessel and channel\s+not started\s+3 Design line\s+not started\s+4 Weirs and pools\s+not started\s+4b Refine the line\s+not started\s+5 Quantities\s+not started\s+6 Checks\s+not started\s+7 Drawings and report\s+not started$/);
  });

  it("0018-2 and 0018-6: each choice does what the header did, and the card closes once a design is open; New brings it back", async () => {
    const b = await start();
    await until(b, "the card", async () => shown(b, "start-card"));
    // Open the example.
    await (await tid(b, "start-open-example")).click();
    await until(b, "the example", async () => (await text(b, "file-label")).includes("river-example.owd"));
    await until(b, "the card to close", async () => !(await exists(b, "start-card")));
    // New: the card again (0018-6).
    await press(b, "new");
    await until(b, "the card again", async () => shown(b, "start-card"));
    // Start from a river: the step panel shows it, and the card makes way for the map.
    await (await tid(b, "start-river")).click();
    await until(b, "Start from a river", async () => exists(b, "reach-view"));
    assert.equal(await exists(b, "start-card"), false);
    // Or open a single design file.
    await press(b, "new");
    await press(b, "start-from-river");
    await until(b, "the reach view to close", async () => !(await exists(b, "reach-view")));
    await until(b, "the card again", async () => shown(b, "start-card"));
    await pick(b, tid(b, "start-open-file"), path.join(FIXTURES, "river-rolling-circle.owd"));
    await until(b, "the design", async () => (await text(b, "file-label")).includes("river-rolling-circle.owd"));
    assert.equal(await exists(b, "start-card"), false);
    // Open a project folder: the same folder dialog as Open project.
    await press(b, "new");
    await until(b, "the card again", async () => shown(b, "start-card"));
    await b.execute(() => {
      window.__asked = [];
      window.showDirectoryPicker = async (o) => {
        window.__asked.push(o);
        throw new DOMException("The user aborted a request.", "AbortError");
      };
    });
    await (await tid(b, "start-open-project")).click();
    await until(b, "the folder dialog", async () => (await b.execute(() => window.__asked.length)) === 1);
    assert.deepEqual(await b.execute(() => window.__asked), [{ mode: "readwrite", id: "owd-project" }]);
    assert.equal(await shown(b, "start-card"), true, "no design is open: the card stays");
  });

  it("0018-4: in a browser with no folder dialog, Open a project folder is greyed and says Chrome or Edge only", async () => {
    const b = await start({ args: ["--disable-blink-features=FileSystemAccessLocal"] });
    await until(b, "the card", async () => shown(b, "start-card"));
    const button = await tid(b, "start-open-project");
    assert.equal(await button.getAttribute("disabled"), "true");
    assert.match(await text(b, "start-row-project"), /Chrome or Edge only/);
  });

  it("0018-5: Escape and the close button close the card; New brings it back", async () => {
    const b = await start();
    await until(b, "the card", async () => shown(b, "start-card"));
    await b.keys("Escape");
    await until(b, "the card to close", async () => !(await exists(b, "start-card")));
    assert.equal(await exists(b, "start-dim"), false, "the map is not dimmed");
    // The step panel is whole again: Load… is there.
    assert.equal(await exists(b, "load-dem"), true);
    await press(b, "new");
    await until(b, "the card again", async () => shown(b, "start-card"));
    await (await tid(b, "start-close")).click();
    await until(b, "the card to close", async () => !(await exists(b, "start-card")));
    await b.keys(["Control", "n"]);
    await until(b, "the card again", async () => shown(b, "start-card"));
  });
});

describe("OWD web: the menu bar (spec 0019)", () => {
  it("0019-1: at 1280 × 800 the header is one row and the map starts directly under it", async () => {
    const b = await start({ size: "1280,800" });
    await (await tid(b, "start-close")).click();
    const header = await rect(b, "[data-testid=menu-bar]");
    const map = await rect(b, "[data-testid=map-area]");
    assert.ok(header.height <= 48, `one row: ${header.height} px`);
    assert.ok(Math.abs(map.y - header.bottom) <= 1, `the map starts under the header: ${map.y} vs ${header.bottom}`);
    const wraps = await b.execute(() => {
      const bar = document.querySelector("[data-testid=menu-bar]");
      const tops = [...bar.children].filter((c) => c.offsetParent).map((c) => c.getBoundingClientRect());
      return tops.filter((r) => r.bottom > bar.getBoundingClientRect().bottom + 0.5).length;
    });
    assert.equal(wraps, 0, "nothing wraps below the bar");
    assert.equal(await exists(b, "narrow-note"), true);
    assert.equal(await (await tid(b, "narrow-note")).isDisplayed(), false, "1280 px wide is not narrow");
    assert.equal(await text(b, "status-line"), "Screening — not for construction");
  });

  it("0019-2: every action of the old header has a menu item or button", async () => {
    const b = await start();
    await (await tid(b, "start-close")).click();
    const file = ["new", "open-project", "open", "open-example", "start-from-river", "save", "save-as", "export-geojson", "export-csv"];
    await (await tid(b, "file-menu")).click();
    const labels = [];
    for (const id of file) {
      assert.equal(await (await tid(b, id)).isDisplayed(), true, `${id} in the File menu`);
      labels.push((await text(b, id)).split("\n")[0]); // the label, without its shortcut
    }
    assert.deepEqual(labels, ["New", "Open project", "Open", "Open the example", "Start from a river", "Save", "Save as", "Export GeoJSON", "Export CSV"]);
    assert.equal(await exists(b, "file-divider"), true);
    await b.keys("Escape");
    await until(b, "the File menu to close", async () => !(await (await tid(b, "new")).isDisplayed()));
    await (await tid(b, "panels-menu")).click();
    for (const [id, label] of [["steps-toggle", "Steps"], ["profile-toggle", "Profile"], ["section-toggle", "Section"], ["sheets-toggle", "Sheets"]]) {
      assert.equal(await (await tid(b, id)).isDisplayed(), true, `${id} in the Panels menu`);
      assert.equal(await text(b, id), label);
      assert.equal(await (await tid(b, id)).getAttribute("role"), "menuitemcheckbox");
    }
    await b.keys("Escape");
    assert.equal(await exists(b, "run-button"), true);
    assert.equal(await exists(b, "imagery-toggle"), true);
    // Theme is in Settings; the engine version, the web line and the desktop link are under "?".
    assert.equal(await (await item(b, "theme-select")).isDisplayed(), true);
    await b.keys("Escape");
    assert.match(await (await item(b, "web-label")).getText(), /Web version: runs in this browser, nothing is uploaded/);
    assert.match(await text(b, "engine-version"), /^Engine \d/);
    assert.equal(await (await b.$("a=Get the desktop app")).getAttribute("href"), "/owd/docs#install");
    await b.keys("Escape");
    // Each does what it did: the example opens from the File menu, the exports export.
    await openExample(b);
    // The example has its design line: the exports and the sheets have something to give.
    await until(b, "the design line card", async () => (await b.$$("[data-testid=option-row]")).length === 1);
    await noSaveDialog(b);
    await press(b, "export-csv");
    await until(b, "the CSV export", async () => (await exists(b, "notice")) && /Exported to .*\.csv/.test(await text(b, "notice")));
    await press(b, "export-geojson");
    await until(b, "the GeoJSON export", async () => (await exists(b, "notice")) && /Exported to .*\.geojson/.test(await text(b, "notice")));
    await press(b, "sheets-toggle");
    await until(b, "the sheets", async () => exists(b, "sheets-view"));
    assert.equal(await (await item(b, "sheets-toggle")).getAttribute("aria-checked"), "true");
  });

  it("0019-3: the keyboard shortcuts New, Open, Save and Save as still work", async () => {
    const b = await start();
    await noSaveDialog(b);
    await openExample(b);
    await b.keys(["Control", "Shift", "s"]);
    await until(b, "saved as", async () => (await text(b, "file-label")).includes("renamed.owd"));
    await (await tid(b, "study-title")).click();
    await (await tid(b, "study-title-input")).waitForDisplayed();
    await b.keys([..."Shortcut study"]);
    await b.keys("Enter");
    await until(b, "unsaved", async () => /unsaved/.test(await text(b, "file-label")));
    await b.keys(["Control", "s"]);
    await until(b, "saved", async () => !/unsaved/.test(await text(b, "file-label")));
    await b.keys(["Control", "n"]);
    await until(b, "a new design", async () => /Untitled/.test(await text(b, "file-label")));
    await pick(b, () => b.keys(["Control", "o"]), path.join(FIXTURES, "river-rolling-circle.owd"));
    await until(b, "the opened design", async () => (await text(b, "file-label")).includes("river-rolling-circle.owd"));
  });

  it("0019-4: untick Profile and the panel hides; tick it and it comes back where it was", async () => {
    const b = await start();
    await openExample(b);
    await press(b, "profile-toggle");
    await until(b, "the profile", async () => exists(b, "profile-panel"));
    assert.equal(await (await item(b, "profile-toggle")).getAttribute("aria-checked"), "true");
    await b.keys("Escape");
    // Move the panel by its title bar, then hide and show it.
    await b.execute(() => {
      const bar = document.querySelector("[data-testid=profile-panel] [data-testid=profile-bar]") ?? document.querySelector("[data-testid=profile-panel] header");
      const r = bar.getBoundingClientRect();
      const fire = (type, x, y) => bar.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, pointerId: 1, button: 0, clientX: x, clientY: y }));
      fire("pointerdown", r.x + 40, r.y + 8);
      fire("pointermove", r.x + 140, r.y - 60);
      fire("pointerup", r.x + 140, r.y - 60);
    });
    const moved = await rect(b, "[data-testid=profile-panel]");
    await press(b, "profile-toggle");
    await until(b, "the profile to hide", async () => !(await shown(b, "profile-panel")));
    assert.equal(await (await item(b, "profile-toggle")).getAttribute("aria-checked"), "false");
    await b.keys("Escape");
    await press(b, "profile-toggle");
    await until(b, "the profile back", async () => shown(b, "profile-panel"));
    const back = await rect(b, "[data-testid=profile-panel]");
    assert.deepEqual([back.x, back.y, back.width, back.height], [moved.x, moved.y, moved.width, moved.height], "the same place and size");
  });

  it("0019-5: Run says Up to date when nothing is due; with a step due it runs it and offers Cancel while running", async () => {
    const b = await start();
    await (await tid(b, "start-close")).click();
    assert.equal(await text(b, "run-button"), "Up to date");
    assert.equal(await (await tid(b, "run-button")).getAttribute("disabled"), "true");
    await pick(b, item(b, "open"), path.join(FIXTURES, "river-rolling-circle.owd"));
    await until(b, "the design", async () => (await text(b, "file-label")).includes("river-rolling-circle.owd"));
    await pick(b, item(b, "load-dem"), path.join(FIXTURES, "river-dem.tif"));
    await until(b, "the DEM", async () => (await text(b, "data-dem")).includes("river-dem.tif"));
    await until(b, "a step due", async () => (await text(b, "run-button")) === "Run");
    // Alignment is quick; the pool search after it is not: Run shows the step and Cancel while it runs.
    await (await tid(b, "run-button")).click();
    await until(b, "the step running", async () => (await exists(b, "run-step")) && /Optimise/.test(await text(b, "run-step")), 120000);
    await (await tid(b, "run-cancel")).click();
    await until(b, "the cancelled note", async () => (await exists(b, "notice")) && /cancelled/.test(await text(b, "notice")), 60000);
    assert.match(await stageStatus(b), /alignment:fresh optimise:stale/);
    assert.equal(await text(b, "run-button"), "Run");
    // Cancel pressed the moment it shows, while the design is still being kept for Cancel, stops the run too.
    await (await tid(b, "message-dismiss-all")).click();
    const before = await stageStatus(b);
    await b.execute(async () => {
      document.querySelector("[data-testid=run-button]").click();
      for (let i = 0; i < 600 && !document.querySelector("[data-testid=run-cancel]"); i++) await new Promise((r) => requestAnimationFrame(r));
      document.querySelector("[data-testid=run-cancel]").click();
    });
    await until(b, "the cancelled note", async () => (await exists(b, "notice")) && /cancelled/.test(await text(b, "notice")), 60000);
    assert.equal(await stageStatus(b), before, "the early Cancel left the design as it was");
  });

  it("0019-6: unsaved changes show unsaved beside the file name, and Save clears it; the study name renames the study", async () => {
    const b = await start();
    await noSaveDialog(b);
    await openExample(b);
    assert.doesNotMatch(await text(b, "file-label"), /unsaved/);
    assert.equal(await text(b, "study-title"), await b.execute(async () => (await window.__owdPlatform.call("snapshot")).document.project.title));
    await (await tid(b, "study-title")).click();
    await (await tid(b, "study-title-input")).waitForDisplayed();
    await b.keys([..."Renamed reach"]);
    await b.keys("Enter");
    await until(b, "the new name", async () => (await text(b, "study-title")) === "Renamed reach");
    assert.equal(await text(b, "unsaved"), "(unsaved)");
    await press(b, "save");
    await until(b, "saved", async () => !(await exists(b, "unsaved")));
    // An empty name is refused and the name stays.
    await (await tid(b, "study-title")).click();
    await (await tid(b, "study-title-input")).waitForDisplayed();
    await b.keys([..." "]);
    await b.keys("Enter");
    await until(b, "the refusal", async () => exists(b, "error"));
    assert.equal(await text(b, "study-title"), "Renamed reach");
    // Escape leaves the name as it was.
    await (await tid(b, "study-title")).click();
    await (await tid(b, "study-title-input")).waitForDisplayed();
    await b.keys([..."Not kept"]);
    await b.keys("Escape");
    assert.equal(await text(b, "study-title"), "Renamed reach");
  });

  it("in a window narrower than 1280 px one line says the app is made for wider screens", async () => {
    const b = await start({ size: "1000,800" });
    assert.equal(await (await tid(b, "narrow-note")).isDisplayed(), true);
    assert.match(await text(b, "narrow-note"), /1280 px/);
    const header = await rect(b, "[data-testid=menu-bar]");
    assert.ok(header.height <= 48, `still one row: ${header.height} px`);
    assert.equal(await (await tid(b, "file-menu")).isDisplayed(), true);
    assert.equal(await (await tid(b, "panels-menu")).isDisplayed(), true);
  });
});

describe("OWD web: one message bar (spec 0020)", () => {
  it("0020-1, 2 and 3: three warnings make one bar, 1 of 3; the arrows step through; Dismiss and Dismiss all", async () => {
    const b = await start();
    const map0 = await rect(b, "[data-testid=map-area]");
    await openThreeWarnings(b);
    assert.equal((await b.$$("[data-testid=message-bar]")).length, 1, "one bar");
    assert.equal(await text(b, "message-count"), "1 of 3");
    assert.equal(await (await tid(b, "message-bar")).getAttribute("data-kind"), "warning");
    const bar = await rect(b, "[data-testid=message-bar]");
    assert.ok(bar.height <= 32, `one line: ${bar.height} px`);
    const map1 = await rect(b, "[data-testid=map-area]");
    assert.ok(Math.abs(map0.y + bar.height - map1.y) <= 1, "the map loses one line only");
    const seen = [await text(b, "message-text")];
    await (await tid(b, "message-next")).click();
    assert.equal(await text(b, "message-count"), "2 of 3");
    seen.push(await text(b, "message-text"));
    await (await tid(b, "message-next")).click();
    assert.equal(await text(b, "message-count"), "3 of 3");
    seen.push(await text(b, "message-text"));
    assert.equal(new Set(seen).size, 3, `three different messages: ${JSON.stringify(seen)}`);
    assert.ok(seen.some((t) => /DEM/.test(t)) && seen.some((t) => /houses\.geojson/.test(t)) && seen.some((t) => /villages\.geojson/.test(t)));
    await (await tid(b, "message-prev")).click();
    assert.equal(await text(b, "message-count"), "2 of 3");
    await (await tid(b, "message-dismiss")).click();
    assert.match(await text(b, "message-count"), /of 2$/);
    assert.ok(!(await b.execute(() => document.body.innerText)).includes(seen[1]), "the dismissed message is gone");
    await (await tid(b, "message-dismiss-all")).click();
    await until(b, "the bar to go", async () => !(await exists(b, "message-bar")));
    const map2 = await rect(b, "[data-testid=map-area]");
    assert.ok(Math.abs(map2.y - map0.y) <= 1, "the map moves up");
  });

  it("0020-4: an error and two warnings make the bar red while the error is in the list", async () => {
    const b = await start();
    await openThreeWarnings(b);
    await (await tid(b, "message-dismiss")).click();
    assert.equal(await text(b, "message-count"), "1 of 2");
    // A file that is not a design: refused, and the open design stays.
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-menu-"));
    const bad = path.join(dir, "broken.owd");
    fs.writeFileSync(bad, "not a design");
    await pick(b, item(b, "open"), bad);
    await until(b, "the error", async () => (await text(b, "message-count")) === "1 of 3");
    assert.equal(await (await tid(b, "message-bar")).getAttribute("data-kind"), "error");
    assert.equal(await text(b, "message-kind"), "Error");
    assert.equal(await exists(b, "error"), true, "the newest message is the error");
    await (await tid(b, "message-next")).click();
    assert.equal(await (await tid(b, "message-bar")).getAttribute("data-kind"), "error", "red while the error is in the list");
    await (await tid(b, "message-prev")).click();
    await (await tid(b, "message-dismiss")).click();
    assert.equal(await text(b, "message-count"), "1 of 2");
    assert.equal(await (await tid(b, "message-bar")).getAttribute("data-kind"), "warning");
  });

  it("0020-5: a message longer than the bar is cut with … and opens in full on a click", async () => {
    const b = await start({ size: "1280,800" });
    await openThreeWarnings(b);
    // Find the longest of the three: the missing-file lines are longer than the bar at 1280 px less the controls.
    await b.execute(() => {
      const bar = document.querySelector("[data-testid=message-text]");
      bar.style.maxWidth = "160px";
    });
    const cut = await b.execute(() => {
      const el = document.querySelector("[data-testid=message-text]");
      const s = getComputedStyle(el);
      return { overflow: s.textOverflow, nowrap: s.whiteSpace, wider: el.scrollWidth > el.clientWidth };
    });
    assert.deepEqual(cut, { overflow: "ellipsis", nowrap: "nowrap", wider: true });
    const whole = await b.execute(() => document.querySelector("[data-testid=message-text]").textContent);
    await (await tid(b, "message-text")).click();
    await until(b, "the full message", async () => exists(b, "message-full"));
    assert.equal(await text(b, "message-full"), whole.trim());
    await (await tid(b, "message-text")).click();
    await until(b, "the message to fold", async () => !(await exists(b, "message-full")));
  });

  it("0020-7: New starts with no bar", async () => {
    const b = await start();
    await openThreeWarnings(b);
    await press(b, "new");
    await until(b, "a new design", async () => /Untitled/.test(await text(b, "file-label")));
    assert.equal(await exists(b, "message-bar"), false);
  });
});
