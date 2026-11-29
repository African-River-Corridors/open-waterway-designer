// The structures layer on the map (spec 0030): the pure helpers, no browser. The glTF models are made here.
// Run: node --test e2e/structures-layer.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { boxGlb } from "./synthetic-gltf.mjs";
import { NOT_CHECKED, SL_KINDS, footprint, local, modelFootprint, modelSize, modelToMercator, newStructure, nextId, readGltf, rectangle, structureRows } from "../src/lib/structuresLayer.ts";

const near = (a, b, tol = 1e-6) => assert.ok(Math.abs(a - b) < tol, `${a} is not ${b}`);
const at = [-2.99, 5.42];
const structure = (over = {}) => ({ id: "s", name: "S", kind: "quay", kind_label: "Quay", status: "existing", geometry: { type: "Point", coordinates: at }, lon_lat: at, heading_deg: 0, level_m: null, dimensions: null, model: null, source: null, checked: false, note: NOT_CHECKED, properties: {}, ...over });

describe("the structures layer (spec 0030)", () => {
  it("knows the six kinds of the standard, in its order", () => {
    assert.deepEqual(SL_KINDS.map((k) => k.kind), ["bridge", "quay", "control_structure", "navigation_aid", "transshipment_point", "other"]);
  });
  it("reads a GLB made in the test: its triangles and its box, with the node's scale and turn", () => {
    const m = readGltf(boxGlb(2, 5, 3));
    assert.equal(m.triangles, 12);
    assert.deepEqual(m.min, [-1, 0, -1.5]);
    assert.deepEqual(m.max, [1, 5, 1.5]);
    // A node that doubles it and turns it a quarter about y: x and z swap.
    const s = Math.SQRT1_2;
    const t = readGltf(boxGlb(2, 5, 3, { scale: [2, 2, 2], rotation: [0, s, 0, s] }));
    near(t.max[0] - t.min[0], 6, 1e-5);
    near(t.max[1] - t.min[1], 10, 1e-5);
    near(t.max[2] - t.min[2], 4, 1e-5);
  });
  it("reads the example's .gltf with its buffer as a data URI, and refuses what is not glTF 2.0", () => {
    const file = path.resolve(import.meta.dirname, "../../examples/structures-layer/models/marker.gltf");
    const m = readGltf(new Uint8Array(fs.readFileSync(file)));
    assert.equal(m.triangles, 12);
    assert.deepEqual(modelSize(m, 1), [2, 5, 2]);
    assert.throws(() => readGltf(new TextEncoder().encode(JSON.stringify({ asset: { version: "1.0" } }))), /not glTF 2.0/);
  });
  it("draws a point as a rectangle of its length and width on its heading, and a line widened to its width", () => {
    const [ring] = footprint(structure({ heading_deg: 90, dimensions: { length_m: 80, width_m: 30 } }));
    assert.equal(ring.length, 5);
    const [e, n] = local(ring[0], ring[1]);
    near(e, 80, 1e-3);
    near(n, 0, 1e-3);
    const line = footprint(structure({ geometry: { type: "LineString", coordinates: [at, [at[0], at[1] + 150 / 111_320]] }, dimensions: { width_m: 8 } }));
    assert.equal(line.length, 1);
    const [a, b] = [local(line[0][0], line[0][1]), local(line[0][1], line[0][2])];
    near(Math.hypot(...a), 150, 1e-3);
    near(Math.hypot(...b), 8, 1e-3);
  });
  it("puts a model's footprint where its box lies, turned by its heading", () => {
    const box = { min: [-1, 0, -10], max: [1, 5, 0] }; // 10 m long, ahead of its origin (−z is forward)
    const ring = modelFootprint({ path: "m.glb", lon_lat: at, heading_deg: 90, scale: 2, base_m: null }, box);
    // Heading east, scale 2: 20 m long east of the origin, 4 m wide.
    const xs = ring.map((p) => local(at, p)[0]);
    const ys = ring.map((p) => local(at, p)[1]);
    near(Math.min(...xs), 0, 1e-6);
    near(Math.max(...xs), 20, 1e-6);
    near(Math.max(...ys) - Math.min(...ys), 4, 1e-6);
  });
  it("sends a model's forward axis north at heading 0 and east at heading 90, at true size", () => {
    const apply = (m, p) => [0, 1, 2].map((r) => m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r]);
    const north = apply(modelToMercator([0.5, 0.5, 0], 1e-3, 0, 1), [0, 0, -1]);
    near(north[0], 0.5);
    near(north[1], 0.5 - 1e-3); // Mercator y runs south
    const east = apply(modelToMercator([0.5, 0.5, 0], 1e-3, 90, 1), [0, 0, -1]);
    near(east[0], 0.5 + 1e-3);
    near(east[1], 0.5);
    const up = apply(modelToMercator([0.5, 0.5, 0], 1e-3, 37, 2), [0, 5, 0]);
    near(up[2], 0.01);
  });
  it("says every structure is shown, not checked, and names a box when there is no model", () => {
    const rows = structureRows(structure({ level_m: 4, dimensions: { width_m: 15, height_m: 2 } }));
    assert.deepEqual(rows.at(-1), ["Check", "shown, not checked"]);
    assert.deepEqual(rows.find((r) => r[0] === "Model"), ["Model", "none: drawn as a box"]);
    assert.deepEqual(rows.find((r) => r[0] === "Level"), ["Level", "4.00 m"]);
  });
  it("makes a new point structure to the standard, with an id the layer does not hold", () => {
    assert.equal(nextId("transshipment_point", ["transshipment-point-1"]), "transshipment-point-2");
    const f = newStructure({ id: "t-1", name: "Barge transfer", kind: "transshipment_point", status: "proposed", lon: -2.95, lat: 5.41, heading_deg: -30, date: "2026-11-27" });
    assert.deepEqual(f.geometry, { type: "Point", coordinates: [-2.95, 5.41] });
    assert.equal(f.properties.heading_deg, 330);
    assert.equal(f.properties.checked, false);
    assert.deepEqual(f.properties.source, { name: "added in OWD", date: "2026-11-27" });
    assert.equal(rectangle(at, 0, 10, 10).length, 5);
  });
});
