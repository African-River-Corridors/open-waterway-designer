// Step 7's actions (spec 0031, part b): Make report, Download all sheets, and the GeoJSON and CSV
// exports. What each offers, when each is open, and what it says. Pure: no Svelte, no session, so the
// rules are tested without a browser. The files come from the engine, as `owd report` and `owd draw`
// write them; the exports are the File menu's.
import type { ReportAsk } from "./api";

/** The words every report, sheet and export carries. */
export const NOTICE = "Screening — not for construction";

export type ReportFormat = "pdf" | "html" | "docx";
export type ReportKind = "screening" | "quantities" | "sections" | "run";
export type Step7Action = "report" | "sheets" | "geojson" | "csv";

export const REPORT_FORMATS: { value: ReportFormat; label: string }[] = [
  { value: "pdf", label: "PDF" },
  { value: "html", label: "HTML" },
  { value: "docx", label: "Word" },
];

/** The screening report first: it is the one a study ends with. */
export const REPORT_KINDS: { value: ReportKind; label: string }[] = [
  { value: "screening", label: "Screening report" },
  { value: "quantities", label: "Quantity schedule" },
  { value: "sections", label: "Section pack" },
  { value: "run", label: "Run report" },
];

/** Step 7 asks for one kind in one format, as a draft at revision A, dated today. The Sheets view's
 * Report form keeps the full document control. */
export const reportAsk = (choice: { kind: ReportKind; format: ReportFormat }, today: Date): ReportAsk => ({
  kind: choice.kind,
  format: choice.format,
  revision: "A",
  status: "draft",
  prepared: "",
  date: today.toISOString().slice(0, 10),
});

/** What the report holds: the design line it reports in full, or the design when there is no line. */
export function reportHolds(line: string | null, kind: ReportKind): string {
  const name = REPORT_KINDS.find((k) => k.value === kind)!.label.toLowerCase();
  const of = line ? `design line ${line}, in full` : "the design";
  return `The ${name} of ${of}. It says "${NOTICE}" on every page.`;
}

/** Why a format cannot be made where the app runs, or null when it can. The engine makes all three in
 * the browser and on the desktop; a platform that cannot make one names it here, and the app says so
 * beside the button rather than hide it. */
export function formatLimit(_format: ReportFormat, _platform: "web" | "desktop"): string | null {
  return null;
}

/** The engine gives each sheet as its own PDF; it does not join them. */
export const SHEETS_NOTE = "One PDF per sheet, as owd draw writes them. One joined PDF needs new engine work.";

const FORMAT_LABEL = Object.fromEntries(REPORT_FORMATS.map((f) => [f.value, f.label])) as Record<ReportFormat, string>;
const ACTION_WORD: Record<Step7Action, string> = { report: "the report", sheets: "the sheets", geojson: "the GeoJSON export", csv: "the CSV export" };

export function runningNote(action: Step7Action, format: ReportFormat = "pdf"): string {
  if (action === "report") return `Making the ${FORMAT_LABEL[format]} report…`;
  if (action === "sheets") return "Making the sheets' PDFs…";
  return `Making ${ACTION_WORD[action]}…`;
}

/** `where`: what the platform says it saved (file names, or a count, or a project folder path). */
export function doneNote(action: "report" | "sheets", where: string): string {
  return action === "report" ? `Report made: ${where}. It says "${NOTICE}".` : `Sheets made as PDF: ${where}. Each says "${NOTICE}".`;
}

export type Gate = { enabled: boolean; why: string | null };

/** When each action is open. `design`: a design is open; `line`: its design line (the table's row id);
 * `rows`: the quantity table's rows; `busy`: a step is running; `running`: a step 7 action is running. */
export function step7Actions(s: { design: boolean; line: string | null; rows: number; busy: boolean; running: Step7Action | null }): Record<Step7Action, Gate> {
  const open: Gate = { enabled: true, why: null };
  const shut = (why: string): Gate => ({ enabled: false, why });
  const wait = s.busy ? shut("Wait for the step that is running.") : s.running ? shut(`Wait for ${ACTION_WORD[s.running]} to finish.`) : null;
  const exports = wait ?? (s.rows ? open : shut("Run step 3 for a design line: the exports hold it."));
  return {
    report: wait ?? (s.design ? open : shut("Open a design first.")),
    sheets: wait ?? (s.line ? open : shut("Run step 3 for a design line: the sheets draw it.")),
    geojson: exports,
    csv: exports,
  };
}
