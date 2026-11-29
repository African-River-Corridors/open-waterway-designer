// The sea chart layers (spec 0025): the built web app in headless Chrome, served like the live site. Run by
// e2e/run-web.sh. No test calls OpenSeaMap or GEBCO: a test server here stands in for both, and the page
// (a build in test mode) is pointed at it. Each test names the acceptance checks of the spec it covers.
import { after, afterEach, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import http from "node:http";
import path from "node:path";
import zlib from "node:zlib";
import { launch } from "./browser.mjs";
import { serve } from "./web-server.mjs";
import { press } from "./menu.mjs";

const here = import.meta.dirname;
const DIST = path.resolve(here, "../dist-web-test");

/** One 256 px RGBA PNG: the left half `left`, the right half `right`. */
function png(left, right) {
  const chunk = (type, data) => {
    const head = Buffer.alloc(4);
    head.writeUInt32BE(data.length);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(zlib.crc32(Buffer.concat([Buffer.from(type), data])));
    return Buffer.concat([head, Buffer.from(type), data, crc]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(256, 0);
  header.writeUInt32BE(256, 4);
  header.set([8, 6, 0, 0, 0], 8); // 8-bit RGBA
  const row = Buffer.concat([Buffer.from([0]), ...Array.from({ length: 256 }, (_, x) => Buffer.from(x < 128 ? left : right))]);
  const pixels = zlib.deflateSync(Buffer.concat(Array.from({ length: 256 }, () => row)));
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk("IHDR", header), chunk("IDAT", pixels), chunk("IEND", Buffer.alloc(0))]);
}

/** Stands in for both servers. Sea marks: a clear tile with one grey half. Depth: sea blue on the left, land
 * green on the right, as GEBCO colours them. Every request is kept, to read what the page sent. */
function serveSea() {
  const marks = png([0, 0, 0, 0], [128, 128, 128, 255]);
  const depth = png([40, 120, 200, 255], [51, 204, 102, 255]);
  const asked = { marks: [], depth: [] };
  const server = http.createServer((req, res) => {
    const url = new URL(req.url, "http://localhost");
    const send = (body) => res.writeHead(200, { "content-type": "image/png", "access-control-allow-origin": "*" }).end(body);
    if (url.pathname.startsWith("/seamark/")) {
      asked.marks.push(req.url);
      send(marks);
    } else if (url.pathname === "/mapserv") {
      asked.depth.push(req.url);
      send(depth);
    } else res.writeHead(404).end("not found");
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve({ server, origin: `http://127.0.0.1:${server.address().port}`, asked })));
}

let origin, server, sea;
const sessions = [];
before(async () => {
  ({ server, origin } = await serve(DIST));
  sea = await serveSea();
});
afterEach(async () => {
  while (sessions.length) await sessions.pop().deleteSession().catch(() => {});
});
after(async () => {
  for (const b of sessions) await b.deleteSession().catch(() => {});
  server?.close();
  sea?.server.close();
});

const until = (b, what, check, timeout = 60000) => b.waitUntil(check, { timeout, interval: 150, timeoutMsg: `timed out waiting for: ${what}` });
const tid = (b, id) => b.$(`[data-testid="${id}"]`);
const text = async (b, id) => (await tid(b, id)).getText();
const exists = async (b, id) => (await tid(b, id)).isExisting();
const box = (b, id) => b.execute((i) => {
  const c = document.querySelector(`[data-testid="layer-${i}"]`);
  return { checked: c.checked, disabled: c.disabled, grey: c.closest("label").classList.contains("none"), row: c.closest("label").textContent.replace(/\s+/g, " ").trim() };
}, id);
/** The sea layer's source and layer on the map, and whether its tiles are in. */
const onMap = (b, id) => b.execute((i) => {
  const m = window.__owdMap;
  return { source: !!m.getSource(i), visible: m.getLayer(i) ? m.getLayoutProperty(i, "visibility") !== "none" : false, loaded: !!m.getSource(i) && m.isSourceLoaded(i) };
}, id);

/** The app with the synthetic example open, the map over the sea off its coast, the sea layers pointed at `at`. */
async function start(at) {
  // WebGL from SwiftShader, in software: the map needs it to load tiles.
  const b = await launch();
  sessions.push(b);
  await b.url(`${origin}/owd/app`);
  await until(b, "the app", async () => (await exists(b, "file-label")) && (await exists(b, "web-label")));
  await press(b, "open-example");
  await until(b, "the example", async () => (await text(b, "file-label")).includes("river-example.owd"));
  await until(b, "the map", () => b.execute(() => !!window.__owdMap?.loaded()));
  await b.execute((o) => {
    window.__owdSeaTiles = { marks: `${o}/seamark/{z}/{x}/{y}.png`, depth: `${o}/mapserv` };
    window.__owdMap.jumpTo({ center: [-1, 2], zoom: 7 });
  }, at);
  if ((await (await tid(b, "layers-button")).getAttribute("aria-expanded")) !== "true") await (await tid(b, "layers-button")).click();
  return b;
}

describe("OWD web: the sea chart layers (spec 0025)", () => {
  it("checks 1 and 2: each layer starts off, draws its tiles and shows its credit while ticked, and both go when unticked", async () => {
    const b = await start(sea.origin);
    for (const id of ["sea-marks", "sea-depth"]) {
      assert.deepEqual(await box(b, id), { checked: false, disabled: false, grey: false, row: id === "sea-marks" ? "Sea marks" : "Sea-bed depth" });
      assert.equal((await onMap(b, id)).source, false, `${id}: no source, so no tile is asked for, while off`);
    }
    assert.equal(sea.asked.marks.length + sea.asked.depth.length, 0, "nothing asked for before a tick");
    assert.doesNotMatch(await text(b, "attribution"), /OpenSeaMap|GEBCO/);

    await (await tid(b, "layer-sea-marks")).click();
    await until(b, "the sea-mark tiles", async () => sea.asked.marks.length > 0 && (await onMap(b, "sea-marks")).loaded);
    assert.equal((await onMap(b, "sea-marks")).visible, true);
    assert.match(await text(b, "attribution"), /EOxCloudless.* \| Sea marks © OpenSeaMap contributors, data © OpenStreetMap contributors \(ODbL\)$/);

    await (await tid(b, "layer-sea-depth")).click();
    await until(b, "the depth tiles, through the page", async () => sea.asked.depth.length > 0 && (await onMap(b, "sea-depth")).loaded);
    assert.equal((await onMap(b, "sea-depth")).visible, true);
    assert.equal(await exists(b, "layer-offline-sea-depth"), false, "the land was cleared and the tile reached the map");
    assert.match(await text(b, "attribution"), /OpenSeaMap.* \| Imagery reproduced from the GEBCO_2026 Grid, .*Not for navigation$/);
    // The legend (spec 0032) lists both, and the depth with its scale in metres: ten classes from 0 m.
    await until(b, "the sea layers in the legend", async () => (await exists(b, "legend-sea-marks")) && (await exists(b, "legend-sea-depth")));
    assert.deepEqual(await b.execute(() => [...document.querySelectorAll('[data-testid="legend-sea-depth-row"] .swatch')].length), 10);
    assert.equal((await text(b, "legend-sea-depth-scale")).replace(/\s+/g, " ").trim(), "0 200 500 1000 2000 3000 4000 5000 6000 7000 m");
    const order = await b.execute(() => window.__owdMap.getStyle().layers.map((l) => l.id));
    assert.ok(order.indexOf("basemap") < order.indexOf("sea-depth") && order.indexOf("sea-depth") < order.indexOf("sea-marks") && order.indexOf("sea-marks") < order.indexOf("polygon"), "over the imagery, the depth under the marks, both under the design");

    for (const id of ["sea-marks", "sea-depth"]) await (await tid(b, `layer-${id}`)).click();
    await until(b, "both layers to go", async () => !(await onMap(b, "sea-marks")).source && !(await onMap(b, "sea-depth")).source);
    assert.equal(await exists(b, "legend-sea-depth"), false, "unticked: gone from the legend");
    assert.doesNotMatch(await text(b, "attribution"), /OpenSeaMap|GEBCO/);
    assert.equal(await b.execute(() => localStorage.getItem("owd-map-layers")), null, "both off is the default: nothing kept");
  });

  it("asks each server only for a tile by its place: no key and nothing of the design", async () => {
    // The requests of the test above, and of this one.
    const b = await start(sea.origin);
    await (await tid(b, "layer-sea-marks")).click();
    await (await tid(b, "layer-sea-depth")).click();
    await until(b, "both layers' tiles", async () => (await onMap(b, "sea-marks")).loaded && (await onMap(b, "sea-depth")).loaded);
    assert.ok(sea.asked.marks.length > 0 && sea.asked.depth.length > 0);
    for (const u of sea.asked.marks) assert.match(u, /^\/seamark\/\d+\/\d+\/\d+\.png$/, u);
    for (const u of sea.asked.depth) {
      const q = new URL(u, "http://localhost").searchParams;
      assert.deepEqual([...q.keys()].sort(), ["BBOX", "CRS", "FORMAT", "HEIGHT", "LAYERS", "REQUEST", "SERVICE", "STYLES", "TRANSPARENT", "VERSION", "WIDTH"], u);
      assert.match(q.get("BBOX"), /^-?[\d.]+(,-?[\d.]+){3}$/, u);
      assert.equal(q.get("LAYERS"), "GEBCO_LATEST_2");
    }
  });

  it("check 4: with the servers out of reach, each layer greys and says so, and the rest of the map works", async () => {
    // A port with nothing on it stands for no network.
    const closed = await new Promise((resolve) => {
      const s = http.createServer().listen(0, "127.0.0.1", () => {
        const at = `http://127.0.0.1:${s.address().port}`;
        s.close(() => resolve(at));
      });
    });
    const b = await start(closed);
    for (const id of ["sea-marks", "sea-depth"]) await (await tid(b, `layer-${id}`)).click();
    for (const id of ["sea-marks", "sea-depth"]) {
      await until(b, `${id} to say it is offline`, async () => await exists(b, `layer-offline-${id}`));
      assert.equal(await text(b, `layer-offline-${id}`), "not available offline");
      const c = await box(b, id);
      assert.deepEqual([c.checked, c.disabled, c.grey], [true, false, true], `${id}: greyed, and can still be unticked`);
    }
    // The rest of the map: the design layers still tick on and off.
    await (await tid(b, "layer-centreline")).click();
    await until(b, "the centreline to go", () => b.execute(() => window.__owdMap.getLayoutProperty("centre", "visibility") === "none"));
    assert.equal(await exists(b, "error"), false);
    // Unticked, the note goes with the layer.
    await (await tid(b, "layer-sea-marks")).click();
    await until(b, "the note to go", async () => !(await exists(b, "layer-offline-sea-marks")));
    assert.equal((await box(b, "sea-marks")).grey, false);
  });
});
