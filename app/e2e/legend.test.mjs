// The map legend's rules (spec 0032), no browser. Run: node --test e2e/legend.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { boxOf, inside, joinBoxes, legendList, meets, optionEntryName, rampStops } from "../src/lib/legend.ts";
import { defaultTicks } from "../src/lib/mapLayers.ts";
import { structuresBox } from "../src/lib/structures.ts";

const entry = (key, layer) => ({ key, layer, name: key, symbol: { kind: "none" } });

describe("the map legend", () => {
  it("lists only the layers ticked on with something drawn, in the Layers list's order, each layer's entries in their order", () => {
    const all = [entry("weir", "structures"), entry("option-a", "design-line"), entry("option-b", "design-line"), entry("polygon", "river-polygon"), entry("building", "buildings"), entry("bank", "bank-lines")];
    const ticks = { ...defaultTicks(), buildings: false };
    const drawn = { structures: true, "design-line": true, "river-polygon": true, buildings: true, "bank-lines": false };
    assert.deepEqual(legendList(all, ticks, drawn).map((e) => e.key), ["polygon", "option-a", "option-b", "weir"]);
    assert.deepEqual(legendList(all, { ...ticks, buildings: true }, drawn).map((e) => e.key), ["polygon", "option-a", "option-b", "weir", "building"]);
    assert.deepEqual(legendList(all, ticks, {}), []);
  });
  it("finds the box round any GeoJSON coordinates, and tells when two boxes meet", () => {
    assert.deepEqual(boxOf([[[1, 2], [3, -1]], [[0, 5]]]), [0, -1, 3, 5]);
    assert.deepEqual(boxOf([4, 5]), [4, 5, 4, 5]);
    assert.equal(boxOf([]), null);
    assert.equal(boxOf(undefined), null);
    assert.deepEqual(joinBoxes([null, [0, 0, 1, 1], [2, -1, 3, 0]]), [0, -1, 3, 1]);
    assert.equal(joinBoxes([null]), null);
    assert.equal(meets([0, 0, 1, 1], [1, 1, 2, 2]), true, "a shared corner");
    assert.equal(meets([0, 0, 1, 1], [1.1, 0, 2, 1]), false);
    assert.equal(meets(null, [0, 0, 1, 1]), false);
    assert.equal(inside([0.5, 0.5], [0, 0, 1, 1]), true);
    assert.equal(inside([1.5, 0.5], [0, 0, 1, 1]), false);
  });
  it("counts the weir sites that hold no weir as drawn by the structures layer, so a design with sites alone shows its legend", () => {
    const site = (id, position, used) => ({ id, site_use: "candidate", river_km: 1, position, used });
    const ring = [[0, 0], [0.1, 0], [0.1, 0.1], [0, 0.1], [0, 0]];
    const weir = { number: 1, position: [0.05, 0.05], parts: [{ kind: "weir", ring, top_m: 2 }] };
    const sitesOnly = { model: {}, pools: [], weirs: [], sites: [site("W1", [2, 3], false), site("W2", [4, 1], false)] };
    assert.deepEqual(structuresBox(sitesOnly), [2, 1, 4, 3]);
    assert.equal(meets(structuresBox(sitesOnly), [4.1, 3.1, 5, 4]), false, "a view clear of the sites shows none");
    assert.equal(meets(structuresBox(sitesOnly), [3.9, 0.9, 4.1, 1.1]), true);
    // A site that holds a weir is drawn as the weir, not as a site mark.
    assert.deepEqual(structuresBox({ ...sitesOnly, weirs: [weir], sites: [site("W1", [2, 3], false), site("W2", [9, 9], true)] }), [0, 0, 2, 3]);
    assert.deepEqual(structuresBox({ ...sitesOnly, weirs: [weir], sites: [] }), [0, 0, 0.1, 0.1]);
    assert.equal(structuresBox({ ...sitesOnly, sites: [site("W1", [2, 3], true)] }), null);
    assert.equal(structuresBox(null), null);
  });
  it("names a design line's entry plainly, and lays a depth scale out from its stops", () => {
    assert.equal(optionEntryName("Option B"), "Design line, option B");
    assert.equal(optionEntryName("Rolling circle"), "Design line, rolling circle");
    assert.equal(optionEntryName("Design line 2"), "Design line 2");
    assert.deepEqual(rampStops([[0, "a"], [2.5, "b"], [10, "c"]]), [[0, "a"], [0.25, "b"], [1, "c"]]);
    assert.deepEqual(rampStops([[0, "a"]]), [[0, "a"]]);
  });
});
