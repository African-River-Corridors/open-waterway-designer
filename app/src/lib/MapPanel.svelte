<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import * as maplibregl from "maplibre-gl";
  import "maplibre-gl/dist/maplibre-gl.css";
  import workerUrl from "maplibre-gl/dist/maplibre-gl-worker.mjs?url";
  import type * as GeoJSON from "geojson";
  import { contourTile, cutAt, cutTile, mapStructures, poolSurfaceTile, poolWaterAt, poolWaterInfo, poolWaterTile, terrainTile, type Hillshade, type LonLat, type MapGeometry, type MapStructures, type PoolWaterInfo, type StretchCollection, type TerrainInfo, type WaterAt } from "./api";
  import { CUT_PROTOCOL, TERRAIN_STATES, cutTemplate, loadTerrainState, otherState, parseCutUrl, readout, saveTerrainState, type ChannelView, type CutAt, type TerrainState } from "./channel";
  import { DEFAULT_IMAGERY, layerFor, type ImageryLayer, type ImagerySource } from "./imagery";
  import MapLegend from "./MapLegend.svelte";
  import { boxOf, joinBoxes, legendList, meets, optionEntryName, rampStops, type Box, type LegendEntry } from "./legend";
  import { optionColour, token } from "./theme";
  import { MAP_LAYERS, STARTS_OFF, STYLE_LAYERS, loadLayerTicks, parentOf, saveLayerTicks, type LayerTicks, type MapLayerId } from "./mapLayers";
  import { CONTOUR_DEEP_ZOOM, CONTOUR_MIN_ZOOM, CONTOUR_PROTOCOL, INTERVALS, LABEL_PREFIX, contourTemplate, intervalAt, loadContourChoice, parseContourUrl, saveContourChoice, type ContourChoice } from "./contours";
  import StructureCard from "./StructureCard.svelte";
  import MapFeatures from "./MapFeatures.svelte";
  import MapStructuresLayer from "./MapStructuresLayer.svelte";
  import { SL_KINDS, type StructuresLayerInfo } from "./structuresLayer";
  import type { FeaturesFlooded, Snapshot } from "./api";
  import { PLACEHOLDER_NOTE, POOL_PROTOCOL, POOL_SURFACE_PROTOCOL, extrusionFeatures, linkFeatures, parsePoolUrl, partFeatures, poolFeatures, poolLabel, poolSurfaceTemplate, poolTemplate, stepsCheck, stopColour, structuresBox, unusedSites, waterReadout, weirLabel } from "./structures";
  import { VIEW_KEYS, fitLine, orbitControls, resetView, studyLine } from "./navigation3d";
  import { EXAGGERATIONS, PITCH_3D, TERRAIN_PROTOCOL, loadTerrainPrefs, parseTileUrl, saveTerrainPrefs, stateTileTemplate, type TerrainPrefs } from "./terrain3d";
  import { bandFeatures, boxFeature, hullFeature, ruleFeatures, type VesselModel } from "./vessel";
  import { GEBCO_WMS, SEA_DEPTH_CLASSES, SEA_DEPTH_MAX_ZOOM, SEA_DEPTH_PROTOCOL, SEA_LAYERS, SEA_MARK_MAX_ZOOM, SEA_MARK_TILES, SEA_OFFLINE, clearLand, depthTemplate, gebcoGetMap, parseDepthUrl, seaAttributions, tileBox } from "./seaCharts";

  let {
    geometry,
    selectedId = null,
    stretches = null,
    selectedStretch = null,
    hillshade = null,
    terrain = null,
    terrainNote = null,
    channel = null,
    imagery = layerFor(DEFAULT_IMAGERY),
    onImageryFail,
    stationPosition = null,
    onPick,
    onReady,
    offline = $bindable(false),
    features = undefined,
    structuresLayer = null,
    focus = null,
    vessel = null,
  }: {
    geometry: MapGeometry | null;
    selectedId?: string | null;
    /** The constraint stretches as the session exports them (WGS84 lines). */
    stretches?: StretchCollection | null;
    /** The stretch picked in the table: drawn heavier, and the map moves to it. */
    selectedStretch?: { option: string; index: number } | null;
    /** The DEM hillshade, shown in place of the imagery while the tiles cannot load. */
    hillshade?: Hillshade | null;
    /** The DEM in memory as terrain tiles, for the 3D view and the terrain shading. Null with no DEM. */
    terrain?: TerrainInfo | null;
    /** Why this app cannot show the DEM in 3D at all (the desktop app, for now). Null where it can. */
    terrainNote?: string | null;
    /** The channel of the design line as the engine derives it (MAP-5): its edges, or why there are none. Null where the app cannot derive it. */
    channel?: ChannelView | null;
    /** The imagery to draw under the design, and its attribution. */
    imagery?: ImageryLayer;
    /** Called when imagery that is not the open default cannot load (a refused key, or tiles that keep failing). */
    onImageryFail?: (source: ImagerySource) => void;
    /** Where the section station is, as `[lon, lat]`: a marker follows it. */
    stationPosition?: [number, number] | null;
    /** A click on the map: the point under it. */
    onPick?: (lon: number, lat: number) => void;
    /** Called once with the map, when it has loaded: an editor adds its own layers and handlers. */
    onReady?: (map: maplibregl.Map) => void;
    /** True while the basemap tiles are failing. The parent reads it to fetch the hillshade. */
    offline?: boolean;
    /** The buildings, places and settlements the design names (BLD-1), as the snapshot shows them. */
    features?: Snapshot["feature_inputs"];
    /** The structures layer the design names (spec 0030), as the snapshot shows it. */
    structuresLayer?: StructuresLayerInfo | null;
    /** A row picked in the results panel (spec 0023): the map flies to its place and marks it. */
    focus?: { key: string; line: LonLat[] } | null;
    /** The design vessel (spec 0024) while its control is open: its model, its place, and the stretch of
     * the line it has been along (its swept path stays drawn there). Null while the control is closed. */
    vessel?: { model: VesselModel; at: number; from: number; to: number } | null;
  } = $props();
  /** The buildings the pool water floods, by pool (BLD-1): a column of the Land table. */
  let buildingsFlooded = $state<FeaturesFlooded | null>(null);
  /** The map, once loaded, for the buildings, places and settlements. */
  let featureMap = $state.raw<maplibregl.Map | undefined>(undefined);

  // The worker is served with the app (never from a CDN), so the map starts offline too.
  maplibregl.setWorkerUrl(workerUrl);

  // The terrain tiles (MAP-2) are made by the engine in this browser, from the DEM in memory: the map asks
  // the page for them under a scheme of its own, and no request leaves the page. The engine may be busy
  // (a stage is running) or starting again (a run was cancelled): a tile that fails is asked for again.
  const wait = (ms: number, signal: AbortSignal) =>
    new Promise<void>((done, stop) => {
      const t = setTimeout(done, ms);
      signal.addEventListener("abort", () => (clearTimeout(t), stop(new Error("the tile is no longer wanted"))), { once: true });
    });
  /** A tile from the engine, as the map wants it. A tile that fails is asked for again, five times in all. */
  async function engineTile(make: () => Promise<Uint8Array>, abort: AbortController): Promise<{ data: ArrayBuffer }> {
    for (let tries = 0; ; tries += 1) {
      try {
        const bytes = await make();
        return { data: bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer };
      } catch (e) {
        if (tries >= 4 || abort.signal.aborted) throw new Error(String(e));
        await wait(1000, abort.signal);
      }
    }
  }
  maplibregl.addProtocol(TERRAIN_PROTOCOL, (params, abort) => {
    const tile = parseTileUrl(params.url);
    if (!tile) throw new Error(`not a terrain tile address: ${params.url}`);
    return engineTile(() => terrainTile(tile.z, tile.x, tile.y, tile.state), abort);
  });
  // The contour tiles (MAP-3) come the same way: the engine traces the lines of one map tile from the
  // DEM, off this thread, and answers with a vector tile. The interval is the one for the tile's zoom level.
  maplibregl.addProtocol(CONTOUR_PROTOCOL, (params, abort) => {
    const tile = parseContourUrl(params.url);
    if (!tile) throw new Error(`not a contour tile address: ${params.url}`);
    return engineTile(() => contourTile(tile.z, tile.x, tile.y, intervalAt(tile.choice, tile.z), tile.state ?? "before"), abort);
  });
  // The cut-depth picture (MAP-5) comes the same way: a PNG for each map tile, coloured by the engine from
  // the cut surface and the DEM. A tile with no cut in it has no bytes: the map is given a clear picture.
  maplibregl.addProtocol(CUT_PROTOCOL, (params, abort) => {
    const tile = parseCutUrl(params.url);
    if (!tile) throw new Error(`not a cut-depth tile address: ${params.url}`);
    return engineTile(async () => {
      const bytes = await cutTile(tile.z, tile.x, tile.y);
      return bytes.length ? bytes : Uint8Array.from(atob(BLANK.slice(BLANK.indexOf(",") + 1)), (c) => c.charCodeAt(0));
    }, abort);
  });

  /** Where the sea layers' tiles come from (spec 0025). A build in test mode lets a test point them at its own server. */
  function seaSources(): { marks: string; depth: string } {
    const test = import.meta.env.MODE === "test" ? (window as unknown as { __owdSeaTiles?: { marks: string; depth: string } }).__owdSeaTiles : undefined;
    return { marks: test?.marks ?? SEA_MARK_TILES, depth: test?.depth ?? GEBCO_WMS };
  }
  // The sea-bed depth: GEBCO's picture of the tile's box, with the land made clear, so over land and rivers the
  // layer draws nothing. The request names the box and the size, nothing of the design.
  maplibregl.addProtocol(SEA_DEPTH_PROTOCOL, async (params, abort) => {
    const tile = parseDepthUrl(params.url);
    if (!tile) throw new Error(`not a sea-depth tile address: ${params.url}`);
    const res = await fetch(gebcoGetMap(tileBox(tile.z, tile.x, tile.y), 256, seaSources().depth), { signal: abort.signal });
    if (!res.ok) throw new Error(`the depth tile was refused (${res.status})`);
    const picture = await createImageBitmap(await res.blob());
    const canvas = new OffscreenCanvas(picture.width, picture.height);
    const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
    ctx.drawImage(picture, 0, 0);
    const pixels = ctx.getImageData(0, 0, picture.width, picture.height);
    clearLand(pixels.data);
    ctx.putImageData(pixels, 0, 0);
    return { data: await (await canvas.convertToBlob({ type: "image/png" })).arrayBuffer() };
  });

  /** The colour of the water-surface edges and of the daylight lines: fixed, since they lie on imagery in both themes. */
  const WATER_EDGE = "#9ecae1";
  const DAYLIGHT = "#fdae6b";
  // The pool water (MAP-4) comes the same way, under two schemes: the picture of the water, coloured by
  // depth, and the terrain with the water on it, which the 3D view stands on while the water is shown.
  for (const scheme of [POOL_PROTOCOL, POOL_SURFACE_PROTOCOL]) {
    maplibregl.addProtocol(scheme, (params, abort) => {
      const tile = parsePoolUrl(params.url);
      if (!tile) throw new Error(`not a pool water tile address: ${params.url}`);
      return engineTile(() => (tile.surface ? poolSurfaceTile(tile.id, tile.z, tile.x, tile.y, tile.state ?? "before") : poolWaterTile(tile.id, tile.z, tile.x, tile.y)), abort);
    });
  }

  /** A 1 x 1 PNG, fully clear (alpha 0). The picture here before was half-clear blue: it washed every cut tile with no cut in it. */
  const BLANK = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNgYGBgAAAABQABeqhXUAAAAABJRU5ErkJggg==";

  let host: HTMLDivElement;
  let map: maplibregl.Map | undefined;
  let ready = $state(false);
  let failure = $state<string | null>(null);
  let labels: maplibregl.Marker[] = [];
  let bendMarkers: maplibregl.Marker[] = [];
  let stationMarker: maplibregl.Marker | undefined;
  /** The option the map has drawn as selected: what a test reads to know the map followed the table. */
  let drawn = $state<string | null>(null);
  /** The stretch the map has drawn as picked, as `option:index`, for the same reason. */
  let drawnStretch = $state("");

  /** The layers ticked on in the Layers list: remembered on this machine, never in the design. */
  let ticks = $state<LayerTicks>(loadLayerTicks());
  let layersOpen = $state(false);
  /** The weirs, the locks and the pools of the design (MAP-4): asked of the session whenever the design
   * changes. It is made on demand and never stored; a design with no pools has empty lists. */
  let structures = $state<MapStructures | null>(null);
  let structuresText = "";
  let structuresAsk = 0;
  $effect(() => {
    void geometry;
    const ask = ++structuresAsk;
    const take = (next: MapStructures | null) => {
      const text = JSON.stringify(next);
      if (ask !== structuresAsk || text === structuresText) return;
      structuresText = text;
      structures = next;
    };
    mapStructures().then(take, () => take(null));
  });
  /** The layers this design has something to draw for. Imagery is always there. */
  const present = $derived<Record<MapLayerId, boolean>>({
    "river-polygon": !!geometry?.river_polygon,
    centreline: !!geometry?.centreline,
    "bank-lines": !!geometry?.banks.length,
    "design-line": !!geometry?.options.length,
    "weir-step-line": !!geometry?.weir_step_line,
    channel: !!channel?.geometry,
    cut: !!channel?.geometry?.daylight && terrain?.cut != null,
    "constraint-stretches": !!stretches?.features.length,
    "station-marks": !!geometry?.options.some((o) => o.ticks.length),
    structures: !!structures?.weirs.length || !!structures?.sites.length,
    "pool-levels": !!structures?.pools.length,
    "pool-water": !!structures?.pools.length && !!terrain,
    "terrain-shading": !!terrain,
    contours: !!terrain,
    // Spec 0025: the sea layers need no design, only a network.
    "sea-marks": true,
    "sea-depth": true,
    places: !!features?.points_of_interest?.attached,
    buildings: !!features?.buildings?.attached,
    settlements: !!features?.settlements?.attached,
    roads: !!features?.roads?.attached,
    vessel: !!vessel,
    "swept-path": !!vessel,
    "structures-layer": !!structuresLayer?.attached,
    ...(Object.fromEntries(SL_KINDS.map((k) => [`structures-kind-${k.kind}`, !!structuresLayer?.structures?.some((s) => s.kind === k.kind)])) as Record<`structures-kind-${(typeof SL_KINDS)[number]["kind"]}`, boolean>),
    imagery: true,
  });

  /** 3D on or off and the vertical exaggeration: remembered on this machine, never in the design. */
  let prefs = $state<TerrainPrefs>(loadTerrainPrefs());
  /** The map is in 3D: the user asked for it and there is a DEM to show. */
  const terrainOn = $derived(prefs.on && !!terrain);
  function setPrefs(next: TerrainPrefs) {
    prefs = next;
    saveTerrainPrefs(next);
  }
  /** The ground the map shows (MAP-5): as it is, or with the channel cut into it. Remembered on this machine, never in the design. */
  let terrainState = $state<TerrainState>(loadTerrainState());
  /** True while Compare is held: the map shows the other state until it is let go. */
  let peek = $state(false);
  /** There is a cut to show: the volumes are fresh on the DEM in memory. */
  const hasCut = $derived(terrain?.cut != null);
  /** The state the map shows now: After only while there is a cut to show. */
  const shownState = $derived<TerrainState>(!hasCut ? "before" : peek ? otherState(terrainState) : terrainState);
  function setTerrainState(next: TerrainState) {
    terrainState = next;
    saveTerrainState(next);
  }
  /** The DEM and the cut whose tiles the map has now, by their numbers; "" for none. */
  let drawnTerrain = "";
  /** The shading layers the map has now, by the tiles and the state they are drawn from; "" for none. */
  let drawnShade = "";
  /** Whether the map is tilted for 3D now, so the camera moves only when 3D goes on or off. */
  let tilted = false;
  /** What the map itself has done, for a test to read: "on" once the terrain is set. */
  let terrainDrawn = $state("off");
  /** The state of the ground the map itself draws from now, for a test to read. */
  let stateDrawn = $state<TerrainState>("before");
  /** Give the map the DEM's tiles (or take them away), then set 3D, the state, the exaggeration and the shading. */
  function applyTerrain() {
    if (!map || !ready) return;
    const m = map;
    const key = terrain ? `${terrain.id}/${terrain.cut ?? ""}` : "";
    const unshade = () => {
      for (const id of ["terrain-tint", "terrain-shading"]) if (m.getLayer(id)) m.removeLayer(id);
      drawnShade = "";
    };
    if (key !== drawnTerrain) {
      // Another DEM or another cut, or none: everything drawn from the old tiles goes.
      if (m.getTerrain()) m.setTerrain(null);
      dropPoolWater();
      unshade();
      for (const id of ["dem", "dem-shade", "dem-after", "dem-after-shade"]) if (m.getSource(id)) m.removeSource(id);
      if (terrain) {
        // Two sources of the same tiles: the map's own advice, so the 3D surface and the shading
        // each keep their own tiles. The engine makes each tile once and answers both.
        const t = terrain;
        const source = (state: TerrainState): maplibregl.RasterDEMSourceSpecification => ({ type: "raster-dem", tiles: [stateTileTemplate(t.id, state, t.cut ?? 0)], tileSize: t.tile_size, maxzoom: t.max_zoom, encoding: t.encoding });
        m.addSource("dem", source("before"));
        // The shading is drawn only where the DEM is: outside its box there is no terrain to shade.
        m.addSource("dem-shade", { ...source("before"), bounds: t.bounds });
        // The ground with the channel cut into it (MAP-5): a second pair of sources, so Before and After
        // each keep their tiles and a change of state asks the engine for nothing twice.
        if (t.cut != null) {
          m.addSource("dem-after", source("after"));
          m.addSource("dem-after-shade", { ...source("after"), bounds: t.bounds });
        }
      }
      drawnTerrain = key;
    }
    const after = shownState === "after" && !!m.getSource("dem-after");
    const shadeKey = terrain ? `${key}/${after ? "after" : "before"}` : "";
    if (shadeKey !== drawnShade) {
      unshade();
      if (terrain) {
        // Over the imagery, under the design. The tint colours the ground by its height, low ground dark
        // and high ground pale, between the DEM's lowest and highest height: flat river country has little
        // slope to shade, so without the imagery the tint is what shows the DEM. A layer cannot change its
        // source, so the two are made again for the other state.
        const [low, mid, high] = [token("plate-ink"), token("hillshade"), token("cream")];
        shadeColours = [low, mid, high];
        const span = Math.max(terrain.max_m - terrain.min_m, 0.01);
        const from = after ? "dem-after-shade" : "dem-shade";
        // Under the pool water and the contours when they are on the map.
        const over = ["pool-water", "contours-casing", "polygon"].find((id) => m.getLayer(id));
        m.addLayer({ id: "terrain-tint", type: "color-relief", source: from, layout: { visibility: "none" }, paint: { "color-relief-color": ["interpolate", ["linear"], ["elevation"], terrain.min_m, low, terrain.min_m + span / 2, mid, terrain.max_m, high] } }, over);
        m.addLayer({ id: "terrain-shading", type: "hillshade", source: from, layout: { visibility: "none" }, paint: { "hillshade-exaggeration": 0.6, "hillshade-shadow-color": low, "hillshade-highlight-color": high } }, over);
      }
      drawnShade = shadeKey;
    }
    if (terrainOn) {
      // While the pool water is shown the 3D view stands on the terrain with the water on it: the pool's
      // level where there is water, the ground of the state shown elsewhere. So each pool reads as a flat surface.
      const surface = ticks["pool-water"] && m.getSource("dem-water") ? "dem-water" : after ? "dem-after" : "dem";
      m.setTerrain({ source: surface, exaggeration: prefs.exaggeration });
      if (!tilted) m.easeTo({ pitch: PITCH_3D, duration: 600 });
    } else {
      if (m.getTerrain()) m.setTerrain(null);
      // Back to the flat view, north up.
      if (tilted) m.easeTo({ pitch: 0, bearing: 0, duration: 600 });
    }
    tilted = terrainOn;
    // In 3D a right-drag turns about the point clicked (spec 0027); the flat map keeps the map's own turn.
    if (terrainOn) m.dragRotate.disable();
    else m.dragRotate.enable();
    terrainDrawn = m.getTerrain() ? "on" : "off";
    stateDrawn = after ? "after" : "before";
    waterTerrain = map.getTerrain()?.source === "dem-water" ? "on" : "off";
    // The blocks of the weirs and locks stand up only in the 3D view.
    if (map.getLayer("structures-3d")) map.setLayoutProperty("structures-3d", "visibility", ticks.structures && terrainOn ? "visible" : "none");
    raiseBlocks();
    // The vessel's box too (spec 0024).
    if (map.getLayer("vessel-3d")) map.setLayoutProperty("vessel-3d", "visibility", shows("vessel") && terrainOn ? "visible" : "none");
    drawVessel();
    // With the imagery: the shading alone, laid over it. Without: the tint under the shading, the DEM itself.
    const shaded = ticks["terrain-shading"];
    if (m.getLayer("terrain-shading")) m.setLayoutProperty("terrain-shading", "visibility", shaded ? "visible" : "none");
    if (m.getLayer("terrain-tint")) m.setLayoutProperty("terrain-tint", "visibility", shaded && !ticks.imagery ? "visible" : "none");
    applyContours();
    applyCut();
  }

  /** The cut-depth picture the map has now, as the DEM's and the cut's numbers; "" for none. */
  let drawnCut = "";
  /** What the map itself has done, for a test to read: "on" once the cut-depth layer is there. */
  let cutDrawn = $state("off");
  /** Put the cut-depth picture on the map, or take it off (MAP-5). It is a raster layer, so in 3D the map
   * drapes it on whichever ground is shown. It is made only while the tick is on. */
  function applyCut() {
    if (!map || !ready) return;
    const key = terrain && terrain.cut != null && ticks.cut && channel?.geometry?.daylight ? `${terrain.id}/${terrain.cut}` : "";
    if (key !== drawnCut) {
      if (map.getLayer("cut-depth")) map.removeLayer("cut-depth");
      if (map.getSource("cut")) map.removeSource("cut");
      if (terrain && terrain.cut != null && key) {
        // Further out than zoom 8 a channel is thinner than a pixel: nothing is asked for there. The cut is
        // worked out at each pixel from the stations, not read from the DEM's cells, so tiles are made three
        // zoom levels past the DEM's own: zoomed in close, the colour's edge follows the daylight line and not
        // a staircase of DEM-sized pixels.
        map.addSource("cut", { type: "raster", tiles: [cutTemplate(terrain.id, terrain.cut)], tileSize: 256, minzoom: 8, maxzoom: Math.min(Math.max(terrain.max_zoom + 3, 9), 22), bounds: terrain.bounds });
        // Over the imagery, the shading, the contours and the river polygon; under the lines of the design.
        map.addLayer({ id: "cut-depth", type: "raster", source: "cut", paint: { "raster-opacity": 0.85, "raster-resampling": "nearest", "raster-fade-duration": 0 } }, "banks");
      }
      drawnCut = key;
      cutDrawn = key ? "on" : "off";
    }
    if (!key) cutRead = null;
  }
  /** What the last click on the cut read out; null for none. */
  let cutRead = $state<CutAt | null>(null);
  /** A click on the map while the cut extent is shown: read the cut out at the point. */
  function readCut(lon: number, lat: number) {
    if (!drawnCut) return;
    cutAt(lon, lat).then(
      (c) => (cutRead = c),
      () => (cutRead = null),
    );
  }

  /** Draw the channel's edges and the daylight lines the engine derived (MAP-5). */
  function drawChannel() {
    if (!map || !ready) return;
    const g = channel?.geometry;
    const rings = (e: { polygons: GeoJSON.Position[][] } | null | undefined) => (e?.polygons ?? []).map((ring) => feature({ type: "Polygon", coordinates: [ring] }));
    const lines = (e: { left: GeoJSON.Position[][]; right: GeoJSON.Position[][] } | null | undefined, kind: string) => [...(e?.left ?? []), ...(e?.right ?? [])].map((l) => feature({ type: "LineString", coordinates: l }, { kind }));
    (map.getSource("channel-bed") as maplibregl.GeoJSONSource).setData(fc(rings(g?.bed)));
    (map.getSource("channel-lines") as maplibregl.GeoJSONSource).setData(fc([...lines(g?.bed, "bed"), ...lines(g?.water_surface, "water")]));
    (map.getSource("cut-daylight") as maplibregl.GeoJSONSource).setData(fc(lines(g?.daylight, "daylight")));
    channelDrawn = g ? `${g.bed.polygons.length}` : "";
    untrack(applyCut);
  }
  /** The parts of the channel bed the map has drawn, for a test to read; "" for none. */
  let channelDrawn = $state("");

  /** The pool water (MAP-4): the ground each pool floods. The engine works it out in this browser, from the
   * DEM in memory, only while the tick is on; null until then, and with no DEM or no pools. */
  let poolWater = $state<PoolWaterInfo | null>(null);
  /** What the pool water is waiting for, or why it could not be made. */
  let poolWaterNote = $state<string | null>(null);
  let poolAsk = 0;
  const poolWaterWanted = $derived(ticks["pool-water"] && !!terrain && !!structures?.pools.length);
  $effect(() => {
    void structures;
    void terrain?.id;
    const ask = ++poolAsk;
    // Another DEM or other pools: the water on the map is out of date.
    poolWater = null;
    waterRead = null;
    if (!poolWaterWanted) {
      poolWaterNote = null;
      return;
    }
    poolWaterNote = "Working out the pool water…";
    poolWaterInfo().then(
      (info) => {
        if (ask !== poolAsk) return;
        poolWater = info;
        poolWaterNote = null;
      },
      (e) => {
        if (ask !== poolAsk) return;
        poolWaterNote = `The pool water could not be worked out: ${e}`;
      },
    );
  });
  /** The pool water the map has now, as the DEM's number and the flood mask's; "" for none. */
  let drawnPool = "";
  /** What the map itself has done, for a test to read: "on" once the pool water layer is there. */
  let poolWaterDrawn = $state("off");
  /** "on" while the 3D view stands on the terrain with the water on it. */
  let waterTerrain = $state("off");
  /** Take the pool water off the map. */
  function dropPoolWater() {
    if (!map) return;
    if (map.getTerrain()?.source === "dem-water") map.setTerrain(null);
    if (map.getLayer("pool-water")) map.removeLayer("pool-water");
    for (const id of ["pool-water", "dem-water"]) if (map.getSource(id)) map.removeSource(id);
    drawnPool = "";
    poolWaterDrawn = "off";
  }
  /** Put the pool water on the map, or take it off: the picture of the water over the ground, and the
   * terrain with the water on it for the 3D view. */
  function applyPoolWater() {
    if (!map || !ready) return;
    // The terrain with the water on it is of the ground shown: with After, the cut channel filled to the pool level.
    const state = shownState === "after" && terrain?.cut != null ? "after" : "before";
    const key = poolWater && terrain ? `${terrain.id}/${poolWater.id}/${state}/${terrain.cut ?? ""}` : "";
    if (key !== drawnPool) {
      dropPoolWater();
      if (poolWater && terrain) {
        map.addSource("pool-water", { type: "raster", tiles: [poolTemplate(poolWater.id)], tileSize: terrain.tile_size, maxzoom: terrain.max_zoom, bounds: terrain.bounds });
        map.addSource("dem-water", { type: "raster-dem", tiles: [poolSurfaceTemplate(poolWater.id, state, terrain.cut ?? 0)], tileSize: terrain.tile_size, maxzoom: terrain.max_zoom, encoding: terrain.encoding });
        // Over the imagery and the terrain shading, under the contours and the design.
        map.addLayer({ id: "pool-water", type: "raster", source: "pool-water", paint: { "raster-fade-duration": 0 } }, ["contours-casing", "polygon"].find((id) => map!.getLayer(id)));
        drawnPool = key;
        poolWaterDrawn = "on";
      }
    }
    applyTerrain();
  }
  /** What the last click on the pool water read: the water level, the ground, the depth and the pool. */
  let waterRead = $state<WaterAt | null>(null);
  let readAsk = 0;
  function readWater(lon: number, lat: number) {
    const ask = ++readAsk;
    if (!poolWater || !ticks["pool-water"]) {
      waterRead = null;
      return;
    }
    poolWaterAt(poolWater.id, lon, lat).then(
      (w) => ask === readAsk && (waterRead = w),
      () => ask === readAsk && (waterRead = null),
    );
  }
  /** The flooded land table is open. */
  let landOpen = $state(false);

  /** The weir whose card is open, by its number. */
  let selectedWeir = $state<number | null>(null);
  const weirShown = $derived(ticks.structures ? (structures?.weirs.find((w) => w.number === selectedWeir) ?? null) : null);
  let weirMarkers: maplibregl.Marker[] = [];
  let poolMarkers: maplibregl.Marker[] = [];
  /** The engineer's weir sites that hold no weir (spec 0029). */
  let siteMarkers: maplibregl.Marker[] = [];
  /** The weirs the map has drawn, for a test to read. */
  let structuresDrawn = $state(0);
  /** Draw the weirs, the locks and the pools: the blocks as map shapes, the labels as HTML markers (the map
   * has no glyph server, so it has no text of its own). */
  function drawStructures() {
    if (!map || !ready) return;
    (map.getSource("structures") as maplibregl.GeoJSONSource).setData(fc(partFeatures(structures)));
    (map.getSource("structures-link") as maplibregl.GeoJSONSource).setData(fc(linkFeatures(structures)));
    (map.getSource("pool-reaches") as maplibregl.GeoJSONSource).setData(fc(poolFeatures(structures)));
    weirMarkers.forEach((m) => m.remove());
    poolMarkers.forEach((m) => m.remove());
    siteMarkers.forEach((m) => m.remove());
    weirMarkers = [];
    poolMarkers = [];
    siteMarkers = [];
    for (const x of unusedSites(structures)) {
      // A small hollow mark with the site's id: a place the search could have used and did not.
      const el = document.createElement("span");
      el.className = "site-marker";
      el.dataset.testid = "site-marker";
      el.dataset.site = x.id;
      el.title = `weir site ${x.id} (${x.site_use}) · km ${x.river_km.toFixed(1)}: no weir`;
      const ring = document.createElement("span");
      ring.className = "site-ring";
      const words = document.createElement("span");
      words.textContent = x.id;
      el.append(ring, words);
      siteMarkers.push(new maplibregl.Marker({ element: el, anchor: "left", offset: [-5, 0] }).setLngLat(x.position).addTo(map));
    }
    for (const w of structures?.weirs ?? []) {
      // A square with the weir's number: a clear mark at any zoom. Its words show from WEIR_TEXT_ZOOM in.
      const el = document.createElement("button");
      el.type = "button";
      el.className = w.warning ? "weir-marker warn" : "weir-marker";
      el.dataset.testid = "weir-marker";
      el.dataset.weir = String(w.number);
      el.title = `${weirLabel(w)} (${PLACEHOLDER_NOTE})${w.warning ? `: ${w.warning}` : ""}`;
      const mark = document.createElement("span");
      mark.className = "weir-mark";
      mark.textContent = String(w.number);
      const words = document.createElement("span");
      words.className = "weir-text";
      words.textContent = weirLabel(w);
      el.append(mark, words);
      // The click opens the card and goes no further: it does not move the section station.
      el.addEventListener("click", (e) => {
        e.stopPropagation();
        selectedWeir = w.number;
      });
      weirMarkers.push(new maplibregl.Marker({ element: el, anchor: "left", offset: [-10, 0], opacityWhenCovered: "1" }).setLngLat(w.position).addTo(map));
    }
    for (const p of structures?.pools ?? []) {
      const el = document.createElement("span");
      el.className = "pool-label";
      el.dataset.testid = "pool-label";
      el.textContent = poolLabel(p);
      poolMarkers.push(new maplibregl.Marker({ element: el, offset: [0, 16] }).setLngLat(p.mid).addTo(map));
    }
    structuresDrawn = weirMarkers.length;
    if (!structures?.weirs.some((w) => w.number === selectedWeir)) selectedWeir = null;
    untrack(applyLayers);
  }
  /** The heights of the 3D blocks the map has now. */
  let blocksKey = "";
  /** Stand the blocks of the weirs and locks up in the 3D view, each top at its level. The map measures a
   * block's height from the terrain at its middle (see `extrusionHeight`), so the heights are worked out
   * from the terrain the map has drawn, and again whenever it settles (a tile arrived, the exaggeration
   * changed, the pool water went on or off). */
  function raiseBlocks() {
    if (!map || !ready) return;
    const source = map.getSource("structures-3d") as maplibregl.GeoJSONSource | undefined;
    if (!source) return;
    const m = map;
    const on = terrainOn && ticks.structures && !!m.getTerrain();
    const blocks = on ? extrusionFeatures(structures, prefs.exaggeration, (at: LonLat) => m.queryTerrainElevation(at) ?? 0) : [];
    const key = `${structuresText}|${blocks.map((b) => b.properties?.height).join(",")}`;
    if (key === blocksKey) return;
    blocksKey = key;
    source.setData(fc(blocks));
  }

  /** The colours of the swept path and of the rule's width: fixed, since they lie on imagery in both themes. */
  const SWEPT = "#cfe3f0";
  const SWEPT_OUT = "#d7301f";
  const RULE_WIDTH = "#ffd54f";
  /** The vessel's place the map has drawn, for a test to read; "" for none. */
  let vesselDrawn = $state("");
  /** The stretch of swept path and of the rule's lines the map has now, so they are not set again at every frame. */
  let vesselRange = "";
  let boxKey = "";
  /** Draw the design vessel (spec 0024): its hull at its place, its swept path and the rule's width along the
   * stretch it has been, and in 3D its box on the water. The box's base is worked out from the terrain the
   * map has drawn, as the weirs' blocks are, and again whenever the map settles. */
  function drawVessel() {
    if (!map || !ready) return;
    const m = map;
    const set = (id: string, features: GeoJSON.Feature[]) => (m.getSource(id) as maplibregl.GeoJSONSource | undefined)?.setData(fc(features));
    if (!vessel) {
      if (vesselDrawn !== "" || vesselRange !== "") for (const id of ["vessel", "vessel-band", "vessel-rule", "vessel-3d"]) set(id, []);
      vesselDrawn = "";
      vesselRange = boxKey = "";
      return;
    }
    const v = vessel;
    set("vessel", [hullFeature(v.model, v.at)]);
    // The band grows piece by piece: set it again only when the stretch has grown by a piece.
    const range = `${v.model.band.length}|${Math.floor(v.from / 5)}|${Math.ceil(v.to / 5)}`;
    if (range !== vesselRange) {
      vesselRange = range;
      set("vessel-band", bandFeatures(v.model, v.from, v.to));
      set("vessel-rule", ruleFeatures(v.model, v.from, v.to));
    }
    const box = terrainOn && ticks.vessel && m.getTerrain() ? [boxFeature(v.model, v.at, prefs.exaggeration, (at: LonLat) => m.queryTerrainElevation(at) ?? 0)] : [];
    const key = box.map((b) => `${b.properties?.chainage}|${Math.round((b.properties?.base ?? 0) * 100)}`).join(",");
    if (key !== boxKey) {
      boxKey = key;
      set("vessel-3d", box);
    }
    vesselDrawn = v.at.toFixed(1);
  }

  /** The contour interval the user chose: remembered on this machine, never in the design. */
  let contourChoice = $state<ContourChoice>(loadContourChoice());
  function setContourChoice(next: ContourChoice) {
    contourChoice = next;
    saveContourChoice(next);
  }
  /** The contours the map has now, as the DEM's number and the interval choice; "" for none. */
  let drawnContours = "";
  /** What the map itself has done, for a test to read: "on" once the contour layers are there. */
  let contoursDrawn = $state("off");
  /** Put the contours of the DEM on the map, or take them off. They are made only while the tick is on:
   * with the tick off the map has no contour source, and asks the engine for nothing. */
  function applyContours() {
    if (!map || !ready) return;
    const state = shownState === "after" && terrain?.cut != null ? "after" : "before";
    const key = terrain && ticks.contours ? `${terrain.id}/${contourChoice}/${state}/${terrain.cut ?? ""}` : "";
    if (key === drawnContours) return;
    for (const id of ["contours-labels", "contours", "contours-casing"]) if (map.getLayer(id)) map.removeLayer(id);
    if (map.getSource("contours")) map.removeSource("contours");
    if (terrain && key) {
      // The lines are made only inside the DEM's box. Tiles go deeper than the DEM's own cells when it
      // is coarse, so a 1 m interval can still be drawn when zoomed in.
      map.addSource("contours", { type: "vector", tiles: [contourTemplate(terrain.id, contourChoice, state, terrain.cut ?? 0)], minzoom: CONTOUR_MIN_ZOOM, maxzoom: Math.max(terrain.max_zoom, CONTOUR_DEEP_ZOOM), bounds: terrain.bounds });
      // A thin pale line on a soft dark casing: it reads on bright imagery, on dark imagery, on the
      // shaded DEM and on the bare page in either theme. Over the imagery and the shading, under the design.
      const index: maplibregl.ExpressionSpecification = ["==", ["get", "index"], true];
      const line = { type: "line", source: "contours", "source-layer": "contours", layout: { "line-join": "round", "line-cap": "round" } } as const;
      map.addLayer({ ...line, id: "contours-casing", paint: { "line-color": token("plate-ink"), "line-opacity": 0.5, "line-width": ["case", index, 3.2, 2] } }, "polygon");
      map.addLayer({ ...line, id: "contours", paint: { "line-color": token("cream"), "line-opacity": ["case", index, 1, 0.85], "line-width": ["case", index, 1.6, 0.7] } }, "polygon");
      // The level along each index contour is a small picture the page draws (see `levelPicture`): the map
      // has no glyph server, so it has no text of its own, and this works offline too.
      map.addLayer({ id: "contours-labels", type: "symbol", source: "contours", "source-layer": "contours", filter: index, layout: { "symbol-placement": "line", "symbol-spacing": 320, "icon-image": ["concat", LABEL_PREFIX, ["to-string", ["get", "level"]]], "icon-rotation-alignment": "map", "icon-keep-upright": true, "icon-padding": 6 } }, "polygon");
    }
    drawnContours = key;
    contoursDrawn = key ? "on" : "off";
  }
  // Counters for the sea layers' tiles since each was put on: a layer whose tiles all fail is offline.
  const seaFailed: Record<string, number> = {};
  const seaLoaded: Record<string, number> = {};
  let seaOffline = $state<Record<string, boolean>>({});
  /** Put each sea layer on the map, or take it off, by its tick. With the tick off the map has no source for
   * it and asks its server for nothing. Over the imagery and the shading, under the contours and the design. */
  function applySea() {
    if (!map || !ready) return;
    const from = seaSources();
    for (const id of SEA_LAYERS) {
      if (ticks[id] === !!map.getSource(id)) continue;
      if (!ticks[id]) {
        map.removeLayer(id);
        map.removeSource(id);
        seaOffline = { ...seaOffline, [id]: false };
        continue;
      }
      seaFailed[id] = 0;
      seaLoaded[id] = 0;
      seaOffline = { ...seaOffline, [id]: navigator.onLine === false };
      const under = ["contours-casing", "polygon"].find((l) => map!.getLayer(l));
      if (id === "sea-marks") {
        map.addSource(id, { type: "raster", tiles: [from.marks], tileSize: 256, maxzoom: SEA_MARK_MAX_ZOOM });
        map.addLayer({ id, type: "raster", source: id, paint: { "raster-fade-duration": 0 } }, under);
      } else {
        map.addSource(id, { type: "raster", tiles: [depthTemplate()], tileSize: 256, maxzoom: SEA_DEPTH_MAX_ZOOM });
        map.addLayer({ id, type: "raster", source: id, paint: { "raster-opacity": 0.8, "raster-fade-duration": 0 } }, map.getLayer("sea-marks") ? "sea-marks" : under);
      }
    }
  }
  /** Draw the picture of a level the map asks for: the number in metres, pale on a dark edge like the lines. */
  function levelPicture(id: string) {
    if (!map || !id.startsWith(LABEL_PREFIX) || map.hasImage(id)) return;
    const text = id.slice(LABEL_PREFIX.length);
    const scale = 2;
    const font = `600 ${11 * scale}px system-ui, -apple-system, "Segoe UI", sans-serif`;
    const canvas = document.createElement("canvas");
    const measure = canvas.getContext("2d");
    if (!measure) return;
    measure.font = font;
    canvas.width = Math.ceil(measure.measureText(text).width) + 8 * scale;
    canvas.height = 16 * scale;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) return;
    ctx.font = font;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.lineJoin = "round";
    ctx.lineWidth = 3.5 * scale;
    ctx.strokeStyle = token("plate-ink");
    ctx.fillStyle = token("cream");
    ctx.strokeText(text, canvas.width / 2, canvas.height / 2);
    ctx.fillText(text, canvas.width / 2, canvas.height / 2);
    map.addImage(id, ctx.getImageData(0, 0, canvas.width, canvas.height), { pixelRatio: scale });
  }
  /** A layer the design has and that is ticked on. */
  const shows = (id: MapLayerId) => present[id] && ticks[id];
  function setTick(id: MapLayerId, on: boolean) {
    ticks = { ...ticks, [id]: on };
    saveLayerTicks(ticks);
  }
  /** Show or hide each map layer by its tick. The imagery layers are set in `shade`. */
  function applyLayers() {
    if (!map || !ready) return;
    for (const l of MAP_LAYERS) {
      if (l.id === "imagery" || l.id === "terrain-shading" || l.id === "contours") continue;
      // The cut-depth picture is put on and taken off in `applyCut`; its daylight lines are set here.
      for (const id of STYLE_LAYERS[l.id]) if (map.getLayer(id)) map.setLayoutProperty(id, "visibility", ticks[l.id] ? "visible" : "none");
    }
    // The chainage labels and the tight-bend marks are HTML markers, not map layers.
    for (const m of labels) m.getElement().style.display = ticks["station-marks"] ? "" : "none";
    for (const m of bendMarkers) m.getElement().style.display = ticks["design-line"] ? "" : "none";
    for (const m of weirMarkers) m.getElement().style.display = ticks.structures ? "" : "none";
    for (const m of siteMarkers) m.getElement().style.display = ticks.structures ? "" : "none";
    for (const m of poolMarkers) m.getElement().style.display = ticks["pool-levels"] ? "" : "none";
    shade();
    applyTerrain();
    untrack(applySea);
  }

  /** Why a layer has nothing to draw: said beside its greyed tick. */
  function noneNote(id: MapLayerId): string {
    if (id === "vessel" || id === "swept-path") return channel?.geometry?.vessel ? "open Panels, Vessel" : "needs a vessel and a design line";
    if ((id === "contours" || id === "pool-water" || id === "channel" || id === "cut") && terrainNote) return "web app only for now";
    if (id === "channel") return geometry?.options.length ? "needs the sizing and a water level" : "no design line yet";
    if (id === "cut") return !terrain ? "load the DEM first" : "run the volumes first";
    if (id === "weir-step-line") return "only while step 4b, Refine the line, is on and up to date";
    if (id === "structures" || id === "pool-levels" || (id === "pool-water" && !structures?.pools.length)) return "none";
    if (id === "pool-water") return "load a DEM";
    if ((id === "places" || id === "buildings" || id === "settlements" || id === "roads") && features?.[id === "places" ? "points_of_interest" : id]) return "file missing";
    if (id === "structures-layer" && structuresLayer) return "file missing";
    if (parentOf(id)) return "none";
    return "none loaded";
  }

  const empty = { type: "FeatureCollection", features: [] } as GeoJSON.FeatureCollection;
  const feature = (geometry: GeoJSON.Geometry, properties: GeoJSON.GeoJsonProperties = {}): GeoJSON.Feature => ({
    type: "Feature",
    geometry,
    properties,
  });

  function sources(g: MapGeometry | null, selected: string | null) {
    const bank = [...(g?.banks ?? [])].map((b) => feature(b.line as GeoJSON.Geometry, { side: b.side }));
    const centre = g?.centreline ? [feature(g.centreline as GeoJSON.Geometry)] : [];
    const polygon = g?.river_polygon ? [feature(g.river_polygon as GeoJSON.Geometry)] : [];
    const options = (g?.options ?? []).map((o, i) =>
      feature(o.line as GeoJSON.Geometry, {
        id: o.id,
        colour: optionColour(i, "map"),
        selected: o.id === selected,
        failed: !o.radius_ok,
        dim: selected != null && o.id !== selected,
      }),
    );
    const bends = (g?.options ?? []).flatMap((o) =>
      o.tight_bends.map((b) =>
        feature({ type: "Point", coordinates: b.position }, { option: o.id, radius: Math.round(b.radius_m) }),
      ),
    );
    const ticks = (g?.options ?? []).flatMap((o) =>
      o.ticks.map((t) => feature({ type: "Point", coordinates: t.position }, { option: o.id, label: t.label })),
    );
    return { bank, centre, polygon, options, bends, ticks };
  }

  /** The stretches of the option shown, each numbered in its option's list (the table's order). */
  function stretchFeatures(shown: string | null): GeoJSON.Feature[] {
    const seen = new Map<string, number>();
    const out: GeoJSON.Feature[] = [];
    for (const f of stretches?.features ?? []) {
      const option = f.properties.option_id;
      const index = seen.get(option) ?? 0;
      seen.set(option, index + 1);
      if (shown != null && option !== shown) continue;
      const picked = selectedStretch?.option === option && selectedStretch.index === index;
      out.push(feature(f.geometry as GeoJSON.Geometry, { option, index, kind: f.properties.kind, picked }));
    }
    return out;
  }

  const fc = (features: GeoJSON.Feature[]): GeoJSON.FeatureCollection => ({ type: "FeatureCollection", features });

  function draw() {
    if (!map || !ready) return;
    const s = sources(geometry, selectedId);
    (map.getSource("polygon") as maplibregl.GeoJSONSource).setData(fc(s.polygon));
    (map.getSource("banks") as maplibregl.GeoJSONSource).setData(fc(s.bank));
    (map.getSource("centre") as maplibregl.GeoJSONSource).setData(fc(s.centre));
    (map.getSource("options") as maplibregl.GeoJSONSource).setData(fc(s.options));
    (map.getSource("weir-step-line") as maplibregl.GeoJSONSource).setData(fc(geometry?.weir_step_line ? [feature(geometry.weir_step_line as GeoJSON.Geometry)] : []));
    (map.getSource("bends") as maplibregl.GeoJSONSource).setData(fc(s.bends));
    (map.getSource("ticks") as maplibregl.GeoJSONSource).setData(fc(s.ticks));
    const st = stretchFeatures(selectedId);
    (map.getSource("stretches") as maplibregl.GeoJSONSource).setData(fc(st));
    drawn = selectedId;
    const picked = st.find((f) => f.properties?.picked);
    drawnStretch = picked ? `${picked.properties!.option}:${picked.properties!.index}` : "";
    // Chainage labels are HTML markers: the map needs no glyph server, so it works offline too.
    labels.forEach((m) => m.remove());
    labels = [];
    const shown = geometry?.options.find((o) => o.id === selectedId) ?? geometry?.options[0];
    // A tight bend is a disc with a cross: a shape as well as a colour. Also HTML, so it needs no glyphs.
    bendMarkers.forEach((m) => m.remove());
    bendMarkers = [];
    for (const o of geometry?.options ?? []) {
      for (const b of o.tight_bends) {
        const el = document.createElement("span");
        el.className = "bend-marker";
        el.textContent = "✕";
        el.title = `Radius ${Math.round(b.radius_m)} m`;
        bendMarkers.push(new maplibregl.Marker({ element: el }).setLngLat(b.position).addTo(map));
      }
    }
    for (const t of shown?.ticks ?? []) {
      const el = document.createElement("span");
      el.className = "tick-label";
      el.textContent = t.label;
      labels.push(new maplibregl.Marker({ element: el, offset: [0, -10] }).setLngLat(t.position).addTo(map));
    }
    // The ticks are applied to the new markers; a tick alone never redraws the geometry.
    untrack(applyLayers);
  }

  /** Move the station marker, or take it off the map. */
  function placeStation() {
    if (!map || !ready) return;
    if (!stationPosition) {
      stationMarker?.remove();
      stationMarker = undefined;
      return;
    }
    if (!stationMarker) {
      const el = document.createElement("div");
      el.className = "station-marker";
      el.dataset.testid = "station-marker";
      stationMarker = new maplibregl.Marker({ element: el }).setLngLat(stationPosition).addTo(map);
    } else {
      stationMarker.setLngLat(stationPosition);
    }
    stationMarker.getElement().dataset.position = stationPosition.map((v) => v.toFixed(6)).join(",");
  }

  /** The raster source for a layer. The attribution is drawn by the page (below), never by the map. */
  function rasterSource(l: ImageryLayer): maplibregl.RasterSourceSpecification {
    return { type: "raster", tiles: [l.tiles], tileSize: l.tileSize, maxzoom: l.maxzoom };
  }
  /** The imagery layer: drawn only from its own first zoom level in, when it has one. */
  function rasterLayer(l: ImageryLayer): maplibregl.RasterLayerSpecification {
    return { id: "basemap", type: "raster", source: "basemap", ...(l.minzoom ? { minzoom: l.minzoom } : {}) };
  }
  /** The open tiles under imagery that has a first zoom level: what shows further out, and while tiles load. */
  const underSource = (tiles: string): maplibregl.RasterSourceSpecification => ({ type: "raster", tiles: [tiles], tileSize: 256, maxzoom: 14 });
  const UNDER_LAYER: maplibregl.RasterLayerSpecification = { id: "under", type: "raster", source: "under" };

  // Counters for the tiles of the imagery now shown; a change of source starts them again.
  let failed = 0;
  let loaded = 0;
  let loadingTiles = $state(false);
  let zoomNow = $state(2);
  let drawnTiles = "";
  /** Put another imagery source under everything else. */
  function swapImagery() {
    if (!map || !ready || imagery.tiles === drawnTiles) return;
    drawnTiles = imagery.tiles;
    failed = 0;
    loaded = 0;
    offline = false;
    map.removeLayer("basemap");
    map.removeSource("basemap");
    if (map.getLayer("under")) {
      map.removeLayer("under");
      map.removeSource("under");
    }
    if (imagery.under) {
      map.addSource("under", underSource(imagery.under));
      map.addLayer(UNDER_LAYER, "hillshade");
    }
    map.addSource("basemap", rasterSource(imagery));
    map.addLayer(rasterLayer(imagery), "hillshade");
    shade();
  }

  let shownShade: string | null = null;
  /** Lay the hillshade under the vector layers, and show it only while the imagery is offline. */
  function shade() {
    if (!map || !ready) return;
    const src = map.getSource("hillshade") as maplibregl.ImageSource;
    if (hillshade && hillshade.url !== shownShade) {
      shownShade = hillshade.url;
      src.updateImage({ url: hillshade.url, coordinates: hillshade.corners });
    }
    // With Imagery unticked nothing is drawn under the design: no tiles, no hillshade.
    const on = ticks.imagery;
    map.setLayoutProperty("hillshade", "visibility", on && offline && hillshade ? "visible" : "none");
    map.setLayoutProperty("basemap", "visibility", on && !offline ? "visible" : "none");
    if (map.getLayer("under")) map.setLayoutProperty("under", "visibility", on ? "visible" : "none");
  }

  /** Move the map to the picked stretch: the box around its line, with room around it. */
  let fittedStretch = "";
  function fitStretch() {
    if (!map || !ready) return;
    const key = selectedStretch ? `${selectedStretch.option}:${selectedStretch.index}` : "";
    if (key === fittedStretch) return;
    fittedStretch = key;
    const f = stretchFeatures(selectedStretch?.option ?? null).find((x) => x.properties?.picked);
    const pts = (f?.geometry as GeoJSON.LineString | undefined)?.coordinates ?? [];
    if (!pts.length) return;
    const lons = pts.map((p) => p[0]);
    const lats = pts.map((p) => p[1]);
    map.fitBounds([[Math.min(...lons), Math.min(...lats)], [Math.max(...lons), Math.max(...lats)]], { padding: 80, maxZoom: 16, animate: false });
  }

  /** The padding of a fit: `edge` pixels round it, and the part of the map the steps panel (on the left)
   * and the results panel (at the bottom) cover, so what is fitted shows beside them. */
  function room(edge: number) {
    const css = getComputedStyle(host);
    const below = parseFloat(css.getPropertyValue("--results-inset")) || 0;
    const side = parseFloat(css.getPropertyValue("--steps-inset")) || 0;
    return { top: edge, right: edge, bottom: Math.min(below, host.clientHeight * 0.6) + edge, left: Math.min(side, host.clientWidth * 0.5) + edge };
  }

  /** Fly to the place of the row picked in the results panel, and mark it. Once a flight ends, the map says
   * which place it shows (`data-focus`). */
  let flownTo: object | null = null;
  let focusShown = $state("");
  function flyToFocus() {
    if (!map || !ready || !focus || focus === flownTo) return;
    flownTo = focus;
    const f = focus;
    const pts = f.line.filter((p) => Number.isFinite(p[0]) && Number.isFinite(p[1]));
    (map.getSource("focus") as maplibregl.GeoJSONSource).setData(fc(pts.length > 1 ? [feature({ type: "LineString", coordinates: pts })] : pts.length ? [feature({ type: "Point", coordinates: pts[0] })] : []));
    if (!pts.length) return;
    focusShown = "";
    const lons = pts.map((p) => p[0]);
    const lats = pts.map((p) => p[1]);
    // A flight that does not move the map ends at once: say so then too.
    const shown = () => focus === f && (focusShown = f.key);
    map.once("moveend", shown);
    setTimeout(shown, 1500);
    map.fitBounds([[Math.min(...lons), Math.min(...lats)], [Math.max(...lons), Math.max(...lats)]], { padding: room(60), maxZoom: 16, duration: 700 });
  }

  let fitted: string | null = null;
  function fit() {
    if (!map || !geometry?.bbox) return;
    const key = geometry.bbox.join(",");
    if (key === fitted) return;
    fitted = key;
    const [w, s, e, n] = geometry.bbox;
    map.fitBounds([[w, s], [e, n]], { padding: room(40), animate: false });
  }

  /** Frame the whole study at the tilt and bearing the map has (spec 0027). */
  function fitStudy() {
    if (map) fitLine(map, studyLine(geometry, selectedId), room(40));
  }
  /** The "?" list of the 3D view's keys is open. */
  let keysOpen = $state(false);
  let offOrbit: (() => void) | undefined;

  onMount(() => {
    drawnTiles = imagery.tiles;
    try {
      map = new maplibregl.Map({
        container: host,
        attributionControl: false,
        style: {
          version: 8,
          sources: {
            ...(imagery.under ? { under: underSource(imagery.under) } : {}),
            basemap: rasterSource(imagery),
          },
          layers: [...(imagery.under ? [UNDER_LAYER] : []), rasterLayer(imagery)],
        },
        center: [0, 5],
        zoom: 2,
        maxPitch: 80,
      });
    } catch (e) {
      failure = `The map could not start: ${e instanceof Error ? e.message : e}`;
      return;
    }
    // The compass shows the bearing and the tilt; a click on it turns the map north up again.
    map.addControl(new maplibregl.NavigationControl({ showCompass: true, visualizePitch: true }), "top-right");
    map.addControl(new maplibregl.ScaleControl({ unit: "metric" }), "bottom-left");
    offOrbit = orbitControls(map, () => terrainOn, fitStudy);
    map.on("click", (e) => {
      // A click on a weir or a lock opens its card; a click on the pool water reads the water there.
      const blocks = ["structures-3d", "structures-weir", "structures-lock", "structures-chamber"].filter((id) => map!.getLayer(id));
      const hit = ticks.structures && blocks.length ? map!.queryRenderedFeatures(e.point, { layers: blocks }) : [];
      if (hit.length) selectedWeir = Number(hit[0].properties.weir);
      readWater(e.lngLat.lng, e.lngLat.lat);
      readCut(e.lngLat.lng, e.lngLat.lat);
      onPick?.(e.lngLat.lng, e.lngLat.lat);
    });
    map.on("idle", raiseBlocks);
    map.on("idle", drawVessel);
    map.on("styleimagemissing", (e) => levelPicture(e.id));
    map.on("load", () => {
      const m = map!;
      // A placeholder picture until the hillshade arrives; `setCoordinates` and `updateImage` replace it.
      m.addSource("hillshade", { type: "image", url: BLANK, coordinates: [[0, 1], [1, 1], [1, 0], [0, 0]] });
      for (const id of ["polygon", "banks", "centre", "weir-step-line", "options", "bends", "ticks", "stretches", "focus", "channel-bed", "channel-lines", "cut-daylight", "pool-reaches", "structures", "structures-link", "structures-3d", "vessel", "vessel-band", "vessel-rule", "vessel-3d"]) m.addSource(id, { type: "geojson", data: empty });
      m.addLayer({ id: "hillshade", type: "raster", source: "hillshade", paint: { "raster-fade-duration": 0 }, layout: { visibility: "none" } });
      // Colours are read from the tokens. On imagery the same cream and plate ink serve both themes.
      // The legend draws its symbols with the same colours (spec 0032).
      const cream = token("cream");
      const ink = token("plate-ink");
      drawnColours = { cream, ink, river: token("river"), fail: token("fail"), casing: token("opt-casing") };
      m.addLayer({ id: "polygon", type: "fill", source: "polygon", paint: { "fill-color": token("river"), "fill-opacity": 0.18 } });
      // The polygon's edge: a pale line over a dark casing, so it reads on bright and on dark imagery alike.
      m.addLayer({ id: "polygon-casing", type: "line", source: "polygon", paint: { "line-color": ink, "line-width": 3, "line-opacity": 0.65 } });
      m.addLayer({ id: "polygon-outline", type: "line", source: "polygon", paint: { "line-color": token("river"), "line-width": 1.25 } });
      m.addLayer({ id: "banks", type: "line", source: "banks", paint: { "line-color": cream, "line-width": 1.5 } });
      m.addLayer({ id: "centre", type: "line", source: "centre", paint: { "line-color": cream, "line-width": 1, "line-dasharray": [3, 3] } });
      // The channel (MAP-5), under the design line: the bed as a pale band between its two edges, and the
      // edges at the water surface as thin lines. Pale on a dark casing, like the river polygon's edge.
      m.addLayer({ id: "channel-bed", type: "fill", source: "channel-bed", paint: { "fill-color": cream, "fill-opacity": 0.4 } });
      m.addLayer({ id: "channel-bed-casing", type: "line", source: "channel-lines", filter: ["==", ["get", "kind"], "bed"], paint: { "line-color": ink, "line-width": 3, "line-opacity": 0.6 } });
      m.addLayer({ id: "channel-bed-edges", type: "line", source: "channel-lines", filter: ["==", ["get", "kind"], "bed"], paint: { "line-color": cream, "line-width": 1.5 } });
      m.addLayer({ id: "channel-water", type: "line", source: "channel-lines", filter: ["==", ["get", "kind"], "water"], paint: { "line-color": WATER_EDGE, "line-width": 1 } });
      // The vessel's swept path (spec 0024), over the channel bed: a light tint, red where it leaves the
      // bottom. Beside it, dashed, the width the Rules give at the line's local radius.
      m.addLayer({ id: "vessel-band", type: "fill", source: "vessel-band", paint: { "fill-color": ["case", ["get", "outside"], SWEPT_OUT, SWEPT], "fill-opacity": ["case", ["get", "outside"], 0.75, 0.45] } });
      m.addLayer({ id: "vessel-rule", type: "line", source: "vessel-rule", paint: { "line-color": RULE_WIDTH, "line-width": 1.5, "line-dasharray": [3, 2] } });
      // The daylight lines of the cut: where the cut slopes meet the ground. Dashed, so they are not read as a bank.
      m.addLayer({ id: "cut-daylight-casing", type: "line", source: "cut-daylight", paint: { "line-color": ink, "line-width": 3, "line-opacity": 0.6 } });
      m.addLayer({ id: "cut-daylight", type: "line", source: "cut-daylight", paint: { "line-color": DAYLIGHT, "line-width": 1.5, "line-dasharray": [3, 2] } });
      // Each pool's reach: a wide pale band under the design line, of two blues in turn, so that the place
      // where one pool ends and the next begins shows.
      m.addLayer({ id: "pool-reaches", type: "line", source: "pool-reaches", layout: { "line-cap": "butt" }, paint: { "line-color": ["case", ["get", "odd"], token("river"), cream], "line-width": 14, "line-opacity": 0.45 } });
      // The deep line over a cream casing keeps each option readable on any imagery. The design line is the heaviest line.
      // Step 4's line beside step 4b's refined line (spec 0034): thin and dashed, under the design line.
      m.addLayer({ id: "weir-step-line", type: "line", source: "weir-step-line", layout: { visibility: "none" }, paint: { "line-color": ink, "line-width": 1.5, "line-dasharray": [3, 2] } });
      m.addLayer({ id: "options-casing", type: "line", source: "options", paint: { "line-color": token("opt-casing"), "line-width": ["case", ["get", "selected"], 8, 6] } });
      m.addLayer({ id: "options", type: "line", source: "options", paint: { "line-color": ["get", "colour"], "line-width": 4, "line-opacity": ["case", ["get", "dim"], 0.55, 1] } });
      // Constraint stretches: a dashed red band under the ticks, heavier and solid-cased when picked in the table.
      const fail = token("fail");
      m.addLayer({ id: "stretches-casing", type: "line", source: "stretches", filter: ["==", ["get", "picked"], true], paint: { "line-color": cream, "line-width": 12 } });
      m.addLayer({ id: "stretches", type: "line", source: "stretches", paint: { "line-color": fail, "line-width": ["case", ["get", "picked"], 7, 4], "line-dasharray": [2, 1] } });
      // The place of a row picked in the results panel: a wide pale band with a dark edge, and its two ends.
      m.addLayer({ id: "focus-casing", type: "line", source: "focus", layout: { "line-cap": "round" }, paint: { "line-color": ink, "line-width": 14, "line-opacity": 0.5 } });
      m.addLayer({ id: "focus", type: "line", source: "focus", layout: { "line-cap": "round" }, paint: { "line-color": cream, "line-width": 8, "line-opacity": 0.8 } });
      m.addLayer({ id: "ticks", type: "circle", source: "ticks", paint: { "circle-radius": 3, "circle-color": cream, "circle-stroke-color": ink, "circle-stroke-width": 1 } });
      // The design vessel's hull, to scale, over the design line; in 3D a box on the water (see `drawVessel`).
      m.addLayer({ id: "vessel-fill", type: "fill", source: "vessel", paint: { "fill-color": cream, "fill-opacity": 0.9 } });
      m.addLayer({ id: "vessel-outline", type: "line", source: "vessel", paint: { "line-color": ink, "line-width": 1.5 } });
      // The weirs and locks (MAP-4), a placeholder model, not a design: the weir a pale bar across the river,
      // the lock two pale walls and two dark gates on the design line with water between. Flat on the 2D
      // map; in the 3D view the same shapes stand up as blocks (see `raiseBlocks`).
      const kind = (...kinds: string[]): maplibregl.FilterSpecification => ["in", ["get", "kind"], ["literal", kinds]];
      const river = token("river");
      m.addLayer({ id: "structures-chamber", type: "fill", source: "structures", filter: kind("lock_chamber"), paint: { "fill-color": river } });
      m.addLayer({ id: "structures-lock", type: "fill", source: "structures", filter: kind("lock_wall", "lock_gate"), paint: { "fill-color": ["match", ["get", "kind"], "lock_gate", ink, cream] } });
      m.addLayer({ id: "structures-weir", type: "fill", source: "structures", filter: kind("weir"), paint: { "fill-color": cream } });
      // A site that does not fit (spec 0050) is outlined in the warning colour; its card says why.
      m.addLayer({ id: "structures-outline", type: "line", source: "structures", paint: { "line-color": ["case", ["get", "warn"], token("warn"), ink], "line-width": ["case", ["get", "warn"], 3, 1] } });
      // At a cut-through, a thin dashed line joins the lock in the cut to its weir on the loop.
      m.addLayer({ id: "structures-link", type: "line", source: "structures-link", paint: { "line-color": ink, "line-width": 1, "line-dasharray": [2, 2] } });
      m.addLayer({ id: "structures-3d", type: "fill-extrusion", source: "structures-3d", layout: { visibility: "none" }, paint: { "fill-extrusion-color": ["match", ["get", "kind"], "lock_gate", ink, "lock_chamber", river, cream], "fill-extrusion-height": ["get", "height"], "fill-extrusion-base": 0, "fill-extrusion-opacity": 1 } });
      m.addLayer({ id: "vessel-3d", type: "fill-extrusion", source: "vessel-3d", layout: { visibility: "none" }, paint: { "fill-extrusion-color": cream, "fill-extrusion-base": ["get", "base"], "fill-extrusion-height": ["get", "top"], "fill-extrusion-opacity": 1 } });
      ready = true;
      featureMap = m;
      // A test reads the map's own state (terrain, pitch) through this; only a build in test mode has it.
      if (import.meta.env.MODE === "test") (window as unknown as { __owdMap: maplibregl.Map }).__owdMap = m;
      onReady?.(m);
    });
    // Offline: tiles keep failing and none has loaded. One success puts the imagery back.
    // Imagery of the user's own choosing that fails is handed back to the page, which falls back to the open one.
    map.on("error", (e) => {
      const sea = (e as { sourceId?: string }).sourceId;
      if (sea && SEA_LAYERS.includes(sea as MapLayerId)) {
        seaFailed[sea] = (seaFailed[sea] ?? 0) + 1;
        if (seaFailed[sea] >= 2 && !seaLoaded[sea]) seaOffline = { ...seaOffline, [sea]: true };
        return;
      }
      if ((e as { sourceId?: string }).sourceId !== "basemap") return;
      failed += 1;
      const status = (e as { error?: { status?: number } }).error?.status;
      if (imagery.source !== "open") {
        if (loaded === 0 && (failed >= 2 || status === 401 || status === 403)) onImageryFail?.(imagery.source);
        return;
      }
      if (failed >= 2 && loaded === 0) offline = true;
    });
    map.on("sourcedata", (e) => {
      if (SEA_LAYERS.includes(e.sourceId as MapLayerId) && "tile" in e && e.tile) {
        seaLoaded[e.sourceId] = (seaLoaded[e.sourceId] ?? 0) + 1;
        if (seaOffline[e.sourceId]) seaOffline = { ...seaOffline, [e.sourceId]: false };
        return;
      }
      if (e.sourceId !== "basemap" || !("tile" in e) || !e.tile) return;
      loaded += 1;
      offline = false;
    });
    // Say so while imagery tiles are on their way, and where the sharper imagery starts.
    map.on("dataloading", (e) => {
      const id = (e as { sourceId?: string }).sourceId;
      if (id === "basemap" || id === "under") loadingTiles = true;
    });
    map.on("idle", () => (loadingTiles = false));
    map.on("zoom", () => (zoomNow = map?.getZoom() ?? 0));
    // The legend lists what is drawn in the view: the view is read again whenever the map stops moving.
    const look = () => {
      const b = map?.getBounds();
      if (b) view = [b.getWest(), b.getSouth(), b.getEast(), b.getNorth()];
    };
    map.on("moveend", look);
    map.on("resize", look);
    map.on("load", look);
  });

  onDestroy(() => {
    offOrbit?.();
    map?.remove();
  });

  $effect(() => {
    void geometry;
    void selectedId;
    void stretches;
    void selectedStretch;
    void ready;
    draw();
    fit();
    fitStretch();
  });

  $effect(() => {
    void stationPosition;
    void ready;
    placeStation();
  });

  $effect(() => {
    void focus;
    void ready;
    untrack(flyToFocus);
  });

  $effect(() => {
    void imagery.tiles;
    void ready;
    swapImagery();
  });

  $effect(() => {
    void hillshade;
    void offline;
    void ready;
    shade();
  });

  $effect(() => {
    void ticks;
    void ready;
    applyLayers();
  });

  $effect(() => {
    void terrain;
    void prefs;
    void shownState;
    void ready;
    untrack(applyTerrain);
  });

  $effect(() => {
    void channel;
    void ready;
    untrack(drawChannel);
  });

  $effect(() => {
    void structures;
    void ready;
    untrack(drawStructures);
  });

  $effect(() => {
    void poolWater;
    void shownState;
    void terrain?.cut;
    void ready;
    untrack(applyPoolWater);
  });

  $effect(() => {
    void contourChoice;
    void ready;
    untrack(applyContours);
  });

  $effect(() => {
    void vessel;
    void ready;
    untrack(drawVessel);
  });

  /** From this zoom level in, a weir's mark has its words beside it and each pool its label. */
  const LABEL_ZOOM = 9;
  /** The deepest depth the pool water's colours tell apart, in metres. */
  const deepest = $derived(poolWater?.depth_stops[poolWater.depth_stops.length - 1]?.[0] ?? 0);
  const m1 = (v: number) => v.toFixed(1);
  /** The contour interval the map draws at this zoom level, in metres; null further out than any contour. */
  const contourNow = $derived(zoomNow < CONTOUR_MIN_ZOOM ? null : intervalAt(contourChoice, Math.floor(zoomNow)));

  // The legend (spec 0032): the layers ticked on that have something drawn in the view, each as the map draws it.
  /** The colours the map's own layers were given when it loaded: the legend draws with the same. */
  let drawnColours = $state<{ cream: string; ink: string; river: string; fail: string; casing: string } | null>(null);
  /** The terrain tint's colours, low to high ground. */
  let shadeColours = $state<[string, string, string] | null>(null);
  /** The part of the map in view, west, south, east and north. */
  let view = $state<Box | null>(null);
  /** The legend is open: remembered on this machine, never in the design. Open at first. */
  const LEGEND_KEY = "owd-map-legend";
  let legendOpen = $state((() => {
    try {
      return localStorage.getItem(LEGEND_KEY) !== "closed";
    } catch {
      return true;
    }
  })());
  function setLegendOpen(open: boolean) {
    legendOpen = open;
    try {
      if (open) localStorage.removeItem(LEGEND_KEY);
      else localStorage.setItem(LEGEND_KEY, "closed");
    } catch {
      /* storage is blocked: the choice lasts for the session */
    }
  }
  /** The entries the places, roads, buildings and settlements give: only those drawn in the view. */
  let featureLegend = $state<LegendEntry[]>([]);
  /** The boxes round what each layer of this panel draws, made again only when the drawing changes. */
  const boxes = $derived.by(() => {
    const st = stretchFeatures(selectedId);
    return {
      "river-polygon": boxOf(geometry?.river_polygon?.coordinates),
      centreline: boxOf(geometry?.centreline?.coordinates),
      "bank-lines": boxOf(geometry?.banks.map((b) => b.line.coordinates)),
      "design-line": boxOf(geometry?.options.map((o) => o.line.coordinates)),
      channel: joinBoxes([boxOf(channel?.geometry?.bed.polygons), boxOf([channel?.geometry?.water_surface?.left, channel?.geometry?.water_surface?.right])]),
      cut: boxOf([channel?.geometry?.daylight?.left, channel?.geometry?.daylight?.right]),
      "constraint-stretches": boxOf(st.map((f) => (f.geometry as GeoJSON.LineString).coordinates)),
      "station-marks": boxOf(geometry?.options.flatMap((o) => o.ticks.map((t) => t.position))),
      structures: structuresBox(structures),
      "pool-levels": boxOf(structures?.pools.map((p) => p.line)),
    } as Partial<Record<MapLayerId, Box | null>>;
  });
  /** The boxes round the design vessel and its swept path (spec 0024): apart, as they change while the vessel moves. */
  const vesselBoxes = $derived.by(() => {
    if (!vessel) return {};
    const v = vessel;
    const coords = (fs: GeoJSON.Feature[]) => fs.map((f) => (f.geometry as GeoJSON.Polygon | GeoJSON.LineString).coordinates);
    return { vessel: boxOf(coords([hullFeature(v.model, v.at)])), "swept-path": boxOf(coords([...bandFeatures(v.model, v.from, v.to), ...ruleFeatures(v.model, v.from, v.to)])) } as Partial<Record<MapLayerId, Box | null>>;
  });
  /** Which layers have something drawn in the view. */
  const drawnInView = $derived.by(() => {
    const v = view;
    const inView: Partial<Record<MapLayerId, boolean>> = {};
    if (!v) return inView;
    for (const [id, box] of Object.entries({ ...boxes, ...vesselBoxes })) inView[id as MapLayerId] = meets(box, v);
    const dem = terrain ? meets(terrain.bounds, v) : false;
    inView["pool-water"] = poolWaterDrawn === "on" && dem && !!poolWater;
    inView["terrain-shading"] = dem;
    inView.contours = dem && contourNow != null;
    // The sea layers (spec 0025) cover the world; listed while their server answers.
    for (const id of SEA_LAYERS) inView[id] = !seaOffline[id];
    for (const e of featureLegend) inView[e.layer] = true;
    return inView;
  });
  /** Every entry a layer of the map could show now; `legendList` keeps those ticked and drawn in view. */
  const allEntries = $derived.by((): LegendEntry[] => {
    const c = drawnColours;
    if (!c) return [];
    const out: LegendEntry[] = [];
    const chip = (key: string, layer: MapLayerId, name: string, symbol: LegendEntry["symbol"], warn = false) => out.push({ key, layer, name, symbol, warn });
    chip("river-polygon", "river-polygon", "River polygon", { kind: "fill", colour: c.river, opacity: 0.35, edge: c.river, edgeWidth: 1.5, mapLayer: "polygon" });
    chip("centreline", "centreline", "Centreline", { kind: "line", colour: c.cream, width: 1, dash: true, mapLayer: "centre" });
    chip("bank-lines", "bank-lines", "Bank line", { kind: "line", colour: c.cream, width: 1.5, mapLayer: "banks" });
    for (const [i, o] of (geometry?.options ?? []).entries()) {
      chip(`option-${o.id}`, "design-line", `${optionEntryName(o.name)}${o.radius_ok ? "" : ": radius fails"}`, { kind: "line", colour: optionColour(i, "map"), width: 4, casing: c.casing, casingWidth: 6, mapLayer: "options" }, !o.radius_ok);
    }
    if (geometry?.options.some((o) => o.tight_bends.length)) chip("tight-bend", "design-line", "Tight bend", { kind: "point", shape: "cross", fill: "var(--surface)", edge: "var(--ink)" });
    chip("channel", "channel", "Channel bed", { kind: "fill", colour: c.cream, opacity: 0.4, edge: c.cream, edgeWidth: 1.5, mapLayer: "channel-bed" });
    chip("channel-water", "channel", "Channel edge at the water surface", { kind: "line", colour: WATER_EDGE, width: 1, mapLayer: "channel-water" });
    chip("cut-daylight", "cut", "Daylight line: where the cut meets the ground", { kind: "line", colour: DAYLIGHT, width: 1.5, dash: true, casing: c.ink, casingWidth: 3, mapLayer: "cut-daylight" });
    if (cutDrawn === "on" && channel?.legend.length) {
      const rows = (["dredge", "dry"] as const).map((k) => ({ name: k === "dredge" ? "dredge, in the river" : "dry cut", colours: channel!.legend.map((x) => x[k]) }));
      chip("cut", "cut", "Depth of cut, m (click the cut to read a point)", { kind: "classes", rows, ends: [...channel.legend.map((x) => String(x.from_m)), "m"] });
    }
    chip("stretch", "constraint-stretches", "Constraint stretch", { kind: "line", colour: c.fail, width: 4, dash: true, mapLayer: "stretches" });
    chip("station-marks", "station-marks", "Station mark", { kind: "point", shape: "circle", fill: c.cream, edge: c.ink, mapLayer: "ticks" });
    chip("vessel", "vessel", "Design vessel, to scale", { kind: "fill", colour: c.cream, opacity: 0.9, edge: c.ink, edgeWidth: 1.5, mapLayer: "vessel-fill" });
    chip("swept-path", "swept-path", "Swept path", { kind: "fill", colour: SWEPT, opacity: 0.45, mapLayer: "vessel-band" });
    chip("swept-path-outside", "swept-path", "Swept path outside the channel bottom", { kind: "fill", colour: SWEPT_OUT, opacity: 0.75, mapLayer: "vessel-band" });
    chip("swept-path-rule", "swept-path", "Width the rules give at the line's radius", { kind: "line", colour: RULE_WIDTH, width: 1.5, dash: true, mapLayer: "vessel-rule" });
    chip("structures", "structures", `Weir: ${PLACEHOLDER_NOTE}`, { kind: "fill", colour: c.cream, edge: c.ink, mapLayer: "structures-weir" });
    // A site that holds no weir (spec 0029): a small hollow ring, as the map marks it.
    if (unusedSites(structures).length) chip("weir-site", "structures", "Weir site that holds no weir", { kind: "point", shape: "circle", fill: "none", edge: c.cream, edgeWidth: 2 });
    if (structures?.weirs.some((w) => w.parts.some((p) => p.kind.startsWith("lock")))) {
      chip("lock", "structures", "Lock: two walls, the chamber between, a dark gate at each end", { kind: "fill", colour: c.river, edge: c.ink, mapLayer: "structures-chamber" });
    }
    const check = stepsCheck(structures);
    chip("steps-check", "structures", `${check.text}${check.ok ? "" : ": a step has no weir"}`, { kind: "none" }, !check.ok);
    chip("pool-levels", "pool-levels", "Pool reach, with its water level in metres", { kind: "line", colour: c.river, width: 10, opacity: 0.45, mapLayer: "pool-reaches" });
    if (poolWater) {
      const stops = rampStops(poolWater.depth_stops.map(([d, col]) => [d, stopColour(col)]));
      chip("pool-water", "pool-water", "Pool water, by depth", { kind: "ramp", stops, from: "0 m", to: `${deepest} m and deeper` });
    }
    if (terrain && shadeColours) {
      const [low, mid, high] = shadeColours;
      if (ticks.imagery) chip("terrain-shading", "terrain-shading", "Terrain shading: the DEM's slopes in light and shadow", { kind: "ramp", stops: [[0, low], [1, high]], from: "shadow", to: "light" });
      else chip("terrain-shading", "terrain-shading", "Ground height, from the DEM", { kind: "ramp", stops: [[0, low], [0.5, mid], [1, high]], from: `${m1(terrain.min_m)} m`, to: `${m1(terrain.max_m)} m` });
    }
    if (contourNow) {
      chip("contours", "contours", `Contour, every ${contourNow} m`, { kind: "line", colour: c.cream, width: 0.7, casing: c.ink, casingWidth: 2, mapLayer: "contours" });
      chip("contours-index", "contours", `Index contour, every ${contourNow * 5} m, level in metres`, { kind: "line", colour: c.cream, width: 1.6, casing: c.ink, casingWidth: 3.2, mapLayer: "contours" });
    }
    out.push(...featureLegend);
    chip("sea-marks", "sea-marks", "Sea marks: buoys, beacons, lights and harbours, from OpenSeaMap", { kind: "none" });
    chip("sea-depth", "sea-depth", "Sea-bed depth below sea level, from GEBCO", { kind: "classes", rows: [{ name: "", colours: SEA_DEPTH_CLASSES.map(([, c]) => c) }], ends: [...SEA_DEPTH_CLASSES.map(([d]) => String(d)), "m"] });
    return out;
  });
  /** The legend as shown: a layer the design lacks is never listed. */
  const legend = $derived(legendList(allEntries, ticks, Object.fromEntries(MAP_LAYERS.map((l) => [l.id, present[l.id] && !!drawnInView[l.id]]))));
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && (layersOpen = false)} />

<div class="map" class:far={zoomNow < LABEL_ZOOM} data-testid="plan-map" data-structures={structuresDrawn} data-pool-water={poolWaterDrawn} data-water-terrain={waterTerrain} data-layers-off={MAP_LAYERS.filter((l) => !ticks[l.id] && !STARTS_OFF.includes(l.id)).map((l) => l.id).join(" ")} data-terrain={terrainDrawn} data-terrain-state={stateDrawn} data-channel={channelDrawn} data-cut={cutDrawn} data-terrain-shading={ticks["terrain-shading"] && terrain ? "shown" : "hidden"} data-contours={contoursDrawn} data-contour-interval={shows("contours") ? (contourNow ?? "") : ""} data-hillshade={ticks.imagery && offline && hillshade ? "shown" : "hidden"} data-selected={drawn ?? ""} data-stretch={drawnStretch} data-focus={focusShown} data-vessel={vesselDrawn}>
  <div class="canvas" bind:this={host}></div>
  {#if failure}
    <p class="failure" role="alert" data-testid="map-failure">{failure}</p>
  {/if}
  {#if legendOpen}
    <MapLegend entries={legend} onClose={() => setLegendOpen(false)} />
  {/if}
  <div class="layers">
    <div class="map-buttons">
      {#if terrain && (terrainOn || shows("terrain-shading") || shows("contours"))}
        <div class="terrain-state" role="group" aria-label="Ground shown" data-testid="terrain-state" data-state={shownState}>
          {#each TERRAIN_STATES as st}
            <button class="state-button" class:on={shownState === st.id} data-testid="terrain-state-{st.id}" aria-pressed={shownState === st.id} disabled={st.id === "after" && !hasCut} title={st.id === "after" && !hasCut ? "After: run the volumes first, with the DEM loaded" : st.title} onclick={() => setTerrainState(st.id)}>{st.label}</button>
          {/each}
          <button
            class="state-button compare"
            data-testid="terrain-compare"
            disabled={!hasCut}
            aria-pressed={peek}
            title={hasCut ? "Compare: hold to see the other ground, let go to come back" : "Compare: run the volumes first, with the DEM loaded"}
            onpointerdown={() => (peek = true)}
            onpointerup={() => (peek = false)}
            onpointerleave={() => (peek = false)}
            onpointercancel={() => (peek = false)}
            onkeydown={(e) => (e.key === " " || e.key === "Enter") && (e.preventDefault(), (peek = true))}
            onkeyup={(e) => (e.key === " " || e.key === "Enter") && (peek = false)}
            onblur={() => (peek = false)}>Compare</button>
        </div>
      {/if}
      {#if terrainOn}
        <label class="exaggeration" title="Vertical exaggeration: how many times taller the ground is drawn">
          <span>Height</span>
          <select data-testid="terrain-exaggeration" aria-label="Vertical exaggeration" value={prefs.exaggeration} onchange={(e) => setPrefs({ ...prefs, exaggeration: Number(e.currentTarget.value) })}>
            {#each EXAGGERATIONS as x}<option value={x}>{x}×</option>{/each}
          </select>
        </label>
      {/if}
      <button class="layers-button three-d" class:on={terrainOn} data-testid="terrain-3d" aria-pressed={terrainOn} disabled={!terrain} title={terrain ? (terrainOn ? "3D: back to the flat map" : "3D: see the DEM as a surface. Right-drag or Ctrl-drag to turn and tilt about the point clicked") : (terrainNote ?? "3D: load a DEM first")} onclick={() => setPrefs({ ...prefs, on: !terrainOn })}>3D</button>
      <button class="layers-button" data-testid="layers-button" aria-label="Layers" title="Layers: show or hide what the map draws" aria-expanded={layersOpen} aria-controls="map-layers-list" onclick={() => (layersOpen = !layersOpen)}>
        <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"><path d="M10 3 2.5 7 10 11l7.5-4L10 3Z" /><path d="M2.5 10.5 10 14.5l7.5-4" /><path d="M2.5 14 10 18l7.5-4" /></svg>
      </button>
    </div>
    <button class="layers-button legend-button" class:on={legendOpen} data-testid="legend-button" aria-label="Legend" title="Legend: what each colour and line on the map means" aria-pressed={legendOpen} onclick={() => setLegendOpen(!legendOpen)}>
      <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.5"><rect x="3" y="4" width="4" height="3" /><path d="M9.5 5.5H17" /><path d="M3 10h4" stroke-dasharray="1.6 1" /><path d="M9.5 10H17" /><circle cx="5" cy="14.5" r="1.6" /><path d="M9.5 14.5H17" /></svg>
    </button>
    {#if terrainOn}
      <div class="map-buttons" role="group" aria-label="3D view">
        <button class="view-button" data-testid="view-reset" title="Reset view: north up, no tilt (N)" onclick={() => map && resetView(map)}>Reset view</button>
        <button class="view-button" data-testid="view-fit" title="Fit the study: the whole design line in view, at this tilt (Home)" onclick={fitStudy}>Fit the study</button>
        <button class="layers-button view-help" data-testid="view-keys" aria-label="The 3D view's keys" title="The 3D view's keys" aria-expanded={keysOpen} aria-controls="map-view-keys" onclick={() => (keysOpen = !keysOpen)}>?</button>
      </div>
      {#if keysOpen}
        <ul class="view-keys" id="map-view-keys" data-testid="view-keys-list" aria-label="The 3D view's keys, when the map has the keyboard">
          {#each VIEW_KEYS as [keys, does]}<li data-testid="view-key"><kbd>{keys}</kbd>: {does}</li>{/each}
        </ul>
      {/if}
    {/if}
    {#if layersOpen}
      <fieldset class="layers-list" id="map-layers-list" data-testid="layers-list">
        <legend>Layers</legend>
        {#each MAP_LAYERS as l}
          {@const under = parentOf(l.id)}
          <div class="layer-row" class:sub={!!under}>
            <label class:none={!present[l.id] || seaOffline[l.id]} data-testid="layer-row-{l.id}">
              <input type="checkbox" data-testid="layer-{l.id}" checked={ticks[l.id]} disabled={!present[l.id] || (!!under && !shows(under))} onchange={(e) => setTick(l.id, e.currentTarget.checked)} />
              <span>{l.label}</span>
              {#if !present[l.id]}<span class="none-note">{noneNote(l.id)}</span>{:else if seaOffline[l.id]}<span class="none-note" data-testid="layer-offline-{l.id}">{SEA_OFFLINE}</span>{/if}
            </label>
            {#if l.id === "pool-water" && shows("pool-water") && poolWater}
              <button class="land-button" data-testid="pool-land-button" aria-expanded={landOpen} title="The land each pool floods, in hectares" onclick={() => (landOpen = !landOpen)}>Land</button>
            {/if}
            {#if l.id === "contours" && shows("contours")}
              <select data-testid="contour-interval" aria-label="Contour interval" title="Contour interval. Auto picks it from the zoom level; zoomed far out, a chosen interval is drawn coarser so the map does not fill with lines" value={String(contourChoice)} onchange={(e) => setContourChoice(e.currentTarget.value === "auto" ? "auto" : (Number(e.currentTarget.value) as ContourChoice))}>
                <option value="auto">Auto</option>
                {#each INTERVALS as i}<option value={String(i)}>{i} m</option>{/each}
              </select>
            {/if}
          </div>
        {/each}
      </fieldset>
    {/if}
    {#if landOpen && shows("pool-water") && poolWater}
      <section class="land" data-testid="pool-land-table" aria-label="Land flooded by each pool">
        <header>
          <h3>Land flooded by each pool</h3>
          <button class="close" aria-label="Close" onclick={() => (landOpen = false)}>×</button>
        </header>
        <table>
          <thead>
            <tr><th>Pool</th><th>Level, m</th><th>Flooded, ha</th><th>Outside the river polygon, ha</th>{#if buildingsFlooded}<th data-testid="pool-land-buildings-head" title="Buildings the map's pool water covers at least {buildingsFlooded.min_depth_m} m deep, of those counted (confidence and area). The weir search's count can differ near a weir.">Buildings flooded</th>{/if}</tr>
          </thead>
          <tbody>
            {#each poolWater.pools as p}
              <tr data-testid="pool-land-row"><td>{p.number}</td><td>{m1(p.level_m)}</td><td>{m1(p.flooded_ha)}</td><td>{p.outside_river_ha == null ? "no polygon" : m1(p.outside_river_ha)}</td>{#if buildingsFlooded}<td data-testid="pool-land-buildings">{buildingsFlooded.pools.find((b) => b.number === p.number)?.counted ?? 0}</td>{/if}</tr>
            {/each}
          </tbody>
        </table>
        <p>Ground below each pool's level that is joined to the river, from the DEM. {poolWater.mask.factor > 1 ? `Whether ground is joined to the river is worked out on cells of ${Math.round(poolWater.mask.cell_m)} m.` : ""} A study figure, not a survey.</p>
      </section>
    {/if}
  </div>
  {#if cutRead && shows("cut")}
    <section class="cut-readout" data-testid="cut-readout" aria-label="The cut at the point clicked">
      <header>
        <strong>Cut at this point</strong>
        <button data-testid="cut-readout-close" aria-label="Close the cut read-out" onclick={() => (cutRead = null)}>×</button>
      </header>
      <dl>
        {#each readout(cutRead) as [name, value]}<dt>{name}</dt><dd>{value}</dd>{/each}
      </dl>
    </section>
  {/if}
  <MapFeatures map={featureMap} {ready} {features} ticks={{ buildings: ticks.buildings, places: ticks.places, settlements: ticks.settlements, roads: ticks.roads }} poolOn={shows("pool-water") && poolWaterDrawn === "on"} {poolWater} minDepth={features?.buildings?.min_depth_m ?? 0.3} bind:flooded={buildingsFlooded} {terrainOn} exaggeration={prefs.exaggeration} channelKey={channel?.key ?? ""} river={geometry?.river_polygon ?? null} {view} zoom={zoomNow} bind:legend={featureLegend} />
  <MapStructuresLayer map={featureMap} {ready} layer={structuresLayer} on={shows("structures-layer")} kinds={Object.fromEntries(SL_KINDS.map((k) => [k.kind, ticks[`structures-kind-${k.kind}`]]))} {terrainOn} exaggeration={prefs.exaggeration} focusKey={focus?.key ?? null} />
  {#if weirShown && structures}
    <StructureCard weir={weirShown} {structures} {poolWater} onClose={() => (selectedWeir = null)} />
  {/if}
  {#if shows("pool-water") && waterRead}
    <p class="water-read" role="status" data-testid="pool-water-readout">{waterReadout(waterRead)}<button class="close" aria-label="Close" onclick={() => (waterRead = null)}>×</button></p>
  {:else if shows("pool-water") && poolWaterNote}
    <p class="water-read" role="status" data-testid="pool-water-note">{poolWaterNote}</p>
  {/if}
  {#if offline}
    <p class="offline" role="status" data-testid="offline-note">
      Imagery offline{hillshade ? " — showing the DEM hillshade" : " — no DEM to show a hillshade from"}
    </p>
  {/if}
  {#if !offline && imagery.minzoom && zoomNow < imagery.minzoom}
    <p class="imagery-state" role="status" data-testid="imagery-zoom-note">Zoom in to see the sharper imagery</p>
  {:else if !offline && loadingTiles}
    <p class="imagery-state" role="status" data-testid="imagery-loading">Loading imagery…</p>
  {/if}
  <p class="attribution" data-testid="attribution" data-source={imagery.source}>{[imagery.attribution, ...seaAttributions(ticks)].join(" | ")}</p>
</div>

<style>
  .map { position: relative; width: 100%; height: 100%; min-height: 160px; background: var(--paper); }
  .canvas { position: absolute; inset: 0; }
  .attribution { position: absolute; right: 0; bottom: var(--results-inset, 0px); margin: 0; padding: 1px 6px; font-size: 10px; background: var(--surface); color: var(--ink-3); z-index: 2; max-width: 100%; }
  /* The steps panel (spec 0021) docked on the left sets --steps-inset: these notes sit beside it, not under it.
     The results panel (spec 0023) docked at the bottom sets --results-inset: the notes at the bottom sit above it. */
  .map :global(.maplibregl-ctrl-bottom-left), .map :global(.maplibregl-ctrl-bottom-right) { bottom: var(--results-inset, 0px); }
  .terrain-state { display: flex; align-items: stretch; background: var(--surface); border: var(--lw-thin) solid var(--ink); border-radius: var(--radius); }
  .state-button { padding: 0 var(--sp-2); font: 600 var(--fs-12) / 1 var(--font-ui); background: none; color: var(--ink); border: 0; border-right: var(--lw-thin) solid var(--rule); }
  .state-button:last-child { border-right: 0; }
  .state-button.on, .state-button.compare[aria-pressed="true"] { background: var(--ink); color: var(--surface); }
  .state-button:disabled { color: var(--ink-3); cursor: not-allowed; }
  .state-button.compare { font-weight: 400; touch-action: none; }
  /* At the top of the map, in the middle: clear of the legend's first place, the buttons and the floating panels. */
  .cut-readout { position: absolute; left: 50%; top: var(--sp-3); transform: translateX(-50%); z-index: 3; min-width: 250px; padding: var(--sp-2) var(--sp-3); font-size: var(--fs-12); color: var(--ink); background: var(--surface); border: var(--lw-thin) solid var(--ink); }
  .cut-readout header { display: flex; justify-content: space-between; align-items: center; gap: var(--sp-3); }
  .cut-readout header button { padding: 0 var(--sp-1); background: none; border: 0; color: var(--ink); font-size: var(--fs-12); cursor: pointer; }
  .cut-readout dl { margin: var(--sp-1) 0 0; display: grid; grid-template-columns: auto auto; gap: 2px var(--sp-3); }
  .cut-readout dt { color: var(--ink-3); }
  .cut-readout dd { margin: 0; text-align: right; font-variant-numeric: tabular-nums; }
  .land-button { padding: 0 var(--sp-2); font-size: var(--fs-12); background: var(--surface); color: var(--ink); border: var(--lw-thin) solid var(--rule-strong); border-radius: var(--radius); }
  .land { padding: var(--sp-2) var(--sp-3); font-size: var(--fs-12); color: var(--ink); background: var(--surface); border: var(--lw-thin) solid var(--ink); max-width: 330px; min-height: 0; overflow-y: auto; }
  .land header { display: flex; justify-content: space-between; align-items: center; gap: var(--sp-2); }
  .land h3 { margin: 0; font-size: var(--fs-12); font-weight: 600; }
  .land table { border-collapse: collapse; margin: var(--sp-1) 0; font-variant-numeric: tabular-nums; }
  .land th, .land td { padding: 1px var(--sp-2) 1px 0; text-align: right; vertical-align: bottom; }
  .land th { font-weight: 600; color: var(--ink-2); }
  .land p { margin: 0; color: var(--ink-2); }
  .close { width: 22px; height: 22px; padding: 0; line-height: 1; background: none; border: var(--lw-thin) solid var(--rule-strong); border-radius: var(--radius); color: var(--ink); }
  .water-read { position: absolute; left: 50%; bottom: calc(var(--results-inset, 0px) + 28px); transform: translateX(-50%); margin: 0; padding: 3px var(--sp-2); display: flex; gap: var(--sp-2); align-items: center; font-size: var(--fs-12); font-variant-numeric: tabular-nums; background: var(--surface); color: var(--ink); border: var(--lw-thin) solid var(--ink); z-index: 3; max-width: 90%; }
  :global(.weir-marker) { display: flex; gap: 4px; align-items: center; padding: 0; background: none; border: 0; cursor: pointer; font: 600 var(--fs-11) / 1 var(--font-ui); color: var(--cream); text-shadow: 0 0 3px var(--plate-ink), 0 0 3px var(--plate-ink); white-space: nowrap; }
  :global(.weir-mark) { display: grid; place-items: center; min-width: 20px; height: 20px; padding: 0 2px; box-sizing: border-box; background: var(--plate-ink); color: var(--cream); border: 2px solid var(--cream); box-shadow: 0 0 0 1px var(--plate-ink); text-shadow: none; }
  :global(.weir-marker.warn .weir-mark) { background: var(--warn-soft); color: var(--warn); border-color: var(--warn); }
  :global(.site-marker) { display: flex; gap: 3px; align-items: center; pointer-events: none; font: 600 var(--fs-11) / 1 var(--font-ui); color: var(--cream); text-shadow: 0 0 3px var(--plate-ink), 0 0 3px var(--plate-ink); white-space: nowrap; }
  :global(.site-ring) { width: 8px; height: 8px; border: 2px solid var(--cream); border-radius: 50%; box-shadow: 0 0 0 1px var(--plate-ink); }
  :global(.pool-label) { padding: 1px 4px; font: 600 var(--fs-11) / 1.2 var(--font-ui); color: var(--plate-ink); background: color-mix(in srgb, var(--cream) 85%, var(--river)); border: 1px solid var(--plate-ink); white-space: nowrap; pointer-events: none; }
  .far :global(.weir-text), .far :global(.pool-label) { display: none; }
  /* Under the map's zoom buttons and compass, the same size as they are. */
  .layers { position: absolute; top: 107px; right: 10px; z-index: 4; max-height: calc(100% - 107px - 24px); display: flex; flex-direction: column; align-items: flex-end; gap: var(--sp-1); }
  .layers-button { display: grid; place-items: center; width: 31px; height: 31px; padding: 0; background: var(--surface); color: var(--ink); border: var(--lw-thin) solid var(--ink); border-radius: var(--radius); }
  .map-buttons { display: flex; gap: var(--sp-1); align-items: stretch; }
  .legend-button.on { background: var(--ink); color: var(--surface); }
  .three-d { font: 600 var(--fs-12) / 1 var(--font-ui); }
  .three-d.on { background: var(--ink); color: var(--surface); }
  .three-d:disabled { color: var(--ink-3); border-color: var(--rule-strong); cursor: not-allowed; }
  .view-button { height: 31px; padding: 0 var(--sp-2); font: 600 var(--fs-12) / 1 var(--font-ui); background: var(--surface); color: var(--ink); border: var(--lw-thin) solid var(--ink); border-radius: var(--radius); }
  .view-help { font: 700 var(--fs-12) / 1 var(--font-ui); }
  .view-keys { margin: 0; padding: var(--sp-2) var(--sp-3); list-style: none; display: flex; flex-direction: column; gap: 3px; font-size: var(--fs-12); color: var(--ink); background: var(--surface); border: var(--lw-thin) solid var(--ink); }
  .view-keys kbd { font: 600 var(--fs-12) / 1.2 var(--font-ui); }
  .exaggeration { display: flex; gap: var(--sp-1); align-items: center; padding: 0 var(--sp-2); font-size: var(--fs-12); color: var(--ink); background: var(--surface); border: var(--lw-thin) solid var(--ink); border-radius: var(--radius); }
  .exaggeration select { font-size: var(--fs-12); }
  .layers-list { margin: 0; padding: var(--sp-2) var(--sp-3); display: flex; flex-direction: column; gap: 3px; font-size: var(--fs-12); color: var(--ink); background: var(--surface); border: var(--lw-thin) solid var(--ink); min-width: 190px; min-height: 0; overflow-y: auto; }
  .layers-list legend { padding: 0 var(--sp-1); font-weight: 600; }
  .layer-row { display: flex; gap: var(--sp-2); align-items: center; }
  .layer-row.sub { padding-left: 1.4em; }
  .layer-row select { font-size: var(--fs-12); }
  .layers-list label { flex: 1; display: flex; gap: var(--sp-2); align-items: center; white-space: nowrap; }
  .layers-list label.none { color: var(--ink-3); }
  .none-note { margin-left: auto; padding-left: var(--sp-3); font-style: italic; }
  .imagery-state { position: absolute; left: calc(var(--steps-inset, 0px) + var(--sp-2)); bottom: calc(var(--results-inset, 0px) + 28px); margin: 0; padding: 3px var(--sp-2); font-size: var(--fs-12); background: var(--surface, #fff); color: var(--ink, #222); border: var(--lw-thin) solid var(--rule-strong); border-radius: var(--radius); z-index: 2; }
  .offline { position: absolute; left: calc(var(--steps-inset, 0px) + var(--sp-2)); bottom: calc(var(--results-inset, 0px) + 28px); margin: 0; padding: 3px var(--sp-2); font-size: var(--fs-12); background: var(--warn-soft); color: var(--warn); border: var(--lw-thin) solid var(--rule-strong); border-radius: var(--radius); z-index: 2; }
  .failure { position: absolute; left: 50%; top: 40%; transform: translateX(-50%); margin: 0; padding: var(--sp-2) var(--sp-3); background: var(--surface); color: var(--ink); border: var(--lw-thin) solid var(--ink); z-index: 2; max-width: 80%; text-align: center; }
  .failure { color: var(--fail); }
  :global(.station-marker) { width: 16px; height: 16px; border-radius: 50%; background: var(--plate-ink); border: 3px solid var(--cream); box-shadow: 0 0 0 1px var(--plate-ink); pointer-events: none; }
  :global(.tick-label) { font-size: var(--fs-11); color: var(--cream); text-shadow: 0 0 3px var(--plate-ink), 0 0 3px var(--plate-ink); white-space: nowrap; }
  :global(.bend-marker) { display: grid; place-items: center; width: 22px; height: 22px; border-radius: 50%; background: var(--surface); border: 1.5px solid var(--ink); color: var(--fail); font: 700 14px / 1 var(--font-ui); pointer-events: none; }
  :global(.maplibregl-ctrl-group) { border-radius: var(--radius); background: var(--surface); border: var(--lw-thin) solid var(--ink); box-shadow: none; }
  :global(.maplibregl-ctrl-group button) { border-color: var(--rule); }
  /* The control icons are dark drawings: show them in ink on the dark theme. */
  :global(:root[data-theme="dark"] .maplibregl-ctrl-icon) { filter: invert(1); }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"]) .maplibregl-ctrl-icon) { filter: invert(1); }
  }
  :global(.maplibregl-ctrl-scale) { background: var(--surface); color: var(--ink); border-color: var(--ink); }
</style>
