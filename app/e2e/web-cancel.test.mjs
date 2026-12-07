// Cancel leaves every control working (#584): the built web app in headless Chrome, served like the live
// site. Step 4b is ticked, step 4 runs and the user presses Cancel, and keeps pressing it while the design
// comes back. After that, the 4b box and Open work again, and the message says what stopped. Run by
// e2e/run-web.sh. The data is the synthetic web example.
import { after, afterEach, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { launch, pick } from "./browser.mjs";
import { serve } from "./web-server.mjs";
import { item } from "./menu.mjs";

const here = import.meta.dirname;
const FIXTURES = path.resolve(here, "../../examples/web");
const DIST = path.resolve(here, "../dist-web-test");

let origin, server;
const sessions = [];
const until = (b, what, check, timeout = 60000) => b.waitUntil(check, { timeout, interval: 150, timeoutMsg: `timed out waiting for: ${what}` });
const tid = (b, id) => b.$(`[data-testid="${id}"]`);
const exists = async (b, id) => (await tid(b, id)).isExisting();
const pageDoc = (b) => b.execute(async () => (await window.__owdPlatform.call("snapshot")).document);
const stageStatus = (b) => b.execute(async () => (await window.__owdPlatform.call("snapshot")).stages.map((s) => `${s.name}:${s.status}`).join(" "));
/** The text of every message in the message bar. */
const messages = (b) => b.execute(() => [...document.querySelectorAll("[data-testid=message-bar] [data-testid]")].map((e) => `${e.getAttribute("data-testid")}: ${e.textContent.trim()}`));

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

describe("OWD web: Cancel (#584)", () => {
  it("with 4b ticked, Cancel pressed again and again during step 4: the design is as it was, and the 4b box and Open work", async () => {
    const b = await launch();
    sessions.push(b);
    await b.url(`${origin}/owd/app`);
    await until(b, "the app", async () => (await exists(b, "file-label")) && (await exists(b, "web-label")));
    await pick(b, item(b, "open"), path.join(FIXTURES, "river-rolling-circle.owd"));
    await until(b, "the design", async () => (await (await tid(b, "file-label")).getText()).includes("river-rolling-circle.owd"));
    await pick(b, item(b, "load-dem"), path.join(FIXTURES, "river-dem.tif"));
    await until(b, "the DEM", async () => (await (await item(b, "data-dem")).getText()).includes("river-dem.tif"));
    await (await item(b, "run-alignment")).click();
    await until(b, "alignment fresh", async () => (await stageStatus(b)).includes("alignment:fresh"));
    await (await item(b, "step-4b-switch")).click();
    await until(b, "4b on", async () => (await pageDoc(b)).stages.refine?.settings?.enabled === true);
    const docBefore = await pageDoc(b);

    await (await item(b, "run-optimise")).click();
    await (await tid(b, "cancel-optimise")).waitForExist({ timeout: 10000 });
    // An impatient user: press Cancel every 20 ms while it can be pressed, for up to five seconds, and
    // note what the step says meanwhile.
    const seen = await b.execute(async () => {
      const lines = new Set();
      for (const t0 = Date.now(); Date.now() - t0 < 5000; await new Promise((r) => setTimeout(r, 20))) {
        const button = document.querySelector("[data-testid=cancel-optimise]");
        const line = document.querySelector("[data-testid=progress]");
        if (line) lines.add(line.textContent.trim());
        if (!button) break;
        if (!button.disabled) button.click();
      }
      return [...lines];
    });
    await until(b, "the run to end", async () => !(await exists(b, "cancel-optimise")), 120000);
    const said = await messages(b);

    // The 4b box works: untick it, and the box says so. Then the design records it.
    const box = await item(b, "step-4b-switch");
    await until(b, "the 4b box enabled", async () => (await box.getAttribute("disabled")) === null, 30000);
    assert.deepEqual(await pageDoc(b), docBefore, "the design is as it was before the run");
    await box.click();
    await until(b, "the 4b box to settle unticked", async () => (await box.getAttribute("disabled")) === null && !(await box.isSelected()), 30000);
    assert.equal((await pageDoc(b)).stages.refine?.settings?.enabled, false);

    // Open works: another design opens (the unsaved 4b change is let go).
    await b.execute(() => {
      window.confirm = () => true;
    });
    await pick(b, item(b, "open"), path.join(FIXTURES, "river-example.owd"));
    await until(b, "the other design", async () => (await (await tid(b, "file-label")).getText()).includes("river-example.owd"), 30000);

    // The message said what stopped and what to do: no bare "cancelled", no error.
    assert.ok(said.some((m) => m.startsWith("notice: Step 4, Weirs and pools, was cancelled.")), `the notice names the step: ${JSON.stringify(said)}`);
    assert.equal(said.filter((m) => m.startsWith("error:")).length, 0, `no error: ${JSON.stringify(said)}`);
    // While the design came back, the step said so: a large DEM takes a while to load again.
    assert.ok(seen.some((l) => l.startsWith("Stopping the run")), `the step says it is stopping while the design comes back: ${JSON.stringify(seen)}`);
  });
});
