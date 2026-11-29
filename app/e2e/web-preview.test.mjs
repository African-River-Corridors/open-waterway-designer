// "Open the example" on the preview server (spec 0018, check 7): Vite's dev server for the web build,
// at /owd/app-files/, the way a developer previews the app. The built site has the example files; the
// dev server must serve them too, not the page in their place ("the file is not valid JSON"). Run by
// e2e/run-web.sh. Needs app/wasm-pkg (bash tools/build_web.sh).
import { after, afterEach, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { createServer } from "vite";
import { launch } from "./browser.mjs";

const here = import.meta.dirname;
const APP = path.resolve(here, "..");
const FIXTURES = path.resolve(here, "../../examples/web");

let vite, origin;
const sessions = [];
before(async () => {
  vite = await createServer({ root: APP, configFile: path.join(APP, "vite.web.config.ts"), mode: "test", logLevel: "error", server: { port: 0, host: "127.0.0.1", strictPort: false, hmr: false } });
  await vite.listen();
  const address = vite.httpServer.address();
  origin = `http://127.0.0.1:${address.port}`;
});
afterEach(async () => {
  while (sessions.length) await sessions.pop().deleteSession().catch(() => {});
});
after(async () => {
  for (const b of sessions) await b.deleteSession().catch(() => {});
  await vite?.close();
});

describe("OWD web: the preview server", () => {
  it("serves the example and its DEM under /owd/app-files/examples/, as the built site does", async () => {
    for (const name of ["river-example.owd", "river-dem.tif"]) {
      const res = await fetch(`${origin}/owd/app-files/examples/${name}`);
      assert.equal(res.status, 200, name);
      const body = Buffer.from(await res.arrayBuffer());
      assert.ok(body.equals(fs.readFileSync(path.join(FIXTURES, name))), `${name} is the example file, not the page`);
    }
    assert.equal((await fetch(`${origin}/owd/app-files/examples/no-such-file.owd`)).status, 404);
  });

  it("Open the example opens on the preview server", async () => {
    const b = await launch();
    sessions.push(b);
    await b.url(`${origin}/owd/app-files/`);
    const tid = (id) => b.$(`[data-testid="${id}"]`);
    await b.waitUntil(async () => (await tid("start-open-example")).isExisting(), { timeout: 120000, interval: 250, timeoutMsg: "the start card" });
    await (await tid("start-open-example")).click();
    await b.waitUntil(async () => (await (await tid("file-label")).getText()).includes("river-example.owd") || (await (await tid("error")).isExisting()), { timeout: 120000, interval: 250, timeoutMsg: "the example or an error" });
    assert.equal(await (await tid("error")).isExisting(), false, (await (await tid("error")).isExisting()) ? await (await tid("error")).getText() : "");
    assert.match(await (await tid("file-label")).getText(), /river-example\.owd/);
  });
});
