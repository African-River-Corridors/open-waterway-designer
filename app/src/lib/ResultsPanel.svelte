<script lang="ts">
  // The results panel (spec 0023): the results of the study in one place, in seven tabs. It floats over
  // the map: it starts along the bottom, about a third of its height; it is dragged by its tab row and
  // resized by its edges, and its place is kept in this browser. Minimise leaves the tab row only. A row
  // with a place takes the map there.
  import { onMount } from "svelte";
  import type { LonLat, StretchCollection } from "./api";
  import ChecksList from "./ChecksList.svelte";
  import StretchesTable from "./StretchesTable.svelte";
  import { clampRect, dragged, follow, storedRect, storeRect, type Grab, type PanelRect } from "./layout";
  import { footprint } from "./structuresLayer";
  import { floodOf, lineBetween, poolRows, riverFollowingOf, summary, tabEmpty, TABS, windowsOf, type Focus, type ResultsInput, type TabId } from "./results";

  let {
    active = $bindable("summary"),
    minimised = $bindable(false),
    inset = $bindable(0),
    left = 0,
    input,
    busy,
    centreline,
    selectedId,
    stretches,
    selectedStretch,
    onSelectStretch,
    onForce,
    onFocus,
    onHide,
  }: {
    active?: TabId;
    minimised?: boolean;
    /** How far the panel covers the map from its bottom edge, when it is docked there; 0 when it is not. */
    inset?: number;
    /** Where the panel starts from the map's left edge, when the user has not placed it: past the steps panel. */
    left?: number;
    input: ResultsInput;
    busy: boolean;
    /** The river centreline in WGS84: a refused cut-through is placed on it. */
    centreline: LonLat[] | null;
    selectedId: string | null;
    stretches: StretchCollection | null;
    selectedStretch: { option: string; index: number } | null;
    onSelectStretch: (s: { option: string; index: number }, chainage: number) => void;
    /** Force a river-following cut-through on or off (step 3 goes out of date). */
    onForce: (settings: Record<string, unknown>) => void;
    /** A row picked: the map flies to its place and marks it. */
    onFocus: (f: Focus) => void;
    onHide: () => void;
  } = $props();

  const ID = "results";
  let el = $state<HTMLElement | undefined>();
  let placed = $state<PanelRect | null>(null);
  let area = $state<{ width: number; height: number } | null>(null);
  const place = (w: number, h: number): PanelRect => {
    const x = left < w - 400 ? left : 0;
    const ph = Math.round(h / 3);
    return { x, y: h - ph, w: w - x, h: ph };
  };
  let rect = $derived(area ? clampRect(placed ?? place(area.width, area.height), area.width, area.height) : null);

  onMount(() => {
    placed = storedRect(ID);
    const parent = el?.parentElement ?? null;
    const measure = () => {
      const [width, height] = [parent?.clientWidth ?? window.innerWidth, parent?.clientHeight ?? window.innerHeight];
      if (width > 0 && height > 0) area = { width, height };
    };
    measure();
    const ro = new ResizeObserver(measure);
    if (parent) ro.observe(parent);
    return () => ro.disconnect();
  });

  /** Move by the tab row, or resize by an edge; remember the place on release. */
  function grab(kind: Grab) {
    return (down: PointerEvent) => {
      if (!rect || !area || down.button !== 0 || (down.target as HTMLElement).closest("button, select")) return;
      down.preventDefault();
      const start = { ...rect };
      const { width, height } = area;
      follow(down, (dx, dy) => (placed = dragged(kind, start, dx, dy, width, height)), () => placed && storeRect(ID, placed));
    };
  }

  const BAR_H = 32;
  // Docked at the bottom edge: the map's own notes move above it.
  $effect(() => {
    inset = !rect || !area || rect.y + rect.h < area.height - 40 ? 0 : minimised ? BAR_H : area.height - rect.y;
  });

  function show(id: TabId) {
    active = id;
    minimised = false;
  }

  let groups = $derived(summary(input));
  let empty = $derived(Object.fromEntries(TABS.map((t) => [t.id, tabEmpty(t.id, input)])) as Record<TabId, string | null>);
  let flood = $derived(floodOf(input.snap));
  let pools = $derived(poolRows(input.structures, flood));
  let windowRows = $derived(windowsOf(input.snap));
  let rf = $derived(riverFollowingOf(input.snap));
  let lineCoords = $derived((input.line?.line.coordinates ?? []) as LonLat[]);
  /** A stretch of the design line between two chainages, as a place to fly to. */
  const onLine = (key: string, from: number, to: number): Focus => ({ key, line: lineBetween(lineCoords, from, to, input.line?.length_m), chainage: (from + to) / 2 });

  const fixed = (x: number | null | undefined, digits: number) => (x == null ? "–" : x.toFixed(digits));

  // --- the cut-throughs: the force choice, as it was in step 3 -------------------------------------------
  let rfForce = $derived((input.snap?.document.stages.alignment.settings?.river_following?.cut_force ?? {}) as Record<string, boolean>);
  /** Force a cut-through on or off by its id, or give it back to the rule. */
  function force(id: string, choice: string) {
    const next: Record<string, boolean> = { ...rfForce };
    if (choice === "rule") delete next[id];
    else next[id] = choice === "on";
    onForce({ cut_force: next });
  }
  const forceChoice = (id: string) => (id in rfForce ? (rfForce[id] ? "on" : "off") : "rule");
  const FORCED: Record<string, string> = { tight_bend: "River tighter than R_min", straight: "Moved to keep a straight", off_river: "Out of the river" };
  /** A cut-through's place: its stretch of the design line when taken, else its stretch of the river. */
  function cutPlace(c: { id: string; river_from: number; river_to: number; from?: number; to?: number }): Focus {
    if (c.from != null && c.to != null) return onLine(`cut:${c.id}`, c.from, c.to);
    return { key: `cut:${c.id}`, line: lineBetween(centreline ?? [], c.river_from, c.river_to), chainage: null };
  }

  // --- the windows ---------------------------------------------------------------------------------------
  const WHY: Record<string, string> = {
    gain: "cheaper",
    polished_start: "polished start cheaper",
    under_threshold: "less than 1 % cheaper",
    dearer: "dearer",
    loop: "loops",
    radius: "breaks R_min",
    left_river: "leaves the river",
    not_closed: "could not join the seams",
    cap: "search limit",
    timeout: "time limit",
    no_path: "no line found",
    no_ground: "no ground",
    too_short: "too short",
    crosses_line: "crosses the line",
    short_straight: "short straight between curves",
    frozen: "frozen",
    cancelled: "cancelled",
  };

  /** A row picked by the keyboard, as by the pointer. */
  const key = (go: () => void) => (e: KeyboardEvent) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), go());
</script>

<div class="anchor" bind:this={el}>
  <section
    class="panel"
    class:ready={rect !== null}
    class:minimised
    aria-label="Results"
    data-testid="results-panel"
    data-minimised={minimised}
    style:left="{rect?.x ?? 0}px"
    style:top={minimised ? null : `${rect?.y ?? 0}px`}
    style:bottom={minimised && rect && area ? `${area.height - rect.y - rect.h}px` : null}
    style:width="{rect?.w ?? 0}px"
    style:height={minimised ? null : `${rect?.h ?? 0}px`}
  >
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <header class="bar" data-testid="results-tabs" title="Drag to move" onpointerdown={grab("move")}>
      <div class="tabs" role="tablist" aria-label="Results">
        {#each TABS as t (t.id)}
          <button
            role="tab"
            class="tab"
            class:empty={empty[t.id] !== null}
            data-tab={t.id}
            data-tab-button={t.id}
            data-name={t.name}
            data-empty={empty[t.id] !== null}
            data-testid="results-tab-{t.id}"
            aria-selected={active === t.id}
            aria-controls="results-{t.id}"
            title={empty[t.id] ?? t.name}
            onclick={() => show(t.id)}>{t.name}</button
          >
        {/each}
      </div>
      <span class="space" data-testid="results-bar-space"></span>
      <button class="small" data-testid="results-minimise" aria-label={minimised ? "Open the results panel" : "Minimise the results panel"} title={minimised ? "Open the panel" : "Minimise to the tab row"} onclick={() => (minimised = !minimised)}>{minimised ? "▴" : "–"}</button>
      <button class="small" data-testid="results-hide" aria-label="Hide the results panel" title="Hide; the Panels menu brings it back" onclick={onHide}>Hide</button>
    </header>
    <div class="body" data-testid="results-body" hidden={minimised}>
      {#each TABS as t (t.id)}
        <div class="pane" role="tabpanel" id="results-{t.id}" aria-label={t.name} data-tab-body={t.id} data-testid="results-pane-{t.id}" hidden={active !== t.id}>
          {#if empty[t.id] !== null}<p class="why" data-testid="results-why-{t.id}">{empty[t.id]}</p>{/if}
          {#if t.id === "summary"}
            <div class="summary" data-testid="design-summary">
              {#each groups as g (g.id)}
                <section class="group" class:stale={g.stale} class:wide={g.id === "limits"} data-group={g.id} data-testid="summary-{g.id}" data-stale={g.stale} aria-label={g.title}>
                  <h4>{g.title}{#if g.stale}<span class="stale-word" data-testid="group-stale">out of date</span>{/if}</h4>
                  <dl>
                    {#each g.items as i (i.key)}
                      <div class="item" class:note={!i.label} data-item={i.key} data-value={i.value} data-why={i.why ?? null}>
                        {#if i.label}<dt>{i.label}</dt>{/if}
                        <dd>{#if i.value != null}{i.value}{:else}<span class="dash">–</span><span class="reason">{i.why}</span>{/if}</dd>
                      </div>
                    {/each}
                  </dl>
                </section>
              {/each}
            </div>
          {:else if t.id === "pools" && pools.length}
            <p class="totals" data-testid="pools-total">
              <span>{pools.length} pool{pools.length === 1 ? "" : "s"}, {input.structures?.weirs.length ?? 0} weir{input.structures?.weirs.length === 1 ? "" : "s"}</span>
              {#if flood}
                <span data-testid="flood-total">Flooded land: {fixed(flood.flooded_ha, 1)} ha outside the river, flood cost {Math.round(flood.flood_cost).toLocaleString()}</span>
                {#if flood.buildings}<span data-testid="flood-buildings">Buildings flooded: {flood.buildings.flooded.toLocaleString()} of {flood.buildings.loaded.toLocaleString()} (water at least {flood.buildings.min_depth_m} m deep), building cost {Math.round(flood.buildings.building_cost).toLocaleString()}; {flood.buildings.flooded_below_confidence + flood.buildings.flooded_below_area} more counted apart (below the confidence or the area).</span>{/if}
              {:else}
                <span class="dim" data-testid="flood-off">The flooded land is counted when step 4 runs with a flood cost or a bank-full limit (its settings).</span>
              {/if}
            </p>
            <table class="rows" data-testid="pools-table">
              <thead>
                <tr><th>Pool</th><th>Pool level (m)</th><th>Lift (m)</th>{#if flood}<th>Flooded (ha)</th><th>Above bank-full (m)</th>{#if flood.buildings}<th>Buildings</th>{/if}{#if flood.settlement_flooded_ha != null}<th>Settlement (ha)</th>{/if}{/if}</tr>
              </thead>
              <tbody>
                {#each pools as p (p.number)}
                  {@const go = () => onFocus(onLine(`pool:${p.number}`, p.from_m, p.to_m))}
                  <tr class="pick" data-testid="pool-row" data-pool={p.number} tabindex="0" title="Show pool {p.number} on the map" onclick={go} onkeydown={key(go)}>
                    <td>{p.number}</td>
                    <td>{fixed(p.level_m, 2)}</td>
                    <td>{fixed(p.lift_m, 2)}</td>
                    {#if flood}
                      <td>{fixed(p.flooded_ha, 1)}{p.reaches_limit ? " or more" : ""}</td>
                      <td>{fixed(p.above_bank_m, 2)}</td>
                      {#if flood.buildings}<td data-testid="flood-pool-buildings">{p.buildings ?? 0}</td>{/if}
                      {#if flood.settlement_flooded_ha != null}<td>{fixed(p.settlement_ha, 1)}</td>{/if}
                    {/if}
                  </tr>
                {/each}
              </tbody>
            </table>
          {:else if t.id === "stretches" && empty.stretches === null}
            <StretchesTable table={input.table} snap={input.snap} {stretches} {selectedId} {selectedStretch} {onSelectStretch} />
          {:else if t.id === "windows" && windowRows}
            <table class="rows" data-testid="windows">
              <thead>
                <tr><th>Start (m)</th><th>End (m)</th><th>Cost before</th><th>Cost after</th><th>Kept</th></tr>
              </thead>
              <tbody>
                {#each windowRows as w (w.id)}
                  {@const go = () => onFocus(onLine(`window:${w.id}`, w.start_m, w.end_m))}
                  <tr class="pick" data-testid="window" tabindex="0" onclick={go} onkeydown={key(go)}>
                    <td>{fixed(w.start_m, 0)}</td>
                    <td>{fixed(w.end_m, 0)}</td>
                    <td>{fixed(w.full_start.cost, 0)}</td>
                    <td>{fixed(w.full_found?.cost, 0)}</td>
                    <td>{w.adopted === "none" ? `not adopted: ${WHY[w.reason] ?? w.reason}` : w.adopted === "found" ? `adopted${w.pass === 2 ? " (pass 2)" : ""}` : "polished start"}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          {:else if t.id === "cuts" && rf}
            {#if rf.cut_throughs.length > 0}
              <table class="rows" data-testid="rf-cuts">
                <thead>
                  <tr><th>Cut-through</th><th>Saves (m)</th><th>Stay cost</th><th>Cut cost</th><th>Face (m)</th><th>Decision</th><th>Force</th></tr>
                </thead>
                <tbody>
                  {#each rf.cut_throughs as c (c.id)}
                    {@const go = () => onFocus(cutPlace(c))}
                    <tr class="pick" data-testid="rf-cut" tabindex="0" onclick={go} onkeydown={key(go)}>
                      <td>{c.id}</td>
                      <td>{fixed(c.options[c.offered].saved_m, 0)}</td>
                      <td>{Math.round(c.stay.cost).toLocaleString()}</td>
                      <td>{Math.round(c.options[c.offered].numbers.cost).toLocaleString()}</td>
                      <td>{fixed(c.options[c.offered].numbers.face_max_m, 1)}</td>
                      <td title={c.refused_because ?? ""}>{c.accepted ? "taken" : "refused"} ({c.decided_by})</td>
                      <td>
                        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
                        <select aria-label="Force {c.id}" data-testid="rf-force" value={forceChoice(c.id)} disabled={busy} onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()} onchange={(e) => force(c.id, e.currentTarget.value)}>
                          <option value="rule">By the rule</option>
                          <option value="on">On</option>
                          <option value="off">Off</option>
                        </select>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {:else}
              <p class="dim" data-testid="rf-no-cuts">The river-following line found no cut-through candidate.</p>
            {/if}
            {#if rf.forced.length > 0}
              <h4 class="sub">Forced stretches</h4>
              <table class="rows" data-testid="rf-forced">
                <thead><tr><th>Why</th><th>From (m)</th><th>To (m)</th><th>River radius (m)</th><th>Farthest from the centreline (m)</th></tr></thead>
                <tbody>
                  {#each rf.forced as f (f.id)}
                    {@const go = () => onFocus(onLine(`forced:${f.id}`, f.from, f.to))}
                    <tr class="pick" data-testid="rf-forced-stretch" tabindex="0" onclick={go} onkeydown={key(go)}>
                      <td>{FORCED[f.kind] ?? f.kind}</td><td>{fixed(f.from, 0)}</td><td>{fixed(f.to, 0)}</td><td>{fixed(f.river_radius_m, 0)}</td><td>{fixed(f.farthest_from_centreline_m, 1)}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {/if}
            {#if rf.seed.bends.length > 0}
              <h4 class="sub">Bends of the seed</h4>
              <table class="rows" data-testid="rf-bends">
                <thead><tr><th>Bend</th><th>Radius (m)</th><th>Hand</th><th>Gap (m)</th><th>Held at the least radius</th></tr></thead>
                <tbody>
                  {#each rf.seed.bends as bend, i (i)}
                    {@const go = () => onFocus(onLine(`bend:${i + 1}`, bend.from, bend.to))}
                    <tr class="pick" data-testid="rf-bend" tabindex="0" onclick={go} onkeydown={key(go)}>
                      <td>{i + 1}</td><td>{fixed(bend.radius_m, 0)}</td><td>{bend.hand}</td><td>{fixed(bend.gap_m, 1)}</td><td>{bend.tight ? "yes" : "no"}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {/if}
          {:else if t.id === "checks" && empty.checks === null}
            <ChecksList table={input.table} />
          {:else if t.id === "structures" && empty.structures === null}
            <table class="rows" data-testid="structure-rows">
              <thead><tr><th>Structure</th><th>Kind</th><th>Status</th><th>Level (m)</th><th>Model</th><th>Check</th></tr></thead>
              <tbody>
                {#each input.snap?.structures_layer?.structures ?? [] as s (s.id)}
                  {@const go = () => onFocus({ key: `structure:${s.id}`, line: footprint(s).flat(), chainage: null })}
                  <tr class="pick" data-testid="structure-row" data-id={s.id} tabindex="0" onclick={go} onkeydown={key(go)}>
                    <td>{s.name}</td><td>{s.kind_label}</td><td>{s.status === "proposed" ? "Proposed" : "Existing"}</td><td>{s.level_m == null ? "" : fixed(s.level_m, 2)}</td><td>{s.model ? s.model.path.split("/").pop() : "box"}</td><td>{s.note}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
            <p class="dim">From the structures layer, to the OWD Structures Layer standard {input.snap?.structures_layer?.standard_version}. Each is drawn on the map and checked against nothing yet.</p>
          {/if}
        </div>
      {/each}
    </div>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="edge top" aria-hidden="true" onpointerdown={grab("top")}></div>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="edge left" aria-hidden="true" onpointerdown={grab("left")}></div>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="edge right" aria-hidden="true" onpointerdown={grab("right")}></div>
    {#if !minimised}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="grip" data-testid="results-grip" title="Drag to resize" aria-hidden="true" onpointerdown={grab("corner")}></div>
    {/if}
  </section>
</div>

<style>
  .anchor { position: absolute; inset: 0; pointer-events: none; z-index: 3; }
  .panel { pointer-events: auto; position: absolute; display: flex; flex-direction: column; visibility: hidden; min-width: 0; color: var(--ink); background: var(--surface); border: var(--lw-thin) solid var(--ink); border-radius: var(--radius-lg); overflow: hidden; }
  .panel.ready { visibility: visible; }
  .bar { flex: none; display: flex; align-items: center; gap: var(--sp-1); min-height: 32px; box-sizing: border-box; padding: 2px var(--sp-1); cursor: move; touch-action: none; user-select: none; background: var(--surface-2); border-bottom: var(--lw-thin) solid var(--rule-strong); }
  .panel.minimised .bar { border-bottom: 0; }
  .tabs { display: flex; gap: 2px; min-width: 0; overflow-x: auto; }
  .tab { padding: 2px 10px; font-size: var(--fs-12); white-space: nowrap; border-color: transparent; background: transparent; cursor: pointer; }
  .tab:hover { background: var(--surface); }
  .tab[aria-selected="true"] { background: var(--surface); border-color: var(--ink); font-weight: 600; }
  /* A tab with nothing in it is greyed; it still opens, to say why. */
  .tab.empty { opacity: 0.55; }
  .space { flex: 1; align-self: stretch; min-width: 24px; }
  .small { flex: none; padding: 1px 8px; font-size: var(--fs-11); }
  .body { flex: 1; min-height: 0; overflow: auto; padding: var(--sp-2) var(--sp-3); }
  .body[hidden], .pane[hidden] { display: none; }
  .why { margin: 0 0 var(--sp-2); font-size: var(--fs-12); color: var(--ink-3); font-style: italic; }
  .dim { margin: var(--sp-1) 0; font-size: var(--fs-12); color: var(--ink-3); }
  .summary { display: grid; grid-template-columns: repeat(auto-fill, minmax(210px, 1fr)); gap: var(--sp-2) var(--sp-4, 16px); }
  .group { min-width: 0; }
  .group.wide { grid-column: 1 / -1; }
  h4 { display: flex; gap: var(--sp-2); align-items: baseline; margin: 0 0 2px; font: 600 var(--fs-11) var(--font-ui); letter-spacing: var(--track-caps); text-transform: uppercase; color: var(--ink-2); }
  h4.sub { margin-top: var(--sp-3); }
  .stale-word { font-weight: 600; letter-spacing: 0; text-transform: none; color: var(--warn); }
  .stale-word::before { content: "! "; }
  dl { margin: 0; font-size: var(--fs-12); }
  .item { display: flex; justify-content: space-between; gap: var(--sp-2); padding: 1px 0; border-bottom: var(--lw-thin) solid var(--rule); }
  .item.note { display: block; color: var(--ink-2); }
  /* A number from a step that is out of date is greyed, with the words in the group's title. */
  .group.stale .item { opacity: 0.5; }
  dt { color: var(--ink-2); }
  dd { margin: 0; text-align: right; font-variant-numeric: tabular-nums; min-width: 0; overflow-wrap: anywhere; }
  .item.note dd { text-align: left; }
  .reason { margin-left: 0.5em; color: var(--ink-3); font-size: var(--fs-11); }
  .totals { display: flex; flex-direction: column; margin: 0 0 var(--sp-2); font-size: var(--fs-12); color: var(--ink-2); }
  .rows { width: 100%; border-collapse: collapse; font-size: var(--fs-12); font-variant-numeric: tabular-nums; }
  .rows th, .rows td { text-align: right; padding: 2px 6px; border-bottom: var(--lw-thin) solid var(--rule); }
  .rows th { font-weight: 600; color: var(--ink-3); position: sticky; top: 0; background: var(--surface); }
  tr.pick { cursor: pointer; }
  tr.pick:hover td, tr.pick:focus-visible td { background: var(--surface-2); }
  select { font-size: var(--fs-12); padding: 1px 4px; }
  .edge { position: absolute; touch-action: none; }
  .edge.top { left: 0; right: 0; top: 0; height: 4px; cursor: ns-resize; }
  .edge.left { left: 0; top: 0; bottom: 0; width: 5px; cursor: ew-resize; }
  .edge.right { right: 0; top: 0; bottom: 0; width: 5px; cursor: ew-resize; }
  .grip { position: absolute; right: 0; bottom: 0; width: 16px; height: 16px; cursor: nwse-resize; touch-action: none; background: linear-gradient(135deg, transparent 50%, var(--ink) 50%, var(--ink) 58%, transparent 58%, transparent 72%, var(--ink) 72%, var(--ink) 80%, transparent 80%); }
</style>
