<script lang="ts">
  import type { InputRole, Snapshot } from "./api";
  import { platform } from "./platform";
  import { bankValue, fileNameOf } from "./words";
  import FeatureInputs from "./FeatureInputs.svelte";

  let {
    snap,
    busy,
    dropTarget,
    onLoad,
    onFetch,
    onFeatureAction = () => {},
  }: {
    snap: Snapshot | null;
    busy: boolean;
    /** The row a dragged file is over, if any. */
    dropTarget: InputRole | null;
    onLoad: (role: InputRole) => void;
    onFetch: () => void;
    /** Run a file action on the buildings, places or settlements (BLD-1). */
    onFeatureAction?: (action: () => Promise<Snapshot | null>) => void;
  } = $props();

  let inputs = $derived(snap?.document.inputs);
  let crs = $derived(snap?.document.project.crs);
  // The CRSs the data came in, when they are not the project's own: the zone it was moved to.
  let moved = $derived(
    [...new Set(Object.values(snap?.document.project.source_crs ?? {}))].filter((c) => crs && c !== `EPSG:${crs.epsg}`),
  );

  const RIVER_ROWS: { role: InputRole; label: string }[] = [
    { role: "left_bank", label: "Left bank" },
    { role: "right_bank", label: "Right bank" },
    { role: "river_polygon", label: "River polygon" },
    { role: "centreline", label: "Centreline" },
  ];
  const DEM_ROW: { role: InputRole; label: string }[] = [{ role: "dem", label: "DEM" }];
  const value = (role: InputRole) => {
    if (role === "dem") return inputs?.dem ? fileNameOf(inputs.dem.path) : "not loaded";
    if (role === "river_polygon") return inputs?.river_polygon ? `${inputs.river_polygon.coordinates[0].length} positions` : "not loaded";
    if (role !== "left_bank" && role !== "right_bank" && role !== "centreline") return "";
    return bankValue(inputs?.[role], role !== "centreline" && !!inputs?.river_polygon);
  };
  /** The full path of a loaded DEM, for the tooltip. */
  const fullPath = (role: InputRole) => (role === "dem" ? (inputs?.dem?.path ?? undefined) : undefined);
</script>

<section aria-label="Data">
  <h3>Data</h3>
  <table>
    <tbody>
      <tr><th>Project CRS</th><td data-testid="project-crs" colspan="2">{crs ? crs.name : "none yet"}</td></tr>
      {#if moved.length}
        <tr><td colspan="3" class="moved" data-testid="moved-note">Data in {moved.join(", ")} was moved to {crs?.name}.</td></tr>
      {/if}
      {#each RIVER_ROWS as r}
        <tr class:drop={dropTarget === r.role} data-drop-role={r.role}>
          <th>{r.label}</th>
          <td data-testid="data-{r.role}" title={fullPath(r.role)}>{value(r.role)}</td>
          <td class="act"><button disabled={busy} data-testid="load-{r.role}" onclick={() => onLoad(r.role)}>Load…</button></td>
        </tr>
      {/each}
    </tbody>
  </table>

  <table class="dem">
    <tbody>
      {#each DEM_ROW as r}
        <tr class:drop={dropTarget === r.role} data-drop-role={r.role}>
          <th>{r.label}</th>
          <td data-testid="data-{r.role}" title={fullPath(r.role)}>{value(r.role)}</td>
          <td class="act"><button disabled={busy} data-testid="load-{r.role}" onclick={() => onLoad(r.role)}>Load…</button></td>
        </tr>
      {/each}
    </tbody>
  </table>
  <p class="row">
    {#if platform().kind === "tauri"}<button disabled={busy} data-testid="fetch-dem" onclick={onFetch} title="Download a Copernicus GLO-30 DEM for the reach, beside the saved design">Fetch DEM</button>{/if}
  </p>
  <FeatureInputs {snap} {busy} {dropTarget} {onLoad} onAction={onFeatureAction} />
  <p class="hint">Drop a file on its row to load it. GeoJSON and GeoPackage in WGS84 or UTM; DEM as GeoTIFF.</p>

  <p class="hint">The water level, the river mouth, the downstream point and the terrain memory limit are in this step's settings (the gear).</p>
</section>

<style>
  table { width: 100%; border-collapse: collapse; }
  th { text-align: left; font-weight: 500; color: var(--ink); padding: var(--sp-1) 0; font-size: var(--fs-12); border-bottom: var(--lw-thin) solid var(--rule); }
  td { text-align: right; padding: var(--sp-1) 0; font-size: var(--fs-12); color: var(--ink-2); font-variant-numeric: tabular-nums; border-bottom: var(--lw-thin) solid var(--rule); }
  td.act { width: 1%; padding-left: var(--sp-2); }
  button { padding: 2px 8px; }
  /* A dragged file over a row: a dashed ink outline, so colour is not the only signal. */
  tr.drop { background: var(--accent-soft); outline: var(--lw-thick) dashed var(--ink); outline-offset: -2px; }
  .moved { text-align: left; font-size: var(--fs-12); color: var(--warn); background: var(--warn-soft); padding: var(--sp-1) var(--sp-2); }
  table.dem { margin-top: var(--sp-2); }
  .row { margin: var(--sp-2) 0 0; }
  .hint { font-size: var(--fs-11); color: var(--ink-3); margin: var(--sp-1) 0 0; }
</style>
