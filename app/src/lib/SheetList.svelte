<script lang="ts">
  // Step 7's drawings (spec 0031, part a): one row and a small preview per sheet, under a heading that
  // names the option. A click opens the Sheets view at that sheet. The sheets come from the same
  // builder as `owd draw` and the Sheets view; they are drawn only while step 7 is open.
  import * as api from "./api";
  import type { OptionTable, SheetPage } from "./api";
  import { sheetHeading, sheetNote, sheetRows } from "./sheetList";
  import type { StudyOption } from "./steps";

  let {
    line,
    option,
    table,
    open,
    onOpen,
  }: {
    /** The design line the sheets draw (the table's row id); null: none yet. */
    line: string | null;
    /** The option the heading names and the sheets draw: the preferred one, else the active one. */
    option: StudyOption | null;
    /** The design line's table: a new one after each run, so the sheets are drawn again. */
    table: OptionTable | null;
    /** True while step 7 is open. */
    open: boolean;
    /** Open the Sheets view at a sheet, by its number. */
    onOpen: (number: string) => void;
  } = $props();

  let pages = $state<SheetPage[] | null>(null);
  let error = $state<string | null>(null);
  let drawnFor: { line: string; option: string | null; table: OptionTable | null } | null = null;
  let asked = 0;

  $effect(() => {
    const [id, t, o] = [line, table, option?.id ?? null];
    if (!open || (drawnFor && drawnFor.line === id && drawnFor.option === o && drawnFor.table === t)) return;
    const ask = ++asked;
    pages = null;
    error = null;
    drawnFor = id ? { line: id, option: o, table: t } : null;
    if (!id || !o) return;
    api.sheets(o).then(
      (p) => {
        if (ask === asked) pages = p;
      },
      (e) => {
        if (ask !== asked) return;
        error = String(e);
        drawnFor = null;
      },
    );
  });

  const rows = $derived(sheetRows(pages));
  const note = $derived(sheetNote({ line, pages, error }));
</script>

<section class="drawings" data-testid="step7-drawings">
  <h3 data-testid="step7-heading">{sheetHeading(option)}</h3>
  {#if note}<p class="note" data-testid="step7-sheets-note">{note}</p>{/if}
  {#if rows.length}
    <ul data-testid="step7-sheet-list">
      {#each rows as r (r.number)}
        <li>
          <button class="sheet" data-testid="step7-sheet" data-number={r.number} aria-label={r.label} title={r.label} onclick={() => onOpen(r.number)}>
            <!-- The sheet as the builder drew it, small: never tinted or inverted. -->
            <img class="preview" src={r.preview} alt="" data-testid="step7-preview" />
            <span class="text">
              <span class="number">{r.number}</span>
              <span class="title">{r.title}</span>
              {#if r.warnings}<span class="warn">{r.warnings} warning{r.warnings === 1 ? "" : "s"}</span>{/if}
            </span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  h3 { margin: 0; font: 600 var(--fs-12) var(--font-ui); }
  .note { margin: var(--sp-1) 0 0; font-size: var(--fs-12); color: var(--ink-3); }
  ul { list-style: none; margin: var(--sp-1) 0 0; padding: 0; display: flex; flex-direction: column; gap: var(--sp-1); }
  .sheet { width: 100%; display: flex; gap: var(--sp-2); align-items: center; text-align: left; padding: var(--sp-1); }
  .preview { flex: none; width: 72px; height: 51px; object-fit: contain; background: var(--sheet); box-shadow: 0 0 0 var(--lw-thin) var(--ink); }
  .text { display: flex; flex-direction: column; gap: 1px; min-width: 0; }
  .number { font-size: var(--fs-12); font-variant-numeric: tabular-nums; }
  .title { font-size: var(--fs-11); color: var(--ink-3); overflow: hidden; text-overflow: ellipsis; }
  .warn { font-size: var(--fs-11); color: var(--ink-3); }
</style>
