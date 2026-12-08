<script lang="ts">
  // What an open step shows (spec 0021): its main choice, its Run button and its short result. Its
  // settings are in its settings window (spec 0022). Its tables are in the results panel (spec 0023): the
  // step links to them.
  import type { InputRole, OptionTable, ProjectStatus, RunMethod, Snapshot, StageName, Choices } from "./api";
  import { useWaterChoice } from "./api";
  import DataSummary from "./DataSummary.svelte";
  import DesignLineCard from "./DesignLineCard.svelte";
  import ProjectPanel from "./ProjectPanel.svelte";
  import SheetList from "./SheetList.svelte";
  import SizingForm from "./SizingForm.svelte";
  import Step7Actions from "./Step7Actions.svelte";
  import { refineOn, sheetOption, type Step } from "./steps";
  import type { TabId } from "./results";

  let {
    step,
    snap,
    choices,
    table,
    busy,
    dropTarget,
    lineName = null,
    method = $bindable("rolling_circle"),
    onVessel,
    onLoad,
    onFetch,
    onFeatureAction,
    project = null,
    onProjectLoad,
    indexOf,
    selectedId,
    onSelect,
    onResults,
    sheetsOpen,
    onSheets,
    onSheet,
    isOpen = false,
    onExport,
    onNotice,
    onError,
  }: {
    step: Step;
    snap: Snapshot | null;
    choices: Choices | null;
    table: OptionTable | null;
    busy: StageName | null;
    dropTarget: InputRole | null;
    lineName?: string | null;
    /** The method the next design line run uses: the step's main choice. */
    method?: RunMethod;
    /** A vessel class, sized at once (step 2 runs by itself). */
    onVessel: (vessel: string, draught: string) => void;
    onLoad: (role: InputRole) => void;
    onFetch: () => void;
    onFeatureAction: (action: () => Promise<Snapshot | null>) => void;
    project?: ProjectStatus | null;
    onProjectLoad: (key: string) => void;
    indexOf: (id: string) => number;
    selectedId: string | null;
    onSelect: (id: string) => void;
    /** Open the results panel at a tab: where the step's tables are. */
    onResults: (tab: TabId) => void;
    sheetsOpen: boolean;
    onSheets: () => void;
    /** Open the Sheets view at a sheet, by its number (step 7). */
    onSheet: (number: string) => void;
    /** True while this step is open: step 7 draws its sheets only then. */
    isOpen?: boolean;
    /** The File menu's GeoJSON and CSV export (step 7 offers the same). */
    onExport: (kind: "geojson" | "csv") => Promise<void>;
    onNotice: (message: string) => void;
    onError: (message: string) => void;
  } = $props();

  const fixed = (x: number | null | undefined, digits: number) => (x == null ? "–" : x.toFixed(digits));

  // --- step 2: the vessel class, the main choice ---------------------------------------------------------
  let sizing = $derived(snap?.document.stages.sizing.settings ?? null);
  let vesselNow = $derived(sizing?.custom_vessel ? "__custom__" : (sizing?.vessel_standard_id ?? ""));
  let vesselGroups = $derived.by(() => {
    const groups = new Map<string, { id: string; label: string }[]>();
    for (const v of choices?.vessels ?? []) groups.set(v.family, [...(groups.get(v.family) ?? []), v]);
    return [...groups.entries()];
  });

  // --- step 3: the design line ---------------------------------------------------------------------------
  const METHOD_LABEL: Record<RunMethod, string> = { rolling_circle: "Rolling circle", reroute: "Re-route", river_following: "River-following" };
  const WATER: Record<string, string> = { default: "Default", true: "Keep to the water", false: "Ignore the water" };
  let lastUsed = $derived.by(() => {
    const line = snap?.document.stages.alignment.results;
    const used = line?.method === "rolling_circle" ? line.settings?.use_water : undefined;
    return used == null ? null : WATER[useWaterChoice(used)];
  });
  let rf = $derived(snap?.document.stages.alignment.results?.river_following ?? null);
  // --- step 4: weirs and pools ---------------------------------------------------------------------------
  let onPlanArea = $derived((snap?.document.stages.optimise.results as { optimised_on?: string } | null)?.optimised_on === "plan_area");
</script>

{#if step.n === 1}
  {#if project}<ProjectPanel {project} busy={busy !== null} onLoad={onProjectLoad} />{/if}
  <DataSummary {snap} busy={busy !== null} {dropTarget} {onLoad} {onFetch} {onFeatureAction} />
{:else if step.n === 2}
  <label class="choice">
    Vessel class
    <select aria-label="Vessel" data-testid="step-vessel" value={vesselNow} disabled={busy !== null} onchange={(e) => e.currentTarget.value !== "__custom__" && onVessel(e.currentTarget.value, "")}>
      {#each vesselGroups as [family, vs] (family)}
        <optgroup label={family}>
          {#each vs as v (v.id)}<option value={v.id}>{v.label}</option>{/each}
        </optgroup>
      {/each}
      {#if vesselNow === "__custom__"}<option value="__custom__">{snap?.document.stages.sizing.results?.vessel_label ?? "Custom vessel"}</option>{/if}
    </select>
  </label>
  <p class="dim">The Rule Sets, the draught and a custom vessel are in the settings (the gear).</p>
  <SizingForm {snap} {choices} part="result" />
{:else if step.n === 3}
  <div class="row">
    <label class="choice grow">
      Method
      <select aria-label="Alignment method" data-testid="alignment-method" bind:value={method} disabled={busy !== null}>
        <option value="rolling_circle">Rolling circle</option>
        <option value="reroute">Re-route</option>
        <option value="river_following">River-following</option>
      </select>
    </label>
  </div>
  <p class="lines" data-testid="alignment-line">
    <span data-testid="line-on-screen">Line on screen: {lineName ?? "none yet"}</span>
    <span data-testid="line-next-run">Next run uses: {METHOD_LABEL[method]}</span>
    {#if lastUsed}<span data-testid="use-water-last">Last run: {lastUsed}</span>{/if}
  </p>
  {#if rf}
    <p class="lines" data-testid="rf-summary">
      <span>Seed: {rf.seed.arc_count} arcs, {rf.seed.element_count} elements, largest gap {fixed(rf.seed.gap_m, 1)} m; costed on {rf.costed_on === "volume" ? "volume" : "plan area (no DEM)"}</span>
      {#each rf.warnings as w}<span class="help" data-testid="rf-warning">{w}</span>{/each}
    </p>
  {/if}
  <p class="links"><button class="link" data-testid="step-3-link-cuts" onclick={() => onResults("cuts")}>Cut-throughs, forced stretches and bends ▸</button></p>
{:else if step.n === 4}
  {#if onPlanArea}
    <p class="help" data-testid="plan-area-note">Optimised on plan area, not volume: no elevation model is loaded. The search kept the channel inside the river polygon; it chose no weirs. Load a DEM and run step 4 again to optimise on volume.</p>
  {/if}
  <p class="links">
    <button class="link" data-testid="step-4-link-pools" onclick={() => onResults("pools")}>Weirs and pools ▸</button>
  </p>
{:else if step.n === "4b"}
  <p class="lines" data-testid="refine-now">
    {#if refineOn(snap)}
      <span>On: the window optimiser redesigns step 4's line window by window; Quantities measure the refined line.</span>
      <span>The weir sites and the pool levels stay as step 4 made them.</span>
    {:else}
      <span>Off: Quantities measure the weir step's line. The switch in this row turns it on.</span>
    {/if}
  </p>
  <p class="links"><button class="link" data-testid="step-4b-link-windows" onclick={() => onResults("windows")}>Windows ▸</button></p>
{:else if step.n === 6}
  <DesignLineCard {table} {snap} {indexOf} {selectedId} {onSelect} onStretches={() => onResults("stretches")} />
  <p class="links"><button class="link" data-testid="step-6-link-checks" onclick={() => onResults("checks")}>Checks ▸</button></p>
{:else if step.n === 7}
  <!-- Spec 0031: the drawings group (part a), then the report and the exports (part b); part c makes
       the heading's option the preferred one (sheetOption). -->
  <SheetList line={selectedId} option={sheetOption(snap)} {table} open={isOpen} onOpen={onSheet} />
  <p class="row sheets-row">
    <button data-testid="step-sheets" aria-pressed={sheetsOpen} disabled={!table?.rows.length} onclick={onSheets} title="The drawing sheets of the preferred option, else the active one, as owd draw makes them">{sheetsOpen ? "Hide the sheets" : "Show the sheets"}</button>
  </p>
  <Step7Actions design={snap !== null} line={selectedId} option={sheetOption(snap)?.id ?? null} lineName={table?.rows.find((r) => r.id === selectedId)?.name ?? null} rows={table?.rows.length ?? 0} busy={busy !== null} {onExport} {onNotice} {onError} />
{/if}

<style>
  .choice { display: flex; flex-direction: column; gap: 3px; font-size: var(--fs-12); color: var(--ink-2); }
  .row { display: flex; gap: var(--sp-2); align-items: flex-end; margin: 0; }
  .grow { flex: 1; min-width: 0; }
  .sheets-row { margin-top: var(--sp-2); }
  .lines { display: flex; flex-direction: column; margin: var(--sp-2) 0 0; font-size: var(--fs-12); color: var(--ink-3); }
  .help { font-size: var(--fs-12); color: var(--ink-3); }
  .dim { margin: var(--sp-2) 0 0; font-size: var(--fs-12); color: var(--ink-3); }
  select { font-size: var(--fs-12); padding: 3px 6px; }
  /* A link to the step's table in the results panel. */
  .links { display: flex; flex-wrap: wrap; gap: var(--sp-1) var(--sp-3); margin: var(--sp-2) 0 0; }
  .link { padding: 0; border: 0; background: none; color: var(--ink); text-decoration: underline; font-size: var(--fs-12); cursor: pointer; }
</style>
