<script lang="ts">
  // The steps panel (spec 0021): eight steps in the order of work, 4b among them (spec 0034). One step
  // is open at a time; steps never lock. A step with a switch (4b) has it in its row, open or closed.
  // The panel floats over the map: it starts on the map's left edge, full height, about
  // 340 px wide; it is dragged by its title bar and resized by its edges, and its place is kept in this
  // browser. Minimise turns it into a strip of the step numbers in their status colours.
  import { onMount, type Snippet } from "svelte";
  import { clampRect, dragged, follow, storedRect, storeRect, type Grab, type PanelRect } from "./layout";
  import { STATUS_WORD, STEPS, type Step, type StepNumber, type StepStatus, type StudyOption } from "./steps";

  let {
    open = $bindable(1),
    minimised = $bindable(false),
    inset = $bindable(0),
    status,
    summary,
    needs,
    gears,
    switches = {},
    onGear,
    onHide,
    onOptionGear,
    optionDot,
    option = null,
    options = [],
    onOption = () => {},
    busy = false,
    startOnly = false,
    body,
    actions,
  }: {
    /** The open step; null: none. */
    open?: StepNumber | null;
    minimised?: boolean;
    /** How far the panel covers the map from its left edge, when it is docked there; 0 when it is not. */
    inset?: number;
    status: (step: Step) => StepStatus;
    summary: (step: Step) => string;
    /** Why the step cannot run yet, in one line; null when it can. */
    needs: (step: Step) => string | null;
    /** The steps with a settings window, and whether any of their settings is not at its default. */
    gears: Partial<Record<StepNumber, boolean>>;
    /** The steps with a switch in their row (spec 0034: 4b), and what it does. */
    switches?: Partial<Record<StepNumber, { on: boolean; label: string; disabled: boolean; onChange: (on: boolean) => void }>>;
    onGear: (step: StepNumber, button: HTMLElement) => void;
    onHide: () => void;
    /** The gear beside the option picker: the run's objective, limits and target level (spec 0028). */
    onOptionGear: (button: HTMLElement) => void;
    optionDot: boolean;
    /** The active option the picker names (steps.ts `activeOption`); none with no design open. */
    option?: StudyOption | null;
    /** Every option of the design, in file order (format 0.6). */
    options?: StudyOption[];
    /** Make another option active, by its id. */
    onOption?: (id: string) => void;
    /** A stage is running: the option stays until it ends. */
    busy?: boolean;
    /** The start card is showing (spec 0018): the step names only, all "not started". */
    startOnly?: boolean;
    /** What an open step shows. */
    body: Snippet<[Step]>;
    /** The open step's Run (or Cancel), under its controls. */
    actions: Snippet<[Step]>;
  } = $props();

  const ID = "steps";
  let el = $state<HTMLElement | undefined>();
  let placed = $state<PanelRect | null>(null);
  let area = $state<{ width: number; height: number } | null>(null);
  const place = (w: number, h: number): PanelRect => ({ x: 0, y: 0, w: Math.min(340, w), h });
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

  /** Move by the title bar, or resize by an edge; remember the place on release. */
  function grab(kind: Grab) {
    return (down: PointerEvent) => {
      if (!rect || !area || down.button !== 0 || (down.target as HTMLElement).closest("button, select")) return;
      down.preventDefault();
      const start = { ...rect };
      const { width, height } = area;
      follow(down, (dx, dy) => (placed = dragged(kind, start, dx, dy, width, height)), () => placed && storeRect(ID, placed));
    };
  }

  // Docked at the left edge: the map's own notes move to its right.
  $effect(() => {
    inset = !rect || rect.x > 40 ? 0 : minimised ? rect.x + 40 : rect.x + rect.w;
  });

  function toggle(n: StepNumber) {
    open = open === n ? null : n;
  }
  function fromStrip(n: StepNumber) {
    open = n;
    minimised = false;
  }
</script>

<div class="anchor" bind:this={el}>
  {#if minimised && !startOnly}
    <nav class="strip" aria-label="Steps" data-testid="steps-strip" style:left="{rect?.x ?? 0}px" style:top="{rect?.y ?? 0}px">
      {#each STEPS as s (s.n)}
        {@const st = status(s)}
        <button class="num {st}" data-strip-step={s.n} data-status={st} data-testid="strip-step-{s.n}" title="{s.n} {s.name}: {STATUS_WORD[st]}. Open the panel at this step" onclick={() => fromStrip(s.n)}>{s.n}</button>
      {/each}
    </nav>
  {:else}
    <section
      class="panel"
      class:ready={rect !== null}
      aria-label="Steps"
      data-testid="steps-panel"
      style:left="{rect?.x ?? 0}px"
      style:top="{rect?.y ?? 0}px"
      style:width="{rect?.w ?? 0}px"
      style:height="{rect?.h ?? 0}px"
    >
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <header class="bar" data-testid="steps-bar" title="Drag to move" onpointerdown={grab("move")}>
        <span class="title">Steps</span>
        <button class="small" data-testid="steps-minimise" aria-label="Minimise the steps panel" title="Minimise to a strip of step numbers" onclick={() => (minimised = true)}>–</button>
        <button class="small" data-testid="steps-hide" aria-label="Hide the steps panel" title="Hide; the Panels menu brings it back" onclick={onHide}>Hide</button>
      </header>
      <!-- The option picker: every option of the design; picking one makes it active. -->
      <div class="option" data-testid="option-row-picker">
        <label>
          Option
          <select data-testid="option-picker" aria-label="Option" disabled={options.length < 2 || busy} title={options.length < 2 ? "This design has one option" : "Show another option: its steps, line and results"} value={option?.id ?? "design"} onchange={(e) => onOption(e.currentTarget.value)}>
            {#each options.length ? options : [option ?? { id: "design", name: "Design" }] as o (o.id)}<option value={o.id}>{o.name}</option>{/each}
          </select>
        </label>
        <button class="gear" data-testid="option-gear" aria-label="The run's objective, limits and target level" title="The run's objective, limits and target level" onclick={(e) => onOptionGear(e.currentTarget)}>⚙{#if optionDot}<span class="gdot" data-testid="option-gear-dot">●</span>{/if}</button>
      </div>
      {#if startOnly}
        <ol class="steps" data-testid="steps-only">
          {#each STEPS as s (s.n)}<li class="only"><span>{s.n} {s.name}</span><span class="chip">not started</span></li>{/each}
        </ol>
      {:else}
        <ol class="steps">
          {#each STEPS as s (s.n)}
            {@const st = status(s)}
            {@const isOpen = open === s.n}
            {@const need = needs(s)}
            {@const sw = switches[s.n]}
            <li data-step={s.n} data-testid="step-{s.n}" class:open={isOpen} class:off={st === "off"} class:switched={!!sw}>
              <button class="head" data-step-button data-testid="step-{s.n}-button" aria-expanded={isOpen} onclick={() => toggle(s.n)}>
                <span class="n">{s.n}</span>
                <span class="text">
                  <span class="name" data-step-name>{s.name}</span>
                  {#if summary(s)}<span class="summary" data-testid="step-{s.n}-summary">{summary(s)}</span>{/if}
                </span>
                <span class="chip {st}" data-step-status data-status={st} data-testid="step-{s.n}-status">{STATUS_WORD[st]}</span>
              </button>
              {#if sw}
                <label class="switch" title={sw.label}>
                  <input type="checkbox" role="switch" data-testid="step-{s.n}-switch" aria-label={sw.label} checked={sw.on} disabled={sw.disabled} onchange={(e) => {
                      // The box shows the design: it changes when the design takes the switch, not on the click.
                      const want = e.currentTarget.checked;
                      e.currentTarget.checked = sw.on;
                      sw.onChange(want);
                    }} />
                </label>
              {/if}
              <div class="body" data-step-body data-testid="step-{s.n}-body" hidden={!isOpen}>
                {#if s.n in gears}
                  <div class="tools">
                    <span class="grow">{s.waits ? "Waits for Run" : s.stage || s.n === 6 ? "Runs by itself" : ""}</span>
                    <button class="gear" data-testid="step-{s.n}-gear" aria-label="Settings of {s.name}" title="Settings of {s.name}" onclick={(e) => onGear(s.n, e.currentTarget)}>⚙ Settings{#if gears[s.n]}<span class="gdot" data-testid="step-{s.n}-gear-dot" title="A setting is not at its default">●</span>{/if}</button>
                  </div>
                {/if}
                {@render body(s)}
                {#if need}<p class="needs" data-testid="step-{s.n}-needs">{need}</p>{/if}
                {@render actions(s)}
              </div>
            </li>
          {/each}
        </ol>
      {/if}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="edge left" data-testid="steps-edge-left" aria-hidden="true" onpointerdown={grab("left")}></div>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="edge right" data-testid="steps-edge-right" aria-hidden="true" onpointerdown={grab("right")}></div>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="edge bottom" data-testid="steps-edge-bottom" aria-hidden="true" onpointerdown={grab("bottom")}></div>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="edge corner" aria-hidden="true" onpointerdown={grab("corner")}></div>
    </section>
  {/if}
</div>

<style>
  /* Under the floating windows (z-index 4), so a settings window opens over the panel. */
  .anchor { position: absolute; inset: 0; pointer-events: none; z-index: 3; }
  .panel, .strip { pointer-events: auto; position: absolute; }
  .panel { display: flex; flex-direction: column; visibility: hidden; min-width: 0; color: var(--ink); background: var(--surface); border: var(--lw-thin) solid var(--ink); border-radius: var(--radius-lg); overflow: hidden; }
  .panel.ready { visibility: visible; }
  .bar { flex: none; display: flex; align-items: center; gap: var(--sp-1); padding: 3px var(--sp-1) 3px var(--sp-2); cursor: move; touch-action: none; user-select: none; background: var(--surface-2); border-bottom: var(--lw-thin) solid var(--rule-strong); }
  .title { flex: 1; font: 600 var(--fs-11) var(--font-ui); letter-spacing: var(--track-caps); text-transform: uppercase; }
  .small { padding: 1px 8px; font-size: var(--fs-11); }
  .option { flex: none; display: flex; gap: var(--sp-2); align-items: flex-end; padding: var(--sp-2) var(--sp-3); border-bottom: var(--lw-thin) solid var(--rule); }
  .option label { flex: 1; display: flex; flex-direction: column; gap: 2px; font-size: var(--fs-11); color: var(--ink-3); }
  .option select { font-size: var(--fs-12); padding: 2px 6px; }
  .gear { position: relative; padding: 2px 8px; font-size: var(--fs-12); white-space: nowrap; }
  .gdot { position: absolute; top: -5px; right: -4px; font-size: 10px; color: var(--ink); }
  .steps { flex: 1; min-height: 0; overflow: auto; list-style: none; margin: 0; padding: 0; }
  /* A row is a grid so a switch can sit beside the step's button, which stays the row's first child. */
  .steps > li { display: grid; grid-template-columns: 1fr auto; border-bottom: var(--lw-thin) solid var(--rule); }
  .steps > li > .head, .steps > li > .body { grid-column: 1 / -1; }
  .steps > li.switched > .head { grid-column: 1; }
  .switch { display: flex; align-items: center; padding: 0 var(--sp-3) 0 0; cursor: pointer; }
  .switch input { margin: 0; cursor: pointer; }
  li.off .name, li.off .n { color: var(--ink-3); border-color: var(--ink-3); }
  .head { display: flex; gap: var(--sp-2); align-items: center; width: 100%; padding: var(--sp-2) var(--sp-3); text-align: left; border: 0; border-radius: 0; background: transparent; cursor: pointer; }
  .head:hover { background: var(--surface-2); }
  li.open > .head { background: var(--accent-soft); box-shadow: inset 3px 0 0 var(--ink); }
  .n { flex: none; width: 1.5em; height: 1.5em; display: grid; place-items: center; border: var(--lw-thin) solid var(--ink); border-radius: 50%; font: 600 var(--fs-11) var(--font-ui); }
  .text { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .name { font: 600 var(--fs-13) var(--font-ui); }
  .summary { font-size: var(--fs-11); color: var(--ink-3); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .body { padding: var(--sp-1) var(--sp-3) var(--sp-3); }
  .body[hidden] { display: none; }
  .tools { display: flex; gap: var(--sp-2); align-items: center; margin-bottom: var(--sp-2); font-size: var(--fs-11); color: var(--ink-3); }
  .grow { flex: 1; }
  .needs { margin: var(--sp-2) 0 0; font-size: var(--fs-12); color: var(--warn); }
  /* A word, a shape and a colour on every chip, as the stage chips were. */
  .chip { flex: none; display: inline-flex; gap: 3px; font-size: var(--fs-11); font-weight: 600; padding: 1px 7px; border-radius: var(--radius); color: var(--ink-3); background: var(--surface-2); white-space: nowrap; }
  /* The shape comes from CSS, so the word stays the chip's only text. */
  .chip.not_run::before { content: "○"; }
  .chip.fresh { color: var(--pass); background: var(--pass-soft); }
  .chip.fresh::before { content: "✓"; }
  .chip.stale { color: var(--warn); background: var(--warn-soft); }
  .chip.stale::before { content: "!"; }
  .chip.running { color: var(--ink); background: var(--accent-soft); }
  .chip.running::before { content: "…"; }
  .chip.off::before { content: "–"; }
  li.only { display: flex; justify-content: space-between; gap: var(--sp-2); padding: var(--sp-1) var(--sp-3); font-size: var(--fs-13); }
  li.only .chip { background: transparent; font-weight: 400; }
  .edge { position: absolute; touch-action: none; }
  .edge.left { left: 0; top: 0; bottom: 0; width: 5px; cursor: ew-resize; }
  .edge.right { right: 0; top: 0; bottom: 0; width: 5px; cursor: ew-resize; }
  .edge.bottom { left: 0; right: 0; bottom: 0; height: 5px; cursor: ns-resize; }
  .edge.corner { right: 0; bottom: 0; width: 12px; height: 12px; cursor: nwse-resize; }
  .strip { display: flex; flex-direction: column; gap: 2px; padding: 3px; background: var(--surface); border: var(--lw-thin) solid var(--ink); border-radius: var(--radius-lg); }
  .num { width: 30px; height: 30px; padding: 0; font: 600 var(--fs-13) var(--font-ui); border-radius: var(--radius); color: var(--ink-3); background: var(--surface-2); }
  .num.fresh { color: var(--pass); background: var(--pass-soft); }
  .num.stale { color: var(--warn); background: var(--warn-soft); }
  .num.running { color: var(--ink); background: var(--accent-soft); }
</style>
