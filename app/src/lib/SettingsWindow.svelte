<script lang="ts">
  // A step's settings window (spec 0022): it floats over the map and can be moved. Changes are held
  // here until Apply, which sends them all at once; Cancel or Escape throws them away. A dot marks a
  // setting that is not at its default; Reset to defaults (held until Apply) sits at the bottom and
  // sets back only the settings of the method in use, never the method (spec 0034). A refused value
  // is marked on its field with the reason, and Apply is greyed until it is fixed.
  import { tick, type Snippet } from "svelte";
  import FloatPanel from "./FloatPanel.svelte";
  import { changed, defaults, methodInUse, notDefault, refusals, resetWords, type Field, type Values } from "./settings";

  let {
    title,
    fields,
    stored,
    busy,
    onApply,
    onClose,
    returnFocus = null,
    method = null,
    extra,
  }: {
    title: string;
    fields: Field[];
    /** The settings as the design holds them now. */
    stored: Values;
    /** A stage is running or a file action is: Apply waits. */
    busy: boolean;
    /** Send the held changes; the window closes when it resolves to true. */
    onApply: (held: Values) => Promise<boolean>;
    onClose: () => void;
    returnFocus?: HTMLElement | null;
    /** The method the step chooses outside this window (step 3's line method), when it has one. */
    method?: string | null;
    /** Settings of their own kind above the fields (step 2's Rule Sets and vessel), with their own held state. */
    extra?: { body: Snippet; changed: boolean; reset: () => void; apply: () => Promise<boolean> };
  } = $props();

  // The held values start from the design's; the window is made anew each time it opens.
  // svelte-ignore state_referenced_locally
  let held = $state<Values>({ ...stored });
  let reasons = $derived(refusals(fields, held));
  let anyChange = $derived(changed(fields, held, stored).length > 0 || !!extra?.changed);
  let canApply = $derived(!busy && anyChange && Object.keys(reasons).length === 0);
  let groups = $derived([...new Set(fields.map((f) => f.group))]);
  let resetLabel = $derived(resetWords(methodInUse(fields, held, method)));

  let panel = $state<FloatPanel | undefined>();
  $effect(() => {
    if (panel) tick().then(() => panel?.focus());
  });

  function reset() {
    held = defaults(fields, held, method);
    extra?.reset();
  }
  let applying = $state(false);
  async function apply() {
    if (!canApply) return;
    applying = true;
    try {
      const ok = (extra ? await extra.apply() : true) && (await onApply({ ...held }));
      if (ok) onClose();
    } finally {
      applying = false;
    }
  }
</script>

<FloatPanel bind:this={panel} id="settings" {title} place={(w, h) => ({ x: Math.max((w - 440) / 2, 12), y: 24, w: Math.min(440, w - 24), h: Math.min(620, h - 48) })} {onClose} {returnFocus}>
  <div class="body">
    {#if extra}{@render extra.body()}{/if}
    {#each groups as g (g)}
      <fieldset>
        <legend>{g}</legend>
        {#each fields.filter((f) => f.group === g) as f (f.id)}
          <div class="field" data-field={f.id}>
            {#if f.kind === "tick"}
              <label class="tick">
                <input type="checkbox" data-testid={f.id} checked={held[f.id] === true} onchange={(e) => (held[f.id] = e.currentTarget.checked)} />
                <span>{f.label}</span>
                {#if notDefault(f, held[f.id])}<span class="dot" data-dot data-testid="{f.id}-dot" title="Not at its default">●</span>{/if}
              </label>
            {:else}
              <label for="setting-{f.id}">
                <span>{f.label}{#if f.unit} <span class="unit">({f.unit})</span>{/if}</span>
                {#if notDefault(f, held[f.id])}<span class="dot" data-dot data-testid="{f.id}-dot" title="Not at its default">●</span>{/if}
              </label>
              {#if f.kind === "choice"}
                <select id="setting-{f.id}" data-testid={f.id} value={held[f.id]} onchange={(e) => (held[f.id] = e.currentTarget.value)}>
                  {#each f.options ?? [] as o (o.value)}<option value={o.value}>{o.label}</option>{/each}
                </select>
              {:else if f.kind === "lines"}
                <textarea id="setting-{f.id}" data-testid={f.id} rows="2" value={held[f.id] as string} oninput={(e) => (held[f.id] = e.currentTarget.value)}></textarea>
              {:else}
                <input id="setting-{f.id}" type="text" inputmode={f.kind === "number" ? "decimal" : undefined} data-testid={f.id} value={held[f.id] as string} aria-invalid={reasons[f.id] ? "true" : undefined} oninput={(e) => (held[f.id] = e.currentTarget.value)} />
              {/if}
              {#if reasons[f.id]}<span class="refused" role="alert" data-testid="{f.id}-error">{reasons[f.id]}</span>{/if}
            {/if}
            {#if f.help}<span class="help" data-testid="{f.id}-help">{f.help}</span>{/if}
          </div>
        {/each}
      </fieldset>
    {/each}
  </div>
  <footer>
    <button data-testid="settings-reset" onclick={reset} title="Set the settings of the method in use back to their defaults; the method stays. Nothing is sent until Apply.">{resetLabel}</button>
    <span class="grow"></span>
    <button data-testid="settings-cancel" onclick={onClose} title="Close without applying (Escape)">Cancel</button>
    <button class="primary" data-testid="settings-apply" disabled={!canApply || applying} onclick={apply} title="Send the changes; the steps they affect go out of date">Apply</button>
  </footer>
</FloatPanel>

<style>
  .body { flex: 1; min-height: 0; overflow: auto; padding: var(--sp-2) var(--sp-3); background: var(--surface); }
  fieldset { border: 0; border-top: var(--lw-thin) solid var(--rule-strong); margin: var(--sp-2) 0 0; padding: var(--sp-1) 0 0; }
  legend { font: 600 var(--fs-11) var(--font-ui); letter-spacing: var(--track-caps); text-transform: uppercase; color: var(--ink-2); padding-right: var(--sp-1); }
  .field { display: flex; flex-direction: column; gap: 3px; margin: var(--sp-2) 0; font-size: var(--fs-12); color: var(--ink-2); }
  .field label { display: flex; gap: var(--sp-1); align-items: center; }
  .field label.tick input { margin: 0; }
  .unit { margin-left: 0.3em; color: var(--ink-3); }
  .field input[type="text"], .field select, .field textarea { font-size: var(--fs-12); max-width: 16em; }
  .field textarea { max-width: none; }
  .help { color: var(--ink-3); font-size: var(--fs-11); }
  .dot { color: var(--ink); font-size: var(--fs-11); }
  .refused { color: var(--fail); font-size: var(--fs-12); }
  input[aria-invalid="true"] { border-color: var(--fail); }
  footer { flex: none; display: flex; gap: var(--sp-2); align-items: center; padding: var(--sp-2) var(--sp-3) var(--sp-3); border-top: var(--lw-thin) solid var(--rule-strong); background: var(--surface); }
  .grow { flex: 1; }
</style>
