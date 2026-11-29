<script lang="ts">
  // The structures layer on the map (spec 0030): bridges, quays, control structures, navigation aids,
  // transshipment points and others, from the one layer file the design names. Flat, each is its footprint
  // (from its model, else its dimensions) and its name. In 3D, a structure with a glTF model stands as that
  // model at true size; one without stands as a plain box from its dimensions. The models are drawn by a
  // small WebGL layer of this component: the map draws no glTF itself. Every structure is shown, not checked.
  import { onDestroy, untrack } from "svelte";
  import * as maplibregl from "maplibre-gl";
  import type * as GeoJSON from "geojson";
  import * as api from "./api";
  import { extrusionHeight } from "./structures";
  import { NOT_CHECKED, SL_KINDS, boxLevels, footprint, modelFootprint, modelSize, modelToMercator, multiply, readGltf, structureRows, type LayerStructure, type ModelMesh, type StructuresLayerInfo } from "./structuresLayer";

  let {
    map,
    ready,
    layer,
    on,
    kinds,
    terrainOn = false,
    exaggeration = 1,
    focusKey = null,
  }: {
    map: maplibregl.Map | undefined;
    ready: boolean;
    layer: StructuresLayerInfo | null | undefined;
    /** The Structures tick. */
    on: boolean;
    /** The tick of each kind. */
    kinds: Record<string, boolean>;
    /** The map is in 3D. */
    terrainOn?: boolean;
    exaggeration?: number;
    /** The row picked in the results panel: a structure's card opens for `structure:<id>`. */
    focusKey?: string | null;
  } = $props();

  const FILL = "#e9b949";
  const INK = "#2b2925";
  const MODEL_RGB = [0.91, 0.86, 0.74];
  const empty = { type: "FeatureCollection", features: [] } as unknown as GeoJSON.FeatureCollection;

  /** The models read, by their path in the layer: the mesh, or why it could not be read. */
  let meshes = $state.raw<Map<string, ModelMesh | string>>(new Map());
  let meshesKey = "";
  /** For a test: what is drawn. */
  let drawn = $state(0);
  let drawnKinds = $state("");
  let boxes = $state(0);
  let modelsShown = $state("");
  let modelsMissing = $state("");
  let el = $state<HTMLElement | undefined>();
  let selected = $state<string | null>(null);
  let labels: maplibregl.Marker[] = [];
  let added = false;
  /** What the 3D view was last raised for: a tile arriving that changes nothing redraws nothing. */
  let raisedKey = "";

  const structures = $derived(layer?.attached ? (layer.structures ?? []) : []);
  const visible = $derived(on ? structures.filter((s) => kinds[s.kind] !== false) : []);
  const meshOf = (s: LayerStructure): ModelMesh | null => {
    const m = s.model ? meshes.get(s.model.path) : undefined;
    return m && typeof m !== "string" ? m : null;
  };

  /** Read the models the layer names, once per layer file. */
  $effect(() => {
    const key = layer?.attached ? `${layer.sha256}` : "";
    if (key === meshesKey) return;
    meshesKey = key;
    if (!key) {
      meshes = new Map();
      return;
    }
    const wanted = [...new Set(untrack(() => structures).flatMap((s) => (s.model ? [s.model.path] : [])))];
    if (!wanted.length) {
      meshes = new Map();
      return;
    }
    api.structureModels().then(
      (got) => {
        if (meshesKey !== key) return;
        const next = new Map<string, ModelMesh | string>();
        for (const p of wanted) {
          const bytes = got[p];
          if (!bytes) next.set(p, "not found");
          else
            try {
              next.set(p, readGltf(bytes));
            } catch (e) {
              next.set(p, String(e));
            }
        }
        meshes = next;
      },
      () => {
        if (meshesKey === key) meshes = new Map(wanted.map((p) => [p, "not found"]));
      },
    );
  });

  // --- the models in 3D: a custom WebGL layer ------------------------------------------------------------
  type Gpu = { buffer: WebGLBuffer; count: number };
  let program: WebGLProgram | null = null;
  let gpu = new Map<ModelMesh, Gpu>();
  let frames = 0;
  /** What the model layer draws: each model with its place, set when the map or the layer changes. */
  let toDraw: { mesh: ModelMesh; s: LayerStructure }[] = [];

  function compile(gl: WebGL2RenderingContext) {
    const shader = (type: number, src: string) => {
      const sh = gl.createShader(type)!;
      gl.shaderSource(sh, src);
      gl.compileShader(sh);
      return sh;
    };
    const p = gl.createProgram()!;
    gl.attachShader(p, shader(gl.VERTEX_SHADER, `#version 300 es
      in vec3 a_pos; in vec3 a_normal; uniform mat4 u_matrix; out float v_shade;
      void main() { gl_Position = u_matrix * vec4(a_pos, 1.0); v_shade = 0.55 + 0.45 * max(dot(normalize(a_normal), normalize(vec3(0.4, 0.8, 0.45))), 0.0); }`));
    gl.attachShader(p, shader(gl.FRAGMENT_SHADER, `#version 300 es
      precision mediump float; in float v_shade; uniform vec3 u_colour; out vec4 colour;
      void main() { colour = vec4(u_colour * v_shade, 1.0); }`));
    gl.linkProgram(p);
    program = p;
  }

  /** The triangles with a flat normal at each corner, for the GPU. */
  function upload(gl: WebGL2RenderingContext, mesh: ModelMesh): Gpu {
    const p = mesh.positions;
    const out = new Float32Array((p.length / 3) * 6);
    for (let t = 0; t < p.length; t += 9) {
      const [ax, ay, az, bx, by, bz, cx, cy, cz] = p.subarray(t, t + 9);
      const [ux, uy, uz, vx, vy, vz] = [bx - ax, by - ay, bz - az, cx - ax, cy - ay, cz - az];
      const n = [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
      for (let k = 0; k < 3; k++) out.set([p[t + k * 3], p[t + k * 3 + 1], p[t + k * 3 + 2], n[0], n[1], n[2]], ((t / 3 + k) * 6));
    }
    const buffer = gl.createBuffer()!;
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, out, gl.STATIC_DRAW);
    return { buffer, count: p.length / 3 };
  }

  const modelLayer: maplibregl.CustomLayerInterface = {
    id: "structures-layer-models",
    type: "custom",
    renderingMode: "3d",
    onAdd: (_m, gl) => compile(gl as WebGL2RenderingContext),
    render: (glAny, opts) => {
      const gl = glAny as WebGL2RenderingContext;
      const m = map;
      if (!m || !program || !toDraw.length) return;
      const main = (opts.defaultProjectionData?.mainMatrix ?? opts.modelViewProjectionMatrix) as unknown as ArrayLike<number>;
      gl.useProgram(program);
      gl.enable(gl.DEPTH_TEST);
      gl.depthFunc(gl.LEQUAL);
      gl.disable(gl.BLEND);
      const aPos = gl.getAttribLocation(program, "a_pos");
      const aNormal = gl.getAttribLocation(program, "a_normal");
      const uMatrix = gl.getUniformLocation(program, "u_matrix");
      gl.uniform3fv(gl.getUniformLocation(program, "u_colour"), MODEL_RGB);
      for (const { mesh, s } of toDraw) {
        const model = s.model!;
        let g = gpu.get(mesh);
        if (!g) gpu.set(mesh, (g = upload(gl, mesh)));
        const ground = model.base_m != null ? model.base_m * exaggeration : (m.queryTerrainElevation(model.lon_lat) ?? 0);
        const o = maplibregl.MercatorCoordinate.fromLngLat(model.lon_lat, ground);
        const local = modelToMercator([o.x, o.y, o.z], o.meterInMercatorCoordinateUnits(), model.heading_deg, model.scale);
        gl.uniformMatrix4fv(uMatrix, false, new Float32Array(multiply(Array.from(main), local)));
        gl.bindBuffer(gl.ARRAY_BUFFER, g.buffer);
        gl.enableVertexAttribArray(aPos);
        gl.vertexAttribPointer(aPos, 3, gl.FLOAT, false, 24, 0);
        gl.enableVertexAttribArray(aNormal);
        gl.vertexAttribPointer(aNormal, 3, gl.FLOAT, false, 24, 12);
        gl.drawArrays(gl.TRIANGLES, 0, g.count);
      }
      frames++;
      if (el) el.dataset.modelFrames = String(frames);
    },
    onRemove: () => {
      gpu = new Map();
      program = null;
    },
  };

  function addLayers(m: maplibregl.Map) {
    if (added) return;
    added = true;
    m.addSource("structures-layer", { type: "geojson", data: empty });
    m.addSource("structures-layer-3d", { type: "geojson", data: empty });
    m.addLayer({ id: "structures-layer-fill", type: "fill", source: "structures-layer", paint: { "fill-color": FILL, "fill-opacity": 0.55 } });
    m.addLayer({ id: "structures-layer-outline", type: "line", source: "structures-layer", paint: { "line-color": INK, "line-width": 1.5 } });
    m.addLayer({ id: "structures-layer-3d", type: "fill-extrusion", source: "structures-layer-3d", paint: { "fill-extrusion-color": FILL, "fill-extrusion-height": ["get", "height"], "fill-extrusion-base": ["get", "base"], "fill-extrusion-opacity": 1 } });
    m.addLayer(modelLayer);
    m.on("click", "structures-layer-fill", (e) => {
      const id = e.features?.[0]?.properties?.id;
      if (typeof id === "string") selected = id;
    });
    m.on("idle", raise);
  }

  /** The footprint of a structure as drawn: from its model when it is read, else from its dimensions. */
  const rings = (s: LayerStructure) => {
    const mesh = meshOf(s);
    return mesh && s.model ? [modelFootprint(s.model, mesh)] : footprint(s);
  };

  function draw() {
    const m = map;
    if (!m || !ready) return;
    addLayers(m);
    const feats = visible.flatMap((s) => rings(s).map((ring) => ({ type: "Feature", geometry: { type: "Polygon", coordinates: [ring] }, properties: { id: s.id, kind: s.kind } })));
    (m.getSource("structures-layer") as maplibregl.GeoJSONSource).setData({ type: "FeatureCollection", features: feats } as unknown as GeoJSON.FeatureCollection);
    for (const l of labels) l.remove();
    labels = visible.map((s) => {
      const div = document.createElement("div");
      div.className = "structure-label";
      div.dataset.testid = "structure-label";
      div.dataset.kind = s.kind;
      div.textContent = s.name;
      div.style.cssText = `font: 600 11px/1.2 system-ui, sans-serif; color: ${INK}; background: rgba(242, 232, 207, 0.9); padding: 1px 4px; border: 1px solid ${INK}; white-space: nowrap; pointer-events: none;`;
      return new maplibregl.Marker({ element: div, anchor: "bottom", offset: [0, -6] }).setLngLat(s.lon_lat).addTo(m);
    });
    drawn = visible.length;
    drawnKinds = SL_KINDS.map((k) => k.kind).filter((k) => visible.some((s) => s.kind === k)).join(" ");
    modelsMissing = structures.flatMap((s) => (s.model && typeof meshes.get(s.model.path) === "string" ? [`${s.id}: ${meshes.get(s.model.path)}`] : [])).join("; ");
    raise();
  }

  /** Stand the structures up in 3D: the models, and a box for each one without. */
  function raise() {
    const m = map;
    if (!m || !added) return;
    const three = terrainOn && !!m.getTerrain();
    const withModel = three ? visible.filter((s) => meshOf(s)) : [];
    toDraw = withModel.map((s) => ({ mesh: meshOf(s)!, s }));
    const plain = three ? visible.filter((s) => !meshOf(s)) : [];
    const solids = plain.flatMap((s) => {
      const { top_m, height_m } = boxLevels(s);
      return rings(s).map((ring) => {
        const mid = ring.slice(0, -1).reduce((a, p) => [a[0] + p[0] / (ring.length - 1), a[1] + p[1] / (ring.length - 1)], [0, 0]) as [number, number];
        const ground = m.queryTerrainElevation(mid) ?? 0;
        const top = top_m != null ? extrusionHeight(top_m, ground, exaggeration) : height_m * exaggeration;
        const base = top_m != null ? Math.max(top - height_m * exaggeration, 0) : 0;
        return { type: "Feature", geometry: { type: "Polygon", coordinates: [ring] }, properties: { id: s.id, height: Math.round(top * 20) / 20, base: Math.round(base * 20) / 20 } };
      });
    });
    const key = JSON.stringify([three, solids.map((f) => [f.properties.id, f.properties.height, f.properties.base, f.geometry.coordinates]), withModel.map((s) => [s.id, s.model, s.lon_lat])]);
    boxes = new Set(plain.map((s) => s.id)).size;
    modelsShown = withModel.map((s) => `${s.id}:${modelSize(meshOf(s)!, s.model!.scale).map((v) => v.toFixed(2)).join("x")}`).join(" ");
    if (key === raisedKey) return;
    raisedKey = key;
    (m.getSource("structures-layer-3d") as maplibregl.GeoJSONSource | undefined)?.setData({ type: "FeatureCollection", features: solids } as unknown as GeoJSON.FeatureCollection);
    if (m.getLayer("structures-layer-fill")) m.setPaintProperty("structures-layer-fill", "fill-opacity", three ? 0 : 0.55);
    m.triggerRepaint();
  }

  $effect(() => {
    void [visible, meshes, ready, map];
    untrack(draw);
  });
  $effect(() => {
    void [terrainOn, exaggeration];
    untrack(raise);
  });
  $effect(() => {
    if (focusKey?.startsWith("structure:")) selected = focusKey.slice("structure:".length);
  });
  onDestroy(() => {
    for (const l of labels) l.remove();
  });
  const card = $derived(selected ? structures.find((s) => s.id === selected) ?? null : null);
</script>

<div hidden bind:this={el} data-testid="map-structures-layer" data-drawn={drawn} data-kinds={drawnKinds} data-boxes={boxes} data-models={modelsShown} data-models-missing={modelsMissing} data-model-frames="0"></div>
{#if card}
  <section class="structure-card" data-testid="structure-card" aria-label="Structure: {card.name}">
    <header>
      <strong>{card.name}</strong>
      <button aria-label="Close" data-testid="structure-card-close" onclick={() => (selected = null)}>×</button>
    </header>
    <dl>
      {#each structureRows(card) as [k, v]}<dt>{k}</dt><dd>{v}</dd>{/each}
    </dl>
    <p class="note">From the structures layer. {NOT_CHECKED[0].toUpperCase() + NOT_CHECKED.slice(1)}: OWD draws it and checks nothing against it yet.</p>
  </section>
{/if}

<style>
  .structure-card { position: absolute; left: 10px; bottom: calc(var(--results-inset, 0px) + 34px); z-index: 5; max-width: 300px; background: var(--surface); color: var(--ink); border: var(--lw-thin) solid var(--ink); padding: var(--sp-2) var(--sp-3); font-size: var(--fs-12); }
  .structure-card header { display: flex; justify-content: space-between; gap: var(--sp-2); align-items: baseline; }
  .structure-card button { padding: 0 6px; }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 2px var(--sp-2); margin: var(--sp-1) 0 0; }
  dt { color: var(--ink-2); }
  dd { margin: 0; font-variant-numeric: tabular-nums; }
  .note { margin: var(--sp-1) 0 0; color: var(--ink-3); font-size: var(--fs-11); }
</style>
