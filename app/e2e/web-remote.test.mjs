// A project read over the web: the built web app in headless Chrome, against a server on this
// machine that answers as an object store does (range-server.mjs), from another origin than the app's,
// so the CORS rule is exercised. Run by e2e/run-web.sh. The data is the synthetic web example, its DEM
// made sectioned with the CLI and padded past the size OWD reads in sections, so the worker reads it
// by range. Checked: opening from the dialog, from `#project=` and from an old `?project=` link, read
// only, the token rules (no request to the app's own host holds it, nor any Referer), each
// refusal, per-file addresses and their expiry, the design's options listed and switched for viewing,
// Run refused, and that no request goes anywhere but the project's host and the app's own.
//
// The red check: with OWD_RANGE_SERVER_IGNORE_RANGE=1 the server sends every file whole (status 200),
// as a store that ignores Range does, and the first test fails: OWD refuses to open the DEM.
import { after, afterEach, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import { execFileSync } from "node:child_process";
import { launch } from "./browser.mjs";
import { item, press, showMessage } from "./menu.mjs";
import { serve } from "./web-server.mjs";
import { noteProxy, rangeServer } from "./range-server.mjs";

const here = import.meta.dirname;
const FIXTURES = path.resolve(here, "../../examples/web");
const DIST = path.resolve(here, "../dist-web-test");
const OWD = process.env.OWD_CLI;
const TOKEN = "zzTOKENzz-5ecret";
const SECTIONED = 64 * 1024 * 1024;

/** The project folder: the example design, with a second option, and a sectioned copy of its DEM,
 * recorded in the design. */
function makeProject() {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-remote-"));
  for (const sub of ["design", "terrain", "inputs"]) fs.mkdirSync(path.join(d, sub));
  fs.copyFileSync(path.join(FIXTURES, "river-example.owd"), path.join(d, "design/reach-a.owd"));
  const tif = path.join(d, "terrain/reach-a-dem.tif");
  execFileSync(OWD, ["dem", "prepare", path.join(FIXTURES, "river-dem.tif"), "-o", tif, "--force"]);
  fs.truncateSync(tif, SECTIONED + 4096);
  execFileSync(OWD, ["import", path.join(d, "design/reach-a.owd"), "--dem", tif]);
  // Every stage fresh on this DEM: a project read over the web is not run, and a section needs fresh volumes.
  execFileSync(OWD, ["run", path.join(d, "design/reach-a.owd")]);
  execFileSync(OWD, ["option", "new", path.join(d, "design/reach-a.owd"), "Wider bed"]);
  fs.writeFileSync(path.join(d, "inputs/pools.csv"), "chainage_m,level_m\n0,31.5\n600,31.25\n");
  const project = {
    owd_project: 1,
    title: "Reach A screening",
    design: "design/reach-a.owd",
    dem: "terrain/reach-a-dem.tif",
    inputs: { centreline: null, river_polygon: null, left_bank: null, right_bank: null, water_pools: "inputs/pools.csv" },
    notes: "",
  };
  fs.writeFileSync(path.join(d, "owd-project.json"), JSON.stringify(project, null, 2));
  return { dir: d, project };
}

let app, data, fixture, proxy;
const sessions = [];
async function start(args = [], path = "/owd/app") {
  const b = await launch({ args });
  sessions.push(b);
  await b.url(`${app.origin}${path}`);
  await until(b, "the app", async () => await exists(b, "web-label"));
  await b.execute(() => {
    // Exports are downloads: keep what each would have saved, to read it.
    window.__saved = [];
    const make = URL.createObjectURL.bind(URL);
    URL.createObjectURL = (blob) => {
      window.__saved.push(blob);
      return make(blob);
    };
    window.__progress = [];
    new MutationObserver(() => {
      const line = document.querySelector("[data-testid=project-progress]")?.textContent;
      if (line && window.__progress.at(-1) !== line) window.__progress.push(line);
    }).observe(document.body, { childList: true, subtree: true, characterData: true });
  });
  return b;
}
const until = (b, what, check, timeout = 120000) => b.waitUntil(check, { timeout, interval: 200, timeoutMsg: `timed out waiting for: ${what}` });
const tid = (b, id) => b.$(`[data-testid="${id}"]`);
/** An element's text, shown or not (the "?" menu's lines are in a closed menu). */
const text = (b, id) => b.execute((id) => document.querySelector(`[data-testid="${id}"]`)?.textContent.trim() ?? "", id);
const exists = async (b, id) => (await tid(b, id)).isExisting();
const call = (b, command, args = {}) => b.execute(async (c, a) => await window.__owdPlatform.call(c, a), command, args);
const opened = (b) => until(b, "the web project", async () => (await exists(b, "project-panel")) && /reading from/.test(await text(b, "web-label")));
async function openFromDialog(b, address, remember = false) {
  await press(b, "open-web-project");
  await (await tid(b, "web-project-address")).setValue(address);
  if (remember) await (await tid(b, "web-project-remember")).click();
  await (await tid(b, "web-project-open")).click();
}
const savedTexts = (b) => b.execute(async () => Promise.all(window.__saved.map((x) => x.text())));
const remembered = (b) =>
  b.execute(
    () =>
      new Promise((resolve) => {
        const open = indexedDB.open("owd-project", 1);
        open.onupgradeneeded = () => open.result.createObjectStore("last");
        open.onsuccess = () => {
          const req = open.result.transaction("last").objectStore("last").get("folder");
          req.onsuccess = () => resolve(JSON.stringify(req.result ?? null));
          req.onerror = () => resolve("error");
        };
        open.onerror = () => resolve("error");
      }),
  );

before(async () => {
  assert.ok(OWD, "OWD_CLI names the CLI (run-web.sh sets it)");
  fixture = makeProject();
  app = await serve(DIST);
  data = await rangeServer(fixture.dir);
});
// One browser at a time: each test closes its own before the next starts.
afterEach(async () => {
  while (sessions.length) await sessions.pop().deleteSession().catch(() => {});
});
after(async () => {
  for (const b of sessions) await b.deleteSession().catch(() => {});
  for (const s of [app?.server, data?.server, proxy?.server]) {
    s?.closeAllConnections?.();
    s?.close();
  }
  if (fixture) fs.rmSync(fixture.dir, { recursive: true, force: true });
});

describe("OWD web: a project read over the web", () => {
  it("opens from a web address, reads the DEM by range only, and is read only", async () => {
    data.state.token = null;
    data.state.seen.length = 0;
    const b = await start();
    assert.match(await text(b, "web-label"), /nothing is uploaded/);
    await openFromDialog(b, `${data.origin}/files/`);
    // The red check (a server that ignores Range) fails here on OWD's refusal, not on a timeout.
    await until(b, "the web project or a refusal", async () => (await exists(b, "error")) || (await exists(b, "project-panel")));
    assert.equal(await exists(b, "error"), false, (await exists(b, "error")) ? await text(b, "error") : "");
    await opened(b);
    assert.match(await text(b, "web-label"), /Web version: reading from 127\.0\.0\.1; nothing is sent to it\./);
    assert.equal(await text(b, "web-source"), "· Reading from 127.0.0.1; nothing is sent to it.");
    assert.equal(await text(b, "project-title"), "Reach A screening");
    assert.match(await text(b, "project-folder"), /read from http:\/\/127\.0\.0\.1:\d+\/files\//);
    const snap = await call(b, "snapshot");
    assert.deepEqual(snap.warnings, [], "the DEM is the one the design recorded (its quick check, over the web)");
    assert.equal(snap.file_name, "reach-a.owd");
    assert.notEqual(await call(b, "terrain_info"), null, "the DEM is open");
    assert.equal(await (await tid(b, "project-item-dem")).getAttribute("data-state"), "loaded");
    assert.equal(await (await tid(b, "project-item-water_pools")).getAttribute("data-state"), "set");
    const progress = await b.execute(() => window.__progress);
    assert.ok(progress.some((l) => /Reading the design/.test(l)), JSON.stringify(progress));
    assert.ok(progress.some((l) => /Opening the DEM from 127\.0\.0\.1/.test(l)), JSON.stringify(progress));

    // The DEM: by range only, never whole; nothing but GET (and the browser's own OPTIONS).
    const dem = data.state.seen.filter((s) => s.path.endsWith(".tif"));
    assert.ok(dem.length > 0);
    assert.ok(dem.filter((s) => s.method === "GET").every((s) => s.range), JSON.stringify(dem.filter((s) => !s.range)));
    const demBytes = dem.reduce((n, s) => n + s.bytes, 0);
    assert.ok(demBytes < SECTIONED / 4, `${demBytes} bytes of the DEM`);
    assert.ok(data.state.seen.every((s) => s.method === "GET" || s.method === "OPTIONS"), "nothing is sent");

    // A section from the web DEM equals the same section from the same file held in the page.
    const option = (await call(b, "option_table")).rows[0].id;
    const web = await call(b, "cross_section", { option, chainage: 300 });
    const long = await call(b, "long_section", { option });
    await b.execute(async (url) => {
      const bytes = await (await fetch(url)).arrayBuffer();
      await window.__owdPlatform.call("load_input", { role: "dem", path: new File([bytes], "reach-a-dem.tif") });
    }, `${data.origin}/files/terrain/reach-a-dem.tif`);
    assert.deepEqual(await call(b, "cross_section", { option, chainage: 300 }), web);
    assert.deepEqual(await call(b, "long_section", { option }), long);

    // Save is read only: it offers a copy on this computer and says why. Cancel saves nothing.
    await b.execute(() => {
      window.__asked = [];
      window.confirm = (m) => (window.__asked.push(m), false);
    });
    await press(b, "save");
    const asked = await b.execute(() => window.__asked);
    assert.equal(asked.length, 1);
    assert.match(asked[0], /read from 127\.0\.0\.1: it is read only, and OWD never sends anything to it\. Save a copy of the design to this computer\?/);
    // Exports go to this computer (downloads), not to the address.
    await press(b, "export-csv");
    await until(b, "the CSV download", async () => (await savedTexts(b)).length > 0);
    assert.ok(data.state.seen.every((s) => s.method === "GET" || s.method === "OPTIONS"), "nothing is sent");
  });

  it("opens from #project= with a token, which reaches no request to the app's host, history, title, DOM, console, design or export, and is not remembered unasked", async () => {
    data.state.token = TOKEN;
    data.state.seen.length = 0;
    app.seen.length = 0;
    const address = `${data.origin}/files/?sv=1&tok=${TOKEN}`;
    const b = await start([], `/owd/app#project=${encodeURIComponent(address)}`);
    await opened(b);
    assert.equal(await b.execute(() => window.location.search), "");
    assert.equal(await b.execute(() => window.location.hash), `#project=${encodeURIComponent(`${data.origin}/files/`)}`, "the history entry has no token");
    // The app's own host: the page and every file of it asked, none with the token in its path, its
    // query or its Referer (the fragment is never sent, and the page's Referer is its origin only).
    assert.ok(app.seen.length > 5, JSON.stringify(app.seen));
    const leaks = app.seen.filter((s) => s.url.includes(TOKEN) || s.referer.includes(TOKEN));
    assert.deepEqual(leaks, [], "no request to the app's host holds the token");
    // strict-origin: the page names its origin, so an imagery key limited by referrer still works,
    // and never its path, query or fragment.
    const referers = [...new Set(app.seen.map((s) => s.referer).filter(Boolean))];
    assert.ok(referers.includes(`${app.origin}/`), `the page sends its origin as Referer: ${JSON.stringify(referers)}`);
    assert.deepEqual(referers.filter((r) => /\/owd\/app([?#]|$)|project=/.test(r)), [], "no Referer names the page's own address");
    assert.ok(!(await b.getUrl()).includes(TOKEN));
    assert.ok(!(await b.getTitle()).includes(TOKEN));
    assert.ok(!(await b.execute(() => document.documentElement.outerHTML)).includes(TOKEN), "the DOM holds no token");
    // Every request carried the token: the folder's files are all asked with it.
    assert.ok(data.state.seen.filter((s) => s.method === "GET").every((s) => s.query.includes(`tok=${TOKEN}`)));
    // The design as saved, an export, local storage: no token.
    await press(b, "export-geojson");
    await press(b, "export-csv");
    await until(b, "two downloads", async () => (await savedTexts(b)).length >= 2);
    for (const t of await savedTexts(b)) assert.ok(!t.includes(TOKEN) && !t.includes("127.0.0.1"), "an export holds no address");
    const last = await b.execute(() => window.localStorage.getItem("owd.lastDesign") ?? "");
    assert.ok(last.length > 0 && !last.includes(TOKEN) && !last.includes("127.0.0.1"), "the design kept for a reload holds no address");
    // Save a copy: the saved design holds no token.
    await b.execute(() => {
      window.confirm = () => true;
      window.prompt = () => "copy.owd";
      delete window.showSaveFilePicker;
    });
    const before = (await savedTexts(b)).length;
    await press(b, "save");
    await until(b, "the copy", async () => (await savedTexts(b)).length > before);
    const copy = (await savedTexts(b)).at(-1);
    // The copy names its DEM from where a copy of the project's top folder would hold it, never by an address.
    assert.equal(JSON.parse(copy).inputs.dem.path, "terrain/reach-a-dem.tif");
    assert.ok(!copy.includes(TOKEN) && !copy.includes("127.0.0.1"), "the saved design holds no address");
    await until(b, "the saved line", () => showMessage(b, "notice"));
    assert.match(await text(b, "notice"), /Saved a copy, .*, on this computer\. The project at .* is read only: nothing was sent to it\./);
    // Not remembered: the token was not ticked to be kept.
    assert.equal(await remembered(b), "null");
    // The console: nothing the page logs holds the token. (Chrome tags its own rendering and network
    // lines with the address the page was opened at, token and all: the docs say so.)
    const logs = (await b.getLogs("browser").catch(() => [])).filter((l) => l.source === "console-api" || l.source === "javascript");
    assert.ok(logs.every((l) => !String(l.message).includes(TOKEN)), JSON.stringify(logs));
  });

  it("opens an old ?project= link, then moves the address to the fragment at once, without its token; no later request holds it", async () => {
    data.state.token = TOKEN;
    app.seen.length = 0;
    const address = `${data.origin}/files/?sv=1&tok=${TOKEN}`;
    const b = await start([], `/owd/app?project=${encodeURIComponent(address)}`);
    await opened(b);
    assert.equal(await b.execute(() => window.location.search), "", "the old query is gone from the address bar");
    assert.equal(await b.execute(() => window.location.hash), `#project=${encodeURIComponent(`${data.origin}/files/`)}`);
    assert.ok(!(await b.getUrl()).includes(TOKEN));
    // The old form sends the token to the app's host in the page request itself (the docs say so); no
    // other request holds it, and no Referer does.
    assert.equal(app.seen[0].url, `/owd/app?project=${encodeURIComponent(address)}`);
    const leaks = app.seen.slice(1).filter((s) => s.url.includes(TOKEN) || s.referer.includes(TOKEN));
    assert.deepEqual(leaks, [], "no later request to the app's host holds the token");
    // Unencoded, its own query running to the end of the page's, as the old docs allowed.
    await b.url(`${app.origin}/owd/app?project=${address}`);
    await until(b, "the app", async () => await exists(b, "web-label"));
    await opened(b);
    assert.equal(await b.execute(() => window.location.hash), `#project=${encodeURIComponent(`${data.origin}/files/`)}`);
    assert.equal(await b.execute(() => window.location.search), "");
  });

  it("opens an unencoded #project= link whose address has its own query string", async () => {
    data.state.token = TOKEN;
    app.seen.length = 0;
    const b = await start([], `/owd/app#project=${data.origin}/files/owd-project.json?sv=1&tok=${TOKEN}`);
    await opened(b);
    assert.equal(await b.execute(() => window.location.hash), `#project=${encodeURIComponent(`${data.origin}/files/`)}`);
    assert.deepEqual(app.seen.filter((s) => s.url.includes(TOKEN) || s.referer.includes(TOKEN)), []);
  });

  it("remembers the address, token and all, only when asked, and Reopen opens it", async () => {
    data.state.token = TOKEN;
    const b = await start();
    await openFromDialog(b, `${data.origin}/files/owd-project.json?tok=${TOKEN}`, true);
    await opened(b);
    const kept = JSON.parse(await remembered(b));
    assert.equal(kept.address, `${data.origin}/files/owd-project.json?tok=${TOKEN}`);
    assert.equal(kept.folder, `${data.origin}/files/`);
    // A new page with nothing open: the start card offers it, without its token.
    await b.execute(() => window.localStorage.removeItem("owd.lastDesign"));
    await b.refresh();
    await until(b, "the reopen row", async () => await exists(b, "reopen-row"));
    assert.match(await text(b, "reopen-row"), /Your last project: http:\/\/127\.0\.0\.1:\d+\/files\/, read over the web\./);
    assert.ok(!(await b.execute(() => document.documentElement.outerHTML)).includes(TOKEN));
    await (await tid(b, "reopen-project")).click();
    await opened(b);
  });

  it("lists the design's options, shows the active one, switches for viewing, refuses Run, and sends nothing", async () => {
    data.state.token = null;
    const b = await start();
    await openFromDialog(b, `${data.origin}/files/`);
    await opened(b);
    data.state.seen.length = 0;
    const listed = () => b.execute(() => [...document.querySelectorAll("[data-testid=option-picker] option")].map((o) => o.textContent.trim()));
    const picked = () => b.execute(() => document.querySelector("[data-testid=option-picker] option:checked")?.textContent.trim());
    assert.deepEqual(await listed(), ["Option 1", "Wider bed"]);
    assert.equal(await picked(), "Option 1");
    assert.equal(await (await tid(b, "option-picker")).isEnabled(), true);
    // Switch: the steps show the other option; the project stays read from the web.
    await b.execute(() => {
      const s = document.querySelector("[data-testid=option-picker]");
      s.value = [...s.options].find((o) => o.textContent.trim() === "Wider bed").value;
      s.dispatchEvent(new Event("change", { bubbles: true }));
    });
    await until(b, "the switch", async () => (await call(b, "snapshot")).active_option?.name === "Wider bed");
    assert.equal(await picked(), "Wider bed");
    assert.match(await text(b, "web-source"), /Reading from 127\.0\.0\.1; nothing is sent to it\./);
    // Run, of a step or of every due one, is refused in one plain line; the design is as it was.
    const refusal = (command, args) =>
      b.execute(async (c, a) => {
        try {
          await window.__owdPlatform.call(c, a);
          return null;
        } catch (e) {
          return String(e);
        }
      }, command, args);
    for (const [command, args] of [["run_stage", { stage: "volumes", method: null }], ["run_stale", {}]]) {
      assert.match(await refusal(command, args), /^This project is read from 127\.0\.0\.1 and is read only: OWD does not run it here\. To run it, copy the project folder to this computer and open it with Open project\.$/);
    }
    assert.equal((await call(b, "snapshot")).active_option?.name, "Wider bed", "a refused run changes nothing");
    assert.equal((await call(b, "snapshot")).running, null);
    assert.ok(data.state.seen.every((s) => s.method === "GET" || s.method === "OPTIONS"), "nothing is sent");
  });

  it("says each refusal plainly, with what to do", async () => {
    data.state.token = null;
    const b = await start();
    const refused = async (address, want) => {
      await b.execute(() => document.querySelector("[data-testid=error] button")?.click());
      await openFromDialog(b, address);
      await until(b, `the refusal of ${address}`, async () => (await exists(b, "error")) && want.test(await text(b, "error")), 60000);
      assert.equal(await exists(b, "web-project-dialog"), false);
    };
    await refused(`${data.origin}/nocors/`, /the server did not allow this page to read it: the bucket needs a CORS rule that allows GET and HEAD from this origin with the Range header, and exposes Content-Range, Content-Length, Accept-Ranges and ETag/);
    await refused(`${data.origin}/noexpose/`, /did not say which bytes it holds \(no Content-Range header\)/);
    await refused(`${data.origin}/norange/`, /ignores Range requests/);
    await refused(`${data.origin}/expired/`, /^This share link has expired: ask for a new one\.$/);
    await refused(`${data.origin}/files/nothing-here/`, /There is no owd-project\.json at/);
    await refused("http://example.org/project/", /only over https/);
  });

  it("reads per-file addresses as given, and an expired one is one plain line, not a broken map", async () => {
    data.state.token = "SIGNED-1";
    // A copy of the text file whose `files` map gives each file its own address.
    const files = {
      "design/reach-a.owd": `${data.origin}/files/design/reach-a.owd?tok=SIGNED-1&X-Amz-Signature=abc`,
      "terrain/reach-a-dem.tif": `${data.origin}/files/terrain/reach-a-dem.tif?tok=SIGNED-1&X-Amz-Signature=def`,
      "inputs/pools.csv": `${data.origin}/files/inputs/pools.csv?tok=SIGNED-1&X-Amz-Signature=ghi`,
    };
    fs.writeFileSync(path.join(fixture.dir, "signed.json"), JSON.stringify({ ...fixture.project, files }));
    fs.mkdirSync(path.join(fixture.dir, "signed"), { recursive: true });
    fs.copyFileSync(path.join(fixture.dir, "signed.json"), path.join(fixture.dir, "signed/owd-project.json"));
    data.state.seen.length = 0;
    const b = await start();
    await openFromDialog(b, `${data.origin}/files/signed/owd-project.json?tok=SIGNED-1`);
    await opened(b);
    const asked = data.state.seen.filter((s) => s.method === "GET").map((s) => s.path + s.query);
    assert.ok(asked.some((q) => q.includes("X-Amz-Signature=def")), "the DEM is read at its own address");
    assert.ok(asked.filter((q) => q.includes("reach-a-dem.tif")).every((q) => q.includes("X-Amz-Signature=def")));
    // The links expire. This DEM is small enough to be read whole in its first request, so the next
    // file read is an input's: its Load is refused with 403, said in one plain line. The design, its
    // map and its DEM stay open.
    data.state.token = "SIGNED-2";
    await (await item(b, "project-load-water_pools")).click();
    await until(b, "the expiry line", async () => (await showMessage(b, "error").catch(() => false)) && (await text(b, "error")) === "This share link has expired: ask for a new one.", 30000);
    assert.notEqual(await call(b, "terrain_info"), null, "the DEM stays open");
    assert.equal((await call(b, "snapshot")).file_name, "reach-a.owd");
  });

  it("says why a DEM the server refuses could not be read, rather than opening without it as missing", async () => {
    data.state.token = null;
    const files = { "design/reach-a.owd": `${data.origin}/files/design/reach-a.owd`, "terrain/reach-a-dem.tif": `${data.origin}/fail500/terrain/reach-a-dem.tif` };
    fs.mkdirSync(path.join(fixture.dir, "down"), { recursive: true });
    fs.writeFileSync(path.join(fixture.dir, "down/owd-project.json"), JSON.stringify({ ...fixture.project, files }));
    const b = await start();
    await openFromDialog(b, `${data.origin}/files/down/`);
    // Either answer ends the wait: the test fails on the words, not on a timeout.
    await until(b, "an answer", async () => (await exists(b, "error")) || (await exists(b, "project-panel")), 60000);
    assert.equal(await exists(b, "error"), true, "the project opened with no word about its DEM");
    assert.match(await text(b, "error"), /the server at 127\.0\.0\.1 failed \(HTTP 500\)/i);
  });

  it("asks no host but the project's and the app's own while a web project is open", async () => {
    data.state.token = TOKEN;
    proxy = await noteProxy();
    // Chrome's own updates and background requests are off: only the page's and its worker's are counted.
    const b = await start([`--proxy-server=http://127.0.0.1:${proxy.port}`, "--proxy-bypass-list=<-loopback>", "--disable-background-networking", "--disable-component-update", "--disable-sync", "--disable-domain-reliability", "--disable-features=AutofillServerCommunication,OptimizationHints,MediaRouter"]);
    proxy.hosts.length = 0;
    await openFromDialog(b, `${data.origin}/files/?tok=${TOKEN}`);
    await opened(b);
    const option = (await call(b, "option_table")).rows[0].id;
    await call(b, "cross_section", { option, chainage: 300 });
    await call(b, "hillshade");
    await new Promise((r) => setTimeout(r, 2000));
    const ours = new Set([new URL(app.origin).host, new URL(data.origin).host]);
    const others = proxy.hosts.filter((h) => !ours.has(h.host));
    // The map's basemap may ask its public tile host (refused here); nothing else may be asked.
    const basemap = others.filter((h) => h.method === "CONNECT");
    assert.deepEqual(others.filter((h) => h.method !== "CONNECT"), [], "no plain request to another host");
    // The map's own basemap (the app's, before and after a web project) is the one other host the page
    // asks; Chrome's own Google services (sign-in, autofill, updates) are the browser's, not the page's.
    const chromeOwn = /(^|\.)(google\.com|googleapis\.com|gvt1\.com):443$/;
    for (const h of basemap.filter((h) => !chromeOwn.test(h.host))) assert.equal(h.host, "tiles.maps.eox.at:443");
    const dataHost = new URL(data.origin).host;
    assert.ok(
      proxy.hosts.filter((h) => h.host === dataHost).every((h) => h.method === "GET" || h.method === "OPTIONS"),
      "only GET to the project's host",
    );
    // The token went only to the project's host.
    assert.ok(proxy.hosts.filter((h) => h.query.includes(TOKEN)).every((h) => h.host === dataHost));
  });
});
