<script lang="ts">
  // Buildings, places and settlements on the map (BLD-1); roads and the bridges they make. The
  // design names each file by path and hash; the worker reads it and gives the map WGS84 GeoJSON once, which MapLibre tiles off the main thread
  // (its GeoJSON source cuts vector tiles in its own worker), so the map stays quick with 36,000 footprints:
  // further out than FOOTPRINT_ZOOM a building is a dot, further out than DOT_ZOOM only a density.
  //
  // The places' names are pictures drawn by this page (the map has no glyph server, as for the contour
  // labels): one picture per distinct kind and name, made when the map first asks for it. The roads' names too.
  //
  // A bridge, from a place of kind bridge or from a road tagged `bridge` across the river (the engine finds those,
  // bridges.rs), is a placeholder model: a deck at its level, two abutments and piers every 30 m (bridges.ts).
  // Its deck spans the river polygon along its bearing, 10 m onto each bank, when its given length is shorter;
  // its piers stand in the water. A bridge place and a bridge road at one crossing are drawn once, as the place.
  // Flat, the map shows its deck; in 3D every part stands up. Roads are lines, which the map drapes on the terrain.
  import { onDestroy, untrack } from "svelte";
  import type * as maplibregl from "maplibre-gl";
  import type * as GeoJSON from "geojson";
  import * as api from "./api";
  import type { BuildingConflicts, FeatureKey, FeatureMap, FeaturesFlooded, PoolWaterInfo, Polygon, RoadBridge, Snapshot } from "./api";
  import { token } from "./theme";
  import { DOT_ZOOM, FOOTPRINT_ZOOM, PLACE_BLOCK_NOTE, PLACE_KINDS, cardRows, kindsPresent, parsePlaceImageId, placeBlock, placeImageId, placeKind, placeSortKey, ringCentre, shortName, type FeatureCard, type PlaceBlock, type PlaceKind } from "./features";
  import { extrusionHeight } from "./structures";
  import { ROAD_LABEL_PREFIX, ROAD_NAME_ZOOM, ROAD_WIDTHS, roadClass, roadLabel } from "./roads";
  import { BRIDGE_DECK_M, bridgeCard, bridgeEnds, bridgeLabel, bridgeModel, bridgeSpan, roadsAlone, type BridgeModel, type BridgeSpan } from "./bridges";
  import { boxOf, inside, meets, type Box, type LegendEntry } from "./legend";

  let {
    map,
    ready,
    features,
    ticks,
    poolOn,
    poolWater,
    minDepth = 0.3,
    flooded = $bindable(null),
    terrainOn = false,
    exaggeration = 1,
    channelKey = "",
    river = null,
    view = null,
    zoom = 0,
    legend = $bindable([]),
  }: {
    map: maplibregl.Map | undefined;
    ready: boolean;
    features: Snapshot["feature_inputs"] | undefined;
    ticks: { buildings: boolean; places: boolean; settlements: boolean; roads: boolean };
    /** The pool water is shown on the map. */
    poolOn: boolean;
    poolWater: PoolWaterInfo | null;
    /** The least depth that counts a building as flooded, metres (the optimise setting). */
    minDepth?: number;
    /** The buildings the pool water floods, by pool: for the Land table. Null with the pool water off. */
    flooded?: FeaturesFlooded | null;
    /** The map is in 3D: the places' blocks stand up. */
    terrainOn?: boolean;
    exaggeration?: number;
    /** Changes when the channel may have changed: the buildings' place against the cut is asked again. */
    channelKey?: string;
    /** The river polygon, WGS84: a bridge's deck spans it. */
    river?: Polygon | null;
    /** The part of the map in view, and the zoom level: the legend lists only what is drawn there. */
    view?: Box | null;
    zoom?: number;
    /** The legend entries of the places, roads, buildings and settlements drawn in the view (spec 0032). */
    legend?: LegendEntry[];
  } = $props();
  /** The buildings and the channel (BLD-1): in the cut, near it, severed. A report, not a cost. */
  let conflicts = $state<BuildingConflicts | null>(null);
  const TAKEN = "#b2182b";
  const NEAR = "#fdae6b";
  const SEVERED = "#8073ac";
  /** The places' placeholder blocks, flat (BLD-1 groundwork for 3D models): a quay's slab; a bridge's deck. */
  let blocks: (PlaceBlock & { fid: number })[] = [];
  /** The bridge places, as given: their ends, width and deck level. Spanned across the river in drawBridges. */
  let placeBridges: { fid: number; ends: [[number, number], [number, number]]; width_m: number; top_m: number | null }[] = [];
  /** Each bridge part's deck against the river, by input and fid (a road can have several): for its card. */
  let spans = new Map<string, BridgeSpan[]>();
  /** A block in 3D: its ring, and its top and base as levels. A null base stands on the ground; a null top is the
   * block's height above the ground; `thickness_m` sets the base under the top when there is no base level. */
  type Solid = { fid: number; part: string; ring: [number, number][]; top_m: number | null; base_m: number | null; height_m: number | null; thickness_m: number | null };
  /** The 3D blocks of the places (a quay's slab; a bridge's deck, abutments and piers) and of the road bridges. */
  let placeSolids: Solid[] = [];
  let roadSolids: Solid[] = [];
  let blocksKey = "";
  let blocksDrawn = $state(0);
  /** The bridges the roads make, and the parts of their models. */
  let roadBridges = $state<RoadBridge[]>([]);
  let roadBridgesDrawn = $state(0);
  let roadBridgeParts = $state(0);
  let roadsCount = $state(0);
  /** Where each building, place, road and settlement is, for the legend to tell what is in view. */
  let buildingAt = $state.raw<{ fid: number; at: [number, number] }[]>([]);
  let placeAt = $state.raw<{ kind: PlaceKind; at: [number, number] }[]>([]);
  let roadBoxes = $state.raw<{ cls: string; box: Box | null }[]>([]);
  let settlementBoxes = $state.raw<(Box | null)[]>([]);

  /** Fixed colours: the layers lie on imagery in both themes, as the design's own lines do. */
  const FLOODED = "#e4572e";
  const CREAM = "#f2e8cf";
  const INK = "#2b2925";
  const KEYS: FeatureKey[] = ["buildings", "points_of_interest", "settlements", "roads"];
  /** The colour of each road class: main roads a warm yellow, the others cream, on a dark casing. */
  const ROAD_MAIN = "#f2c14e";
  const empty = { type: "FeatureCollection", features: [] } as unknown as GeoJSON.FeatureCollection;

  /** What the map has of each input, by the hash of the file it was made from. */
  let drawnSha: Partial<Record<FeatureKey, string>> = {};
  /** The kinds of place on the map, for the legend. */
  let kinds = $state<PlaceKind[]>([]);
  /** For a test: the state of each layer's data, and how long the buildings took to show. */
  let buildingsState = $state("none");
  let buildingsMs = $state<number | null>(null);
  let placesCount = $state(0);
  let placeImages = $state(0);
  let added = false;

  function addLayers(m: maplibregl.Map) {
    if (added) return;
    added = true;
    for (const id of ["buildings", "building-points", "places", "settlements", "places-blocks", "places-blocks-3d", "roads", "road-bridges", "road-bridges-3d", "road-bridges-labels"]) m.addSource(id, { type: "geojson", data: empty, promoteId: "fid" });
    // Over the imagery, the pool water, the cut-depth picture and the channel's pale bed (so a building in
    // the cut shows its own colour), under the pool reaches and the design line.
    const before = ["pool-reaches", "options-casing"].find((id) => m.getLayer(id));
    const vis = (on: boolean) => ({ visibility: on ? "visible" : "none" }) as const;
    const t = untrack(() => ticks);
    const state = ["boolean", ["feature-state", "flooded"], false] as unknown as maplibregl.ExpressionSpecification;
    const cut = ["coalesce", ["feature-state", "cut"], ""] as unknown as maplibregl.ExpressionSpecification;
    const fillColour = ["match", cut, "taken", TAKEN, "near", NEAR, "severed", SEVERED, ["case", state, FLOODED, CREAM]] as unknown as maplibregl.ExpressionSpecification;
    m.addLayer({ id: "settlements-fill", type: "fill", source: "settlements", layout: vis(t.settlements), paint: { "fill-color": ["case", state, FLOODED, CREAM], "fill-opacity": 0.14 } }, before);
    m.addLayer({ id: "settlements-outline", type: "line", source: "settlements", layout: vis(t.settlements), paint: { "line-color": CREAM, "line-width": 1, "line-opacity": 0.9 } }, before);
    // Roads: by class, a main road widest; a track thin and dashed. Lines lie on the terrain in 3D.
    const width = (pad: number) => ["interpolate", ["linear"], ["zoom"], 10, ["match", ["get", "cls"], "main", ROAD_WIDTHS.main[0] + pad, "minor", ROAD_WIDTHS.minor[0] + pad, "track", ROAD_WIDTHS.track[0] + pad, ROAD_WIDTHS.local[0] + pad], 17, ["match", ["get", "cls"], "main", ROAD_WIDTHS.main[1] + pad, "minor", ROAD_WIDTHS.minor[1] + pad, "track", ROAD_WIDTHS.track[1] + pad, ROAD_WIDTHS.local[1] + pad]] as unknown as maplibregl.ExpressionSpecification;
    const notTrack = ["!=", ["get", "cls"], "track"] as unknown as maplibregl.FilterSpecification;
    m.addLayer({ id: "roads-casing", type: "line", source: "roads", filter: notTrack, layout: { ...vis(t.roads), "line-cap": "round", "line-join": "round" }, paint: { "line-color": INK, "line-width": width(1.6), "line-opacity": 0.75 } }, before);
    m.addLayer({ id: "roads", type: "line", source: "roads", filter: notTrack, layout: { ...vis(t.roads), "line-cap": "round", "line-join": "round" }, paint: { "line-color": ["match", ["get", "cls"], "main", ROAD_MAIN, CREAM] as unknown as maplibregl.ExpressionSpecification, "line-width": width(0) } }, before);
    m.addLayer({ id: "roads-tracks", type: "line", source: "roads", filter: ["==", ["get", "cls"], "track"] as unknown as maplibregl.FilterSpecification, layout: vis(t.roads), paint: { "line-color": CREAM, "line-width": width(0.4), "line-dasharray": [2, 1.5], "line-opacity": 0.9 } }, before);
    m.addLayer({ id: "buildings-density", type: "heatmap", source: "building-points", maxzoom: DOT_ZOOM + 1, layout: vis(t.buildings), paint: { "heatmap-radius": ["interpolate", ["linear"], ["zoom"], 8, 6, DOT_ZOOM + 1, 14], "heatmap-intensity": 0.6, "heatmap-opacity": ["interpolate", ["linear"], ["zoom"], DOT_ZOOM, 0.85, DOT_ZOOM + 1, 0], "heatmap-color": ["interpolate", ["linear"], ["heatmap-density"], 0, "rgba(0,0,0,0)", 0.2, "rgba(242,232,207,0.55)", 0.6, "rgba(253,174,107,0.8)", 1, "rgba(228,87,46,0.95)"] } }, before);
    m.addLayer({ id: "buildings-dots", type: "circle", source: "building-points", minzoom: DOT_ZOOM, layout: vis(t.buildings), paint: { "circle-radius": ["interpolate", ["linear"], ["zoom"], DOT_ZOOM, 1.8, FOOTPRINT_ZOOM, 3], "circle-color": ["case", state, FLOODED, CREAM], "circle-stroke-color": INK, "circle-stroke-width": 0.75, "circle-pitch-alignment": "map", "circle-opacity": ["interpolate", ["linear"], ["zoom"], FOOTPRINT_ZOOM, 1, FOOTPRINT_ZOOM + 0.5, ["case", ["==", ["get", "point"], true], 1, 0]], "circle-stroke-opacity": ["interpolate", ["linear"], ["zoom"], FOOTPRINT_ZOOM, 1, FOOTPRINT_ZOOM + 0.5, ["case", ["==", ["get", "point"], true], 1, 0]] } }, before);
    m.addLayer({ id: "buildings-fill", type: "fill", source: "buildings", minzoom: FOOTPRINT_ZOOM, layout: vis(t.buildings), paint: { "fill-color": ["case", state, FLOODED, CREAM], "fill-opacity": 0.8 } }, before);
    // One rule, said in the legend: the FILL says how the building stands against the channel's cut
    // (in it, near it, on severed land); a building with no cut state is filled orange when the pool
    // water floods it, cream when not. A building both flooded and in a cut state keeps the cut fill
    // and has a heavy orange edge.
    m.setPaintProperty("buildings-fill", "fill-color", fillColour);
    m.setPaintProperty("buildings-fill", "fill-opacity", 0.9);
    m.addLayer({ id: "buildings-outline", type: "line", source: "buildings", minzoom: FOOTPRINT_ZOOM, layout: vis(t.buildings), paint: { "line-color": ["case", ["all", state, ["!=", cut, ""]], FLOODED, INK], "line-width": ["case", ["all", state, ["!=", cut, ""]], 3, state, 1.6, 0.8] } }, before);
    m.setPaintProperty("buildings-dots", "circle-color", fillColour);
    m.setPaintProperty("buildings-dots", "circle-stroke-color", ["case", ["all", state, ["!=", cut, ""]], FLOODED, INK]);
    m.setPaintProperty("buildings-dots", "circle-stroke-width", ["case", ["all", state, ["!=", cut, ""]], 2, 0.75]);
    // A bridge's deck and a quay's slab: a placeholder block, pale with a dark edge like the weirs; in 3D it stands up.
    m.addLayer({ id: "places-blocks", type: "fill", source: "places-blocks", layout: vis(t.places), paint: { "fill-color": CREAM, "fill-outline-color": INK, "fill-opacity": 0.9 } });
    m.addLayer({ id: "places-blocks-3d", type: "fill-extrusion", source: "places-blocks-3d", layout: vis(t.places), paint: { "fill-extrusion-color": CREAM, "fill-extrusion-height": ["get", "height"], "fill-extrusion-base": ["get", "base"], "fill-extrusion-opacity": 1 } });
    m.addLayer({ id: "road-bridges", type: "fill", source: "road-bridges", layout: vis(t.roads), paint: { "fill-color": CREAM, "fill-outline-color": INK, "fill-opacity": 0.9 } });
    m.addLayer({ id: "road-bridges-3d", type: "fill-extrusion", source: "road-bridges-3d", layout: vis(t.roads), paint: { "fill-extrusion-color": CREAM, "fill-extrusion-height": ["get", "height"], "fill-extrusion-base": ["get", "base"], "fill-extrusion-opacity": 1 } });
    // The roads' names along their lines, kept upright, from a zoom where they can be read.
    m.addLayer({ id: "roads-names", type: "symbol", source: "roads", minzoom: ROAD_NAME_ZOOM, filter: ["!=", ["get", "img"], ""] as unknown as maplibregl.FilterSpecification, layout: { ...vis(t.roads), "symbol-placement": "line", "symbol-spacing": 320, "icon-image": ["get", "img"], "icon-rotation-alignment": "map", "icon-pitch-alignment": "viewport", "icon-keep-upright": true, "icon-padding": 2 } });
    m.addLayer({ id: "road-bridges-labels", type: "symbol", source: "road-bridges-labels", layout: { ...vis(t.roads), "icon-image": ["get", "img"], "icon-anchor": "left", "icon-offset": [-7, 0], "icon-padding": 2, "icon-pitch-alignment": "viewport", "icon-rotation-alignment": "viewport" } });
    m.on("idle", raiseBlocks);
    // Names over everything but the cards: the larger place is placed first where two would collide.
    m.addLayer({ id: "places", type: "symbol", source: "places", layout: { ...vis(t.places), "icon-image": ["get", "img"], "icon-anchor": "left", "icon-offset": [-7, 0], "symbol-sort-key": ["get", "sort"], "icon-padding": 2, "icon-pitch-alignment": "viewport", "icon-rotation-alignment": "viewport" } });
    m.on("styleimagemissing", (e) => (e.id.startsWith(ROAD_LABEL_PREFIX) ? roadPicture(m, e.id) : placePicture(m, e.id)));
    m.on("click", click);
  }

  /** The picture of a place: its kind's mark and its name, cream on a dark halo. */
  function placePicture(m: maplibregl.Map, id: string) {
    const p = parsePlaceImageId(id);
    if (!p || m.hasImage(id)) return;
    const scale = 2;
    const font = `600 ${12 * scale}px "Public Sans", system-ui, -apple-system, "Segoe UI", sans-serif`;
    const canvas = document.createElement("canvas");
    const measure = canvas.getContext("2d");
    if (!measure) return;
    measure.font = font;
    const mark = 14 * scale;
    const gap = p.name ? 4 * scale : 0;
    canvas.width = Math.ceil(mark + gap + (p.name ? measure.measureText(p.name).width : 0) + 6 * scale);
    canvas.height = 20 * scale;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) return;
    const k = PLACE_KINDS.find((x) => x.kind === p.kind)!;
    const cy = canvas.height / 2;
    const cx = 2 * scale + mark / 2;
    const r = mark / 2 - scale;
    ctx.lineWidth = 2 * scale;
    ctx.strokeStyle = INK;
    ctx.fillStyle = CREAM;
    ctx.beginPath();
    if (k.shape === "circle") ctx.arc(cx, cy, r * 0.7, 0, Math.PI * 2);
    else if (k.shape === "square") ctx.rect(cx - r, cy - r, 2 * r, 2 * r);
    else {
      ctx.moveTo(cx, cy - r);
      ctx.lineTo(cx + r, cy);
      ctx.lineTo(cx, cy + r);
      ctx.lineTo(cx - r, cy);
      ctx.closePath();
    }
    ctx.fill();
    ctx.stroke();
    if (k.letter) {
      ctx.fillStyle = INK;
      ctx.font = `700 ${9 * scale}px "Public Sans", system-ui, sans-serif`;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(k.letter, cx, cy + 0.5 * scale);
    }
    if (p.name) {
      ctx.font = font;
      ctx.textAlign = "left";
      ctx.textBaseline = "middle";
      ctx.lineJoin = "round";
      ctx.lineWidth = 4 * scale;
      ctx.strokeStyle = INK;
      ctx.fillStyle = CREAM;
      const x = 2 * scale + mark + gap;
      ctx.strokeText(p.name, x, cy);
      ctx.fillText(p.name, x, cy);
    }
    m.addImage(id, ctx.getImageData(0, 0, canvas.width, canvas.height), { pixelRatio: scale });
    placeImages += 1;
  }

  /** The picture of a road's name: cream on a dark halo, no mark. */
  function roadPicture(m: maplibregl.Map, id: string) {
    const name = id.slice(ROAD_LABEL_PREFIX.length);
    if (!name || m.hasImage(id)) return;
    const scale = 2;
    const font = `500 ${11 * scale}px "Public Sans", system-ui, -apple-system, "Segoe UI", sans-serif`;
    const canvas = document.createElement("canvas");
    const measure = canvas.getContext("2d");
    if (!measure) return;
    measure.font = font;
    canvas.width = Math.ceil(measure.measureText(name).width + 8 * scale);
    canvas.height = 18 * scale;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) return;
    ctx.font = font;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.lineJoin = "round";
    ctx.lineWidth = 4 * scale;
    ctx.strokeStyle = INK;
    ctx.fillStyle = CREAM;
    ctx.strokeText(name, canvas.width / 2, canvas.height / 2);
    ctx.fillText(name, canvas.width / 2, canvas.height / 2);
    m.addImage(id, ctx.getImageData(0, 0, canvas.width, canvas.height), { pixelRatio: scale });
  }

  /** The 3D blocks of a bridge's model. */
  function bridgeSolids(fid: number, model: BridgeModel): Solid[] {
    const d = model.deck;
    const deck: Solid = d.top_m == null ? { fid, part: "deck", ring: d.ring, top_m: null, base_m: null, height_m: 1, thickness_m: 1 } : { fid, part: "deck", ring: d.ring, top_m: d.top_m, base_m: d.base_m, height_m: null, thickness_m: null };
    // With no deck level there is nothing for the abutments and the piers to reach: the deck lies on the ground.
    if (d.top_m == null) return [deck];
    const standing = (part: string) => (p: BridgeModel["piers"][number]): Solid => ({ fid, part, ring: p.ring, top_m: p.top_m, base_m: null, height_m: null, thickness_m: null });
    return [deck, ...model.abutments.map(standing("abutment")), ...model.piers.map(standing("pier"))];
  }

  /** The bridges the roads make, from the engine: drawn as placeholder models, labelled with their deck levels. */
  let roadBridgesKey = "";
  let roadBridgesAsk = 0;
  function loadRoadBridges() {
    const m = map;
    if (!m || !added) return;
    const ask = ++roadBridgesAsk;
    const take = (list: RoadBridge[]) => {
      if (ask !== roadBridgesAsk) return;
      const key = JSON.stringify(list);
      if (key === roadBridgesKey) return;
      roadBridgesKey = key;
      roadBridges = list;
      drawBridges();
    };
    if (!features?.roads?.attached) return take([]);
    api.roadBridges().then(take, () => take([]));
  }

  /** Draw every bridge: each deck spans the river (bridgeSpan), and a bridge road at a bridge place's crossing is
   * left to the place. The places' blocks are redrawn too, as a bridge's deck is one of them. */
  function drawBridges() {
    const m = map;
    if (!m || !added) return;
    const rings = (river?.coordinates ?? []).length ? [river!.coordinates as [number, number][][]] : [];
    const places = placeBridges.map((b) => ({ b, span: bridgeSpan(b.ends, rings) }));
    const roads = roadBridges.map((r) => ({ r, span: bridgeSpan([r.line[0], r.line[r.line.length - 1]], rings) }));
    const alone = roadsAlone(
      places.map((p) => p.span),
      roads.map((r) => r.span),
    );
    // A road can cross the river in several bridge parts: its card lists them all.
    spans = new Map();
    for (const [key, span] of [...places.map(({ b, span }) => [`points_of_interest:${b.fid}`, span] as const), ...roads.map(({ r, span }) => [`roads:${r.fid}`, span] as const)]) spans.set(key, [...(spans.get(key) ?? []), span]);
    const placeModels = places.map(({ b, span }) => ({ fid: b.fid, model: bridgeModel(span.ends, b.width_m, b.top_m, span.water) }));
    const roadModels = roads.filter((_, i) => alone[i]).map(({ r, span }) => ({ r, span, model: bridgeModel(span.ends, r.width_m, r.deck_level_m, span.water) }));
    // A bridge's block is its model's deck; in 3D its abutments and piers stand up too. A quay is its slab.
    const quays = blocks.filter((b) => b.kind !== "bridge");
    placeSolids = [...quays.map((b): Solid => ({ fid: b.fid, part: "slab", ring: b.ring, top_m: b.top_m, base_m: null, height_m: b.height_m, thickness_m: b.thickness_m })), ...placeModels.flatMap(({ fid, model }) => bridgeSolids(fid, model))];
    const flat = [...quays.map((b) => ({ fid: b.fid, kind: b.kind, ring: b.ring })), ...placeModels.map(({ fid, model }) => ({ fid, kind: "bridge", ring: model.deck.ring }))];
    (m.getSource("places-blocks") as maplibregl.GeoJSONSource).setData({ type: "FeatureCollection", features: flat.map((b) => ({ type: "Feature", geometry: { type: "Polygon", coordinates: [b.ring] }, properties: { fid: b.fid, kind: b.kind, note: PLACE_BLOCK_NOTE } })) } as unknown as GeoJSON.FeatureCollection);
    roadSolids = roadModels.flatMap(({ r, model }) => bridgeSolids(r.fid, model));
    roadBridgesDrawn = roadModels.length;
    roadBridgeParts = roadModels.reduce((n, { model }) => n + 1 + model.abutments.length + model.piers.length, 0);
    (m.getSource("road-bridges") as maplibregl.GeoJSONSource).setData({ type: "FeatureCollection", features: roadModels.map(({ r, model }) => ({ type: "Feature", geometry: { type: "Polygon", coordinates: [model.deck.ring] }, properties: { fid: r.fid, kind: "bridge", note: model.note } })) } as unknown as GeoJSON.FeatureCollection);
    (m.getSource("road-bridges-labels") as maplibregl.GeoJSONSource).setData({ type: "FeatureCollection", features: roadModels.map(({ r, span }) => ({ type: "Feature", geometry: { type: "Point", coordinates: [(span.ends[0][0] + span.ends[1][0]) / 2, (span.ends[0][1] + span.ends[1][1]) / 2] }, properties: { fid: r.fid, img: placeImageId("bridge", bridgeLabel(shortName(r.name), r.deck_level_m)) } })) } as unknown as GeoJSON.FeatureCollection);
    blocksKey = "";
    raiseBlocks();
  }

  /** Give the map one input's features, or take them off. */
  async function load(m: maplibregl.Map, key: FeatureKey) {
    const info = features?.[key];
    const want = info?.attached ? info.sha256 : "";
    if ((drawnSha[key] ?? "") === want) return;
    drawnSha[key] = want;
    const data: FeatureMap | null = want ? await api.featureMap(key).catch(() => null) : null;
    if (drawnSha[key] !== want) return;
    const fs = data?.features ?? [];
    if (key === "buildings") {
      const start = performance.now();
      buildingsState = fs.length ? "loading" : "none";
      const points = fs.flatMap((f) => {
        const c = ringCentre(f.geometry);
        return c ? [{ type: "Feature", geometry: { type: "Point", coordinates: c }, properties: { fid: f.properties.fid, point: f.geometry.type === "Point" } }] : [];
      });
      (m.getSource("buildings") as maplibregl.GeoJSONSource).setData((data ?? empty) as unknown as GeoJSON.FeatureCollection);
      (m.getSource("building-points") as maplibregl.GeoJSONSource).setData({ type: "FeatureCollection", features: points } as unknown as GeoJSON.FeatureCollection);
      buildingAt = points.map((p) => ({ fid: p.properties.fid, at: p.geometry.coordinates as [number, number] }));
      if (fs.length) m.once("idle", () => ((buildingsMs = Math.round(performance.now() - start)), (buildingsState = "on")));
      floodedKey = "";
      untrack(markFlooded);
      conflictsKey = "";
      untrack(markConflicts);
    } else if (key === "points_of_interest") {
      const pts = fs.map((f) => {
        const kind = placeKind(f.properties.kind);
        const c = f.geometry.type === "Point" ? (f.geometry.coordinates as [number, number]) : ringCentre(f.geometry);
        const short = shortName(String(f.properties.name ?? ""));
        const deck = Number(f.properties.deck_level_m);
        // A bridge is labelled with its deck level too.
        const name = kind === "bridge" ? bridgeLabel(short, f.properties.deck_level_m == null || f.properties.deck_level_m === "" || !Number.isFinite(deck) ? null : deck) : short;
        return { type: "Feature", geometry: { type: "Point", coordinates: c }, properties: { fid: f.properties.fid, kind, img: placeImageId(kind, name), sort: placeSortKey(f.properties.area_ha) } };
      });
      kinds = kindsPresent(fs.map((f) => f.properties.kind));
      blocks = fs.flatMap((f, i) => {
        const at = pts[i].geometry.coordinates;
        const b = at ? placeBlock(f.properties, at as [number, number]) : null;
        return b ? [{ ...b, fid: f.properties.fid }] : [];
      });
      blocksDrawn = blocks.length;
      placeBridges = blocks
        .filter((b) => b.kind === "bridge")
        .map((b) => {
          const p = fs.find((f) => f.properties.fid === b.fid)!.properties;
          const at = pts.find((q) => q.properties.fid === b.fid)!.geometry.coordinates as [number, number];
          const bearing = Number.isFinite(Number(p.bearing_deg)) ? Number(p.bearing_deg) : 0;
          return { fid: b.fid, ends: bridgeEnds(at, bearing, Number(p.length_m)), width_m: Number(p.width_m), top_m: b.top_m };
        });
      drawBridges();
      placesCount = pts.length;
      placeAt = pts.filter((p) => p.geometry.coordinates).map((p) => ({ kind: p.properties.kind, at: p.geometry.coordinates as [number, number] }));
      (m.getSource("places") as maplibregl.GeoJSONSource).setData({ type: "FeatureCollection", features: pts } as unknown as GeoJSON.FeatureCollection);
    } else if (key === "roads") {
      // Each road with its class and its name's picture, for the map's styling (the file's own tags are kept).
      const lines = fs.map((f) => {
        const label = shortName(roadLabel(f.properties));
        return { ...f, properties: { ...f.properties, cls: roadClass(f.properties.highway), img: label ? `${ROAD_LABEL_PREFIX}${label}` : "" } };
      });
      roadsCount = lines.length;
      roadBoxes = lines.map((l) => ({ cls: l.properties.cls, box: boxOf(l.geometry.coordinates) }));
      (m.getSource("roads") as maplibregl.GeoJSONSource).setData({ type: "FeatureCollection", features: lines } as unknown as GeoJSON.FeatureCollection);
      roadBridgesKey = "";
      untrack(loadRoadBridges);
    } else {
      (m.getSource("settlements") as maplibregl.GeoJSONSource).setData((data ?? empty) as unknown as GeoJSON.FeatureCollection);
      settlementBoxes = fs.map((f) => boxOf((f.geometry as { coordinates?: unknown }).coordinates));
    }
  }

  let conflictsKey = "";
  let conflictsAsk = 0;
  /** Mark each building's place against the cut, as the engine reads it from the channel's stations. */
  function markConflicts() {
    const m = map;
    if (!m || !added) return;
    const key = features?.buildings?.attached ? `${channelKey}|${drawnSha.buildings}|${features.buildings.near_cut_m}` : "";
    if (key === conflictsKey) return;
    conflictsKey = key;
    const ask = ++conflictsAsk;
    const apply = (c: BuildingConflicts | null) => {
      if (ask !== conflictsAsk) return;
      for (const s of ["buildings", "building-points"]) if (m.getSource(s)) for (const kind of ["taken", "near", "severed"] as const) for (const fid of conflicts?.fids[kind] ?? []) m.setFeatureState({ source: s, id: fid }, { cut: "" });
      conflicts = c;
      for (const s of ["buildings", "building-points"]) for (const kind of ["near", "severed", "taken"] as const) for (const fid of c?.fids[kind] ?? []) m.setFeatureState({ source: s, id: fid }, { cut: kind });
    };
    if (!key) return apply(null);
    api.buildingConflicts().then(apply, () => apply(null));
  }

  /** Stand the places' blocks up in the 3D view: the top at the deck level (or the given height above the
   * ground), measured as the map measures a block, from the terrain at its middle (see `extrusionHeight`). */
  function raiseBlocks() {
    const m = map;
    if (!m || !added) return;
    const on = terrainOn && !!m.getTerrain();
    const stand = (solids: Solid[]) =>
      on
        ? solids.map((b) => {
            const mid = ringCentre({ type: "Polygon", coordinates: [b.ring] })!;
            const drawn = m.queryTerrainElevation(mid) ?? 0;
            const top = b.top_m != null ? extrusionHeight(b.top_m, drawn, exaggeration) : (b.height_m ?? 1) * exaggeration;
            const base = b.base_m != null ? Math.min(extrusionHeight(b.base_m, drawn, exaggeration), top) : b.thickness_m != null ? Math.max(top - b.thickness_m * exaggeration, 0) : 0;
            return { type: "Feature", geometry: { type: "Polygon", coordinates: [b.ring] }, properties: { fid: b.fid, part: b.part, height: Math.round(top * 20) / 20, base: Math.round(base * 20) / 20 } };
          })
        : [];
    const places = stand(placeSolids);
    const roads = stand(roadSolids);
    const key = JSON.stringify([places, roads].map((fs) => fs.map((f) => [f.properties.fid, f.properties.part, f.properties.height, f.properties.base])));
    if (key === blocksKey) return;
    blocksKey = key;
    (m.getSource("places-blocks-3d") as maplibregl.GeoJSONSource | undefined)?.setData({ type: "FeatureCollection", features: places } as unknown as GeoJSON.FeatureCollection);
    (m.getSource("road-bridges-3d") as maplibregl.GeoJSONSource | undefined)?.setData({ type: "FeatureCollection", features: roads } as unknown as GeoJSON.FeatureCollection);
    if (m.getLayer("places-blocks")) m.setPaintProperty("places-blocks", "fill-opacity", on ? 0 : 0.9);
    if (m.getLayer("road-bridges")) m.setPaintProperty("road-bridges", "fill-opacity", on ? 0 : 0.9);
  }

  /** The flood mask and depth the flooded buildings were marked for; "" for none. */
  let floodedKey = "";
  let floodedAsk = 0;
  /** Colour the buildings the pool water covers, and count them by pool. */
  function markFlooded() {
    const m = map;
    if (!m || !added) return;
    const on = poolOn && !!poolWater && !!features?.buildings?.attached;
    const key = on ? `${poolWater!.id}/${minDepth}/${drawnSha.buildings}` : "";
    if (key === floodedKey) return;
    floodedKey = key;
    for (const s of ["buildings", "building-points"]) if (m.getSource(s)) m.removeFeatureState({ source: s });
    if (!on) {
      flooded = null;
      return;
    }
    const ask = ++floodedAsk;
    api.featuresFlooded("buildings", poolWater!.id, minDepth).then(
      (f) => {
        if (ask !== floodedAsk) return;
        for (const fid of f.fids) for (const s of ["buildings", "building-points"]) m.setFeatureState({ source: s, id: fid }, { flooded: true });
        flooded = f;
      },
      () => ask === floodedAsk && (flooded = null),
    );
  }

  /** The card open now. */
  let card = $state<FeatureCard | null>(null);
  let cardAsk = 0;
  function click(e: maplibregl.MapMouseEvent) {
    const m = map;
    if (!m) return;
    const order: [string, FeatureKey][] = [
      ["places", "points_of_interest"],
      ["places-blocks", "points_of_interest"],
      ["places-blocks-3d", "points_of_interest"],
      ["road-bridges-labels", "roads"],
      ["road-bridges", "roads"],
      ["road-bridges-3d", "roads"],
      ["roads", "roads"],
      ["roads-tracks", "roads"],
      ["buildings-fill", "buildings"],
      ["buildings-dots", "buildings"],
      ["settlements-fill", "settlements"],
    ];
    for (const [layer, key] of order) {
      if (!m.getLayer(layer) || m.getLayoutProperty(layer, "visibility") === "none") continue;
      const box: [maplibregl.PointLike, maplibregl.PointLike] = [
        [e.point.x - 3, e.point.y - 3],
        [e.point.x + 3, e.point.y + 3],
      ];
      const hit = m.queryRenderedFeatures(box, { layers: [layer] });
      if (!hit.length) continue;
      const fid = Number(hit[0].properties?.fid);
      const ask = ++cardAsk;
      api.featureCard(key, fid, poolOn && poolWater ? poolWater.id : null).then(
        (c) => {
          if (ask !== cardAsk) return;
          // The deck against the river, as the map draws it.
          const s = spans.get(`${key}:${fid}`);
          card = c.bridge && s?.length ? { ...c, bridge: { ...c.bridge, ...bridgeCard(s) } } : c;
        },
        () => ask === cardAsk && (card = null),
      );
      return;
    }
  }

  $effect(() => {
    void ready;
    void features;
    const m = map;
    if (!m || !ready) return;
    untrack(() => {
      addLayers(m);
      for (const k of KEYS) void load(m, k);
      // The road bridges' deck levels read the terrain, and their crossings the river: asked again on a change.
      loadRoadBridges();
    });
  });
  $effect(() => {
    void poolOn;
    void poolWater?.id;
    void minDepth;
    void features?.buildings?.sha256;
    untrack(markFlooded);
  });
  $effect(() => {
    void channelKey;
    void features?.buildings?.near_cut_m;
    untrack(markConflicts);
  });
  $effect(() => {
    void river;
    untrack(drawBridges);
  });
  $effect(() => {
    void terrainOn;
    void exaggeration;
    untrack(() => {
      blocksKey = "";
      raiseBlocks();
    });
  });
  onDestroy(() => {
    map?.off("click", click);
  });

  const TITLES: Record<string, string> = { buildings: "Building", points_of_interest: "Place", settlements: "Settlement", roads: "Road" };

  /** The heatmap's colours: the buildings drawn as a density, further out than DOT_ZOOM. */
  const DENSITY: [number, string][] = [
    [0.2, "rgba(242,232,207,0.55)"],
    [0.6, "rgba(253,174,107,0.8)"],
    [1, "rgba(228,87,46,0.95)"],
  ];
  /** The legend's entries for what this layer set draws in the view, each kind only where one is in view. */
  function legendEntries(): LegendEntry[] {
    if (!view) return [];
    const v = view;
    const out: LegendEntry[] = [];
    // Places: one entry per kind in view, its mark as drawn.
    const kindsIn = new Set(placeAt.filter((p) => inside(p.at, v)).map((p) => p.kind));
    for (const k of PLACE_KINDS) if (kindsIn.has(k.kind)) out.push({ key: `place-${k.kind}`, layer: "places", name: k.label, symbol: { kind: "point", shape: k.shape, fill: CREAM, edge: INK, letter: k.letter || undefined } });
    // Roads: by class, a main road, any other road and a track; the bridges they make.
    const clsIn = new Set(roadBoxes.filter((r) => meets(r.box, v)).map((r) => (r.cls === "main" || r.cls === "track" ? r.cls : "other")));
    if (clsIn.has("main")) out.push({ key: "road-main", layer: "roads", name: "Main road", symbol: { kind: "line", colour: ROAD_MAIN, width: 3, casing: INK, casingWidth: 5, mapLayer: "roads" } });
    if (clsIn.has("other")) out.push({ key: "road", layer: "roads", name: "Road", symbol: { kind: "line", colour: CREAM, width: 2, casing: INK, casingWidth: 4, mapLayer: "roads" } });
    if (clsIn.has("track")) out.push({ key: "road-track", layer: "roads", name: "Track", symbol: { kind: "line", colour: CREAM, width: 1.5, dash: true, mapLayer: "roads-tracks" } });
    if (roadBridgesDrawn && roadBridges.some((r) => meets(boxOf(r.line), v))) out.push({ key: "road-bridge", layer: "roads", name: "Road bridge: placeholder model", symbol: { kind: "fill", colour: CREAM, edge: INK, mapLayer: "road-bridges" } });
    // Buildings: further out, a density; nearer, each building by its place against the channel's cut.
    const ids = new Set(buildingAt.filter((p) => inside(p.at, v)).map((p) => p.fid));
    if (ids.size && zoom < DOT_ZOOM) {
      out.push({ key: "buildings-density", layer: "buildings", name: "Buildings, by how many: zoom in to see each one", symbol: { kind: "ramp", stops: DENSITY, from: "few", to: "many" } });
    } else if (ids.size) {
      out.push({ key: "building", layer: "buildings", name: "Building", symbol: { kind: "fill", colour: CREAM, edge: INK, mapLayer: "buildings-fill" } });
      if (conflicts) {
        out.push({ key: "building-taken", layer: "buildings", name: "Building in the cut", symbol: { kind: "fill", colour: TAKEN, edge: INK, mapLayer: "buildings-fill" } });
        out.push({ key: "building-near", layer: "buildings", name: `Building within ${conflicts.near_cut_m} m of the cut`, symbol: { kind: "fill", colour: NEAR, edge: INK, mapLayer: "buildings-fill" } });
        out.push({ key: "building-severed", layer: "buildings", name: "Building on severed land", symbol: { kind: "fill", colour: SEVERED, edge: INK, mapLayer: "buildings-fill" } });
      }
      if (flooded) out.push({ key: "building-flooded", layer: "buildings", name: "Building flooded by the pool water (a heavy orange edge when also one of the above)", symbol: { kind: "fill", colour: FLOODED, edge: INK, mapLayer: "buildings-fill" } });
    }
    if (settlementBoxes.some((b) => meets(b, v))) {
      out.push({ key: "settlement", layer: "settlements", name: "Settlement", symbol: { kind: "fill", colour: CREAM, opacity: 0.14, edge: CREAM, mapLayer: "settlements-fill" } });
      if (poolOn && poolWater) out.push({ key: "settlement-flooded", layer: "settlements", name: "Settlement the pool water floods", symbol: { kind: "fill", colour: FLOODED, opacity: 0.14, edge: CREAM, mapLayer: "settlements-fill" } });
    }
    return out;
  }
  $effect(() => {
    legend = legendEntries();
  });
</script>

<div hidden data-testid="map-features" data-buildings={buildingsState} data-buildings-ms={buildingsMs ?? ""} data-places={placesCount} data-place-images={placeImages} data-flooded={flooded ? flooded.fids.length : ""} data-place-kinds={kinds.join(" ")} data-place-blocks={blocksDrawn} data-cut-taken={conflicts?.taken ?? ""} data-cut-near={conflicts?.near ?? ""} data-cut-severed={conflicts?.severed ?? ""} data-roads={roadsCount} data-road-bridges={roadBridgesDrawn} data-road-bridge-parts={roadBridgeParts}></div>
{#if card}
  <section class="feature-card" data-testid="feature-card" data-input={card.input} aria-label="{TITLES[card.input]} at the point clicked">
    <header>
      <strong>{TITLES[card.input]}{card.name ? `: ${card.name}` : card.input === "buildings" ? ` ${card.id}` : ""}</strong>
      <button aria-label="Close" data-testid="feature-card-close" onclick={() => (card = null)}>×</button>
    </header>
    <dl>
      {#each cardRows(card) as [k, v]}<dt>{k}</dt><dd>{v}</dd>{/each}
    </dl>
    {#if card.input === "buildings"}<p class="note">Machine-detected footprint, not a survey.</p>{/if}
    {#if card.bridge}<p class="note">Clearance from the pool water level to the underside of a {BRIDGE_DECK_M} m deck. A placeholder check, not a survey of the bridge.</p>{/if}
    {#if card.water !== undefined}<p class="note">Water from the map's pool water; the weir search's count can differ near a weir.</p>{/if}
  </section>
{/if}

<style>
  .feature-card { position: absolute; left: 10px; bottom: calc(var(--results-inset, 0px) + 34px); z-index: 5; max-width: 300px; max-height: calc(100% - var(--results-inset, 0px) - 44px); overflow-y: auto; background: var(--surface); color: var(--ink); border: var(--lw-thin) solid var(--ink); padding: var(--sp-2) var(--sp-3); font-size: var(--fs-12); }
  .feature-card header { display: flex; justify-content: space-between; gap: var(--sp-2); align-items: baseline; }
  .feature-card button { padding: 0 6px; }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 2px var(--sp-2); margin: var(--sp-1) 0 0; }
  dt { color: var(--ink-2); }
  dd { margin: 0; font-variant-numeric: tabular-nums; }
  .note { margin: var(--sp-1) 0 0; color: var(--ink-3); font-size: var(--fs-11); }
</style>
