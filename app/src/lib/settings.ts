// The step settings windows (spec 0022): what each window lists, each setting's default, and the
// check of a typed value. Pure: no Svelte, no session, so the rules are tested without a browser.
import type { OptimiseSettings, RefineSettings, Snapshot } from "./api";
import { FALL_HELP, roundedFall } from "./words.ts";

/** A setting's value as its field holds it: the text typed, or a tick. */
export type Value = string | boolean;
export type Values = Record<string, Value>;

export interface Field {
  /** The field's test id, and its key in the values. */
  id: string;
  label: string;
  unit?: string;
  /** One line of help. */
  help: string;
  /** The short heading it sits under. */
  group: string;
  kind: "number" | "tick" | "choice" | "text" | "lines";
  options?: { value: string; label: string }[];
  /** The default as the field shows it. Null: input data, not a setting: no dot, and Reset leaves it. */
  default: Value | null;
  /** Why a value is refused, or null when it is taken. */
  refuse?: (v: string) => string | null;
  /** The field is the step's method choice: Reset never changes it (spec 0034). */
  isMethod?: boolean;
  /** The methods this setting belongs to; none said: every method. Reset sets back only the method in use's. */
  methods?: string[];
}

const isNum = (t: string) => t.trim() !== "" && Number.isFinite(Number(t));
/** A number of at least `min`, or (when `empty` is said) nothing. */
const atLeast = (min: number, what: string, empty?: string) => (v: string) =>
  v.trim() === "" ? (empty ? null : `${what} must be a number, ${min} or more.`) : isNum(v) && Number(v) >= min ? null : `${what} must be a number, ${min} or more${empty ? `, or empty for ${empty}` : ""}.`;

/** True when a value is not its field's default. Numbers compare as numbers: "0.0" is 0. */
export function notDefault(f: Field, v: Value | undefined): boolean {
  if (f.default === null || v === undefined) return false;
  if (typeof f.default === "boolean" || typeof v === "boolean") return v !== f.default;
  if (f.kind === "number" && isNum(v) && isNum(f.default)) return Number(v) !== Number(f.default);
  return v.trim() !== f.default;
}

/** The fields whose held value differs from the stored one. */
export const changed = (fields: Field[], held: Values, stored: Values) => fields.filter((f) => held[f.id] !== stored[f.id]);

/** Each field's refusal, by id: only the refused ones. */
export function refusals(fields: Field[], held: Values): Record<string, string> {
  const out: Record<string, string> = {};
  for (const f of fields) {
    const v = held[f.id];
    const why = typeof v === "string" && f.refuse ? f.refuse(v) : null;
    if (why) out[f.id] = why;
  }
  return out;
}

/** The method in use: the window's method field as held, else the step's own choice, else none. */
export function methodInUse(fields: Field[], held: Values, stepMethod?: string | null): string | null {
  const m = fields.find((f) => f.isMethod);
  return m ? String(held[m.id]) : (stepMethod ?? null);
}

/**
 * The settings of the method in use at their defaults (spec 0034). A method choice, a setting of
 * another method and input data (no default) stay as they are held.
 */
export function defaults(fields: Field[], held: Values, stepMethod?: string | null): Values {
  const method = methodInUse(fields, held, stepMethod);
  const resets = (f: Field) => f.default !== null && !f.isMethod && (!f.methods || method === null || f.methods.includes(method));
  return Object.fromEntries(fields.map((f) => [f.id, resets(f) ? (f.default as Value) : held[f.id]]));
}

/** Whose settings Reset sets back, as its button says. */
const RESET_WHOSE: Record<string, string> = {
  lattice: "the weir search's settings",
  windows: "the window optimiser's settings",
  rolling_circle: "the rolling circle's settings",
  reroute: "the re-route's settings",
  river_following: "the river-following settings",
};
export const resetWords = (method: string | null) => (method && RESET_WHOSE[method] ? `Reset ${RESET_WHOSE[method]} to defaults` : "Reset to defaults");

// --- Step 4, Weirs and pools: the optimise stage ------------------------------------------------------
// Always the weir cascade and the pool lattice: it has no method (spec 0034). Its window passes Reset
// the method name `lattice` only so the button says whose settings it sets back.

const POOL = "Pool search";
const JOINS = "Seams and straights";
const FLOOD = "Flooding";

export const OPTIMISE_FIELDS: Field[] = [
  {
    id: "length-weight",
    label: "Cost per metre of line",
    unit: "m³ of cut per m; 0 = off",
    help: "The pool search pays this for every metre of line, so a longer line through deep water is not free. A high value shortens the line and raises the cut.",
    group: POOL,
    kind: "number",
    default: "0",
    refuse: atLeast(0, "The cost per metre of line"),
  },
  {
    id: "land-weight",
    label: "Cost per m² of land",
    unit: "m³ of cut per m²; 0 = off",
    help: "The pool search pays this for every m² of channel outside the river polygon, even where nothing is cut, so the line keeps to the river. A value equal to the channel depth prices land like a full-depth cut.",
    group: POOL,
    kind: "number",
    default: "0",
    refuse: atLeast(0, "The cost per m² of land"),
  },
  {
    id: "corridor-limit",
    label: "Keep the line inside the corridor",
    help: "The pool search may not go further from the baseline than the corridor's half-width. A pool with no line inside the corridor keeps the baseline and says so.",
    group: POOL,
    kind: "tick",
    default: false,
  },
  {
    id: "seams-on-straights",
    label: "Put seams on straights",
    help: "A long pool is searched in pieces; this puts each seam between two pieces where the river line is straightest and inside the river.",
    group: JOINS,
    kind: "tick",
    default: false,
  },
  {
    id: "free-seams",
    label: "Free the line at seams and weirs",
    help: "The line may pass a seam or a weir site anywhere across the river instead of on the river line's exact point and heading, and it runs straight through a weir site.",
    group: JOINS,
    kind: "tick",
    default: false,
  },
  {
    id: "seam-window",
    label: "Seam search window",
    unit: "m",
    help: "How far a seam may move from the even split of a long pool to find a straight.",
    group: JOINS,
    kind: "number",
    default: "1500",
    refuse: atLeast(0, "The seam search window"),
  },
  {
    id: "min-straight",
    label: "Straight between opposite curves",
    unit: "m; 0 = off",
    help: "The line runs straight for at least this length between a left curve and a right curve.",
    group: JOINS,
    kind: "number",
    default: "0",
    refuse: atLeast(0, "The straight between opposite curves"),
  },
  {
    id: "weir-straight",
    label: "Straight through a weir site",
    unit: "m; empty = two vessel lengths",
    help: "With the line freed at weirs, it runs straight for this length through each weir site, half upstream and half downstream.",
    group: JOINS,
    kind: "number",
    default: "",
    refuse: atLeast(0, "The straight through a weir site", "two vessel lengths"),
  },
  {
    id: "flood-cost",
    label: "Cost per hectare flooded",
    unit: "0 = off",
    help: "The weir search pays this for each hectare of land a pool floods outside the river, so it stops taking the highest lift at every weir. A starting value is 3000, in the money of the cut cost; the right value is yours to set.",
    group: FLOOD,
    kind: "number",
    default: "0",
    refuse: atLeast(0, "The cost per hectare flooded"),
  },
  {
    id: "building-cost",
    label: "Cost per building flooded",
    unit: "0 = off",
    help: "The weir search pays this for each building a pool floods, so it moves weirs and lowers pools to flood fewer. It is your price, for example a resettlement cost, not a fact: it needs a buildings file in step 1.",
    group: FLOOD,
    kind: "number",
    default: "0",
    refuse: atLeast(0, "The cost per building flooded"),
  },
  {
    id: "bank-limit",
    label: "Most a pool may stand above bank-full",
    unit: "m; empty = no limit",
    help: "No pool may stand higher than this above the banks anywhere along it. Bank-full is an estimate from the DEM beside the river, so check it against what you know of the banks.",
    group: FLOOD,
    kind: "number",
    default: "",
    refuse: atLeast(0, "The limit above bank-full", "no limit"),
  },
];

type Stored = OptimiseSettings & { building_cost?: number };
const text = (x: number | null | undefined, unset: string) => (x == null ? unset : String(x));

/** The optimise settings as the window shows them: the design's, each default where it holds none. */
export function optimiseValues(settings: unknown): Values {
  const s = (settings ?? {}) as Stored;
  return {
    "length-weight": text(s.length_weight, "0"),
    "land-weight": text(s.land_weight, "0"),
    "corridor-limit": s.corridor_limit ?? false,
    "seams-on-straights": s.seams_on_straights ?? false,
    "free-seams": s.free_seams ?? false,
    "seam-window": text(s.seam_window_m, "1500"),
    "min-straight": text(s.min_straight_m, "0"),
    "weir-straight": text(s.weir_straight_m, ""),
    "flood-cost": text(s.flood_cost_per_ha, "0"),
    "building-cost": text(s.building_cost, "0"),
    "bank-limit": text(s.max_above_bank_m, ""),
  };
}

/** The settings to send for the changed fields, all at once. An empty limit or straight is null. */
export function optimisePatch(held: Values, stored: Values): Stored {
  const out: Stored = {};
  const n = (id: string) => Number(held[id]);
  const orNull = (id: string) => ((held[id] as string).trim() === "" ? null : n(id));
  for (const f of changed(OPTIMISE_FIELDS, held, stored)) {
    switch (f.id) {
      case "length-weight": out.length_weight = n(f.id); break;
      case "land-weight": out.land_weight = n(f.id); break;
      case "corridor-limit": out.corridor_limit = held[f.id] as boolean; break;
      case "seams-on-straights": out.seams_on_straights = held[f.id] as boolean; break;
      case "free-seams": out.free_seams = held[f.id] as boolean; break;
      case "seam-window": out.seam_window_m = n(f.id); break;
      case "min-straight": out.min_straight_m = n(f.id); break;
      case "weir-straight": out.weir_straight_m = orNull(f.id); break;
      case "flood-cost": out.flood_cost_per_ha = n(f.id); break;
      case "building-cost": out.building_cost = n(f.id); break;
      case "bank-limit": out.max_above_bank_m = orNull(f.id); break;
    }
  }
  return out;
}

// --- Step 4b, Refine the line: the refine stage (spec 0034) ------------------------------------------
// The window optimiser's settings. The switch is in the step's row, not here: Reset never touches it.

const WINDOWS = "Windows";
const POLISH = "Polish";

export const REFINE_FIELDS: Field[] = [
  {
    id: "window-length",
    label: "Window length",
    unit: "m",
    help: "The length of each window the optimiser redesigns. The weir sites stay where step 4 put them and the pool levels stay as they are.",
    group: WINDOWS,
    kind: "number",
    default: "1500",
    refuse: atLeast(100, "The window length"),
  },
  {
    id: "least-gain",
    label: "Least gain to keep a change",
    unit: "%",
    help: "A window's new line is kept only when it is at least this much cheaper than step 4's line in that window.",
    group: WINDOWS,
    kind: "number",
    default: "1",
    refuse: (v) => (isNum(v) && Number(v) >= 0 && Number(v) < 100 ? null : "The least gain must be a number from 0 up to, but not, 100."),
  },
  {
    id: "polish",
    label: "Polish each window's line",
    help: "After the search, the line in each window is smoothed and moved a little where that makes it cheaper.",
    group: POLISH,
    kind: "tick",
    default: true,
  },
  {
    id: "polish-max-shift",
    label: "Most the polish may move the line",
    unit: "m; empty = half the bottom width, at least 15 m",
    help: "How far the polish may move any point of the line.",
    group: POLISH,
    kind: "number",
    default: "",
    refuse: atLeast(0, "The most the polish may move the line", "half the bottom width"),
  },
  {
    id: "polish-station",
    label: "Polish station spacing",
    unit: "m",
    help: "How often along the line the polish measures the cut.",
    group: POLISH,
    kind: "number",
    default: "20",
    refuse: (v) => (isNum(v) && Number(v) > 0 ? null : "The polish station spacing must be a number above 0."),
  },
];

/** The refine settings as the window shows them: the design's, each default where it holds none. */
export function refineValues(settings: RefineSettings | null | undefined): Values {
  const s = settings ?? {};
  return {
    "window-length": text(s.window_target_m, "1500"),
    "least-gain": s.adopt_threshold == null ? "1" : String(+(100 * s.adopt_threshold).toPrecision(12)),
    polish: s.polish ?? true,
    "polish-max-shift": text(s.polish_max_shift_m, ""),
    "polish-station": text(s.polish_station_m, "20"),
  };
}

/** The refine settings to send for the changed fields, all at once. Never the switch. */
export function refinePatch(held: Values, stored: Values): RefineSettings {
  const out: RefineSettings = {};
  const n = (id: string) => Number(held[id]);
  for (const f of changed(REFINE_FIELDS, held, stored)) {
    switch (f.id) {
      case "window-length": {
        // The shortest and longest windows widen to take the length.
        const x = n(f.id);
        Object.assign(out, { window_target_m: x, window_min_m: Math.min(800, x), window_max_m: Math.max(2500, x) });
        break;
      }
      case "least-gain": out.adopt_threshold = n(f.id) / 100; break;
      case "polish": out.polish = held[f.id] as boolean; break;
      case "polish-max-shift": out.polish_max_shift_m = (held[f.id] as string).trim() === "" ? null : n(f.id); break;
      case "polish-station": out.polish_station_m = n(f.id); break;
    }
  }
  return out;
}

// --- Step 3, Design line -------------------------------------------------------------------------------

export const ALIGNMENT_FIELDS: Field[] = [
  {
    id: "use-water",
    label: "Rolling circle: water",
    help: "Default keeps to the water when the design has a river polygon.",
    group: "Rolling circle",
    kind: "choice",
    options: [
      { value: "default", label: "Default" },
      { value: "true", label: "Keep to the water" },
      { value: "false", label: "Ignore the water" },
    ],
    default: "default",
    methods: ["rolling_circle"],
  },
  {
    id: "rf-tolerance",
    label: "Seed tolerance to the centreline",
    unit: "m; empty = default",
    help: "How far the seed may stand from the river centreline outside the bends tighter than R_min. The default (5 m, or an eighth of the bottom width when more) gives one arc per bend; a tighter value gives compound curves.",
    group: "River-following",
    kind: "number",
    default: "",
    refuse: atLeast(0, "The seed tolerance", "the default"),
    methods: ["river_following"],
  },
];

export function alignmentValues(snap: Snapshot | null): Values {
  const s = snap?.document.stages.alignment.settings;
  const tol = s?.river_following?.seed_tolerance_m;
  // As the api's useWaterChoice: unset is the default.
  const water = s?.rolling_circle?.use_water;
  return { "use-water": water == null ? "default" : water ? "true" : "false", "rf-tolerance": tol == null ? "" : String(tol) };
}

// --- Step 1, Project and data --------------------------------------------------------------------------

/** Step 1's fields; the mouth's help says where the mouth is now. */
export const dataFields = (snap: Snapshot | null): Field[] => [
  {
    id: "water-level",
    label: "Water level at the river start",
    unit: "m",
    help: "The level of the water where the river starts. It is input data, so it has no default.",
    group: "Water",
    kind: "number",
    default: null,
    refuse: (v) => (v.trim() === "" || isNum(v) ? null : "The water level must be a number of metres."),
  },
  {
    id: "water-fall",
    label: "Fall per metre of river",
    unit: "optional",
    help: FALL_HELP,
    group: "Water",
    kind: "number",
    default: null,
    refuse: (v) => (v.trim() === "" || isNum(v) ? null : "The fall must be a number."),
  },
  {
    id: "river-mouth",
    label: "River mouth: where chainage 0 is",
    help: `Type downstream for the lower end of the river, or a point as lon,lat. Now: ${mouthNow(snap)}.`,
    group: "River",
    kind: "text",
    default: null,
  },
  {
    id: "downstream-point",
    label: "Downstream point for the next bank import",
    unit: "lon,lat; empty = the banks' own direction",
    help: "The banks are run towards this point and named left and right looking downstream.",
    group: "River",
    kind: "text",
    default: "",
  },
  {
    id: "terrain-limit",
    label: "Terrain memory limit",
    unit: "GiB, this machine; empty = the default",
    help: "A terrain file whose grid needs more memory than this is refused. Not saved in the design.",
    group: "This machine",
    kind: "number",
    default: "",
    refuse: atLeast(0, "The terrain memory limit", "the default"),
  },
];

function mouthNow(snap: Snapshot | null): string {
  const m = snap?.document.inputs.mouth;
  return m ? `set at ${m.stated_as === "downstream" ? "the lower end" : "a point"}` : "none, so chainage runs from the start of the centreline";
}

/** The fall as the document holds it (exact): the field shows it rounded, and an unchanged field sends it exact. */
export function exactFall(snap: Snapshot | null): string {
  const p = snap?.document.inputs.water_level?.points;
  if (!p?.length) return "";
  const last = p[p.length - 1];
  return p.length > 1 && last[0] > p[0][0] ? String((p[0][1] - last[1]) / (last[0] - p[0][0])) : "";
}

export function dataValues(snap: Snapshot | null): Values {
  const inputs = snap?.document.inputs;
  const p = inputs?.water_level?.points;
  const mouth = inputs?.mouth;
  return {
    "water-level": p?.length ? String(p[0][1]) : "",
    "water-fall": roundedFall(exactFall(snap)),
    // A point is held in the project's CRS, not as lon,lat: the field starts empty, and its help says where it is.
    "river-mouth": mouth?.stated_as === "downstream" ? "downstream" : "",
    "downstream-point": snap?.downstream_lon_lat ? snap.downstream_lon_lat.join(",") : "",
    "terrain-limit": snap?.terrain_limit_bytes ? String(+(snap.terrain_limit_bytes / 2 ** 30).toFixed(3)) : "",
  };
}

// --- The active option (spec 0028): the run's objective, limits and target level ----------------------

export const RUN_FIELDS: Field[] = [
  {
    id: "run-objective",
    label: "Objective",
    unit: "minimise:cost, minimise:total_cut…; empty = none",
    help: "What the run aims at. Nothing optimises on it yet, so no step goes out of date.",
    group: "Objective and limits",
    kind: "text",
    default: "",
  },
  {
    id: "run-limits",
    label: "Limits, one a line",
    unit: "total_cut<=500000, cost<=2000000 USD; empty = none",
    help: "What the run must stay within.",
    group: "Objective and limits",
    kind: "lines",
    default: "",
  },
  {
    id: "run-target-level",
    label: "Target output level",
    help: "The output level the run aims to reach.",
    group: "Objective and limits",
    kind: "choice",
    options: [
      { value: "", label: "none (concept)" },
      { value: "concept", label: "concept" },
      { value: "pre-feasibility", label: "pre-feasibility" },
      { value: "feasibility", label: "feasibility" },
    ],
    default: "",
  },
];

export function runValues(snap: Snapshot | null): Values {
  const r = snap?.document.inputs.run;
  return {
    "run-objective": r?.objective ? `${r.objective.sense}:${r.objective.measure}` : "",
    "run-limits": (r?.limits ?? []).map((l) => `${l.measure}${l.bound === "at_most" ? "<=" : ">="}${l.value}${l.currency ? ` ${l.currency}` : ""}`).join("\n"),
    "run-target-level": r?.target_level ? r.target_level.replace("_", "-") : "",
  };
}

// --- Step 2, Vessel and channel ------------------------------------------------------------------------

/** True when the sizing holds a choice that is not its default: a typed draught, a typed set input, a custom vessel. */
export function sizingNotDefault(snap: Snapshot | null): boolean {
  const s = snap?.document.stages.sizing.settings;
  return !!s && (s.draught_m != null || !!s.custom_vessel || (s.set_inputs ?? []).some((i) => i.source === "typed"));
}

/** True when any stored setting of these fields is not its default: the gear shows a dot. */
export const anyNotDefault = (fields: Field[], stored: Values) => fields.some((f) => notDefault(f, stored[f.id]));
