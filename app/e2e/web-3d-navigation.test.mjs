// Easier 3D navigation (spec 0027): orbit about the point clicked, Reset view, Fit the study, the keys, and
// the "?" that lists them. Each `it` is one acceptance check of the spec. The built web app in headless
// Chrome, on the synthetic example with three pools (two weirs) and its DEM; run by e2e/run-web.sh.
import { after, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { Key, launch, pick } from "./browser.mjs";
import { item, reveal } from "./menu.mjs";
import { serve } from "./web-server.mjs";

const here = import.meta.dirname;
const FIXTURES = path.resolve(here, "../../examples/web");
const DIST = path.resolve(here, "../dist-web-test");
const CLI = process.env.OWD_CLI;
assert.ok(CLI, "OWD_CLI must be set (run e2e/run-web.sh)");

const until = (b, what, check, timeout = 60000) => b.waitUntil(check, { timeout, interval: 150, timeoutMsg: `timed out waiting for: ${what}` });
const tid = (b, id) => b.$(`[data-testid="${id}"]`);
const exists = async (b, id) => (await tid(b, id)).isExisting();
const text = async (b, id) => {
  await reveal(b, id);
  return (await tid(b, id)).getText();
};
let b, origin, server, dir;
/** The design line, as the engine gives it to the map. */
let line;

/** The camera now, once the map has stopped moving. */
async function camera() {
  await until(b, "the map to stop moving", () => b.execute(() => !window.__owdMap.isMoving()));
  return b.execute(() => {
    const m = window.__owdMap;
    return { center: m.getCenter().toArray(), zoom: m.getZoom(), bearing: m.getBearing(), pitch: m.getPitch() };
  });
}
/** Put the camera somewhere, at once. */
const jump = (options) => b.execute((o) => void window.__owdMap.jumpTo(o), options);
/** Where weir 1's square is on the screen, in the page's pixels. */
const weirOnScreen = () => b.execute(() => {
  const r = document.querySelector('[data-testid="weir-marker"][data-weir="1"] .weir-mark').getBoundingClientRect();
  return [r.left + r.width / 2, r.top + r.height / 2];
});
/** Every point of the design line is inside the map's canvas; and how much of the canvas the line spans. */
const lineInView = () => b.execute((pts) => {
  const m = window.__owdMap;
  const c = m.getCanvas();
  const w = c.clientWidth;
  const h = c.clientHeight;
  const xy = pts.map((p) => m.project(p));
  const out = xy.filter((q) => !(q.x >= 0 && q.x <= w && q.y >= 0 && q.y <= h)).length;
  const xs = xy.map((q) => q.x);
  const ys = xy.map((q) => q.y);
  return { out, span: Math.max((Math.max(...xs) - Math.min(...xs)) / w, (Math.max(...ys) - Math.min(...ys)) / h) };
}, line);
/** Give the map's canvas the keyboard, as a click on it would (a click would also move the section station). */
const focusMap = () => b.execute(() => document.querySelector(".maplibregl-canvas").focus());
/** Press keys, the modifier held down while the others are pressed. */
async function keys(...seq) {
  await b.keys(seq);
  await new Promise((r) => setTimeout(r, 100));
}
const near = (a, c, tol, what) => assert.ok(Math.abs(a - c) <= tol, `${what}: ${a} is not within ${tol} of ${c}`);

before(async () => {
  ({ server, origin } = await serve(DIST));
  // The synthetic example with three pools: 1.0 m from 0 m, 2.5 m from 1000 m and 4.0 m from 2000 m of river.
  dir = fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-3d-nav-"));
  const doc = path.join(dir, "river-pools.owd");
  fs.copyFileSync(path.join(FIXTURES, "river-example.owd"), doc);
  fs.writeFileSync(path.join(dir, "pools.csv"), "chainage_m,level_m\n0,1.0\n1000,2.5\n2000,4.0\n");
  execFileSync(CLI, ["import", doc, "--water-pools", path.join(dir, "pools.csv")], { encoding: "utf8" });
  // The 3D view needs WebGL: headless Chrome gets it from SwiftShader, in software.
  b = await launch();
  await b.url(`${origin}/owd/app`);
  await until(b, "the app", async () => (await exists(b, "file-label")) && (await exists(b, "web-label")));
  await until(b, "the map", () => b.execute(() => !!window.__owdMap));
  await pick(b, item(b, "open"), doc);
  await until(b, "the file name", async () => (await text(b, "file-label")).includes("river-pools.owd"));
  await until(b, "the weirs on the map", async () => (await (await tid(b, "plan-map")).getAttribute("data-structures")) === "2");
  await pick(b, item(b, "load-dem"), path.join(FIXTURES, "river-dem.tif"));
  await until(b, "the DEM", async () => !(await (await tid(b, "terrain-3d")).getAttribute("disabled")));
  line = (await b.execute(async () => (await window.__owdPlatform.call("map_geometry")).options[0].line.coordinates));
  assert.ok(line.length > 10, "the example has a design line");

  // In 2D the map is as it was: none of the 3D controls, and the map's own right-drag turn.
  for (const id of ["view-reset", "view-fit", "view-keys"]) assert.equal(await exists(b, id), false, `${id} in 2D`);
  assert.equal(await b.execute(() => window.__owdMap.dragRotate.isEnabled()), true);

  await (await tid(b, "terrain-3d")).click();
  await until(b, "the terrain", () => b.execute(() => !!window.__owdMap.getTerrain()));
  await camera();
});
after(async () => {
  if (b) {
    // Back in 2D the 3D controls go, and the map turns as it did.
    await (await tid(b, "terrain-3d")).click().catch(() => {});
    await until(b, "2D", () => b.execute(() => !window.__owdMap.getTerrain())).catch(() => {});
    const twoD = await b.execute(() => ({ rotate: window.__owdMap.dragRotate.isEnabled(), controls: ["view-reset", "view-fit", "view-keys"].filter((id) => document.querySelector(`[data-testid="${id}"]`)) })).catch(() => null);
    await b.deleteSession().catch(() => {});
    assert.deepEqual(twoD, { rotate: true, controls: [] }, "2D is unchanged after 3D");
  }
  server?.close();
  if (dir) fs.rmSync(dir, { recursive: true, force: true });
});

describe("easier 3D navigation (spec 0027)", () => {
  it("1. a right-drag that starts on a weir turns and tilts the view about the weir, which stays where it was on the screen; so does a Ctrl-drag", async () => {
    const weir = (await b.execute(() => window.__owdPlatform.call("map_structures"))).weirs[0].position;
    for (const ctrl of [false, true]) {
      // The weir off the middle of the map, so a turn about the middle would move it (to the left: the
      // attribution and the results panel are lower down on the right).
      await jump({ center: weir, zoom: 15, bearing: 0, pitch: 40 });
      await camera();
      await b.execute(() => void window.__owdMap.panBy([250, -120], { animate: false }));
      await until(b, "the map to settle", () => b.execute(() => window.__owdMap.loaded()), 60000);
      const before = await camera();
      const [x, y] = (await weirOnScreen()).map(Math.round);
      if (ctrl) {
        // The driver does not hold Ctrl down for the mouse, so the page is given the mouse events with Ctrl, as a mouse would.
        await b.execute((x, y) => {
          const at = (type, i, buttons) => new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x + 20 * i, clientY: y - 8 * i, button: 0, buttons, ctrlKey: true });
          document.elementFromPoint(x, y).dispatchEvent(at("mousedown", 0, 1));
          for (let i = 1; i <= 6; i++) window.dispatchEvent(at("mousemove", i, 1));
          window.dispatchEvent(at("mouseup", 6, 0));
        }, x, y);
      } else {
        const mouse = b.action("pointer", { parameters: { pointerType: "mouse" } }).move({ x, y, origin: "viewport" }).down({ button: 2 });
        for (let i = 1; i <= 6; i++) mouse.move({ x: x + 20 * i, y: y - 8 * i, origin: "viewport", duration: 30 });
        await mouse.up({ button: 2 }).perform();
      }
      const turned = await camera();
      const what = ctrl ? "Ctrl-drag" : "right-drag";
      assert.ok(Math.abs(turned.bearing - before.bearing) > 20, `${what} turns the view: ${before.bearing} to ${turned.bearing}`);
      assert.ok(Math.abs(turned.pitch - before.pitch) > 10, `${what} tilts the view: ${before.pitch} to ${turned.pitch}`);
      const [x1, y1] = await weirOnScreen();
      assert.ok(Math.hypot(x1 - x, y1 - y) < 6, `${what}: the weir stays where the drag started: (${x}, ${y}) to (${x1.toFixed(1)}, ${y1.toFixed(1)})`);
    }
  });

  it("2. Reset view: north up and no tilt, at the same centre and zoom", async () => {
    await jump({ center: line[Math.floor(line.length / 3)], zoom: 14.5, bearing: 47, pitch: 55 });
    const before = await camera();
    await (await tid(b, "view-reset")).click();
    const after = await camera();
    near(after.bearing, 0, 0.01, "bearing");
    near(after.pitch, 0, 0.01, "pitch");
    near(after.zoom, before.zoom, 0.01, "zoom");
    near(after.center[0], before.center[0], 1e-6, "centre longitude");
    near(after.center[1], before.center[1], 1e-6, "centre latitude");
  });

  it("3. Fit the study: the whole design line is in view, at the tilt it had", async () => {
    for (const [pitch, bearing] of [[0, 0], [45, 30], [75, -60]]) {
      // Far in, on one end of the line: most of it is off the screen.
      await jump({ center: line[0], zoom: 16, bearing, pitch });
      assert.ok((await lineInView()).out > 0, "the line starts partly out of view");
      await (await tid(b, "view-fit")).click();
      const after = await camera();
      near(after.pitch, pitch, 0.5, `the tilt at ${pitch}`);
      near(after.bearing, bearing, 0.5, `the bearing at ${bearing}`);
      const seen = await lineInView();
      assert.equal(seen.out, 0, `at a tilt of ${pitch}, every point of the line is in view`);
      assert.ok(seen.span > 0.3, `at a tilt of ${pitch}, the line fills the view, not a corner of it: ${seen.span}`);
    }
  });

  it("4. each key does what it says while the map has the keyboard, and nothing while typing in a field", async () => {
    const start = { center: line[Math.floor(line.length / 2)], zoom: 14, bearing: 20, pitch: 40 };
    const moved = (a, c) => Math.hypot(a.center[0] - c.center[0], a.center[1] - c.center[1]) > 1e-6;
    for (const arrow of [Key.ArrowLeft, Key.ArrowRight, Key.ArrowUp, Key.ArrowDown]) {
      await jump(start);
      const before = await camera();
      await focusMap();
      await keys(arrow);
      const after = await camera();
      assert.ok(moved(after, before), `${arrow}: the map moves`);
      near(after.bearing, before.bearing, 0.01, "an arrow does not turn");
      near(after.pitch, before.pitch, 0.01, "an arrow does not tilt");
      near(after.zoom, before.zoom, 0.01, "an arrow does not zoom");
    }
    const after = async (...seq) => {
      await jump(start);
      const before = await camera();
      await focusMap();
      await keys(...seq);
      return { before, after: await camera() };
    };
    let r = await after(Key.Shift, Key.ArrowLeft);
    const left = r.after.bearing - r.before.bearing;
    r = await after(Key.Shift, Key.ArrowRight);
    const right = r.after.bearing - r.before.bearing;
    assert.ok(Math.abs(left) > 5 && Math.abs(right) > 5 && Math.sign(left) === -Math.sign(right), `Shift + left and right turn, each its way: ${left}, ${right}`);
    near(r.after.pitch, r.before.pitch, 0.01, "a turn does not tilt");
    r = await after(Key.Shift, Key.ArrowUp);
    const up = r.after.pitch - r.before.pitch;
    r = await after(Key.Shift, Key.ArrowDown);
    const down = r.after.pitch - r.before.pitch;
    assert.ok(Math.abs(up) > 3 && Math.abs(down) > 3 && Math.sign(up) === -Math.sign(down), `Shift + up and down tilt, each its way: ${up}, ${down}`);
    near(r.after.bearing, r.before.bearing, 0.01, "a tilt does not turn");
    r = await after("+");
    assert.ok(r.after.zoom > r.before.zoom + 0.5, `+ zooms in: ${r.before.zoom} to ${r.after.zoom}`);
    r = await after("-");
    assert.ok(r.after.zoom < r.before.zoom - 0.5, `- zooms out: ${r.before.zoom} to ${r.after.zoom}`);
    // Home: far in on one end of the line first, so most of it is off the screen.
    await jump({ center: line[0], zoom: 16, bearing: 20, pitch: 40 });
    assert.ok((await lineInView()).out > 0, "the line starts partly out of view");
    await focusMap();
    await keys(Key.Home);
    near((await camera()).pitch, 40, 0.5, "Home keeps the tilt");
    assert.equal((await lineInView()).out, 0, "Home: the whole design line is in view");
    r = await after("n");
    near(r.after.bearing, 0, 0.01, "N: north up");
    near(r.after.pitch, 0, 0.01, "N: no tilt");
    near(r.after.center[0], r.before.center[0], 1e-6, "N keeps the centre");
    near(r.after.center[1], r.before.center[1], 1e-6, "N keeps the centre");

    // Typing in a field (the seam window of the step 4 settings): the keys are the field's, and the map does not move.
    await jump(start);
    const still = await camera();
    await (await item(b, "step-4-gear")).click();
    const field = await b.$('[data-testid="settings-panel"] [data-testid="seam-window"]');
    await field.waitForDisplayed({ timeout: 10000 });
    await field.clearValue();
    await field.click();
    await keys("n", "+", "-");
    await keys(Key.ArrowLeft);
    await keys(Key.Shift, Key.ArrowLeft);
    await keys(Key.Shift, Key.ArrowUp);
    await keys(Key.Home);
    await new Promise((res) => setTimeout(res, 500));
    assert.deepEqual(await camera(), still, "the map does not move while typing in a field");
    assert.equal(await field.getValue(), "n+-", "the keys went to the field");
    await (await b.$('[data-testid="settings-cancel"]')).click();
  });

  it("5. the \"?\" on the map lists the keys", async () => {
    assert.equal(await exists(b, "view-keys-list"), false, "closed at first");
    const help = await tid(b, "view-keys");
    assert.equal(await help.getText(), "?");
    await help.click();
    const list = await tid(b, "view-keys-list");
    await list.waitForDisplayed({ timeout: 5000 });
    const rows = await b.execute(() => [...document.querySelectorAll('[data-testid="view-keys-list"] [data-testid="view-key"]')].map((r) => r.textContent.replace(/\s+/g, " ").trim()));
    assert.deepEqual(rows, [
      "Right-drag or Ctrl+drag: turn and tilt about the point under the cursor",
      "Arrows: move",
      "Shift + ← →: turn",
      "Shift + ↑ ↓: tilt",
      "+ −: zoom in and out",
      "Home: fit the study",
      "N: north up, no tilt",
    ]);
    await help.click();
    assert.equal(await exists(b, "view-keys-list"), false, "a second press closes it");
  });
});
