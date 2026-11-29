// The sea chart layers' rules (spec 0025), no browser. Run: node --test e2e/sea-charts.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { MAP_LAYERS, STARTS_OFF, STYLE_LAYERS, defaultTicks } from "../src/lib/mapLayers.ts";
import {
  GEBCO_WMS, SEA_DEPTH_ATTRIBUTION, SEA_DEPTH_PROTOCOL, SEA_LAYERS, SEA_MARK_ATTRIBUTION, SEA_MARK_TILES, SEA_OFFLINE, clearLand, depthTemplate, gebcoGetMap, isSea, parseDepthUrl, seaAttributions, tileBox,
} from "../src/lib/seaCharts.ts";

describe("the two sea layers", () => {
  it("are in the Layers list before the imagery, and start off", () => {
    const ids = MAP_LAYERS.map((l) => l.id);
    assert.deepEqual(ids.slice(-3), ["sea-marks", "sea-depth", "imagery"]);
    assert.deepEqual(MAP_LAYERS.filter((l) => SEA_LAYERS.includes(l.id)).map((l) => l.label), ["Sea marks", "Sea-bed depth"]);
    for (const id of SEA_LAYERS) {
      assert.ok(STARTS_OFF.includes(id), id);
      assert.equal(defaultTicks()[id], false, id);
      assert.deepEqual(STYLE_LAYERS[id], [id]);
    }
  });
  it("credit their sources only while on, as each licence asks", () => {
    assert.equal(SEA_MARK_ATTRIBUTION, "Sea marks © OpenSeaMap contributors, data © OpenStreetMap contributors (ODbL)");
    assert.ok(SEA_DEPTH_ATTRIBUTION.startsWith("Imagery reproduced from the GEBCO_2026 Grid, GEBCO Compilation Group (2026) GEBCO 2026 Grid"));
    assert.ok(SEA_DEPTH_ATTRIBUTION.endsWith("Not for navigation"), "GEBCO's terms: not for navigation");
    assert.deepEqual(seaAttributions(defaultTicks()), []);
    assert.deepEqual(seaAttributions({ ...defaultTicks(), "sea-marks": true }), [SEA_MARK_ATTRIBUTION]);
    assert.deepEqual(seaAttributions({ ...defaultTicks(), "sea-marks": true, "sea-depth": true }), [SEA_MARK_ATTRIBUTION, SEA_DEPTH_ATTRIBUTION]);
    assert.equal(SEA_OFFLINE, "not available offline");
  });
});

describe("the tile requests", () => {
  it("name only the tile's place: no key, no design data", () => {
    assert.equal(SEA_MARK_TILES, "https://tiles.openseamap.org/seamark/{z}/{x}/{y}.png");
    const url = new URL(gebcoGetMap([-1, -2, 3, 4]));
    assert.equal(`${url.origin}${url.pathname}`, GEBCO_WMS);
    assert.deepEqual([...url.searchParams.keys()].sort(), ["BBOX", "CRS", "FORMAT", "HEIGHT", "LAYERS", "REQUEST", "SERVICE", "STYLES", "TRANSPARENT", "VERSION", "WIDTH"]);
    assert.equal(url.searchParams.get("BBOX"), "-1,-2,3,4");
    assert.equal(url.searchParams.get("CRS"), "EPSG:3857");
    assert.equal(url.searchParams.get("LAYERS"), "GEBCO_LATEST_2");
    assert.doesNotMatch(url.search, /key|token/i);
  });
  it("ask for each map tile by its box in web Mercator metres", () => {
    const R = 20037508.342789244;
    assert.deepEqual(tileBox(0, 0, 0), [-R, -R, R, R]);
    assert.deepEqual(tileBox(1, 1, 0), [0, 0, R, R]);
    const [x0, y0, x1, y1] = tileBox(3, 2, 5);
    assert.ok(Math.abs(x1 - x0 - R / 4) < 1e-6 && Math.abs(y1 - y0 - R / 4) < 1e-6);
    assert.ok(Math.abs(x0 + R / 2) < 1e-6 && Math.abs(y1 + R / 4) < 1e-6);
  });
  it("go through a scheme of the page's own, so the land can be cleared first", () => {
    assert.equal(depthTemplate(), `${SEA_DEPTH_PROTOCOL}://{z}/{x}/{y}`);
    assert.deepEqual(parseDepthUrl(`${SEA_DEPTH_PROTOCOL}://7/63/61`), { z: 7, x: 63, y: 61 });
    for (const u of ["https://example.org/7/63/61", `${SEA_DEPTH_PROTOCOL}://7/63`, `${SEA_DEPTH_PROTOCOL}://7/63/61.png`]) assert.equal(parseDepthUrl(u), null, u);
  });
});

describe("the land in a depth tile", () => {
  // Colours read from a GEBCO_LATEST_2 tile on 27 Nov 2026: the sea is blue to pale cyan, the land green to tan.
  const SEA = [[8, 48, 107], [40, 120, 200], [129, 238, 238], [210, 255, 237]];
  const LAND = [[51, 204, 102], [124, 216, 125], [208, 225, 158], [254, 219, 184], [255, 255, 255]];
  it("is told from the sea by its colour", () => {
    for (const [r, g, b] of SEA) assert.ok(isSea(r, g, b), `sea ${r},${g},${b}`);
    for (const [r, g, b] of LAND) assert.ok(!isSea(r, g, b), `land ${r},${g},${b}`);
  });
  it("is made clear, and the sea is left as it was", () => {
    const px = [...SEA, ...LAND];
    const rgba = new Uint8ClampedArray(px.flatMap(([r, g, b]) => [r, g, b, 255]));
    clearLand(rgba);
    px.forEach(([r, g, b], i) => {
      const at = Array.from(rgba.slice(i * 4, i * 4 + 4));
      assert.deepEqual(at, i < SEA.length ? [r, g, b, 255] : [r, g, b, 0], `${r},${g},${b}`);
    });
  });
});
