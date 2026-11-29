// The structures layer on the map (spec 0030): the pure helpers, no map. A structure is drawn in 2D as its
// footprint (from its model or its dimensions) with its name; in 3D as its glTF model at true size, or as a
// plain box from its dimensions when it has no model. Every structure is "shown, not checked".

/** The kinds of the OWD Structures Layer standard 1.0, in its order. */
export const SL_KINDS = [
  { kind: "bridge", label: "Bridges" },
  { kind: "quay", label: "Quays" },
  { kind: "control_structure", label: "Control structures" },
  { kind: "navigation_aid", label: "Navigation aids" },
  { kind: "transshipment_point", label: "Transshipment points" },
  { kind: "other", label: "Other" },
] as const;
export type SlKind = (typeof SL_KINDS)[number]["kind"];

/** What every structure says in standard 1.0. */
export const NOT_CHECKED = "shown, not checked";

type LonLat = [number, number];

/** One structure as the snapshot gives it. */
export interface LayerStructure {
  id: string;
  name: string;
  kind: string;
  kind_label: string;
  status: string;
  geometry: { type: "Point"; coordinates: number[] } | { type: "LineString"; coordinates: number[][] } | { type: "Polygon"; coordinates: number[][][] };
  lon_lat: LonLat;
  heading_deg: number;
  level_m: number | null;
  dimensions: { length_m?: number; width_m?: number; height_m?: number; span_m?: number; clearance_m?: number; clearance_above?: string } | null;
  model: { path: string; lon_lat: LonLat; heading_deg: number; scale: number; base_m: number | null } | null;
  source: { name?: string; date?: string } | null;
  checked: false;
  note: string;
  properties: Record<string, unknown>;
}

/** The structures layer as the snapshot gives it. */
export interface StructuresLayerInfo {
  path: string;
  sha256: string;
  count: number;
  crs: string;
  standard_version: string;
  label: string;
  attached: boolean;
  structures?: LayerStructure[];
}

/** The box of a model, in metres of its own frame (glTF: y up), after its nodes' transforms. */
export interface ModelBox {
  min: [number, number, number];
  max: [number, number, number];
}

/** A model read for drawing: a triangle list (x, y, z per corner, in its own frame), its box. */
export interface ModelMesh extends ModelBox {
  positions: Float32Array;
  triangles: number;
}

const M_PER_DEG = 111_320;

/** A point `east` and `north` metres from `o`, on a local flat frame. */
export function offset(o: LonLat, east: number, north: number): LonLat {
  return [o[0] + east / (M_PER_DEG * Math.cos((o[1] * Math.PI) / 180)), o[1] + north / M_PER_DEG];
}

/** Metres east and north of `o`. */
export function local(o: LonLat, p: LonLat): [number, number] {
  return [(p[0] - o[0]) * M_PER_DEG * Math.cos((o[1] * Math.PI) / 180), (p[1] - o[1]) * M_PER_DEG];
}

/** A closed ring for a rectangle `along` metres on the heading and `across` metres square to it, centred on
 * `at`, turned `heading` degrees clockwise from north. */
export function rectangle(at: LonLat, heading: number, along: number, across: number, centre: [number, number] = [0, 0]): LonLat[] {
  const h = (heading * Math.PI) / 180;
  const [ux, uy] = [Math.sin(h), Math.cos(h)]; // along: north at 0
  const [vx, vy] = [Math.cos(h), -Math.sin(h)]; // across: east at 0
  const corners: [number, number][] = [
    [-along / 2, -across / 2],
    [along / 2, -across / 2],
    [along / 2, across / 2],
    [-along / 2, across / 2],
  ];
  const ring = corners.map(([a, c]) => offset(at, centre[0] + a * ux + c * vx, centre[1] + a * uy + c * vy));
  return [...ring, ring[0]];
}

/** The ring of a model's footprint on the map: its box seen from above (glTF −z is north at heading 0). */
export function modelFootprint(m: NonNullable<LayerStructure["model"]>, box: ModelBox): LonLat[] {
  const s = m.scale || 1;
  const along = (box.max[2] - box.min[2]) * s;
  const across = (box.max[0] - box.min[0]) * s;
  // The box's centre in metres east and north of the origin, turned by the heading.
  const cx = ((box.max[0] + box.min[0]) / 2) * s;
  const cn = (-(box.max[2] + box.min[2]) / 2) * s;
  const h = (m.heading_deg * Math.PI) / 180;
  const east = cx * Math.cos(h) + cn * Math.sin(h);
  const north = -cx * Math.sin(h) + cn * Math.cos(h);
  return rectangle(m.lon_lat, m.heading_deg, along, across, [east, north]);
}

/** The width a structure is drawn with when its dimensions give none, metres. */
export const DEFAULT_WIDTH_M = 6;
/** The size of a point structure's square when its dimensions give none, metres. */
export const DEFAULT_SIZE_M = 8;
/** The height of a box when the dimensions give none and there is no level, metres. */
export const DEFAULT_HEIGHT_M = 3;

/** The footprint rings of a structure from its geometry and dimensions (not its model): a footprint as given;
 * a line widened to its width, piece by piece; a point as a rectangle of its length and width on its heading. */
export function footprint(s: LayerStructure): LonLat[][] {
  const d = s.dimensions ?? {};
  const g = s.geometry;
  if (g.type === "Polygon") return [g.coordinates[0].map((p) => [p[0], p[1]] as LonLat)];
  if (g.type === "LineString") {
    const width = d.width_m ?? DEFAULT_WIDTH_M;
    const pts = g.coordinates.map((p) => [p[0], p[1]] as LonLat);
    const rings: LonLat[][] = [];
    for (let i = 0; i + 1 < pts.length; i++) {
      const [e, n] = local(pts[i], pts[i + 1]);
      const len = Math.hypot(e, n);
      if (len === 0) continue;
      const heading = (Math.atan2(e, n) * 180) / Math.PI;
      rings.push(rectangle(offset(pts[i], e / 2, n / 2), heading, len, width));
    }
    return rings;
  }
  return [rectangle(s.lon_lat, s.heading_deg, d.length_m ?? DEFAULT_SIZE_M, d.width_m ?? d.length_m ?? DEFAULT_SIZE_M)];
}

/** A box in 3D: its top at the structure's level when it has one (its base its height below, or the ground),
 * else its height above the ground. */
export function boxLevels(s: LayerStructure): { top_m: number | null; height_m: number } {
  const h = s.dimensions?.height_m;
  return { top_m: s.level_m, height_m: h ?? DEFAULT_HEIGHT_M };
}

/** The rows of a structure's card. */
export function structureRows(s: LayerStructure): [string, string][] {
  const m = (v: number | undefined | null, unit = "m") => (v == null ? null : `${v.toFixed(2)} ${unit}`);
  const d = s.dimensions ?? {};
  const rows: [string, string | null][] = [
    ["Kind", s.kind_label],
    ["Status", s.status === "proposed" ? "Proposed" : "Existing"],
    ["Level", m(s.level_m)],
    ["Length", m(d.length_m)],
    ["Width", m(d.width_m)],
    ["Height", m(d.height_m)],
    ["Span", m(d.span_m)],
    ["Clearance", d.clearance_m == null ? null : `${d.clearance_m.toFixed(2)} m${d.clearance_above ? ` above ${d.clearance_above}` : ""}`],
    ["Model", s.model ? s.model.path.split("/").pop()! : "none: drawn as a box"],
    ["Source", s.source?.name ? `${s.source.name}${s.source.date ? `, ${s.source.date}` : ""}` : null],
    ["Check", NOT_CHECKED],
  ];
  return rows.filter((r): r is [string, string] => r[1] != null);
}

/** A new structure to the standard, at a point in WGS84. */
export function newStructure(a: { id: string; name: string; kind: SlKind; status: "existing" | "proposed"; lon: number; lat: number; heading_deg: number; level_m?: number | null; date: string }) {
  const properties: Record<string, unknown> = {
    id: a.id,
    name: a.name,
    kind: a.kind,
    status: a.status,
    heading_deg: ((a.heading_deg % 360) + 360) % 360,
    source: { name: "added in OWD", date: a.date },
    checked: false,
  };
  if (a.level_m != null && Number.isFinite(a.level_m)) properties.level_m = a.level_m;
  return { type: "Feature", id: a.id, geometry: { type: "Point", coordinates: [a.lon, a.lat] }, properties };
}

/** The one map click a new structure waits for (Pick on the map): taken by the next click, then gone. */
let picker: ((at: LonLat) => void) | null = null;
export function pickNext(f: ((at: LonLat) => void) | null) {
  picker = f;
}
/** Give a map click to the structure waiting for one; false when none waits. */
export function takePick(lon: number, lat: number): boolean {
  if (!picker) return false;
  const f = picker;
  picker = null;
  f([lon, lat]);
  return true;
}

/** An id for a new structure of `kind` that the layer does not hold yet. */
export function nextId(kind: string, taken: string[]): string {
  for (let i = 1; ; i++) {
    const id = `${kind.replace(/_/g, "-")}-${i}`;
    if (!taken.includes(id)) return id;
  }
}

// --- glTF 2.0: the triangles of every mesh, with the nodes' transforms, for drawing and for the box. ---

type Mat4 = number[]; // column-major, 16

const identity = (): Mat4 => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];

export function multiply(a: Mat4, b: Mat4): Mat4 {
  const o = new Array<number>(16).fill(0);
  for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) for (let k = 0; k < 4; k++) o[c * 4 + r] += a[k * 4 + r] * b[c * 4 + k];
  return o;
}

function nodeMatrix(n: { matrix?: number[]; translation?: number[]; rotation?: number[]; scale?: number[] }): Mat4 {
  if (n.matrix?.length === 16) return n.matrix.slice();
  const [tx, ty, tz] = n.translation ?? [0, 0, 0];
  const [x, y, z, w] = n.rotation ?? [0, 0, 0, 1];
  const [sx, sy, sz] = n.scale ?? [1, 1, 1];
  // T * R * S
  return [
    (1 - 2 * (y * y + z * z)) * sx, 2 * (x * y + z * w) * sx, 2 * (x * z - y * w) * sx, 0,
    2 * (x * y - z * w) * sy, (1 - 2 * (x * x + z * z)) * sy, 2 * (y * z + x * w) * sy, 0,
    2 * (x * z + y * w) * sz, 2 * (y * z - x * w) * sz, (1 - 2 * (x * x + y * y)) * sz, 0,
    tx, ty, tz, 1,
  ];
}

function decodeDataUri(uri: string): Uint8Array {
  const comma = uri.indexOf(",");
  const bin = atob(uri.slice(comma + 1));
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

const COMPONENTS: Record<string, number> = { SCALAR: 1, VEC2: 2, VEC3: 3, VEC4: 4 };

/** Read a glTF 2.0 model (`.glb`, or `.gltf` with its buffers as data URIs or given by `buffer`) into one
 * triangle list in its own frame. Refused, in plain words, when it is not glTF 2.0 or has no triangles. */
export function readGltf(bytes: Uint8Array, buffer: (uri: string) => Uint8Array | null = () => null): ModelMesh {
  let json: any;
  let bin: Uint8Array | null = null;
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (bytes.length >= 12 && dv.getUint32(0, true) === 0x46546c67) {
    // GLB: a header, a JSON chunk, then a BIN chunk.
    let at = 12;
    while (at + 8 <= bytes.length) {
      const len = dv.getUint32(at, true);
      const type = dv.getUint32(at + 4, true);
      const chunk = bytes.subarray(at + 8, at + 8 + len);
      if (type === 0x4e4f534a) json = JSON.parse(new TextDecoder().decode(chunk));
      else if (type === 0x004e4942) bin = chunk;
      at += 8 + len;
    }
  } else {
    json = JSON.parse(new TextDecoder().decode(bytes));
  }
  if (!json || !String(json.asset?.version ?? "").startsWith("2")) throw "the model is not glTF 2.0";
  const buffers: Uint8Array[] = (json.buffers ?? []).map((b: { uri?: string }, i: number) => {
    if (b.uri == null) {
      if (i === 0 && bin) return bin;
      throw "the model's binary buffer is missing";
    }
    if (b.uri.startsWith("data:")) return decodeDataUri(b.uri);
    const got = buffer(b.uri);
    if (!got) throw `the model's buffer ${b.uri} is not beside it`;
    return got;
  });
  const read = (index: number): number[] => {
    const a = json.accessors[index];
    const view = json.bufferViews[a.bufferView ?? 0];
    const buf = buffers[view.buffer];
    const n = COMPONENTS[a.type] ?? 1;
    const size = { 5120: 1, 5121: 1, 5122: 2, 5123: 2, 5125: 4, 5126: 4 }[a.componentType as 5126] ?? 4;
    const stride = view.byteStride || n * size;
    const base = buf.byteOffset + (view.byteOffset ?? 0) + (a.byteOffset ?? 0);
    const d = new DataView(buf.buffer);
    const out: number[] = [];
    for (let i = 0; i < a.count; i++)
      for (let c = 0; c < n; c++) {
        const o = base + i * stride + c * size;
        out.push(a.componentType === 5126 ? d.getFloat32(o, true) : a.componentType === 5125 ? d.getUint32(o, true) : a.componentType === 5123 ? d.getUint16(o, true) : a.componentType === 5121 ? d.getUint8(o) : a.componentType === 5122 ? d.getInt16(o, true) : d.getInt8(o));
      }
    return out;
  };
  const tris: number[] = [];
  const visit = (ni: number, parent: Mat4) => {
    const node = json.nodes[ni];
    const m = multiply(parent, nodeMatrix(node));
    if (node.mesh != null)
      for (const p of json.meshes[node.mesh].primitives ?? []) {
        if ((p.mode ?? 4) !== 4 || p.attributes?.POSITION == null) continue;
        const pos = read(p.attributes.POSITION);
        const idx = p.indices != null ? read(p.indices) : [...Array(pos.length / 3).keys()];
        for (const k of idx) {
          const [x, y, z] = [pos[k * 3], pos[k * 3 + 1], pos[k * 3 + 2]];
          tris.push(m[0] * x + m[4] * y + m[8] * z + m[12], m[1] * x + m[5] * y + m[9] * z + m[13], m[2] * x + m[6] * y + m[10] * z + m[14]);
        }
      }
    for (const c of node.children ?? []) visit(c, m);
  };
  const scene = json.scenes?.[json.scene ?? 0];
  const roots: number[] = scene?.nodes ?? (json.nodes ?? []).map((_: unknown, i: number) => i);
  for (const r of roots) visit(r, identity());
  if (!tris.length) throw "the model has no triangles";
  const min: [number, number, number] = [Infinity, Infinity, Infinity];
  const max: [number, number, number] = [-Infinity, -Infinity, -Infinity];
  for (let i = 0; i < tris.length; i += 3)
    for (let c = 0; c < 3; c++) {
      min[c] = Math.min(min[c], tris[i + c]);
      max[c] = Math.max(max[c], tris[i + c]);
    }
  return { positions: new Float32Array(tris), triangles: tris.length / 9, min, max };
}

/** The matrix from a model's own frame (metres, y up, −z north at heading 0) to the map's Mercator units:
 * its origin at `origin` (Mercator x, y, z), `perMetre` Mercator units a metre there. */
export function modelToMercator(origin: [number, number, number], perMetre: number, headingDeg: number, scale: number): Mat4 {
  const s = perMetre * (scale || 1);
  const h = (headingDeg * Math.PI) / 180;
  const [c, n] = [Math.cos(h), Math.sin(h)];
  // X = ox + s(x cos h − z sin h); Y = oy + s(x sin h + z cos h) (Mercator y runs south); Z = oz + s y.
  return [s * c, s * n, 0, 0, 0, 0, s, 0, -s * n, s * c, 0, 0, origin[0], origin[1], origin[2], 1];
}

/** The size of a model as drawn, metres: across (x), up (y), along (z). */
export function modelSize(box: ModelBox, scale: number): [number, number, number] {
  const s = scale || 1;
  return [(box.max[0] - box.min[0]) * s, (box.max[1] - box.min[1]) * s, (box.max[2] - box.min[2]) * s];
}
