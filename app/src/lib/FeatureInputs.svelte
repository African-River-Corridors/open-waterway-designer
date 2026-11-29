<script lang="ts">
  // The buildings, points of interest and settlements (BLD-1): files the design names by path and
  // hash, never copies. Each row says what is loaded, and has Load… and, when loaded, Remove. The
  // building filters (confidence, smallest area, distance from the cut) are set here.
  import * as api from "./api";
  import type { FeatureKey, InputRole, Snapshot } from "./api";
  import { SL_KINDS, newStructure, nextId, pickNext, type SlKind } from "./structuresLayer";

  let {
    snap,
    busy,
    dropTarget,
    onLoad,
    onAction,
  }: {
    snap: Snapshot | null;
    busy: boolean;
    dropTarget: InputRole | null;
    onLoad: (role: InputRole) => void;
    onAction: (action: () => Promise<Snapshot | null>) => void;
  } = $props();

  const ROWS: { key: FeatureKey; label: string; noun: string }[] = [
    { key: "buildings", label: "Buildings", noun: "buildings" },
    { key: "points_of_interest", label: "Places", noun: "places" },
    { key: "settlements", label: "Settlements", noun: "settlements" },
    { key: "roads", label: "Roads", noun: "roads" },
  ];
  const info = (k: FeatureKey) => snap?.feature_inputs?.[k];
  const value = (k: FeatureKey, noun: string) => {
    const i = info(k);
    if (!i) return "not loaded";
    if (!i.attached) return `missing: ${i.path}`;
    if (k === "buildings" && i.counted != null) return `${i.count.toLocaleString()} (${i.counted.toLocaleString()} counted)`;
    return `${i.count.toLocaleString()} ${noun}`;
  };
  let b = $derived(info("buildings"));
  let conf = $state("");
  let area = $state("");
  let near = $state("");
  $effect(() => {
    conf = b?.min_confidence != null ? String(b.min_confidence) : "";
    area = b?.min_area_m2 != null ? String(b.min_area_m2) : "";
    near = b?.near_cut_m != null ? String(b.near_cut_m) : "";
  });
  const num = (t: string) => (t.trim() === "" ? undefined : Number(t));

  // The structures layer (spec 0030): one file the design names by path and hash. A structure added here is
  // written to it, in the project's structures/ folder, and its glTF model is copied into models/.
  let layer = $derived(snap?.structures_layer ?? null);
  const layerValue = () => {
    if (!layer) return "not loaded";
    if (!layer.attached) return `missing: ${layer.path}`;
    return `${layer.count.toLocaleString()} structure${layer.count === 1 ? "" : "s"}`;
  };
  let adding = $state(false);
  let kind = $state<SlKind>("transshipment_point");
  let name = $state("");
  let status = $state<"existing" | "proposed">("proposed");
  let lon = $state("");
  let lat = $state("");
  let heading = $state("0");
  let level = $state("");
  let model = $state<File | null>(null);
  let picking = $state(false);
  function pick() {
    picking = true;
    pickNext(([x, y]) => {
      lon = x.toFixed(6);
      lat = y.toFixed(6);
      picking = false;
    });
  }
  function addOne() {
    const taken = (layer?.structures ?? []).map((s) => s.id);
    const f = newStructure({ id: nextId(kind, taken), name: name.trim() || SL_KINDS.find((k) => k.kind === kind)!.label.replace(/s$/, ""), kind, status, lon: Number(lon), lat: Number(lat), heading_deg: Number(heading) || 0, level_m: num(level) ?? null, date: new Date().toISOString().slice(0, 10) });
    const m = model;
    onAction(async () => {
      const next = await api.addStructure(f, m);
      adding = false;
      name = "";
      model = null;
      return next;
    });
  }
</script>

<table class="features" data-testid="feature-inputs">
  <tbody>
    {#each ROWS as r (r.key)}
      <tr class:drop={dropTarget === r.key} data-drop-role={r.key} class:missing={info(r.key) && !info(r.key)?.attached}>
        <th>{r.label}</th>
        <td data-testid="data-{r.key}" title={info(r.key)?.path}>{value(r.key, r.noun)}</td>
        <td class="act">
          <button disabled={busy} data-testid="load-{r.key}" onclick={() => onLoad(r.key)}>Load…</button>
          {#if info(r.key)}<button disabled={busy} data-testid="clear-{r.key}" title="Remove it from the design (the file stays where it is)" onclick={() => onAction(() => api.clearFeatures(r.key))}>×</button>{/if}
        </td>
      </tr>
    {/each}
    <tr class:drop={dropTarget === "structures_layer"} data-drop-role="structures_layer" class:missing={layer && !layer.attached}>
      <th title="Bridges, quays, control structures, navigation aids, transshipment points: shown on the map, not checked">Structures</th>
      <td data-testid="data-structures_layer" title={layer?.path}>{layerValue()}</td>
      <td class="act">
        <button disabled={busy} data-testid="load-structures_layer" onclick={() => onLoad("structures_layer")}>Load…</button>
        <button disabled={busy} data-testid="add-structure" title="Add a structure at a point: written to the structures layer in the project folder" onclick={() => (adding = !adding)}>Add…</button>
        {#if layer}<button disabled={busy} data-testid="clear-structures_layer" title="Remove it from the design (the file stays where it is)" onclick={() => onAction(() => api.clearStructuresLayer())}>×</button>{/if}
      </td>
    </tr>
  </tbody>
</table>
{#if adding}
  <form class="add" data-testid="structure-add" onsubmit={(e) => { e.preventDefault(); addOne(); }}>
    <label>Kind <select data-testid="structure-kind" bind:value={kind}>{#each SL_KINDS as k}<option value={k.kind}>{k.label.replace(/s$/, "")}</option>{/each}</select></label>
    <label>Name <input data-testid="structure-name" bind:value={name} /></label>
    <label>Status <select data-testid="structure-status" bind:value={status}><option value="existing">Existing</option><option value="proposed">Proposed</option></select></label>
    <label>Longitude <input data-testid="structure-lon" inputmode="decimal" bind:value={lon} /></label>
    <label>Latitude <input data-testid="structure-lat" inputmode="decimal" bind:value={lat} /></label>
    <button type="button" data-testid="structure-pick" onclick={pick}>{picking ? "Click the map…" : "Pick on the map"}</button>
    <label>Heading, ° from north <input data-testid="structure-heading" inputmode="decimal" bind:value={heading} /></label>
    <label>Level, m <input data-testid="structure-level" inputmode="decimal" bind:value={level} /></label>
    <label class="wide">glTF model (.glb or .gltf) <input type="file" accept=".glb,.gltf" data-testid="structure-model" onchange={(e) => (model = e.currentTarget.files?.[0] ?? null)} /></label>
    <button type="submit" disabled={busy || lon.trim() === "" || lat.trim() === ""} data-testid="structure-add-save">Add</button>
    <p class="hint">Written to the structures layer in the project folder; the model is copied into models/. Shown on the map, not checked.</p>
  </form>
{/if}
{#if b}
  <div class="filters" data-testid="building-filters">
    <label>Confidence at least <input aria-label="Building confidence threshold" inputmode="decimal" bind:value={conf} disabled={busy} data-testid="building-min-confidence" /></label>
    <label>Area at least, m² <input aria-label="Smallest building area" inputmode="decimal" bind:value={area} disabled={busy} data-testid="building-min-area" /></label>
    <label>Near the cut within, m <input aria-label="Near the cut distance" inputmode="decimal" bind:value={near} disabled={busy} data-testid="building-near-cut" /></label>
    <button disabled={busy} data-testid="set-building-filters" onclick={() => onAction(() => api.setBuildingFilters({ min_confidence: num(conf), min_area_m2: num(area), near_cut_m: num(near) }))}>Set</button>
    <p class="hint">A building below the confidence or the area is counted apart and never costed. {#if b.below_confidence != null}Now {b.below_confidence.toLocaleString()} below the confidence, {b.below_area?.toLocaleString()} below the area.{/if}</p>
  </div>
{/if}

<style>
  table { width: 100%; border-collapse: collapse; margin-top: var(--sp-2); }
  th { text-align: left; font-weight: 500; color: var(--ink); padding: var(--sp-1) 0; font-size: var(--fs-12); border-bottom: var(--lw-thin) solid var(--rule); }
  td { text-align: right; padding: var(--sp-1) 0; font-size: var(--fs-12); color: var(--ink-2); font-variant-numeric: tabular-nums; border-bottom: var(--lw-thin) solid var(--rule); }
  td.act { width: 1%; padding-left: var(--sp-2); white-space: nowrap; }
  tr.missing td { color: var(--warn); }
  button { padding: 2px 8px; }
  tr.drop { background: var(--accent-soft); outline: var(--lw-thick) dashed var(--ink); outline-offset: -2px; }
  .filters { display: flex; flex-wrap: wrap; gap: var(--sp-1) var(--sp-2); margin-top: var(--sp-1); align-items: flex-end; }
  .filters label { display: flex; flex-direction: column; gap: 2px; font-size: var(--fs-11); color: var(--ink-2); }
  .filters input { width: 5em; }
  .add { display: flex; flex-wrap: wrap; gap: var(--sp-1) var(--sp-2); margin-top: var(--sp-1); align-items: flex-end; }
  .add label { display: flex; flex-direction: column; gap: 2px; font-size: var(--fs-11); color: var(--ink-2); }
  .add input:not([type="file"]) { width: 7em; }
  .add .wide { flex-basis: 100%; }
  .hint { flex-basis: 100%; font-size: var(--fs-11); color: var(--ink-3); margin: 0; }
</style>
