// The map legend (spec 0032): the built web app in headless Chrome. Run by e2e/run-web.sh. One test per
// acceptance check, and one for its place beside the steps and results panels. The data is synthetic:
// the web example and buildings made here on its design line.
import { after, afterEach, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { launch, pick, settled } from "./browser.mjs";
import { press } from "./menu.mjs";
import { serve } from "./web-server.mjs";
import { STYLE_LAYERS } from "../src/lib/mapLayers.ts";

const here = import.meta.dirname;
const DIST = path.resolve(here, "../dist-web-test");
const FIXTURES = path.resolve(here, "../../examples/web");
const CLI = process.env.OWD_CLI;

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
const tick = async (b, id, on) => {
  if (!(await exists(b, "layers-list"))) await (await tid(b, "layers-button")).click();
  const box = await tid(b, `layer-${id}`);
  if ((await box.isSelected()) !== on) await box.click();
};
/** The keys of the legend's entries, in order, and the layer each belongs to. */
const entries = (b) => b.execute(() => [...document.querySelectorAll('[data-testid="map-legend"] li')].map((li) => [li.dataset.testid.replace(/^legend-/, ""), li.dataset.layer]));
const layersOf = async (b) => [...new Set((await entries(b)).map(([, layer]) => layer))];

/** The example, opened with its DEM, the legend shown. */
async function example(b) {
  await press(b, "open-example");
  await until(b, "the example", async () => (await text(b, "file-label")).includes("river-example.owd"));
  await until(b, "the DEM", async () => !(await (await tid(b, "terrain-3d")).getAttribute("disabled")));
  await until(b, "the legend", () => exists(b, "map-legend"));
}

/** The example with three pools, 1.0 m, 2.5 m and 4.0 m, as the pool water tests make it, opened with its DEM. */
async function pools(b) {
  assert.ok(CLI, "OWD_CLI must be set (run e2e/run-web.sh)");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-legend-pools-"));
  const doc = path.join(dir, "river-pools.owd");
  fs.copyFileSync(path.join(FIXTURES, "river-example.owd"), doc);
  fs.copyFileSync(path.join(FIXTURES, "river-dem.tif"), path.join(dir, "river-dem.tif"));
  fs.writeFileSync(path.join(dir, "pools.csv"), "chainage_m,level_m\n0,1.0\n1000,2.5\n2000,4.0\n");
  execFileSync(CLI, ["import", doc, "--water-pools", path.join(dir, "pools.csv")], { encoding: "utf8" });
  await pick(b, () => press(b, "open"), doc);
  await until(b, "the design", async () => (await text(b, "file-label")).includes("river-pools.owd"));
  await pick(b, tid(b, "load-dem"), path.join(FIXTURES, "river-dem.tif"));
  await until(b, "the DEM", async () => (await text(b, "data-dem")).includes("river-dem.tif"));
}

/** Six buildings on the design line (so in the cut), six 60 m beside it (near it), and six 400 m away. */
async function buildings(b) {
  const line = await b.execute(async () => (await window.__owdPlatform.call("map_geometry")).options[0].line.coordinates);
  const sq = ([lon, lat], side) => {
    const dlat = side / 111320 / 2;
    const dlon = side / (111320 * Math.cos((lat * Math.PI) / 180)) / 2;
    return [[lon - dlon, lat - dlat], [lon + dlon, lat - dlat], [lon + dlon, lat + dlat], [lon - dlon, lat + dlat], [lon - dlon, lat - dlat]];
  };
  const on = line.filter((_, i) => i % Math.max(1, Math.floor(line.length / 8)) === 0).slice(1, 7);
  const at = (dy) => on.map((c) => ({ type: "Feature", properties: { area_m2: 900, confidence: 0.9 }, geometry: { type: "Polygon", coordinates: [sq([c[0], c[1] + dy / 111320], 30)] } }));
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-legend-"));
  const file = path.join(dir, "buildings.geojson");
  fs.writeFileSync(file, JSON.stringify({ type: "FeatureCollection", features: [...at(0), ...at(60), ...at(400)] }));
  await pick(b, tid(b, "load-buildings"), file);
  await until(b, "the buildings row", async () => (await text(b, "data-buildings")).startsWith("18"));
  await tick(b, "buildings", true);
  await until(b, "the buildings on the map", async () => (await (await tid(b, "map-features")).getAttribute("data-buildings")) === "on", 60000);
  await until(b, "the buildings against the cut", async () => Number(await (await tid(b, "map-features")).getAttribute("data-cut-taken")) > 0, 60000);
  return on;
}

/** Every legend symbol that names a map layer, against what the map draws for that layer: the colour, and a
 * line's dash. Read in the page; a colour is compared as the browser resolves it. */
const symbolCheck = (b) =>
  b.execute(() => {
    const m = window.__owdMap;
    const probe = document.createElement("i");
    document.body.append(probe);
    const norm = (c) => {
      probe.style.color = "";
      probe.style.color = String(c);
      return getComputedStyle(probe).color;
    };
    const out = [];
    for (const el of document.querySelectorAll('[data-testid="map-legend"] [data-testid="legend-symbol"][data-map-layer]')) {
      const id = el.dataset.mapLayer;
      const key = el.closest("li").dataset.testid;
      const layer = m.getLayer(id);
      if (!layer) {
        out.push({ key, id, problem: "no such map layer" });
        continue;
      }
      const prop = { line: "line-color", fill: "fill-color", circle: "circle-color" }[layer.type];
      const want = m.getPaintProperty(id, prop);
      const style = getComputedStyle(el);
      const got = norm(el.tagName === "line" ? style.stroke : style.fill);
      let colours;
      if (Array.isArray(want) && JSON.stringify(want) === '["get","colour"]') colours = m.querySourceFeatures(layer.source).map((f) => norm(f.properties.colour));
      else if (Array.isArray(want)) colours = (JSON.stringify(want).match(/#[0-9a-fA-F]{3,8}\b|rgba?\([^)]*\)/g) ?? []).map(norm);
      else colours = [norm(want)];
      const ok = colours.includes(got);
      const dashed = layer.type === "line" && m.getPaintProperty(id, "line-dasharray") != null;
      const drawnDashed = el.tagName === "line" && !!el.getAttribute("stroke-dasharray");
      out.push({ key, id, got, colours: [...new Set(colours)], ok: ok && (el.tagName !== "line" || dashed === drawnDashed), dashed, drawnDashed });
    }
    probe.remove();
    return out;
  });

describe("the map legend (spec 0032)", () => {
  it("1. opens from the Legend button under the Layers button, moves, closes, and lists exactly the ticked layers with something drawn in view, in the Layers list's order", async () => {
    const b = await start();
    await example(b);
    // The Legend button sits under the Layers button.
    const [layers, legend] = await Promise.all(["layers-button", "legend-button"].map(async (id) => (await tid(b, id)).getLocation()));
    assert.ok(legend.y > layers.y, `the Legend button (${legend.y}) is under the Layers button (${layers.y})`);
    await settled(b);
    // What the map draws in view, read from the map itself: each ticked layer with a feature rendered there.
    await (await tid(b, "layers-button")).click();
    const ticked = await b.execute(() => [...document.querySelectorAll('[data-testid^="layer-"][type="checkbox"]')].filter((c) => c.checked && !c.disabled).map((c) => c.dataset.testid.replace(/^layer-/, "")));
    await (await tid(b, "layers-button")).click();
    assert.ok(ticked.length > 3, `ticked layers read from the list: ${ticked}`);
    const drawn = await b.execute(
      (ids, style) => {
        const m = window.__owdMap;
        return ids.filter((id) => {
          const ls = style[id].filter((l) => m.getLayer(l));
          if (ls.length > 0 && m.queryRenderedFeatures({ layers: ls }).length > 0) return true;
          // Weir sites with no weir are HTML markers, not map shapes, so count those inside the map (spec 0029).
          if (id !== "structures") return false;
          const box = m.getContainer().getBoundingClientRect();
          return [...document.querySelectorAll('[data-testid="site-marker"]')].some((el) => {
            const r = el.getBoundingClientRect();
            return r.right > box.left && r.left < box.right && r.bottom > box.top && r.top < box.bottom;
          });
        });
      },
      ticked.filter((id) => id !== "imagery"),
      STYLE_LAYERS,
    );
    assert.ok(drawn.includes("design-line") && drawn.includes("river-polygon"), `the example draws its line and polygon: ${drawn}`);
    assert.deepEqual(await layersOf(b), drawn, "the legend lists the ticked layers drawn in view, in the Layers list's order");
    // It moves by its bar, and stays moved; it closes, and opens again from the button.
    const before = await (await tid(b, "map-legend")).getLocation();
    await (await tid(b, "map-legend-bar")).dragAndDrop({ x: 120, y: 40 });
    const moved = await (await tid(b, "map-legend")).getLocation();
    assert.ok(moved.x > before.x + 60 && moved.y > before.y + 20, `moved from ${JSON.stringify(before)} to ${JSON.stringify(moved)}`);
    await (await tid(b, "map-legend-close")).click();
    await until(b, "the legend closed", async () => !(await exists(b, "map-legend")));
    await (await tid(b, "legend-button")).click();
    await until(b, "the legend open again", () => exists(b, "map-legend"));
    const back = await (await tid(b, "map-legend")).getLocation();
    assert.deepEqual([back.x, back.y], [moved.x, moved.y], "it opens where it was left");
  });

  it("2. untick Buildings: its three entries go; tick it: they come back", async () => {
    const b = await start();
    await example(b);
    await buildings(b);
    const kinds = ["building-taken", "building-near", "building-severed"];
    await until(b, "the building entries", async () => (await Promise.all(kinds.map((k) => exists(b, `legend-${k}`)))).every(Boolean));
    assert.match(await text(b, "legend-building-taken"), /Building in the cut/);
    await tick(b, "buildings", false);
    await until(b, "no building entry", async () => !(await layersOf(b)).includes("buildings"));
    for (const k of kinds) assert.equal(await exists(b, `legend-${k}`), false, k);
    await tick(b, "buildings", true);
    await until(b, "the building entries again", async () => (await Promise.all(kinds.map((k) => exists(b, `legend-${k}`)))).every(Boolean));
  });

  it("3. each entry's colour and line style match the map's, in the light and the dark theme", async () => {
    const b = await start();
    await example(b);
    await buildings(b);
    await tick(b, "pool-levels", true);
    await settled(b);
    for (const theme of ["light", "dark"]) {
      await b.execute((t) => (document.documentElement.dataset.theme = t), theme);
      await new Promise((r) => setTimeout(r, 300));
      const checks = await symbolCheck(b);
      const named = checks.map((c) => c.id);
      for (const id of ["options", "polygon", "centre", "buildings-fill", "ticks"]) assert.ok(named.includes(id), `${theme}: the legend has a symbol for ${id}: ${named}`);
      assert.deepEqual(checks.filter((c) => !c.ok), [], `${theme}: every symbol matches the map`);
    }
    // Loaded in the dark theme: the same.
    await b.execute(() => localStorage.setItem("owd-theme", "dark"));
    await b.refresh();
    await until(b, "the app", async () => (await exists(b, "file-label")) && (await exists(b, "web-label")));
    await until(b, "the legend", () => exists(b, "legend-centreline"));
    await settled(b);
    const checks = await symbolCheck(b);
    assert.ok(checks.length > 2, `symbols to check: ${checks.length}`);
    assert.deepEqual(checks.filter((c) => !c.ok), [], "dark at load: every symbol matches the map");
  });

  it("4. two design lines: one entry for each, named", async () => {
    const b = await start();
    // The engine keeps one design line per run (spec 0017). The map is given a second, 150 m north of the
    // first, by wrapping the session's answer in the page: the legend is what is under test.
    await b.execute(() => {
      const p = window.__owdPlatform;
      const call = p.call.bind(p);
      p.call = async (command, args) => {
        const r = await call(command, args);
        if (command !== "map_geometry" || !r?.options?.length) return r;
        const o = r.options[0];
        const north = (c) => [c[0], c[1] + 150 / 111320];
        const second = { ...o, id: "second", name: "Option B", line: { ...o.line, coordinates: o.line.coordinates.map(north) }, ticks: [], tight_bends: [] };
        return { ...r, options: [{ ...o, name: "Option A" }, second] };
      };
    });
    await example(b);
    await until(b, "two design lines in the legend", async () => (await b.$$('[data-testid^="legend-option-"]')).length === 2);
    const names = await b.execute(() => [...document.querySelectorAll('[data-testid^="legend-option-"]')].map((e) => e.textContent.trim()));
    assert.deepEqual(names, ["Design line, option A", "Design line, option B"]);
    const colours = await b.execute(() => [...document.querySelectorAll('[data-testid^="legend-option-"] [data-testid="legend-symbol"]')].map((e) => getComputedStyle(e).stroke));
    assert.notEqual(colours[0], colours[1], "each line its own colour");
  });

  it("5. the pool water shows its colour scale in metres", async () => {
    const b = await start();
    await pools(b);
    await until(b, "the pool water tick", async () => {
      if (!(await exists(b, "layers-list"))) await (await tid(b, "layers-button")).click();
      return !(await (await tid(b, "layer-pool-water")).getAttribute("disabled"));
    });
    await tick(b, "pool-water", true);
    await until(b, "the pool water", async () => (await (await tid(b, "plan-map")).getAttribute("data-pool-water")) === "on", 120000);
    await until(b, "the pool water in the legend", () => exists(b, "legend-pool-water-scale"));
    const scale = await b.execute(() => {
      const li = document.querySelector('[data-testid="legend-pool-water"]');
      const bar = li.querySelector('[data-testid="legend-pool-water-scale"]');
      return { text: li.innerText.replace(/\s+/g, " ").trim(), background: getComputedStyle(bar).backgroundImage, width: bar.getBoundingClientRect().width };
    });
    assert.match(scale.text, /^Pool water, by depth 0 m \d+(\.\d+)? m and deeper$/);
    assert.match(scale.background, /^linear-gradient/);
    assert.ok((scale.background.match(/rgba?\(/g) ?? []).length >= 2, `colours along the scale: ${scale.background}`);
    assert.ok(scale.width > 60, `a scale wide enough to read: ${scale.width}`);
  });

  it("6. pan to where no buildings are: the building entries go, and come back over them", async () => {
    const b = await start();
    await example(b);
    const on = await buildings(b);
    await until(b, "the building entries", () => exists(b, "legend-building-taken"));
    // 20 km south of the river, at the same zoom: no building in view.
    await b.execute((c) => void window.__owdMap.jumpTo({ center: [c[0], c[1] - 0.18], zoom: 14 }), on[0]);
    await until(b, "no building entry", async () => !(await layersOf(b)).includes("buildings"));
    await b.execute((c) => void window.__owdMap.jumpTo({ center: c, zoom: 14 }), on[2]);
    await until(b, "the building entries over them", () => exists(b, "legend-building-taken"));
  });

  it("sits clear of the steps panel and the results panel, where it starts and when dragged towards them", async () => {
    const b = await start();
    await example(b);
    await until(b, "the steps panel", () => exists(b, "steps-panel"));
    const clear = () =>
      b.execute(() => {
        const legend = document.querySelector('[data-testid="map-legend"]').getBoundingClientRect();
        const r = (id) => document.querySelector(`[data-testid="${id}"]`)?.getBoundingClientRect() ?? null;
        const steps = r("steps-panel");
        const results = r("results-panel");
        const overlap = (a, p) => !!p && p.width > 0 && p.height > 0 && a.left < p.right && p.left < a.right && a.top < p.bottom && p.top < a.bottom;
        return { steps: overlap(legend, steps), results: overlap(legend, results), legend: [legend.left, legend.top, legend.right, legend.bottom], panels: [steps && [steps.left, steps.top, steps.right, steps.bottom], results && [results.left, results.top, results.right, results.bottom]] };
      });
    let c = await clear();
    assert.ok(c.panels[0] && c.panels[1], `both panels are shown: ${JSON.stringify(c)}`);
    assert.deepEqual([c.steps, c.results], [false, false], JSON.stringify(c));
    const first = c.legend;
    // Dragged hard left and down, as far as the window goes: it stops at the steps panel's edge and above
    // the results panel.
    const to = await b.execute(() => {
      const r = document.querySelector('[data-testid="map-legend-bar"]').getBoundingClientRect();
      return { x: Math.round(10 - (r.left + r.width / 2)), y: Math.round(window.innerHeight - 10 - (r.top + r.height / 2)) };
    });
    await (await tid(b, "map-legend-bar")).dragAndDrop(to);
    c = await clear();
    assert.ok(c.legend[3] > first[3] + 100, `it moved down: from ${first} to ${c.legend}`);
    assert.deepEqual([c.steps, c.results], [false, false], JSON.stringify(c));
  });
});
