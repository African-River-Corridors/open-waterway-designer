// The results panel (spec 0023): its tabs, whether each has something in it, and the design summary.
// Pure: no Svelte, no session, so the rules are tested without a browser.
import type { BuildingConflicts, CascadeFlood, LonLat, MapOption, MapStructures, OptionTable, Snapshot, StageName, StageState, WindowRow } from "./api";

export type TabId = "summary" | "options" | "pools" | "stretches" | "windows" | "cuts" | "checks" | "structures";

export interface Tab {
  id: TabId;
  name: string;
}

export const TABS: Tab[] = [
  { id: "summary", name: "Summary" },
  { id: "options", name: "Options" },
  { id: "pools", name: "Weirs and pools" },
  { id: "stretches", name: "Stretches" },
  { id: "windows", name: "Windows" },
  { id: "cuts", name: "Cut-throughs" },
  { id: "checks", name: "Checks" },
  { id: "structures", name: "Structures" },
];

/** What the panel reads: the design and what the session gives besides it. */
export interface ResultsInput {
  snap: Snapshot | null;
  table: OptionTable | null;
  /** The design line on the map (its length), if any. */
  line: MapOption | null;
  structures: MapStructures | null;
  conflicts: BuildingConflicts | null;
  /** Where the design vessel's swept path leaves the channel bottom (spec 0024), in words; null with no vessel on a line. */
  swept?: string | null;
}

const statusOf = (snap: Snapshot | null, stage: StageName): StageState => snap?.stages.find((s) => s.name === stage)?.status ?? "not_run";

type OptimiseResults = { cascade?: { flood?: CascadeFlood } };
const optimiseResults = (snap: Snapshot | null) => (snap?.document.stages.optimise.results ?? null) as OptimiseResults | null;
/** The flooded land of the pools; null unless a flood setting was on for the run. */
export const floodOf = (snap: Snapshot | null) => optimiseResults(snap)?.cascade?.flood ?? null;
/** The window optimiser's windows: step 4b's records (spec 0034); null until it has run. */
export const windowsOf = (snap: Snapshot | null): WindowRow[] | null => snap?.document.stages.refine?.results?.design_line?.details?.windows ?? null;
export const riverFollowingOf = (snap: Snapshot | null) => snap?.document.stages.alignment.results?.river_following ?? null;
export const screeningOf = (snap: Snapshot | null) => snap?.document.stages.volumes.results?.screening ?? null;

/** Why a tab has nothing in it, in one line; null when it has something. */
export function tabEmpty(tab: TabId, x: ResultsInput): string | null {
  switch (tab) {
    case "summary":
      return null;
    case "options":
      return "Design options come later: for now a study has one design.";
    case "pools":
      if (statusOf(x.snap, "optimise") === "not_run" || !x.snap?.document.stages.optimise.results) return "Run step 4 to place the weirs and their pools.";
      return x.structures?.pools.length ? null : "Step 4 placed no weirs: the line has one pool.";
    case "stretches":
      return screeningOf(x.snap) ? null : "Run step 5 to find the constraint stretches.";
    case "windows":
      return windowsOf(x.snap) ? null : "Switch on step 4b, Refine the line, and run it.";
    case "cuts":
      return riverFollowingOf(x.snap) ? null : "Run step 3 with the river-following method.";
    case "checks":
      return x.table?.checks.length ? null : "Run step 3 to check the design line.";
    case "structures":
      if (x.snap?.structures_layer && !x.snap.structures_layer.attached) return "The structures layer the design names is missing: load it again in step 1.";
      return x.snap?.structures_layer?.structures?.length ? null : "Load a structures layer in step 1, or add a structure there.";
  }
}

/** One number of the summary: its value as shown, or null with the reason. */
export interface Item {
  key: string;
  label: string;
  /** The number as shown, unit and all; null: "–" with `why`. */
  value: string | null;
  why?: string;
}
export interface Group {
  id: "verdict" | "line" | "cut" | "weirs" | "land" | "stretches" | "limits";
  title: string;
  /** A number in the group comes from a step that is out of date. */
  stale: boolean;
  items: Item[];
}

const whole = (x: number) => Math.round(x).toLocaleString("en");
const VERDICT: Record<string, string> = { "navigable-as-is": "navigable as is", "navigable-with-works": "navigable with works", "not-navigable": "not navigable" };

/** The design summary, grouped; each number with its unit, or "–" with the reason. */
export function summary(x: ResultsInput): Group[] {
  const { snap, table } = x;
  const row = table?.rows[0];
  const st = (s: StageName) => statusOf(snap, s);
  const item = (key: string, label: string, value: string | null, why: string): Item => (value == null ? { key, label, value: null, why } : { key, label, value });
  const num = (v: number | null | undefined, f: (n: number) => string) => (v == null || !Number.isFinite(v) ? null : f(v));

  // Verdict, vessel and rule set.
  const sizing = snap?.document.stages.sizing.results ?? null;
  const screening = screeningOf(snap);
  const verdict = row?.verdict ?? screening?.verdict ?? null;
  const vessel = sizing ? (sizing.vessel_label ?? sizing.vessel_standard_id ?? "Custom vessel") : null;
  const verdictGroup: Group = {
    id: "verdict",
    title: "Verdict",
    stale: st("volumes") === "stale" || st("sizing") === "stale",
    items: [
      item("verdict", "Verdict", verdict ? VERDICT[verdict] ?? verdict : null, "Run step 5"),
      ...(verdict && row?.verdict_reason ? [{ key: "verdict-reason", label: "Why", value: row.verdict_reason }] : []),
      item("vessel", "Vessel", vessel, "Choose a vessel in step 2"),
      item("rule-set", "Rule set", sizing?.rule_sets ?? null, "Choose a vessel in step 2"),
    ],
  };

  // The design line.
  const lineRan = !!snap?.document.stages.alignment.results || !!snap?.document.stages.optimise.results;
  const noLine = "Run step 3";
  const rf = riverFollowingOf(snap);
  const line: Group = {
    id: "line",
    title: "Line",
    stale: st("alignment") === "stale" || st("optimise") === "stale",
    items: [
      item("length", "Length", lineRan ? num(x.line?.length_m, (v) => `${whole(v)} m`) : null, noLine),
      item("least-radius", "Least radius", lineRan ? num(row?.min_radius_m, (v) => `${v.toFixed(0)} m`) : null, noLine),
      item("bends-held", "Bends held at the least radius", rf ? String(rf.seed.bends.filter((b) => b.tight).length) : null, lineRan ? "The river-following line records this" : noLine),
      item("swept-outside", "Swept path outside the channel", x.swept ?? null, lineRan ? "Choose a vessel in step 2" : noLine),
    ],
  };

  // The cut.
  const volumes = st("volumes") !== "not_run" && !!row && (row.dredge_m3 != null || row.dry_cut_m3 != null);
  const noCut = "Run step 5";
  const cut: Group = {
    id: "cut",
    title: "Cut",
    stale: st("volumes") === "stale",
    items: [
      item("dredge", "Dredge", volumes ? num(row?.dredge_m3, (v) => `${whole(v)} m³`) : null, noCut),
      item("dry-cut", "Dry cut", volumes ? num(row?.dry_cut_m3, (v) => `${whole(v)} m³`) : null, noCut),
      item("tallest-face", "Tallest cut face", volumes ? num(row?.tallest_face_m, (v) => `${v.toFixed(1)} m`) : null, noCut),
    ],
  };

  // The weirs and their pools.
  const optimised = st("optimise") !== "not_run" && !!snap?.document.stages.optimise.results;
  const weirs = optimised ? (x.structures?.weirs ?? []) : null;
  const lifts = weirs?.map((w) => w.lift_m) ?? [];
  const noWeirs = "Run step 4";
  const weirGroup: Group = {
    id: "weirs",
    title: "Weirs",
    stale: st("optimise") === "stale",
    items: [
      item("weirs", "Weirs", weirs ? String(weirs.length) : null, noWeirs),
      item("total-lift", "Total lift", weirs ? `${lifts.reduce((a, b) => a + b, 0).toFixed(2)} m` : null, noWeirs),
      item("highest-lift", "Highest lift", weirs ? (lifts.length ? `${Math.max(...lifts).toFixed(2)} m` : null) : null, weirs ? "No weirs" : noWeirs),
      item("pools", "Pools", optimised ? String(x.structures?.pools.length ?? 0) : null, noWeirs),
    ],
  };

  // The land.
  const flood = optimised ? floodOf(snap) : null;
  const noBuildings = !snap?.feature_inputs?.buildings;
  const land: Group = {
    id: "land",
    title: "Land",
    stale: st("optimise") === "stale" || (x.conflicts?.from_volumes === true && st("volumes") === "stale"),
    items: [
      item("land-flooded", "Land flooded", flood ? `${flood.flooded_ha.toFixed(1)} ha` : null, optimised ? "Set a flood cost or a bank-full limit in step 4's settings, then run it" : noWeirs),
      item("buildings-flooded", "Buildings flooded", flood?.buildings ? whole(flood.buildings.flooded) : null, noBuildings ? "No buildings loaded (step 1)" : optimised ? "Set a flood setting in step 4's settings, then run it" : noWeirs),
      item("buildings-in-cut", "Buildings in the cut", x.conflicts ? whole(x.conflicts.taken) : null, noBuildings ? "No buildings loaded (step 1)" : noLine),
    ],
  };

  // The constraint stretches, by the works they need.
  const stretches = screening?.constraint_stretches ?? null;
  const count = (kind: string) => (stretches ? String(stretches.filter((c) => c.kind === kind).length) : null);
  const stretchGroup: Group = {
    id: "stretches",
    title: "Stretches",
    stale: st("volumes") === "stale",
    items: [
      item("widenings", "Widenings", count("width"), noCut),
      item("deepenings", "Deepenings", count("depth"), noCut),
      item("bend-cuts", "Bend cut-throughs", count("radius"), noCut),
    ],
  };

  // The standing caveats of the data: they were the "Data notices" in the map's corner.
  const notices = snap?.notices ?? [];
  const limits: Group = {
    id: "limits",
    title: "Data and limits",
    stale: false,
    items: notices.length ? notices.map((n, i) => ({ key: `limit-${i}`, label: "", value: n })) : [{ key: "limit-none", label: "", value: null, why: "No notices for the data in use" }],
  };

  return [verdictGroup, line, cut, weirGroup, land, stretchGroup, limits];
}

// --- where a row is on the map -----------------------------------------------------------------------

/** The distance between two WGS84 points, in metres (a sphere; near enough to place a row). */
function metres(a: LonLat, b: LonLat): number {
  const r = 6371008.8;
  const rad = Math.PI / 180;
  const dLat = (b[1] - a[1]) * rad;
  const dLon = (b[0] - a[0]) * rad;
  const h = Math.sin(dLat / 2) ** 2 + Math.cos(a[1] * rad) * Math.cos(b[1] * rad) * Math.sin(dLon / 2) ** 2;
  return 2 * r * Math.asin(Math.min(1, Math.sqrt(h)));
}

/** The part of a line between two chainages. `length` is the line's own length in metres, when known:
 * the chainages are scaled to it, so a line measured in its projected CRS is cut where it says. */
export function lineBetween(line: LonLat[], from: number, to: number, length?: number): LonLat[] {
  if (line.length < 2) return line.slice();
  const chain = [0];
  for (let i = 1; i < line.length; i++) chain.push(chain[i - 1] + metres(line[i - 1], line[i]));
  const total = chain[chain.length - 1];
  const k = length && length > 0 && total > 0 ? total / length : 1;
  const [a, b] = [Math.min(from, to) * k, Math.max(from, to) * k].map((c) => Math.min(Math.max(c, 0), total));
  const at = (c: number): LonLat => {
    const i = Math.max(chain.findIndex((x) => x >= c), 1);
    const span = chain[i] - chain[i - 1];
    const t = span > 0 ? (c - chain[i - 1]) / span : 0;
    return [line[i - 1][0] + t * (line[i][0] - line[i - 1][0]), line[i - 1][1] + t * (line[i][1] - line[i - 1][1])];
  };
  return [at(a), ...line.filter((_, i) => chain[i] > a && chain[i] < b), at(b)];
}

/** A place a row of the panel stands for: the map flies there and marks it; the station goes to its middle. */
export interface Focus {
  key: string;
  line: LonLat[];
  /** The design-line chainage of its middle; null when it has none (a refused cut-through). */
  chainage: number | null;
}

/** One row of the Weirs and pools tab. A number the run did not make is null. */
export interface PoolRow {
  number: number;
  level_m: number;
  /** The lift of the weir at the pool's lower end; null below the first weir. */
  lift_m: number | null;
  flooded_ha: number | null;
  reaches_limit: boolean;
  above_bank_m: number | null;
  buildings: number | null;
  settlement_ha: number | null;
  from_m: number;
  to_m: number;
  line: LonLat[];
}

/** The pools of the design, one row each, with what the flood count says of each when step 4 made one. */
export function poolRows(structures: MapStructures | null, flood: CascadeFlood | null): PoolRow[] {
  return (structures?.pools ?? []).map((p) => {
    const mid = (p.from_m + p.to_m) / 2;
    // The flood count's pool over the same stretch of the line.
    const f = flood?.pools.reduce<(typeof flood.pools)[number] | null>((best, q) => (best == null || Math.abs((q.start_m + q.end_m) / 2 - mid) < Math.abs((best.start_m + best.end_m) / 2 - mid) ? q : best), null) ?? null;
    const weir = structures?.weirs.find((w) => w.upstream_pool === p.number);
    return {
      number: p.number,
      level_m: f?.level_m ?? p.level_m,
      lift_m: f ? f.lift_m : (weir?.lift_m ?? null),
      flooded_ha: f?.flooded_ha ?? null,
      reaches_limit: f?.reaches_limit ?? false,
      above_bank_m: f?.max_above_bank_m ?? null,
      buildings: f ? (f.buildings_flooded ?? 0) : null,
      settlement_ha: f ? (f.settlement_flooded_ha ?? 0) : null,
      from_m: p.from_m,
      to_m: p.to_m,
      line: p.line,
    };
  });
}
