// The design vessel in the bends (spec 0024). The engine gives the vessel and, at each station of the design
// line, the channel's bottom half-width, the water level and the width the selected Rules give at the line's
// local radius. This file moves the hull along the line, works out its swept path and where that leaves the
// channel bottom, and lays the rule's width beside it. All of it is worked in a local plane in metres about
// the line's start: over a few tens of kilometres it differs from the project's grid by far less than the
// half-metre the map is read to. Nothing here is kept in the design file.
import type * as GeoJSON from "geojson";
import type { LonLat } from "./api";

/** One station of the design line, as the engine gives it. */
export interface VesselStation {
  chainage_m: number;
  position: LonLat;
  /** The line's local radius; null on a straight. */
  radius_m: number | null;
  /** The channel's bottom half-width, as the Channel layer draws it. */
  half_width_m: number;
  water_level_m: number;
  /** The bottom width the selected Rules give at the local radius. */
  rule_width_m: number;
}

/** The design vessel and the stations it moves along. */
export interface VesselPath {
  length_m: number;
  beam_m: number;
  draught_m: number;
  rule_sets: string;
  min_bend_radius_m: number;
  stations: VesselStation[];
}

/** The speeds offered, as multiples of the stated vessel speed. */
export const SPEEDS = [1, 10, 50] as const;
/** The stated vessel speed, km/h. */
export const VESSEL_KMH = 10;
export const DEFAULT_SPEED = 10;
/** The step of the hull's travel when the swept path is worked out, metres. */
const TRAVEL_STEP_M = 2;
/** The spacing of the points of the hull's outline the swept path is read from, metres. */
const OUTLINE_STEP_M = 1;
/** The length of each piece of the swept band, metres. */
const BIN_M = 5;
/** How far the band may pass the channel's bottom edge before it counts as outside: rounding, not a margin. */
const OUTSIDE_TOL_M = 0.05;

type XY = [number, number];

/** A local plane in metres about `origin`: east and north. */
export function plane(origin: LonLat) {
  const lat = (origin[1] * Math.PI) / 180;
  const kx = 111412.84 * Math.cos(lat) - 93.5 * Math.cos(3 * lat);
  const ky = 111132.92 - 559.82 * Math.cos(2 * lat) + 1.175 * Math.cos(4 * lat);
  return {
    xy: (p: LonLat): XY => [(p[0] - origin[0]) * kx, (p[1] - origin[1]) * ky],
    lonLat: (p: XY): LonLat => [origin[0] + p[0] / kx, origin[1] + p[1] / ky],
  };
}

/** The design line in the plane: its points and the distance along it to each. */
export class Track {
  readonly pts: XY[];
  readonly cum: number[];
  readonly length: number;
  constructor(pts: XY[]) {
    // Repeated points carry no direction: drop them.
    this.pts = pts.filter((p, i) => i === 0 || Math.hypot(p[0] - pts[i - 1][0], p[1] - pts[i - 1][1]) > 1e-9);
    this.cum = [0];
    for (let i = 1; i < this.pts.length; i++) this.cum.push(this.cum[i - 1] + Math.hypot(this.pts[i][0] - this.pts[i - 1][0], this.pts[i][1] - this.pts[i - 1][1]));
    this.length = this.cum[this.cum.length - 1] ?? 0;
  }
  /** The segment that holds distance `s`. */
  segment(s: number): number {
    let [lo, hi] = [0, this.pts.length - 2];
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (this.cum[mid] <= s) lo = mid;
      else hi = mid - 1;
    }
    return Math.max(lo, 0);
  }
  /** The point at distance `s` along the line, and the unit direction there. */
  at(s: number): { p: XY; u: XY } {
    const t = Math.min(Math.max(s, 0), this.length);
    const i = this.segment(t);
    const [a, b] = [this.pts[i], this.pts[i + 1]];
    const d = this.cum[i + 1] - this.cum[i];
    const f = d > 0 ? (t - this.cum[i]) / d : 0;
    const u: XY = d > 0 ? [(b[0] - a[0]) / d, (b[1] - a[1]) / d] : [1, 0];
    return { p: [a[0] + f * (b[0] - a[0]), a[1] + f * (b[1] - a[1])], u };
  }
  /** The point `offset` metres to the left of the line at distance `s` (right is negative). */
  beside(s: number, offset: number): XY {
    const { p, u } = this.at(s);
    return [p[0] - u[1] * offset, p[1] + u[0] * offset];
  }
  /** Where point `q` falls on the line, looking only between distances `from` and `to`: the distance along
   * it and the offset to the left (right negative). */
  project(q: XY, from: number, to: number): { s: number; offset: number } {
    const [i0, i1] = [this.segment(Math.max(from, 0)), this.segment(Math.min(to, this.length))];
    let best = { d: Infinity, s: 0, offset: 0 };
    for (let i = i0; i <= i1; i++) {
      const [a, b] = [this.pts[i], this.pts[i + 1]];
      const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
      const len2 = dx * dx + dy * dy;
      const t = len2 > 0 ? Math.min(Math.max(((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / len2, 0), 1) : 0;
      const [px, py] = [a[0] + t * dx, a[1] + t * dy];
      const d = Math.hypot(q[0] - px, q[1] - py);
      if (d < best.d) {
        const len = Math.sqrt(len2);
        const side = len > 0 ? (dx * (q[1] - a[1]) - dy * (q[0] - a[0])) / len : 0;
        best = { d, s: this.cum[i] + t * len, offset: Math.sign(side) * d };
      }
    }
    return best;
  }
}

/** The hull at one place: the chainage of its middle, and the distances along the line of its stern and bow. */
export interface HullPlace {
  stern: number;
  bow: number;
  /** The outline in the plane: stern corners (left, right), the bow's right shoulder, its tip, its left shoulder. */
  outline: XY[];
}

/** The hull with its middle at distance `mid` along the line: bow and stern on the line, `length` apart in a
 * straight line, heading from stern to bow. The bow tapers over its last half-beam. */
export function hullAt(track: Track, mid: number, length: number, beam: number): HullPlace {
  // Find the half-span along the line whose chord is the hull's length: at least half the length, more in a bend.
  let h = length / 2;
  for (let k = 0; k < 20; k++) {
    const d = Math.hypot(...(sub(track.at(mid + h).p, track.at(mid - h).p) as [number, number]));
    if (d <= 0 || Math.abs(d - length) < 1e-4) break;
    h = Math.max(length / 2, h * (length / d));
  }
  const [stern, bow] = [mid - h, mid + h];
  const [a, b] = [track.at(stern).p, track.at(bow).p];
  const d = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
  const u: XY = [(b[0] - a[0]) / d, (b[1] - a[1]) / d];
  const n: XY = [-u[1], u[0]];
  const c: XY = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
  const at = (along: number, across: number): XY => [c[0] + u[0] * along + n[0] * across, c[1] + u[1] * along + n[1] * across];
  const [l2, b2] = [length / 2, beam / 2];
  const shoulder = Math.max(l2 - b2, -l2);
  return { stern, bow, outline: [at(-l2, b2), at(-l2, -b2), at(shoulder, -b2), at(l2, 0), at(shoulder, b2)] };
}
const sub = (a: XY, b: XY): XY => [a[0] - b[0], a[1] - b[1]];

/** Points along a closed outline, about `step` metres apart, corners kept. */
function densify(outline: XY[], step: number): XY[] {
  const out: XY[] = [];
  for (let i = 0; i < outline.length; i++) {
    const [a, b] = [outline[i], outline[(i + 1) % outline.length]];
    const n = Math.max(Math.ceil(Math.hypot(b[0] - a[0], b[1] - a[1]) / step), 1);
    for (let k = 0; k < n; k++) out.push([a[0] + ((b[0] - a[0]) * k) / n, a[1] + ((b[1] - a[1]) * k) / n]);
  }
  return out;
}

/** One piece of the swept band: from distance `s` to the next piece, its left and right reach from the line. */
export interface BandPiece {
  s: number;
  left: number;
  right: number;
  /** It leaves the channel bottom. */
  outside: boolean;
}

/** A run of the band outside the channel bottom, by chainage. */
export interface OutsideRun {
  from_m: number;
  to_m: number;
}

/** The vessel's model along one design line: worked out once, read at each frame. */
export interface VesselModel {
  path: VesselPath;
  track: Track;
  toLonLat: (p: XY) => LonLat;
  /** Chainage (the engine's metres) per metre of the track. */
  scale: number;
  /** The range of the hull's middle, in chainage: the hull is on the line all the way. */
  min: number;
  max: number;
  band: BandPiece[];
  outside: OutsideRun[];
}

/** A station's value at chainage `c`, straight between stations. */
export function stationValue(stations: VesselStation[], c: number, pick: (s: VesselStation) => number): number {
  if (!stations.length) return NaN;
  if (c <= stations[0].chainage_m) return pick(stations[0]);
  const last = stations[stations.length - 1];
  if (c >= last.chainage_m) return pick(last);
  let [lo, hi] = [0, stations.length - 1];
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (stations[mid].chainage_m <= c) lo = mid;
    else hi = mid;
  }
  const [a, b] = [stations[lo], stations[hi]];
  const f = (c - a.chainage_m) / (b.chainage_m - a.chainage_m || 1);
  return pick(a) + f * (pick(b) - pick(a));
}

/** The vessel's model along `line` (the design line as the map draws it, `length_m` long as the engine
 * measures it). Null when the line is shorter than the vessel. */
export function vesselModel(path: VesselPath, line: LonLat[], length_m: number): VesselModel | null {
  if (line.length < 2) return null;
  const pl = plane(line[0]);
  const track = new Track(line.map(pl.xy));
  const { length_m: L, beam_m: B } = path;
  if (track.length <= L) return null;
  const scale = length_m > 0 ? length_m / track.length : 1;
  // The hull's outline at each step of its travel, each point read as a place along the line and a reach
  // across it; the band's reach in each piece is the furthest any point gets, each side.
  const bins = Math.ceil(track.length / BIN_M);
  const left = new Array<number>(bins + 1).fill(-Infinity);
  const right = new Array<number>(bins + 1).fill(Infinity);
  const [lo, hi] = [L / 2, track.length - L / 2];
  // A long line is stepped more coarsely, so the work stays near a few thousand hull places.
  const steps = Math.max(Math.ceil((hi - lo) / Math.max(TRAVEL_STEP_M, (hi - lo) / 4000)), 1);
  for (let k = 0; k <= steps; k++) {
    const mid = lo + ((hi - lo) * k) / steps;
    const hull = hullAt(track, mid, L, B);
    // Each point is looked for near where it lies along the hull, not along the whole hull's reach.
    const [a, b] = hull.outline;
    const stern: XY = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
    const u = sub(hull.outline[3], stern);
    const span = hull.bow - hull.stern;
    for (const q of densify(hull.outline, OUTLINE_STEP_M)) {
      const along = hull.stern + (span * ((q[0] - stern[0]) * u[0] + (q[1] - stern[1]) * u[1])) / (L * L);
      const { s, offset } = track.project(q, along - B - 10, along + B + 10);
      const i = Math.round(s / BIN_M);
      if (offset > left[i]) left[i] = offset;
      if (offset < right[i]) right[i] = offset;
    }
  }
  const band: BandPiece[] = [];
  for (let i = 0; i <= bins; i++) {
    if (!Number.isFinite(left[i]) || !Number.isFinite(right[i])) continue;
    const s = Math.min(i * BIN_M, track.length);
    const hb = stationValue(path.stations, s * scale, (st) => st.half_width_m);
    band.push({ s, left: Math.max(left[i], 0), right: Math.min(right[i], 0), outside: left[i] > hb + OUTSIDE_TOL_M || -right[i] > hb + OUTSIDE_TOL_M });
  }
  // The runs outside, end to end: a run is the pieces outside, from the first to the last.
  const outside: OutsideRun[] = [];
  for (let i = 0; i < band.length; i++) {
    if (!band[i].outside) continue;
    const from = band[i].s * scale;
    while (i + 1 < band.length && band[i + 1].outside) i++;
    outside.push({ from_m: from, to_m: band[i].s * scale });
  }
  return { path, track, toLonLat: pl.lonLat, scale, min: lo * scale, max: hi * scale, band, outside };
}

/** The summary line: "N places, longest M m". A run of one piece is one piece long. */
export function outsideText(model: VesselModel | null): string | null {
  if (!model) return null;
  const n = model.outside.length;
  if (n === 0) return "0 places";
  const longest = Math.max(...model.outside.map((r) => r.to_m - r.from_m + BIN_M * model.scale));
  return `${n} ${n === 1 ? "place" : "places"}, longest ${Math.round(longest)} m`;
}

const feature = (geometry: GeoJSON.Geometry, properties: GeoJSON.GeoJsonProperties = {}): GeoJSON.Feature => ({ type: "Feature", geometry, properties });
const ring = (m: VesselModel, pts: XY[]): LonLat[] => [...pts, pts[0]].map(m.toLonLat);

/** The hull at chainage `c` (its middle), drawn to scale. */
export function hullFeature(m: VesselModel, c: number): GeoJSON.Feature {
  const mid = Math.min(Math.max(c, m.min), m.max) / m.scale;
  const hull = hullAt(m.track, mid, m.path.length_m, m.path.beam_m);
  return feature({ type: "Polygon", coordinates: [ring(m, hull.outline)] }, { chainage: c });
}

/** The 3D box at chainage `c`: the hull's footprint as a box of the vessel's length and beam, a draught tall,
 * its base on the water surface. `ground` gives the map's drawn terrain height at a point (exaggeration in
 * it): the map measures the base and the top from the terrain at the box's middle, so both are worked out
 * from there (as the weirs' blocks are). */
export function boxFeature(m: VesselModel, c: number, exaggeration: number, ground: (at: LonLat) => number): GeoJSON.Feature {
  const mid = Math.min(Math.max(c, m.min), m.max) / m.scale;
  const hull = hullAt(m.track, mid, m.path.length_m, m.path.beam_m);
  const [a, b] = hull.outline;
  // The box is the rectangle of the hull: its stern corners, and the same a length ahead at the bow.
  const u = sub(hull.outline[3], [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]);
  const box: XY[] = [a, b, [b[0] + u[0], b[1] + u[1]], [a[0] + u[0], a[1] + u[1]]];
  const coords = ring(m, box);
  const n = coords.length - 1;
  const centre: LonLat = [coords.slice(0, n).reduce((s, p) => s + p[0], 0) / n, coords.slice(0, n).reduce((s, p) => s + p[1], 0) / n];
  const wl = stationValue(m.path.stations, mid * m.scale, (st) => st.water_level_m);
  const base = Math.max(wl * exaggeration - ground(centre), 0);
  return feature({ type: "Polygon", coordinates: [coords] }, { base, top: base + m.path.draught_m * exaggeration, chainage: c });
}

/** The swept band between chainages `from` and `to`: one quad per piece, flagged where it leaves the channel bottom. */
export function bandFeatures(m: VesselModel, from: number, to: number): GeoJSON.Feature[] {
  const out: GeoJSON.Feature[] = [];
  const [lo, hi] = [from / m.scale - m.path.length_m / 2, to / m.scale + m.path.length_m / 2];
  for (let i = 0; i + 1 < m.band.length; i++) {
    const [p, q] = [m.band[i], m.band[i + 1]];
    if (q.s < lo || p.s > hi) continue;
    const quad = [m.track.beside(p.s, p.left), m.track.beside(q.s, q.left), m.track.beside(q.s, q.right), m.track.beside(p.s, p.right)];
    out.push(feature({ type: "Polygon", coordinates: [ring(m, quad)] }, { s: p.s * m.scale, outside: p.outside || q.outside }));
  }
  return out;
}

/** The rule's width as two dashed lines, centred on the design line, between chainages `from` and `to`:
 * one point a station, the left and the right line point for point. */
export function ruleFeatures(m: VesselModel, from: number, to: number): GeoJSON.Feature[] {
  const [lo, hi] = [from - m.path.length_m / 2, to + m.path.length_m / 2];
  const stations = m.path.stations.filter((s) => s.chainage_m >= lo && s.chainage_m <= hi);
  if (stations.length < 2) return [];
  const side = (sign: number) => stations.map((s) => m.toLonLat(m.track.beside(s.chainage_m / m.scale, (sign * s.rule_width_m) / 2)));
  return [feature({ type: "LineString", coordinates: side(1) }, { side: "left" }), feature({ type: "LineString", coordinates: side(-1) }, { side: "right" })];
}

/** The speed choice's words: "×10". */
export const speedLabel = (k: number) => `×${k}`;
/** Metres a second at speed choice `k`. */
export const metresPerSecond = (k: number) => (VESSEL_KMH * k * 1000) / 3600;
