// Roads on the map. Pure helpers: the class of a road from its OpenStreetMap `highway` tag,
// the width each class is drawn at, and the words a road is labelled with. The map work is in MapFeatures.svelte.
//
// Written so that Node can run it without a build (type stripping): no parameter properties, no enums.

/** The classes a road is drawn in, widest first. */
export const ROAD_CLASSES = ["main", "minor", "local", "track"] as const;
export type RoadClass = (typeof ROAD_CLASSES)[number];

const MAIN = new Set(["motorway", "trunk", "primary"]);
const MINOR = new Set(["secondary", "tertiary"]);
const TRACK = new Set(["track", "path", "footway", "bridleway", "cycleway", "steps", "pedestrian"]);

/** The class of a road from its `highway` tag (a `_link` road is its road's class); anything else is local. */
export function roadClass(highway: unknown): RoadClass {
  const h = String(highway ?? "")
    .trim()
    .toLowerCase()
    .replace(/_link$/, "");
  if (MAIN.has(h)) return "main";
  if (MINOR.has(h)) return "minor";
  if (TRACK.has(h)) return "track";
  return "local";
}

/** The width a road of each class is drawn at, pixels, at zoom 10 and at zoom 17 (in between, a straight line). */
export const ROAD_WIDTHS: Record<RoadClass, [number, number]> = {
  main: [2.2, 9],
  minor: [1.6, 6.5],
  local: [0.9, 4],
  track: [0.6, 2],
};

/** The width a road of class `c` is drawn at at zoom `z`, pixels: what the map's interpolation gives. */
export function roadWidth(c: RoadClass, z: number): number {
  const [lo, hi] = ROAD_WIDTHS[c];
  const t = Math.min(Math.max((z - 10) / 7, 0), 1);
  return lo + t * (hi - lo);
}

/** From this zoom level in, roads are labelled with their names. */
export const ROAD_NAME_ZOOM = 14;

/** The words a road is labelled with: its name, else its ref; "" with neither. */
export function roadLabel(props: Record<string, unknown>): string {
  const name = String(props.name ?? "").trim();
  return name || String(props.ref ?? "").trim();
}

/** The prefix of a road name picture's name; the rest is the name. */
export const ROAD_LABEL_PREFIX = "owd-road:";
