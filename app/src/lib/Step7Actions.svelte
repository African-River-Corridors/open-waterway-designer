<script lang="ts">
  // Step 7's report and exports (spec 0031, part b), under its drawings: Make report (PDF, HTML or
  // Word), Download all sheets, and the GeoJSON and CSV exports. The reports and the sheets come from
  // the engine, as `owd report` and `owd draw` write them; the exports are the File menu's own.
  import * as api from "./api";
  import { platform } from "./platform";
  import { REPORT_FORMATS, REPORT_KINDS, SHEETS_NOTE, doneNote, formatLimit, reportAsk, reportHolds, runningNote, step7Actions, type ReportFormat, type ReportKind, type Step7Action } from "./step7Actions";

  let {
    design,
    line,
    option,
    lineName,
    rows,
    busy,
    onExport,
    onNotice,
    onError,
  }: {
    /** True while a design is open. */
    design: boolean;
    /** The design line the report and the sheets show (the table's row id); null: none yet. */
    line: string | null;
    /** The option the report and the sheets show, by id: the preferred one, else the active one. */
    option: string | null;
    /** The design line's name, as the table shows it. */
    lineName: string | null;
    /** The quantity table's rows: the exports need one. */
    rows: number;
    /** True while a step runs. */
    busy: boolean;
    /** The File menu's export, the same files. */
    onExport: (kind: "geojson" | "csv") => Promise<void>;
    onNotice: (message: string) => void;
    onError: (message: string) => void;
  } = $props();

  const where = platform().kind === "web" ? "web" : "desktop";
  let kind = $state<ReportKind>("screening");
  let format = $state<ReportFormat>("pdf");
  let running = $state<Step7Action | null>(null);
  const gates = $derived(step7Actions({ design, line, rows, busy, running }));
  const limit = $derived(formatLimit(format, where));

  async function run(action: Step7Action, work: () => Promise<void>) {
    running = action;
    try {
      await work();
    } catch (e) {
      onError(String(e));
    } finally {
      running = null;
    }
  }
  const makeReport = () =>
    run("report", async () => {
      const saved = await api.exportReport(option, reportAsk({ kind, format }, new Date()));
      if (saved) onNotice(doneNote("report", saved));
    });
  const downloadSheets = () =>
    run("sheets", async () => {
      if (!line || !option) return;
      const saved = await api.exportSheets(option);
      if (saved) onNotice(doneNote("sheets", saved));
    });
  const exportAs = (k: "geojson" | "csv") => run(k, () => onExport(k));
</script>

<section class="group" data-testid="step7-report">
  <h3>Report</h3>
  <div class="row">
    <label class="choice grow">
      Which report
      <select data-testid="step7-report-kind" bind:value={kind} disabled={!gates.report.enabled}>
        {#each REPORT_KINDS as k (k.value)}<option value={k.value}>{k.label}</option>{/each}
      </select>
    </label>
    <label class="choice">
      As
      <select data-testid="step7-report-format" bind:value={format} disabled={!gates.report.enabled}>
        {#each REPORT_FORMATS as f (f.value)}<option value={f.value}>{f.label}</option>{/each}
      </select>
    </label>
  </div>
  <p class="note" data-testid="step7-report-holds">{reportHolds(lineName, kind)}</p>
  <!-- A format the platform cannot make keeps its place in the list; this says why. -->
  {#if limit}<p class="note" data-testid="step7-format-limit">{limit}</p>{/if}
  <p class="row">
    <button class="primary" data-testid="step7-make-report" disabled={!gates.report.enabled || !!limit} title={gates.report.why ?? "Make the report and download it"} onclick={makeReport}>
      {running === "report" ? runningNote("report", format) : "Make report"}
    </button>
  </p>
  {#if gates.report.why && running !== "report"}<p class="note" data-testid="step7-report-why">{gates.report.why}</p>{/if}
</section>

<section class="group" data-testid="step7-sheets">
  <p class="row">
    <button data-testid="step7-download-sheets" disabled={!gates.sheets.enabled} title={gates.sheets.why ?? "Each sheet as PDF, the same files as owd draw writes"} onclick={downloadSheets}>
      {running === "sheets" ? runningNote("sheets") : "Download all sheets"}
    </button>
  </p>
  <p class="note" data-testid="step7-sheets-pdf-note">{SHEETS_NOTE}</p>
  {#if gates.sheets.why && running !== "sheets"}<p class="note" data-testid="step7-sheets-why">{gates.sheets.why}</p>{/if}
</section>

<section class="group" data-testid="step7-exports">
  <h3>Exports</h3>
  <p class="row">
    <button data-testid="step7-export-geojson" disabled={!gates.geojson.enabled} title="Design line options as GeoJSON (WGS84), with their checks" onclick={() => exportAs("geojson")}>Export GeoJSON</button>
    <button data-testid="step7-export-csv" disabled={!gates.csv.enabled} title="The quantity table as CSV" onclick={() => exportAs("csv")}>Export CSV</button>
  </p>
  {#if gates.geojson.why && !running}<p class="note" data-testid="step7-exports-why">{gates.geojson.why}</p>{/if}
</section>

<style>
  .group { margin-top: var(--sp-3); }
  h3 { margin: 0; font: 600 var(--fs-12) var(--font-ui); }
  .row { display: flex; gap: var(--sp-2); align-items: flex-end; margin: var(--sp-1) 0 0; }
  .grow { flex: 1; min-width: 0; }
  .choice { display: flex; flex-direction: column; gap: 3px; font-size: var(--fs-12); color: var(--ink-2); }
  select { font-size: var(--fs-12); padding: 3px 6px; }
  .note { margin: var(--sp-1) 0 0; font-size: var(--fs-12); color: var(--ink-3); }
</style>
