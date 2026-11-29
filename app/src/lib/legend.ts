// The map legend (spec 0032): what each colour and line on the map means. It lists only the layers that
// are ticked and have something drawn in the view, in the Layers list's order. Each entry is the symbol
// as the map draws it, with the colours the map was given, so the legend and the map agree in either theme.

import { MAP_LAYERS, type LayerTicks, type MapLayerId } from "./mapLayers.ts";

/** West, south, east and north, in degrees. */
export type Box = [number, number, number, number];

/** The symbol of an entry, as the map draws it. `mapLayer` names the map's own layer it shows, for a test. */
export type LegendSymbol =
  | { kind: "line"; colour: string; width: number; dash?: boolean; casing?: string; casingWidth?: number; opacity?: number; mapLayer?: string }
  | { kind: "fill"; colour: string; opacity?: number; edge?: string; edgeWidth?: number; mapLayer?: string }
  | { kind: "point"; shape: "circle" | "square" | "diamond" | "cross"; fill: string; edge: string; edgeWidth?: number; letter?: string; mapLayer?: string }
  /** A colour that runs smoothly with a value: the stops as fractions of the way along, and the values at its ends. */
  | { kind: "ramp"; stops: [number, string][]; from: string; to: string }
  /** Colours in classes: each row a run of swatches, one per class, and the values where the classes begin. */
  | { kind: "classes"; rows: { name: string; colours: string[] }[]; ends: string[] }
  /** Words only: a note that belongs with a layer. */
  | { kind: "none" };

export interface LegendEntry {
  /** Unique in the legend; the entry's test id is `legend-{key}`. */
  key: string;
  layer: MapLayerId;
  /** A short plain name: "Building in the cut", "Pool water", "Design line, option B". */
  name: string;
  symbol: LegendSymbol;
  /** Said in warning colour: a check that fails. */
  warn?: boolean;
}

/** The box round every position in a GeoJSON coordinate array, however deep; null for none. */
export function boxOf(coords: unknown): Box | null {
  let box: Box | null = null;
  const walk = (c: unknown) => {
    if (!Array.isArray(c)) return;
    if (typeof c[0] === "number" && typeof c[1] === "number") {
      const [x, y] = c as number[];
      if (!Number.isFinite(x) || !Number.isFinite(y)) return;
      box = box ? [Math.min(box[0], x), Math.min(box[1], y), Math.max(box[2], x), Math.max(box[3], y)] : [x, y, x, y];
      return;
    }
    for (const p of c) walk(p);
  };
  walk(coords);
  return box;
}

/** The box round several boxes; null for none. */
export function joinBoxes(boxes: (Box | null | undefined)[]): Box | null {
  const some = boxes.filter((b): b is Box => !!b);
  if (!some.length) return null;
  return [Math.min(...some.map((b) => b[0])), Math.min(...some.map((b) => b[1])), Math.max(...some.map((b) => b[2])), Math.max(...some.map((b) => b[3]))];
}

/** True when the two boxes share any ground (a box with no size, a point or a straight line, counts). */
export const meets = (a: Box | null | undefined, b: Box | null | undefined): boolean => !!a && !!b && a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3];

/** True when the point is inside the box, edges included. */
export const inside = (p: readonly [number, number], b: Box): boolean => p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3];

/** The legend: the entries of each layer that is ticked and has something drawn in the view, in the Layers
 * list's order, and within a layer in the order given. */
export function legendList(entries: LegendEntry[], ticks: LayerTicks, drawn: Partial<Record<MapLayerId, boolean>>): LegendEntry[] {
  return MAP_LAYERS.flatMap((l) => (ticks[l.id] && drawn[l.id] ? entries.filter((e) => e.layer === l.id) : []));
}

/** The name of a design line's entry: "Design line, option B". A name that already says it is a design line is kept. */
export const optionEntryName = (name: string) => (/design line/i.test(name) ? name : `Design line, ${name.charAt(0).toLowerCase()}${name.slice(1)}`);

/** A ramp's stops from depth stops `[value, colour]`: each value as a fraction of the last. */
export function rampStops(stops: [number, string][]): [number, string][] {
  const last = stops[stops.length - 1]?.[0] ?? 0;
  return stops.map(([v, c]) => [last ? v / last : 0, c]);
}
