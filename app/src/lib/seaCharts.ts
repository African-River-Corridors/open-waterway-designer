// The sea chart layers (spec 0025): OpenSeaMap's sea marks and GEBCO's sea-bed depth, both off by default.
// Plain constants and functions, so the rules can be tested without a browser. The map asks each server only
// for tiles by their place (zoom, column and row, or the tile's box): no key, and nothing of the design.
// The terms of each source are in docs/licences/sea-charts.md.
import type { LayerTicks, MapLayerId } from "./mapLayers";

/** The ticks of the sea layers, in the order of the Layers list. */
export const SEA_LAYERS: readonly MapLayerId[] = ["sea-marks", "sea-depth"];

/** OpenSeaMap's sea-mark overlay: buoys, beacons, lights and harbours on a clear tile (wiki.openseamap.org, "Server"). */
export const SEA_MARK_TILES = "https://tiles.openseamap.org/seamark/{z}/{x}/{y}.png";
/** OpenSeaMap documents no deepest level; its own embed goes to 18. Nearer in, the map enlarges level 18. */
export const SEA_MARK_MAX_ZOOM = 18;
/** The data is OpenStreetMap's (ODbL) and the tiles OpenSeaMap's (CC BY-SA 2.0): both are credited. */
export const SEA_MARK_ATTRIBUTION = "Sea marks © OpenSeaMap contributors, data © OpenStreetMap contributors (ODbL)";

/** GEBCO's web map service, the only service GEBCO offers for its grid. */
export const GEBCO_WMS = "https://wms.gebco.net/mapserv";
/** The flat colour layer of the latest grid, shaded by height above and below sea level. */
export const SEA_DEPTH_LAYER = "GEBCO_LATEST_2";
/** The credit the WMS asks for (its service abstract), and its terms: not for navigation. The `LATEST`
 * layers move to each new grid: the year and the DOI change with them. */
export const SEA_DEPTH_ATTRIBUTION =
  "Imagery reproduced from the GEBCO_2026 Grid, GEBCO Compilation Group (2026) GEBCO 2026 Grid (doi:10.5285/4f68d5c7-45eb-f999-e063-7086abc036fa). Not for navigation";
/** The grid is 15 arc-seconds (about 460 m), three pixels of a level-10 tile: nearer in, the map enlarges level 10. */
export const SEA_DEPTH_MAX_ZOOM = 10;

/** The depth classes of GEBCO_LATEST_2, for the map legend (spec 0032): where each class begins, in metres
 * below sea level, and its colour. GEBCO publishes no legend graphic for the layer (its GetLegendGraphic
 * answers LayerNotDefined); its capabilities point to a colour key image instead, gebco.net,
 * .../web_map_service/images/gebco_depth_colour_key_vertical.jpg. The colours were sampled from the middle
 * of each band of that image on 28 Nov 2026: a JPEG, so each is close, not exact. If GEBCO changes the key,
 * sample it again. */
export const SEA_DEPTH_CLASSES: readonly [number, string][] = [
  [0, "#b3e1d6"],
  [200, "#98dad8"],
  [500, "#72d6e5"],
  [1000, "#4db6c9"],
  [2000, "#2ca2be"],
  [3000, "#368fbb"],
  [4000, "#3570a8"],
  [5000, "#104587"],
  [6000, "#002b62"],
  [7000, "#000a3b"],
];

/** Said beside a sea layer's tick while its server cannot be reached. */
export const SEA_OFFLINE = "not available offline";

/** The credits of the sea layers that are on, in the order of the list. */
export function seaAttributions(ticks: LayerTicks): string[] {
  return SEA_LAYERS.filter((id) => ticks[id]).map((id) => (id === "sea-marks" ? SEA_MARK_ATTRIBUTION : SEA_DEPTH_ATTRIBUTION));
}

/** Half the width of the web Mercator world, in metres. */
const R = 20037508.342789244;

/** A map tile's box in web Mercator metres: west, south, east, north. */
export function tileBox(z: number, x: number, y: number): [number, number, number, number] {
  const size = (2 * R) / 2 ** z;
  return [-R + x * size, R - (y + 1) * size, -R + (x + 1) * size, R - y * size];
}

/** The WMS address of one picture of the depth: the box and the size, and nothing else of the map. */
export function gebcoGetMap(box: readonly number[], size = 256, base = GEBCO_WMS): string {
  const q = new URLSearchParams({
    SERVICE: "WMS",
    VERSION: "1.3.0",
    REQUEST: "GetMap",
    LAYERS: SEA_DEPTH_LAYER,
    STYLES: "",
    CRS: "EPSG:3857",
    BBOX: box.join(","),
    WIDTH: String(size),
    HEIGHT: String(size),
    FORMAT: "image/png",
    TRANSPARENT: "TRUE",
  });
  return `${base}?${q}`;
}

/** The depth tiles come through the page, which clears the land from GEBCO's picture before the map has it. */
export const SEA_DEPTH_PROTOCOL = "owd-sea-depth";
export const depthTemplate = () => `${SEA_DEPTH_PROTOCOL}://{z}/{x}/{y}`;
export function parseDepthUrl(url: string): { z: number; x: number; y: number } | null {
  const m = new RegExp(`^${SEA_DEPTH_PROTOCOL}://(\\d+)/(\\d+)/(\\d+)$`).exec(url);
  return m ? { z: Number(m[1]), x: Number(m[2]), y: Number(m[3]) } : null;
}

/** Whether a colour of GEBCO_LATEST_2 is sea. The sea runs from dark blue to pale cyan, blue over red and
 * blue near green; the land runs from green, where green is well over blue, to tan and white, where red is
 * over blue. Read from the layer's colours on 27 Nov 2026: if GEBCO changes its colours, check this again. */
export const isSea = (r: number, g: number, b: number) => b > r && b + 24 >= g;

/** Make every land pixel of an RGBA picture clear, in place: over land and rivers the layer draws nothing. */
export function clearLand(rgba: Uint8ClampedArray) {
  for (let i = 0; i < rgba.length; i += 4) if (!isSea(rgba[i], rgba[i + 1], rgba[i + 2])) rgba[i + 3] = 0;
}
