// A tiny glTF model made in the test (spec 0030): synthetic, no file from outside.

/** A box `w` wide (x), `h` tall (y) and `d` deep (z), its origin at the middle of its base, as a GLB. */
export function boxGlb(w, h, d, node = {}) {
  const v = [];
  for (const x of [-w / 2, w / 2]) for (const y of [0, h]) for (const z of [-d / 2, d / 2]) v.push(x, y, z);
  const q = (a, b, c, e) => [a, b, c, a, c, e];
  const idx = [...q(0, 1, 3, 2), ...q(4, 6, 7, 5), ...q(0, 2, 6, 4), ...q(1, 5, 7, 3), ...q(0, 4, 5, 1), ...q(2, 3, 7, 6)];
  const pos = Buffer.from(new Float32Array(v).buffer);
  const ind = Buffer.from(new Uint16Array(idx).buffer);
  const bin = Buffer.concat([pos, ind, Buffer.alloc((4 - ((pos.length + ind.length) % 4)) % 4)]);
  const json = {
    asset: { version: "2.0", generator: "OWD test (synthetic)" },
    scene: 0,
    scenes: [{ nodes: [0] }],
    nodes: [{ mesh: 0, ...node }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0 }, indices: 1 }] }],
    buffers: [{ byteLength: bin.length }],
    bufferViews: [
      { buffer: 0, byteOffset: 0, byteLength: pos.length },
      { buffer: 0, byteOffset: pos.length, byteLength: ind.length },
    ],
    accessors: [
      { bufferView: 0, componentType: 5126, count: 8, type: "VEC3", min: [-w / 2, 0, -d / 2], max: [w / 2, h, d / 2] },
      { bufferView: 1, componentType: 5123, count: idx.length, type: "SCALAR" },
    ],
  };
  let text = Buffer.from(JSON.stringify(json));
  text = Buffer.concat([text, Buffer.alloc((4 - (text.length % 4)) % 4, 0x20)]);
  const header = Buffer.alloc(12);
  header.writeUInt32LE(0x46546c67, 0);
  header.writeUInt32LE(2, 4);
  header.writeUInt32LE(12 + 8 + text.length + 8 + bin.length, 8);
  const chunk = (type, data) => {
    const h8 = Buffer.alloc(8);
    h8.writeUInt32LE(data.length, 0);
    h8.writeUInt32LE(type, 4);
    return Buffer.concat([h8, data]);
  };
  return new Uint8Array(Buffer.concat([header, chunk(0x4e4f534a, text), chunk(0x004e4942, bin)]));
}
