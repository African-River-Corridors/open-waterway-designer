// The map layer ticks (MAP-1), no browser. Run: node --test e2e/layers.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { LAYERS_KEY, MAP_LAYERS, STARTS_OFF, STYLE_LAYERS, defaultTicks, loadLayerTicks, parseTicks, saveLayerTicks, serialiseTicks } from "../src/lib/mapLayers.ts";

describe("the map layer ticks", () => {
  it("lists the thirty layers, each with the map layers it shows or hides", () => {
    assert.deepEqual(MAP_LAYERS.map((l) => l.label), ["River polygon", "Centreline", "Bank lines", "Design line", "Weir step line", "Channel", "Cut extent", "Constraint stretches", "Station marks", "Vessel", "Swept path", "Weirs and locks", "Pool levels", "Pool water", "Places", "Roads", "Buildings", "Settlements", "Structures", "Bridges", "Quays", "Control structures", "Navigation aids", "Transshipment points", "Other", "Terrain shading", "Contours", "Sea marks", "Sea-bed depth", "Imagery"]);
    // A kind of structure has no map layer of its own: its tick filters the Structures layer (spec 0030).
    for (const l of MAP_LAYERS) assert.ok(STYLE_LAYERS[l.id].length > 0 || l.sub === "structures-layer", l.id);
  });
  it("are all on by default but the weir step line, the cut extent, the pool levels, the pool water, the terrain shading, the contours, the buildings, the settlements and the two sea layers, and for stored text that is not ours", () => {
    assert.deepEqual(STARTS_OFF, ["weir-step-line", "cut", "pool-levels", "pool-water", "terrain-shading", "contours", "buildings", "settlements", "sea-marks", "sea-depth"]);
    // The weirs and their labels show; the pool labels wait to be asked for, their layer still in the list.
    assert.deepEqual([defaultTicks().structures, defaultTicks()["pool-levels"]], [true, false]);
    assert.ok(MAP_LAYERS.some((l) => l.id === "pool-levels"));
    for (const l of MAP_LAYERS) assert.equal(defaultTicks()[l.id], !STARTS_OFF.includes(l.id), l.id);
    for (const text of [null, "", "{", "{}", "7", '["no-such-layer"]']) assert.deepEqual(parseTicks(text), defaultTicks(), String(text));
  });
  it("round-trip through the stored text, which names only the layers turned off", () => {
    const ticks = { ...defaultTicks(), "river-polygon": false, imagery: false };
    assert.equal(serialiseTicks(ticks), '["river-polygon","imagery"]');
    assert.deepEqual(parseTicks(serialiseTicks(ticks)), ticks);
    assert.equal(serialiseTicks(defaultTicks()), null);
  });
  it("keep a layer that starts off by naming it when it is on, and read the older stored text as before", () => {
    const shaded = { ...defaultTicks(), "terrain-shading": true };
    assert.equal(serialiseTicks(shaded), '["terrain-shading"]');
    assert.deepEqual(parseTicks('["terrain-shading"]'), shaded);
    // Text stored before the terrain shading was a layer: the same layers are off, and the shading too.
    assert.deepEqual(parseTicks('["imagery"]'), { ...defaultTicks(), imagery: false });
    const both = { ...defaultTicks(), imagery: false, "terrain-shading": true };
    assert.deepEqual(parseTicks(serialiseTicks(both)), both);
    // The contours (MAP-3) start off too, and text stored before them reads as before.
    const lines = { ...defaultTicks(), contours: true };
    assert.equal(serialiseTicks(lines), '["contours"]');
    assert.deepEqual(parseTicks('["contours"]'), lines);
    assert.equal(parseTicks('["terrain-shading","imagery"]').contours, false);
    // The weirs and locks (MAP-4) start on, the pool levels and the pool water off.
    const water = { ...defaultTicks(), "pool-water": true, structures: false };
    assert.equal(serialiseTicks(water), '["structures","pool-water"]');
    assert.deepEqual(parseTicks('["structures","pool-water"]'), water);
    assert.deepEqual(parseTicks('["contours"]'), lines);
    assert.equal(parseTicks('["imagery"]')["pool-levels"], false);
    const pools = { ...defaultTicks(), "pool-levels": true };
    assert.equal(serialiseTicks(pools), '["pool-levels"]');
    assert.deepEqual(parseTicks(serialiseTicks(pools)), pools);
    // The places start on, the buildings and the settlements off (BLD-1); older text reads as before.
    const places = { ...defaultTicks(), buildings: true, places: false };
    assert.equal(serialiseTicks(places), '["places","buildings"]');
    assert.deepEqual(parseTicks('["places","buildings"]'), places);
    assert.deepEqual([parseTicks('["imagery"]').places, parseTicks('["imagery"]').buildings, parseTicks('["imagery"]').settlements], [true, false, false]);
  });
  it("are remembered, and a blocked store gives all on without an error", () => {
    const store = new Map();
    globalThis.localStorage = { getItem: (k) => store.get(k) ?? null, setItem: (k, v) => store.set(k, v), removeItem: (k) => store.delete(k) };
    saveLayerTicks({ ...defaultTicks(), centreline: false });
    assert.equal(store.get(LAYERS_KEY), '["centreline"]');
    assert.equal(loadLayerTicks().centreline, false);
    saveLayerTicks(defaultTicks());
    assert.equal(store.size, 0, "all on leaves nothing behind");
    globalThis.localStorage = {
      getItem() { throw new Error("blocked"); },
      setItem() { throw new Error("blocked"); },
      removeItem() { throw new Error("blocked"); },
    };
    assert.doesNotThrow(() => saveLayerTicks({ ...defaultTicks(), centreline: false }));
    assert.deepEqual(loadLayerTicks(), defaultTicks());
    delete globalThis.localStorage;
  });
});
