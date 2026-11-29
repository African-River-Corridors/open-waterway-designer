// A bridge's placeholder model on the map. Pure helpers: the deck, the two abutments and the piers
// of a bridge between its two ends, and its label. Not a design: like the weirs and the locks, the model shows
// where a bridge is and how high its deck stands. The map work is in MapFeatures.svelte.
//
// A bridge comes from a place of kind `bridge` (its middle, bearing and length) or from a road tagged `bridge`
// that crosses the river (its two ends); the engine finds the second kind and its deck level (bridges.rs).
//
// A bridge spans the whole river: where its given deck falls short of the water along its bearing
// plus BRIDGE_BANK_M onto each bank, the deck runs that far instead, centred on the water. The piers stand in
// the water, the abutments on the banks. A bridge place and a bridge road at one crossing are one bridge.
//
// Lengths are measured on the WGS 84 ellipsoid at the bridge's latitude (features.ts
// metresPerDegree), within 0.1% of the project's projected length.
//
// Written so that Node can run it without a build (type stripping): no parameter properties, no enums.

import { BRIDGE_BANK_M, PLACE_BLOCK_NOTE, metresPerDegree, type DeckPart } from "./features.ts";

export { BRIDGE_BANK_M };

/** The distance between piers, metres (the engine's `PIER_SPACING_M`). */
export const BRIDGE_PIER_SPACING_M = 30;
/** The depth of the deck, from its top (the deck level) to its underside, metres (the engine's `DECK_THICKNESS_M`). */
export const BRIDGE_DECK_M = 1.5;
/** How far an abutment runs along the bridge from each end, metres. */
export const ABUTMENT_M = 4;
/** A pier's size along the bridge, metres; across it, it is the deck's width less a metre on each side. */
export const PIER_M = 1.5;
/** Two bridges whose water crossings lie this close, metres, are one bridge. */
export const BRIDGE_SAME_M = 30;

type LonLat = [number, number];

/** One block of the model: its ring (longitude, latitude; closed), its top as a level, and its base as a level
 * or, when null, the ground. A null top (the deck level unknown) is drawn flat. */
export interface BridgePart {
  ring: LonLat[];
  top_m: number | null;
  base_m: number | null;
}

export interface BridgeModel {
  deck: BridgePart;
  abutments: BridgePart[];
  piers: BridgePart[];
  note: string;
}

/** A frame from `a` to `b`: a point `u` metres along the bridge and `v` across it (to the right) as longitude and latitude. */
function frame(a: LonLat, b: LonLat) {
  const [mLon, mLat] = metresPerDegree((a[1] + b[1]) / 2);
  const e = (b[0] - a[0]) * mLon;
  const n = (b[1] - a[1]) * mLat;
  const length = Math.hypot(e, n);
  const along: [number, number] = length > 0 ? [e / length, n / length] : [0, 1];
  const across: [number, number] = [along[1], -along[0]];
  const at = (u: number, v: number): LonLat => [a[0] + (u * along[0] + v * across[0]) / mLon, a[1] + (u * along[1] + v * across[1]) / mLat];
  const box = (u0: number, u1: number, hw: number): LonLat[] => [at(u0, -hw), at(u1, -hw), at(u1, hw), at(u0, hw), at(u0, -hw)];
  return { length, box };
}

/** The model of a bridge from end `a` to end `b`, `width_m` wide, its deck's top at `deck_m` (null: unknown).
 * The abutments stand at the two ends, the piers where pierStations puts them. Abutments and piers stand on the
 * ground and reach the deck's underside. */
export function bridgeModel(ends: [LonLat, LonLat], width_m: number, deck_m: number | null, water: [number, number] | null = null): BridgeModel {
  const { length, box } = frame(ends[0], ends[1]);
  const hw = width_m / 2;
  const top = deck_m == null || !Number.isFinite(deck_m) ? null : deck_m;
  const under = top == null ? null : top - BRIDGE_DECK_M;
  const abut = Math.min(ABUTMENT_M, length / 4);
  const piers = pierStations(length, water).map((u): BridgePart => ({ ring: box(u - PIER_M / 2, u + PIER_M / 2, Math.max(hw - 1, PIER_M / 2)), top_m: under, base_m: null }));
  return {
    deck: { ring: box(0, length, hw), top_m: top, base_m: under },
    abutments: [
      { ring: box(0, abut, hw), top_m: under, base_m: null },
      { ring: box(length - abut, length, hw), top_m: under, base_m: null },
    ],
    piers,
    note: PLACE_BLOCK_NOTE,
  };
}

/** Where the piers stand, metres along a deck `length` long. With `water` (metres along the deck from its first
 * end, as bridgeSpan gives it) in the water only, BRIDGE_PIER_SPACING_M apart and centred on it: no span in the
 * water is longer than that, but a span from an end of the deck to its nearest pier can be. Without,
 * every BRIDGE_PIER_SPACING_M from the first end, none nearer the far end than half a span. */
export function pierStations(length: number, water: [number, number] | null): number[] {
  const at: number[] = [];
  if (water) {
    // Water within a centimetre of a whole number of spans takes that number: 300 m of water has nine piers.
    const n = Math.max(0, Math.ceil((water[1] - water[0] - 0.01) / BRIDGE_PIER_SPACING_M) - 1);
    const mid = (water[0] + water[1]) / 2;
    for (let k = 0; k < n; k++) at.push(mid + (k - (n - 1) / 2) * BRIDGE_PIER_SPACING_M);
  } else for (let u = BRIDGE_PIER_SPACING_M; u <= length - BRIDGE_PIER_SPACING_M / 2; u += BRIDGE_PIER_SPACING_M) at.push(u);
  return at;
}

/** The two ends of a bridge place: `length_m` long through its middle `at`, along `bearing_deg` (clockwise from north). */
export function bridgeEnds(at: LonLat, bearing_deg: number, length_m: number): [LonLat, LonLat] {
  const b = (bearing_deg * Math.PI) / 180;
  const [mLon, mLat] = metresPerDegree(at[1]);
  const h = length_m / 2;
  const e = Math.sin(b) * h;
  const n = Math.cos(b) * h;
  return [
    [at[0] - e / mLon, at[1] - n / mLat],
    [at[0] + e / mLon, at[1] + n / mLat],
  ];
}

/** A bridge's label: its name, or "Bridge", and its deck level when known. */
export function bridgeLabel(name: string, deck_m: number | null): string {
  const n = name.trim();
  if (deck_m == null || !Number.isFinite(deck_m)) return n || "Bridge";
  return `${n || "Bridge"} · deck ${deck_m.toFixed(1)} m`;
}

/** A bridge's deck against the river: its two ends, its length and the length it was given, the river's width
 * under it along its bearing, and where the water lies along it (metres from the first end). The width and the
 * water are null when no river lies under the deck or within BRIDGE_BANK_M of its ends. `spanned` when the deck
 * was moved or lengthened to reach both banks. */
export interface BridgeSpan {
  ends: [LonLat, LonLat];
  length_m: number;
  given_m: number;
  river_width_m: number | null;
  water: [number, number] | null;
  spanned: boolean;
}

/** The deck of a bridge given end to end as `ends`, against the river polygons `river` (each a list of rings:
 * longitude, latitude). The water crossing is the stretch of the line through the ends, along their bearing,
 * that lies in the river: the one under the deck's middle, else the nearest that the deck reaches within
 * `bank_m`. When the given deck already covers it and `bank_m` onto each bank, it is kept as it is; else the
 * deck is the longer of the given length and the crossing plus `bank_m` each side, centred on the crossing. */
export function bridgeSpan(ends: [LonLat, LonLat], river: LonLat[][][], bank_m = BRIDGE_BANK_M): BridgeSpan {
  const mid: LonLat = [(ends[0][0] + ends[1][0]) / 2, (ends[0][1] + ends[1][1]) / 2];
  const [mLon, mLat] = metresPerDegree(mid[1]);
  // Metres east and north of the middle, and back.
  const xy = (p: LonLat): [number, number] => [(p[0] - mid[0]) * mLon, (p[1] - mid[1]) * mLat];
  const ll = (x: number, y: number): LonLat => [mid[0] + x / mLon, mid[1] + y / mLat];
  const [ax, ay] = xy(ends[0]);
  const given = 2 * Math.hypot(ax, ay);
  const asGiven: BridgeSpan = { ends, length_m: given, given_m: given, river_width_m: null, water: null, spanned: false };
  if (!(given > 0)) return asGiven;
  const d: [number, number] = [-ax / (given / 2), -ay / (given / 2)];
  const rings = river.flatMap((poly) => poly.map((r) => r.map(xy)));
  // Where the line through the ends meets the river's edges, as metres along it from the middle.
  const ts: number[] = [];
  for (const r of rings)
    for (let i = 0; i + 1 < r.length; i++) {
      const [p, q] = [r[i], r[i + 1]];
      const e: [number, number] = [q[0] - p[0], q[1] - p[1]];
      const den = d[0] * e[1] - d[1] * e[0];
      if (Math.abs(den) < 1e-12) continue;
      const t = (p[0] * e[1] - p[1] * e[0]) / den;
      const s = (p[0] * d[1] - p[1] * d[0]) / den;
      if (s >= 0 && s < 1) ts.push(t);
    }
  ts.sort((a, b) => a - b);
  const inside = (t: number) => {
    const [x, y] = [t * d[0], t * d[1]];
    let n = false;
    for (const r of rings)
      for (let i = 0; i + 1 < r.length; i++) {
        const [p, q] = [r[i], r[i + 1]];
        if (p[1] > y !== q[1] > y && x < p[0] + ((y - p[1]) * (q[0] - p[0])) / (q[1] - p[1])) n = !n;
      }
    return n;
  };
  // The stretches in the water, adjoining ones joined.
  const wet: [number, number][] = [];
  for (let i = 0; i + 1 < ts.length; i++) {
    if (ts[i + 1] - ts[i] < 1e-6 || !inside((ts[i] + ts[i + 1]) / 2)) continue;
    const last = wet[wet.length - 1];
    if (last && ts[i] - last[1] < 1e-6) last[1] = ts[i + 1];
    else wet.push([ts[i], ts[i + 1]]);
  }
  const gap = (w: [number, number]) => (w[0] > 0 ? w[0] : w[1] < 0 ? -w[1] : 0);
  const reach = given / 2 + bank_m;
  const w = wet.filter((w) => gap(w) <= reach).sort((a, b) => gap(a) - gap(b))[0];
  if (!w) return asGiven;
  const width = w[1] - w[0];
  const h = given / 2;
  if (-h <= w[0] - bank_m && w[1] + bank_m <= h) return { ...asGiven, river_width_m: width, water: [w[0] + h, w[1] + h] };
  const length = Math.max(given, width + 2 * bank_m);
  const c = (w[0] + w[1]) / 2;
  const [u0, u1] = [c - length / 2, c + length / 2];
  return {
    ends: [ll(u0 * d[0], u0 * d[1]), ll(u1 * d[0], u1 * d[1])],
    length_m: length,
    given_m: given,
    river_width_m: width,
    water: [w[0] - u0, w[1] - u0],
    spanned: true,
  };
}

/** Which road bridges stand alone: false for one at the water crossing of a bridge place, which is that place's
 * bridge (the place gives its deck), true for the others. Crossings are compared by the middle of their water. */
export function roadsAlone(places: BridgeSpan[], roads: BridgeSpan[]): boolean[] {
  const wetMiddle = (s: BridgeSpan): LonLat | null => {
    if (!s.water) return null;
    const f = (s.water[0] + s.water[1]) / 2 / s.length_m;
    return [s.ends[0][0] + (s.ends[1][0] - s.ends[0][0]) * f, s.ends[0][1] + (s.ends[1][1] - s.ends[0][1]) * f];
  };
  const apart = (a: LonLat, b: LonLat) => {
    const [mLon, mLat] = metresPerDegree(a[1]);
    return Math.hypot((a[0] - b[0]) * mLon, (a[1] - b[1]) * mLat);
  };
  const wet = places.map(wetMiddle).filter((p): p is LonLat => p != null);
  return roads.map((r) => {
    const m = wetMiddle(r);
    return !m || !wet.some((p) => apart(p, m) <= BRIDGE_SAME_M);
  });
}

/** What a bridge's card adds from the map: its deck against the river, part by part. A road can cross
 * the river in several bridge parts; the card lists each one. The first part also gives the single-part fields. */
export function bridgeCard(parts: BridgeSpan[]): { river_width_m: number | null; deck_length_m: number; deck_spanned: boolean; deck_parts: DeckPart[] } {
  const deck_parts = parts.map((s): DeckPart => {
    const at = pierStations(s.length_m, s.water);
    if (!s.water) return { river_width_m: s.river_width_m, deck_length_m: s.length_m, deck_spanned: s.spanned, piers: null, water_span_m: null, end_span_m: null };
    if (!at.length) return { river_width_m: s.river_width_m, deck_length_m: s.length_m, deck_spanned: s.spanned, piers: 0, water_span_m: null, end_span_m: null };
    const wet = [s.water[0], ...at, s.water[1]];
    const water_span_m = Math.max(...wet.slice(1).map((u, i) => u - wet[i]));
    const end_span_m = Math.max(at[0], s.length_m - at[at.length - 1]);
    return { river_width_m: s.river_width_m, deck_length_m: s.length_m, deck_spanned: s.spanned, piers: at.length, water_span_m, end_span_m };
  });
  const first = deck_parts[0];
  return { river_width_m: first?.river_width_m ?? null, deck_length_m: first?.deck_length_m ?? 0, deck_spanned: first?.deck_spanned ?? false, deck_parts };
}
