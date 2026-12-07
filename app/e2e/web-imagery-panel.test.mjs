// The Imagery panel (#585): its help text wraps inside the panel, and the open panel sits above the map's
// buttons, at a laptop width and a desktop width. The built web app in headless Chrome. Run by
// e2e/run-web.sh. The data is the synthetic web example.
import { after, afterEach, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { launch } from "./browser.mjs";
import { serve } from "./web-server.mjs";
import { press } from "./menu.mjs";

const here = import.meta.dirname;
const DIST = path.resolve(here, "../dist-web-test");

let origin, server;
const sessions = [];
const until = (b, what, check, timeout = 60000) => b.waitUntil(check, { timeout, interval: 150, timeoutMsg: `timed out waiting for: ${what}` });
const tid = (b, id) => b.$(`[data-testid="${id}"]`);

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

describe("OWD web: the Imagery panel (#585)", () => {
  for (const size of ["1280,800", "1920,1080"]) {
    it(`at ${size.split(",")[0]} px wide, the Esri help text wraps inside the panel and nothing on the map covers it`, async () => {
      const b = await launch({ size });
      sessions.push(b);
      await b.url(`${origin}/owd/app`);
      await until(b, "the app", async () => (await tid(b, "file-label")).isExisting());
      await press(b, "open-example");
      await until(b, "the example", async () => (await (await tid(b, "file-label")).getText()).includes("river-example.owd"));
      await (await tid(b, "imagery-toggle")).click();
      await (await tid(b, "imagery-select")).selectByAttribute("value", "esri");
      await until(b, "the Esri key field", async () => (await tid(b, "imagery-key")).isExisting());
      const found = await b.execute(() => {
        const panel = document.querySelector("[data-testid=imagery-panel]");
        const p = panel.getBoundingClientRect();
        const out = [];
        for (const t of panel.querySelectorAll("p, label, .row")) {
          const r = t.getBoundingClientRect();
          if (r.right > p.right + 0.5 || t.scrollWidth > t.clientWidth + 1) out.push(`runs past the panel: ${t.textContent.trim().slice(0, 40)}`);
        }
        // Every point of the panel shows the panel, not a map button over it.
        for (let x = p.left + 2; x < p.right - 1; x += 8)
          for (let y = p.top + 2; y < p.bottom - 1; y += 8) {
            const e = document.elementFromPoint(x, y);
            if (e && !panel.contains(e)) out.push(`covered at ${Math.round(x)},${Math.round(y)} by ${e.tagName.toLowerCase()}.${e.className}`);
          }
        return [...new Set(out)].slice(0, 10);
      });
      assert.deepEqual(found, []);
    });
  }
});
