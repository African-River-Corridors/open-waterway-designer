// The structures layer in the web app (spec 0030): the built web app in headless Chrome. Run by e2e/run-web.sh.
// Each test makes a project folder in the Origin Private File System, as web-project.test.mjs does: the
// synthetic web example, the example layer of the repository (one structure of each kind), and a glTF model
// made in the test. Spec 0030's checks: each kind draws in 2D; the model in 3D at true size and a box for the
// others; the design holds the layer's path and hash, not the structures; a layer edited outside OWD says the
// structures changed and draws the new ones; a structure added on the map with a model is written to the
// layer and its model copied into models/; an unknown field survives; every row says "shown, not checked".
import { after, afterEach, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { launch } from "./browser.mjs";
import { item, press, showMessage } from "./menu.mjs";
import { serve } from "./web-server.mjs";
import { boxGlb } from "./synthetic-gltf.mjs";

const here = import.meta.dirname;
const FIXTURES = path.resolve(here, "../../examples/web");
const DIST = path.resolve(here, "../dist-web-test");
const DEM = fs.readFileSync(path.join(FIXTURES, "river-dem.tif"));
const FOLDER = "zz-structures-project";
const LAYER_PATH = "structures/structures.geojson";
const SHOTS = process.env.OWD_WEB_SHOTS;

/** The repository's example layer, its navigation aid's model a GLB made here (2 m by 5 m tall by 2 m). */
function exampleLayer() {
  const l = JSON.parse(fs.readFileSync(path.resolve(here, "../../examples/structures-layer/structures/structures.geojson"), "utf8"));
  l.features[3].properties.model = { path: "../models/marker.glb", scale: 1 };
  return l;
}
const sha = (text) => crypto.createHash("sha256").update(text).digest("hex");
/** The web example's design, naming the layer by path and hash, as a design saved in the project would. */
function designFor(layerText, count) {
  const d = JSON.parse(fs.readFileSync(path.join(FIXTURES, "river-example.owd"), "utf8"));
  d.inputs.structures_layer = { path: `../${LAYER_PATH}`, sha256: sha(layerText), count, crs: "WGS 84 / UTM zone 30N", standard_version: "1.0" };
  return JSON.stringify(d, null, 2);
}
const b64 = (bytes) => ({ base64: Buffer.from(bytes).toString("base64") });
function projectFiles(layer = exampleLayer()) {
  const text = JSON.stringify(layer, null, 2);
  return {
    "owd-project.json": JSON.stringify({ owd_project: 1, title: "Structures", design: "design/reach.owd", dem: "terrain/river-dem.tif", inputs: {} }, null, 2),
    "design/reach.owd": designFor(text, layer.features.length),
    "terrain/river-dem.tif": b64(DEM),
    [LAYER_PATH]: text,
    "models/marker.glb": b64(boxGlb(2, 5, 2)),
  };
}

let origin, server;
const sessions = [];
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
const attr = async (b, name) => (await tid(b, "map-structures-layer")).getAttribute(name);
const snapshot = (b) => b.execute(async () => await window.__owdPlatform.call("snapshot"));

/** Make the folder in the Origin Private File System, and have the folder dialog answer with it. */
async function folder(b, files) {
  await b.execute(
    async (name, files) => {
      const root = await navigator.storage.getDirectory();
      await root.removeEntry(name, { recursive: true }).catch(() => {});
      const dir = await root.getDirectoryHandle(name, { create: true });
      for (const [p, data] of Object.entries(files)) {
        const names = p.split("/");
        const file = names.pop();
        let at = dir;
        for (const n of names) at = await at.getDirectoryHandle(n, { create: true });
        const w = await (await at.getFileHandle(file, { create: true })).createWritable();
        await w.write(typeof data === "string" ? data : Uint8Array.from(atob(data.base64), (c) => c.charCodeAt(0)));
        await w.close();
      }
      window.showDirectoryPicker = async () => dir;
    },
    FOLDER,
    files,
  );
}
/** Write one file of the folder, as an editor outside OWD would. */
const writeFile = (b, p, data) =>
  b.execute(
    async (name, p, data) => {
      let at = await (await navigator.storage.getDirectory()).getDirectoryHandle(name);
      const names = p.split("/");
      const file = names.pop();
      for (const n of names) at = await at.getDirectoryHandle(n, { create: true });
      const w = await (await at.getFileHandle(file, { create: true })).createWritable();
      await w.write(data);
      await w.close();
    },
    FOLDER,
    p,
    data,
  );
/** A file of the folder as text, or null when it is not there. */
const fileText = (b, p) =>
  b.execute(
    async (name, p) => {
      try {
        let at = await (await navigator.storage.getDirectory()).getDirectoryHandle(name);
        const names = p.split("/");
        const file = names.pop();
        for (const n of names) at = await at.getDirectoryHandle(n);
        return await (await (await at.getFileHandle(file)).getFile()).text();
      } catch {
        return null;
      }
    },
    FOLDER,
    p,
  );
async function openProject(b) {
  await press(b, "open-project");
  await until(b, "the project's design", async () => (await text(b, "file-label")).includes("reach.owd"));
}
const box = (b, id) =>
  b.execute((i) => {
    const c = document.querySelector(`[data-testid="layer-${i}"]`);
    return c ? { checked: c.checked, disabled: c.disabled, row: c.closest("label").textContent.replace(/\s+/g, " ").trim() } : null;
  }, id);

describe("the structures layer (spec 0030)", () => {
  it("each kind draws in 2D with a tick per kind; in 3D the model at true size and a box for each other; the design holds the path and hash; every row says shown, not checked", async () => {
    const b = await start();
    await folder(b, projectFiles());
    await openProject(b);
    await until(b, "the layer attached", async () => (await snapshot(b)).structures_layer?.attached === true);
    // Step 1 says what is loaded.
    assert.equal(await (await item(b, "data-structures_layer")).getText(), "6 structures");
    // The design holds the reference only.
    const rec = (await snapshot(b)).document.inputs.structures_layer;
    assert.deepEqual([rec.path, rec.count, rec.standard_version], [`../${LAYER_PATH}`, 6, "1.0"]);
    assert.equal(JSON.stringify((await snapshot(b)).document).includes("Ferry Road bridge"), false, "the design copies no structure in");

    // 2D: one footprint and one name for each, of every kind.
    await until(b, "six structures in 2D", async () => (await attr(b, "data-drawn")) === "6");
    assert.equal(await attr(b, "data-kinds"), "bridge quay control_structure navigation_aid transshipment_point other");
    assert.equal(await b.execute(() => document.querySelectorAll("[data-testid=structure-label]").length), 6);
    // The Layers list: a Structures tick, and a tick per kind.
    await (await tid(b, "layers-button")).click();
    assert.deepEqual(await box(b, "structures-layer"), { checked: true, disabled: false, row: "Structures" });
    assert.deepEqual(await box(b, "structures-kind-bridge"), { checked: true, disabled: false, row: "Bridges" });
    await (await tid(b, "layer-structures-kind-bridge")).click();
    await until(b, "the bridge hidden", async () => (await attr(b, "data-drawn")) === "5" && !(await attr(b, "data-kinds")).includes("bridge"));
    await (await tid(b, "layer-structures-kind-bridge")).click();
    await until(b, "the bridge back", async () => (await attr(b, "data-drawn")) === "6");
    await (await tid(b, "layer-structures-layer")).click();
    await until(b, "every structure hidden", async () => (await attr(b, "data-drawn")) === "0");
    assert.equal(await box(b, "structures-kind-quay").then((x) => x.disabled), true, "a kind's tick waits for the layer's");
    await (await tid(b, "layer-structures-layer")).click();
    await until(b, "every structure back", async () => (await attr(b, "data-drawn")) === "6");
    await (await tid(b, "layers-button")).click();

    // 3D: the navigation aid's model at true size, read from the project's models/ folder; a box for the five others.
    await until(b, "the DEM", async () => !(await (await tid(b, "terrain-3d")).getAttribute("disabled")));
    await (await tid(b, "terrain-3d")).click();
    await until(b, "the model and the boxes in 3D", async () => (await attr(b, "data-boxes")) === "5" && (await attr(b, "data-models")) === "marker-1:2.00x5.00x2.00", 90000).catch(async (e) => {
      throw new Error(`${e.message}: boxes ${await attr(b, "data-boxes")}, models ${await attr(b, "data-models")}, missing ${await attr(b, "data-models-missing")}`);
    });
    await until(b, "the model drawn", async () => Number(await attr(b, "data-model-frames")) > 0);
    if (SHOTS) {
      await b.saveScreenshot(path.join(SHOTS, "structures-3d.png"));
      // Close to the navigation aid's model and the weir's box.
      const at = (await snapshot(b)).structures_layer.structures[3].lon_lat;
      await b.execute((at) => void window.__owdMap.jumpTo({ center: at, zoom: 18.6, pitch: 62, bearing: 30 }), at);
      await new Promise((r) => setTimeout(r, 4000));
      await b.saveScreenshot(path.join(SHOTS, "structures-3d-model.png"));
    }
    await (await tid(b, "terrain-3d")).click();
    await until(b, "flat again", async () => (await attr(b, "data-boxes")) === "0");

    // The Structures tab of the results panel: one row per structure, each "shown, not checked"; a row moves the map.
    await press(b, "results-tab-structures");
    const rows = await b.execute(() => [...document.querySelectorAll("[data-testid=structure-row]")].map((r) => r.textContent.replace(/\s+/g, " ").trim()));
    assert.equal(rows.length, 6);
    for (const r of rows) assert.match(r, /shown, not checked/);
    assert.match(rows[0], /Ferry Road bridge/);
    const row = (await b.$$("[data-testid=structure-row]"))[4];
    await row.click();
    await until(b, "the map at the structure", async () => (await (await tid(b, "plan-map")).getAttribute("data-focus")) === "structure:transfer-1");
    // The card says it too.
    assert.match(await text(b, "structure-card"), /Offshore transfer point[\s\S]*shown, not checked/);
  });

  it("a layer edited outside OWD: reopened, the app says the structures changed and draws the new ones; no step goes stale", async () => {
    const b = await start();
    await folder(b, projectFiles());
    await openProject(b);
    await until(b, "six structures", async () => (await attr(b, "data-drawn")) === "6");
    const statuses = (await snapshot(b)).stages.map((s) => `${s.name}:${s.status}`);
    const edited = exampleLayer();
    edited.features.push({ type: "Feature", id: "aid-2", geometry: { type: "Point", coordinates: [503000, 599700] }, properties: { id: "aid-2", name: "Channel marker 2", kind: "navigation_aid", status: "proposed", source: { name: "edited outside OWD" }, checked: false } });
    await writeFile(b, LAYER_PATH, JSON.stringify(edited));
    // Opening re-points the design's DEM into the project, an unsaved change: open again and discard it.
    await b.execute(() => {
      window.confirm = () => true;
    });
    await openProject(b);
    await until(b, "seven structures", async () => (await attr(b, "data-drawn")) === "7");
    assert.equal(await showMessage(b, "structures-changed"), true, "the message bar says the structures changed");
    assert.match(await text(b, "structures-changed"), /structures changed/);
    const snap = await snapshot(b);
    assert.equal(snap.document.inputs.structures_layer.count, 7);
    assert.deepEqual(snap.stages.map((s) => `${s.name}:${s.status}`), statuses, "no step goes stale");
  });

  it("add a transshipment point with a glTF model: written to the layer file, the model copied into models/, an unknown field kept", async () => {
    const b = await start();
    await folder(b, projectFiles());
    await openProject(b);
    await until(b, "six structures", async () => (await attr(b, "data-drawn")) === "6");
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-structures-"));
    const model = path.join(dir, "barge.glb");
    fs.writeFileSync(model, boxGlb(12, 4, 40));
    await press(b, "add-structure");
    await (await item(b, "structure-kind")).selectByAttribute("value", "transshipment_point");
    await (await tid(b, "structure-name")).setValue("Barge transfer");
    await (await tid(b, "structure-lon")).setValue("-2.955");
    await (await tid(b, "structure-lat")).setValue("5.418");
    await (await tid(b, "structure-heading")).setValue("90");
    await (await tid(b, "structure-model")).setValue(model);
    await (await tid(b, "structure-add-save")).click();
    await until(b, "seven structures", async () => (await attr(b, "data-drawn")) === "7");
    // The layer file in the project folder holds it, with its model under models/; the rest is as it was.
    const layer = JSON.parse(await fileText(b, LAYER_PATH));
    const added = layer.features.at(-1);
    assert.equal(added.properties.name, "Barge transfer");
    assert.equal(added.properties.kind, "transshipment_point");
    assert.equal(added.properties.checked, false);
    assert.equal(added.properties.model.path, "../models/barge.glb");
    assert.ok(added.geometry.coordinates[0] > 400000, "written in the layer's own CRS (UTM)");
    assert.equal(layer.producer, "hand-written example, synthetic data", "an unknown member is kept");
    assert.equal(layer.features[1].properties.owner_ref, "synthetic-7", "an unknown field is kept");
    assert.notEqual(await fileText(b, "models/barge.glb"), null, "the model is copied into models/");
    // The design records the new layer.
    const rec = (await snapshot(b)).document.inputs.structures_layer;
    assert.equal(rec.count, 7);
    // In 3D the new model stands at its true size: 12 m across, 4 m tall, 40 m long.
    await until(b, "the DEM", async () => !(await (await tid(b, "terrain-3d")).getAttribute("disabled")));
    await (await tid(b, "terrain-3d")).click();
    await until(b, "two models", async () => (await attr(b, "data-models")) === "marker-1:2.00x5.00x2.00 transshipment-point-1:12.00x4.00x40.00", 90000).catch(async (e) => {
      throw new Error(`${e.message}: models ${await attr(b, "data-models")}, missing ${await attr(b, "data-models-missing")}`);
    });
  });

  it("a design at the top of the project: the structure goes into the project's structures/, and a failed write leaves the design as it was", async () => {
    const b = await start();
    const d = JSON.parse(fs.readFileSync(path.join(FIXTURES, "river-example.owd"), "utf8"));
    // The project has no design/ folder; "structures" is a file, so the first write into structures/ fails.
    await folder(b, {
      "owd-project.json": JSON.stringify({ owd_project: 1, title: "Top level", design: "reach.owd", dem: "terrain/river-dem.tif", inputs: {} }, null, 2),
      "reach.owd": JSON.stringify(d, null, 2),
      "terrain/river-dem.tif": b64(DEM),
      structures: "not a folder",
    });
    await openProject(b);
    const transfer = { type: "Feature", geometry: { type: "Point", coordinates: [-2.955, 5.418] }, properties: { id: "transshipment-point-1", name: "Barge transfer", kind: "transshipment_point", status: "proposed", source: { name: "added in OWD" }, checked: false } };
    const add = () => b.execute(async (f) => window.__owdPlatform.call("add_structure", { structure: f, model: null }).then(() => "added", (e) => String(e)), transfer);
    const before = (await snapshot(b)).document;
    assert.match(await add(), /cannot write structures\/structures\.geojson/);
    assert.deepEqual((await snapshot(b)).document, before, "the design records no layer that was never written");
    // With the folder there, the same structure is written inside the project and the design records it from the top level.
    await b.execute(async (name) => {
      const dir = await (await navigator.storage.getDirectory()).getDirectoryHandle(name);
      await dir.removeEntry("structures");
    }, FOLDER);
    assert.equal(await add(), "added");
    assert.equal(JSON.parse(await fileText(b, LAYER_PATH)).features.length, 1);
    assert.equal((await snapshot(b)).document.inputs.structures_layer.path, LAYER_PATH);
  });

  it("a design naming a layer outside the project: the project opens, says so, and reads nothing from outside", async () => {
    const b = await start();
    const files = projectFiles();
    const d = JSON.parse(files["design/reach.owd"]);
    d.inputs.structures_layer.path = "../../elsewhere/structures.geojson";
    files["design/reach.owd"] = JSON.stringify(d, null, 2);
    await folder(b, files);
    await openProject(b);
    const snap = await snapshot(b);
    assert.equal(snap.structures_layer.attached, false);
    assert.ok(snap.warnings.some((w) => w.includes("outside the project folder")), JSON.stringify(snap.warnings));
    assert.ok(snap.document.inputs.dem, "the rest of the project opened: the DEM");
  });
});
