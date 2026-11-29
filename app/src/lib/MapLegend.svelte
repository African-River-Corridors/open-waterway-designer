<script lang="ts">
  // The map legend (spec 0032): a small floating box, moved by its title bar and closed by its button.
  // It sits in the part of the map the steps panel (left) and the results panel (bottom) leave free: its
  // place is kept from the steps panel's edge, and it is never taller than the room above the results panel.
  import { follow, storedRect, storeRect } from "./layout";
  import type { LegendEntry, LegendSymbol } from "./legend";

  let { entries, onClose }: { entries: LegendEntry[]; onClose: () => void } = $props();

  const W = 28;
  const H = 14;
  /** Where the box is, from the free area's top-left corner: remembered on this machine, never in the design. */
  let at = $state(storedRect("legend") ?? { x: 12, y: 12, w: 0, h: 0 });
  let box: HTMLElement;

  function grab(down: PointerEvent) {
    if (down.button !== 0 || (down.target as HTMLElement).closest("button")) return;
    down.preventDefault();
    const start = { ...at };
    const area = box.offsetParent as HTMLElement | null;
    const css = area ? getComputedStyle(area) : null;
    const left = parseFloat(css?.getPropertyValue("--steps-inset") ?? "") || 0;
    const below = parseFloat(css?.getPropertyValue("--results-inset") ?? "") || 0;
    const width = (area?.clientWidth ?? window.innerWidth) - left;
    const height = (area?.clientHeight ?? window.innerHeight) - below;
    follow(
      down,
      (dx, dy) => {
        at = { ...at, x: Math.round(Math.min(Math.max(start.x + dx, 0), Math.max(width - box.offsetWidth, 0))), y: Math.round(Math.min(Math.max(start.y + dy, 0), Math.max(height - 60, 0))) };
      },
      () => storeRect("legend", at),
    );
  }
  const dash = (s: LegendSymbol) => (s.kind === "line" && s.dash ? "4 3" : undefined);
  const DIAMOND = `${W / 2},1 ${W / 2 + 6},${H / 2} ${W / 2},${H - 1} ${W / 2 - 6},${H / 2}`;
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="legend" bind:this={box} data-testid="map-legend" aria-label="Legend" style:--x="{at.x}px" style:--y="{at.y}px" onkeydown={(e) => e.key === "Escape" && (e.stopPropagation(), onClose())}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <header data-testid="map-legend-bar" title="Drag to move" onpointerdown={grab}>
    <span>Legend</span>
    <button class="close" data-testid="map-legend-close" aria-label="Close the legend" title="Close" onclick={onClose}>×</button>
  </header>
  {#if entries.length}
    <ul>
      {#each entries as e (e.key)}
        {@const s = e.symbol}
        <li data-testid="legend-{e.key}" data-layer={e.layer} class:warn={e.warn} class:graded={s.kind === "ramp" || s.kind === "classes"}>
          {#if s.kind === "line" || s.kind === "fill" || s.kind === "point"}
            <svg class="chip" width={W} height={H} viewBox="0 0 {W} {H}" aria-hidden="true">
              {#if s.kind === "line"}
                {#if s.casing}<line x1="2" y1={H / 2} x2={W - 2} y2={H / 2} stroke={s.casing} stroke-width={s.casingWidth ?? s.width + 2} />{/if}
                <line data-testid="legend-symbol" data-map-layer={s.mapLayer} data-paint="line-color" x1="2" y1={H / 2} x2={W - 2} y2={H / 2} stroke={s.colour} stroke-width={s.width} stroke-opacity={s.opacity ?? 1} stroke-dasharray={dash(s)} />
              {:else if s.kind === "fill"}
                <rect data-testid="legend-symbol" data-map-layer={s.mapLayer} data-paint="fill-color" x="3" y="2" width={W - 6} height={H - 4} fill={s.colour} fill-opacity={s.opacity ?? 1} stroke={s.edge ?? "none"} stroke-width={s.edgeWidth ?? 1} />
              {:else if s.shape === "circle"}
                <circle data-testid="legend-symbol" data-map-layer={s.mapLayer} data-paint="fill" cx={W / 2} cy={H / 2} r="4" fill={s.fill} stroke={s.edge} stroke-width={s.edgeWidth ?? 1} />
              {:else if s.shape === "square"}
                <rect data-testid="legend-symbol" data-map-layer={s.mapLayer} data-paint="fill" x={W / 2 - 5} y={H / 2 - 5} width="10" height="10" fill={s.fill} stroke={s.edge} stroke-width={s.edgeWidth ?? 1.5} />
              {:else if s.shape === "diamond"}
                <polygon data-testid="legend-symbol" data-map-layer={s.mapLayer} data-paint="fill" points={DIAMOND} fill={s.fill} stroke={s.edge} stroke-width={s.edgeWidth ?? 1.5} />
              {:else}
                <circle cx={W / 2} cy={H / 2} r="6" fill={s.fill} stroke={s.edge} stroke-width="1.2" />
                <text x={W / 2} y={H / 2 + 0.5} fill="var(--fail)" text-anchor="middle" dominant-baseline="middle" font-size="9" font-weight="700">✕</text>
              {/if}
              {#if s.kind === "point" && s.letter}<text x={W / 2} y={H / 2 + 0.5} fill={s.edge} text-anchor="middle" dominant-baseline="middle" font-size="7" font-weight="700">{s.letter}</text>{/if}
            </svg>
            <span>{e.name}</span>
          {:else if s.kind === "ramp"}
            <span>{e.name}</span>
            <span class="ramp" data-testid="legend-{e.key}-scale" aria-hidden="true" style:background="linear-gradient(to right, {s.stops.map(([f, c]) => `${c} ${f * 100}%`).join(', ')})"></span>
            <span class="ends"><span>{s.from}</span><span>{s.to}</span></span>
          {:else if s.kind === "classes"}
            <span>{e.name}</span>
            {#each s.rows as r}
              <span class="row" data-testid="legend-{e.key}-row">{#each r.colours as c}<span class="swatch" style:background={c}></span>{/each}<span class="row-name">{r.name}</span></span>
            {/each}
            <span class="ends" data-testid="legend-{e.key}-scale">{#each s.ends as v}<span class="end">{v}</span>{/each}</span>
          {:else}
            <span>{e.name}</span>
          {/if}
        </li>
      {/each}
    </ul>
  {:else}
    <p class="empty" data-testid="map-legend-empty">Nothing in this view.</p>
  {/if}
</section>

<style>
  /* Over the steps and results panels' layer (z-index 3), and kept clear of them by its place: left of the
     steps panel's edge, and no lower than the results panel's top. */
  .legend { --top: max(0px, min(var(--y), calc(100% - var(--results-inset, 0px) - 80px))); position: absolute; z-index: 4; left: calc(var(--steps-inset, 0px) + var(--x)); top: var(--top); max-width: 300px; max-height: calc(100% - var(--results-inset, 0px) - var(--top) - 12px); display: flex; flex-direction: column; font-size: var(--fs-12); color: var(--ink); background: var(--surface); border: var(--lw-thin) solid var(--ink); border-radius: var(--radius); }
  header { flex: none; display: flex; align-items: center; justify-content: space-between; gap: var(--sp-2); padding: 2px var(--sp-1) 2px var(--sp-2); cursor: move; touch-action: none; user-select: none; background: var(--surface-2); border-bottom: var(--lw-thin) solid var(--rule-strong); font: 600 var(--fs-11) var(--font-ui); letter-spacing: var(--track-caps); text-transform: uppercase; }
  .close { width: 20px; height: 20px; padding: 0; line-height: 1; background: none; border: 0; color: var(--ink); cursor: pointer; font-size: var(--fs-12); }
  ul { margin: 0; padding: var(--sp-1) var(--sp-2); list-style: none; overflow-y: auto; min-height: 0; }
  li { display: flex; gap: var(--sp-2); align-items: center; margin: 3px 0; }
  li.warn { color: var(--warn); font-weight: 600; }
  li.graded { flex-direction: column; align-items: flex-start; gap: 2px; }
  /* The symbols of lines drawn pale on the imagery: shown on a small dark chip, as they look on the map. */
  .chip { flex: none; background: var(--hillshade); }
  .ramp { display: block; width: 132px; height: 10px; border: 1px solid var(--plate-ink); box-sizing: border-box; }
  .ends { display: flex; justify-content: space-between; width: 132px; font-size: var(--fs-11); color: var(--ink-3); }
  .row { display: flex; align-items: center; }
  .swatch { width: 24px; height: 10px; }
  .row-name { margin-left: var(--sp-2); }
  .ends .end { width: 24px; }
  .ends:has(.end) { justify-content: flex-start; width: auto; }
  .empty { margin: 0; padding: var(--sp-1) var(--sp-2); color: var(--ink-3); }
</style>
