// The steps panel (spec 0021): eight steps in the order of work, each with a status and a one-line
// summary. Step 4b, Refine the line (spec 0034), sits between 4 and 5 so the later steps keep their
// numbers. Pure: no Svelte, no session, so the rules are tested without a browser.
import type { OptionTable, Snapshot, StageName, StageState } from "./api";

export type StepNumber = 1 | 2 | 3 | 4 | "4b" | 5 | 6 | 7;
/** A step's status: a stage's three, and running; and off, for step 4b while it is switched off. */
export type StepStatus = StageState | "running" | "off";

export interface Step {
  n: StepNumber;
  name: string;
  /** The session stage the step runs, if it runs one. */
  stage: StageName | null;
  /** True for the steps that wait for Run; the others run by themselves. */
  waits: boolean;
}

export const STEPS: Step[] = [
  { n: 1, name: "Project and data", stage: null, waits: false },
  { n: 2, name: "Vessel and channel", stage: "sizing", waits: false },
  { n: 3, name: "Design line", stage: "alignment", waits: true },
  { n: 4, name: "Weirs and pools", stage: "optimise", waits: true },
  { n: "4b", name: "Refine the line", stage: "refine", waits: true },
  { n: 5, name: "Quantities", stage: "volumes", waits: true },
  { n: 6, name: "Checks", stage: null, waits: false },
  { n: 7, name: "Drawings and report", stage: null, waits: false },
];

/** Each status is a word (and, on the screen, a shape and a colour). */
export const STATUS_WORD: Record<StepStatus, string> = { not_run: "not run", fresh: "up to date", stale: "out of date", running: "running", off: "off" };

/** True when the design holds some of the river: a bank, the centreline or the polygon. */
export const hasRiver = (snap: Snapshot | null) => {
  const i = snap?.document.inputs;
  return !!i && !!(i.centreline || i.river_polygon || i.left_bank || i.right_bank);
};
/** True when the design has a design line: the alignment's, or the line the optimise stage left. */
export const hasLine = (snap: Snapshot | null) => !!(snap?.document.stages.alignment.results || snap?.document.stages.optimise.results);

/** True when step 4b is switched on (spec 0034): the design's `stages.refine.settings.enabled`. */
export const refineOn = (snap: Snapshot | null) => snap?.document.stages.refine?.settings?.enabled === true;

/** A design option (spec 0028): its id and the name the picker shows. */
export interface StudyOption {
  id: string;
  name: string;
}

/** The active option: the one the option picker names and the steps work on, as the session names it
 * (format 0.6). With no design open, none. */
export const activeOption = (snap: Snapshot | null): StudyOption | null => snap?.active_option ?? null;

/** The option step 7's drawings and report come from (spec 0031): the preferred one, or the active
 * one when none is preferred. */
export const sheetOption = (snap: Snapshot | null): StudyOption | null => snap?.preferred_option ?? activeOption(snap);

/** A step's status. The stages' come from the session; Checks and Drawings follow the design line's table. */
export function stepStatus(step: Step, snap: Snapshot | null, table: OptionTable | null, busy: StageName | null): StepStatus {
  if (step.stage && busy === step.stage) return "running";
  // The refine stage is not one of the four: the session gives its status beside them.
  if (step.stage === "refine") return refineOn(snap) ? (snap?.refine_status ?? "not_run") : "off";
  if (step.stage) return snap?.stages.find((s) => s.name === step.stage)?.status ?? "not_run";
  if (step.n === 1) return hasRiver(snap) ? "fresh" : "not_run";
  if (step.n === 6) return table && (table.checks.length || table.rows.length) ? "fresh" : "not_run";
  return table?.rows.length ? "fresh" : "not_run";
}

/** Why a step cannot run yet, in one line; null when it can. */
export function stepNeeds(step: Step, snap: Snapshot | null): string | null {
  if (step.n === 3 && !hasRiver(snap)) return "Needs the river: load it in step 1";
  if (step.n === 3 && snap?.stages.find((s) => s.name === "sizing")?.status === "not_run") return "Needs a vessel: choose one in step 2";
  if ((step.n === 4 || step.n === 5) && !hasLine(snap)) return "Needs a design line: run step 3";
  if (step.n === "4b" && refineOn(snap) && !snap?.document.stages.optimise.results) return "Needs the weirs and pools: run step 4";
  // The quantities run the refine stage first while it is on, and it starts from step 4's weirs (#584).
  if (step.n === 5 && refineOn(snap) && !snap?.document.stages.optimise.results) return "Waits on step 4b, which needs the weirs and pools: run step 4, or switch 4b off";
  return null;
}

const METHOD: Record<string, string> = { rolling_circle: "Rolling circle", reroute: "Re-route", river_following: "River-following" };
const m3 = (x: number | null | undefined) => (x == null ? "–" : `${Math.round(x).toLocaleString("en")} m³`);
/** A change in per cent, signed, one decimal: "−4.2 %", "+0.5 %". */
const pct = (from: number, to: number) => {
  const x = (100 * (to - from)) / from;
  return `${x < 0 ? "−" : "+"}${Math.abs(x).toFixed(1)} %`;
};

/** Step 4b's summary: how many windows changed, and the cut (on plan area, the cost) against step 4's line. */
function refineSummary(snap: Snapshot | null): string {
  if (!refineOn(snap)) return "off: Quantities measure the weir step's line";
  const d = snap?.document.stages.refine?.results?.design_line?.details;
  if (!d || snap?.refine_status === "not_run") return "";
  const changed = `${d.n_adopted} of ${d.n_windows} windows changed`;
  const [a, b] = [d.totals?.start, d.totals?.result];
  if (a?.total_m3 != null && b?.total_m3 != null && a.total_m3 > 0) return `${changed}, cut ${pct(a.total_m3, b.total_m3)}`;
  if (a?.cost != null && b?.cost != null && a.cost > 0) return `${changed}, cost ${pct(a.cost, b.cost)}`;
  return changed;
}

/** The one-line summary of a step's result; empty when it has none yet. */
export function stepSummary(step: Step, snap: Snapshot | null, table: OptionTable | null): string {
  const doc = snap?.document;
  const row = table?.rows[0];
  switch (step.n) {
    case 1: {
      const i = doc?.inputs;
      if (!i) return "";
      const have = [i.centreline && "centreline", i.river_polygon && "river polygon", (i.left_bank || i.right_bank) && "banks", i.dem && "DEM", i.water_level && "water level"].filter(Boolean);
      return have.length ? `${have.join(", ")}`.replace(/^./, (c) => c.toUpperCase()) : "No river yet";
    }
    case 2: {
      const s = doc?.stages.sizing.results;
      if (!s) return "";
      const vessel = s.vessel_label ?? s.vessel_standard_id ?? "Custom vessel";
      return `${vessel}: bottom ${s.bottom_width_straight_m.toFixed(1)} m, depth ${s.design_depth_m.toFixed(2)} m, R_min ${s.min_bend_radius_m.toFixed(0)} m`;
    }
    case 3: {
      const line = doc?.stages.alignment.results;
      if (!line) return "";
      const least = row?.min_radius_m != null ? `, least radius ${row.min_radius_m.toFixed(0)} m` : "";
      return `${METHOD[line.method] ?? line.method}${least}`;
    }
    case 4: {
      if (!doc?.stages.optimise.results) return "";
      const weirs = (doc.stages.optimise.results as { cascade?: { weirs?: unknown[] } }).cascade?.weirs;
      return `Weirs and pool lattice${Array.isArray(weirs) ? `, ${weirs.length} weir${weirs.length === 1 ? "" : "s"}` : ""}`;
    }
    case "4b":
      return refineSummary(snap);
    case 5:
      return row && (row.dredge_m3 != null || row.dry_cut_m3 != null) ? `Dredge ${m3(row.dredge_m3)}, dry cut ${m3(row.dry_cut_m3)}` : "";
    case 6: {
      if (!table?.checks.length) return "";
      const failed = table.checks.filter((c) => !c.passed).length;
      return failed ? `${failed} of ${table.checks.length} checks fail` : `All ${table.checks.length} checks pass`;
    }
    case 7:
      return table?.rows.length ? "Sheets, report and exports" : "";
  }
}
