// The only door to the Rust side. Every function forwards to a command (a Tauri command on the desktop,
// the WebAssembly session in a browser, see lib/platform); none computes.
import { platform } from "./platform";
import type { ChannelView, CutAt } from "./channel";

const invoke = <T>(command: string, args?: Record<string, unknown>) => platform().call<T>(command, args);

/** A stage the app runs: the chain of four, and the refine stage after the optimise stage (spec 0034). */
export type StageName = "sizing" | "alignment" | "optimise" | "refine" | "volumes";
export type StageState = "not_run" | "fresh" | "stale";

/** Who made a choice: `default` is the tool's, `typed` is the user's own. */
export type ChoiceSource = "default" | "typed";
/** One quantity of the design basis: its value and the Rule that governs it (spec 0007). */
export interface DesignBasisRow {
  quantity: string;
  waterway: string | null;
  value: number;
  unit: string;
  rule: string;
  rule_sets: string[];
  citation: string;
  origin: string;
  status: string;
  other_rules: { rule: string; limit: number }[];
}
/** The channel shape the sizing stage gives (all SI). */
export interface ChannelShape {
  /** The Rule Set selection as words, such as `pianc-wg141@0.3.0 (se_quality B)`. */
  rule_sets: string;
  /** The class id; null for a custom vessel, which has `vessel_label` (spec 0015). */
  vessel_standard_id: string | null;
  /** A custom vessel's label, such as `Custom: My barge, 140 × 29 × 4.7 m`. */
  vessel_label?: string;
  loa_m: number;
  beam_m: number;
  draught_m: number;
  formation: string;
  bottom_width_straight_m: number;
  min_bend_radius_m: number;
  design_depth_m: number;
  bend_widening_at_rmin_m: number;
  bottom_width_at_rmin_m: number;
  width_basis: string;
  source: string;
  warnings: string[];
  design_basis?: DesignBasisRow[];
  rules_notice?: string;
}
/** The Rule Set selection and the vessel, as the document stores them. */
export interface SizingSettings {
  rule_sets: { id: string; version: string; hash: string; source: ChoiceSource }[];
  set_inputs: { name: string; value: string; source: ChoiceSource }[];
  vessel_standard_id: string | null;
  draught_m: number | null;
  /** A custom vessel (spec 0015); `vessel_standard_id` is then null. */
  custom_vessel?: CustomVessel;
}
/** A custom vessel as the study keeps it (spec 0015). */
export interface CustomVessel {
  name: string;
  loa_m: number;
  beam_m: number;
  draught_m: number;
  formation: "motor" | "convoy";
  n_abreast?: number;
  n_in_line?: number;
  gb_class?: string;
  air_draught_m?: number;
  deadweight_t?: number;
}
/** A custom vessel's fields as the form has them: the text typed, empty for none. */
export type CustomFields = Record<keyof CustomVessel, string>;
/** The form's fields of a stored custom vessel (empty text for a field it does not have). */
export const customFields = (v: CustomVessel): CustomFields => {
  const t = (x: number | string | undefined) => (x == null ? "" : String(x));
  return {
    name: v.name, loa_m: t(v.loa_m), beam_m: t(v.beam_m), draught_m: t(v.draught_m), formation: v.formation,
    n_abreast: t(v.n_abreast), n_in_line: t(v.n_in_line), gb_class: t(v.gb_class),
    air_draught_m: t(v.air_draught_m), deadweight_t: t(v.deadweight_t),
  };
};
/** The check of a custom vessel's fields: the refusal and the field it is on, or the warnings. */
export interface CustomCheck {
  refusal: { field: keyof CustomVessel; message: string } | null;
  warnings: string[];
}
export type StretchKind = "width" | "depth" | "radius" | "infeasible";
/** A stretch of a design line where the river falls short of a Rule, with the works it needs. */
export interface ConstraintStretch {
  kind: StretchKind;
  start_chainage_m: number;
  end_chainage_m: number;
  governing_rule: string | null;
  required: number | null;
  river: number | null;
  worst_chainage_m: number | null;
  deficit: number | null;
  works: string | null;
  dredge_m3: number | null;
  dry_cut_m3: number | null;
  reason?: string;
}
export type Verdict = "navigable-as-is" | "navigable-with-works" | "not-navigable";
/** The screening outputs of one option (spec 0007). */
export interface Screening {
  verdict: Verdict;
  notice: string;
  rules_notice: string;
  blocking_not_evaluated: { count: number; rules: string[] };
  constraint_stretches: ConstraintStretch[];
}
/** The parts of the design line the app reads (spec 0017: one design line per run). */
export interface DesignLine {
  id: string;
  method: string;
  settings?: { use_water?: boolean | null } & Record<string, unknown>;
  /** What a river-following line records about itself (OPT-4); absent for other methods. */
  river_following?: RiverFollowingRecord;
}
/** One way through a stretch: staying in the river, or a cut-through. */
export interface CutNumbers {
  length_m: number;
  wet_m3: number;
  dry_m3: number;
  plain_m3: number;
  cost: number;
  land_m2: number;
  face_max_m: number;
}
/** A meander cut-through candidate, accepted or refused, with both sets of numbers. */
export interface CutThrough {
  id: string;
  river_from: number;
  river_to: number;
  stay: CutNumbers;
  options: { radius_m: number; length_m: number; saved_m: number; numbers: CutNumbers }[];
  offered: number;
  passes: boolean;
  accepted: boolean;
  decided_by: "rule" | "forced on" | "forced off";
  refused_because?: string;
}
/** A stretch the river forces on the line. */
export interface ForcedStretch {
  id: string;
  kind: "tight_bend" | "straight" | "off_river";
  from: number;
  to: number;
  river_radius_m?: number;
  farthest_from_centreline_m: number;
}
/** One bend of the seed. */
export interface SeedBend {
  from: number;
  to: number;
  radius_m: number;
  hand: "left" | "right";
  gap_m: number;
  tight: boolean;
}
export interface RiverFollowingRecord {
  costed_on: "volume" | "plan_area";
  derived: { seed_tolerance_m: number; r_min_m: number; r_clip_m: number; min_straight_m: number };
  seed: { element_count: number; arc_count: number; gap_m: number; settled: boolean; bends: SeedBend[] };
  cut_throughs: CutThrough[];
  forced: ForcedStretch[];
  elements: unknown[];
  warnings: string[];
}
/** The parts of the design line's volumes results the app reads. */
export interface VolumesOption {
  id: string;
  name: string;
  screening?: Screening;
}
interface StageRecord<S, R> {
  settings: S | null;
  results: R | null;
  depends_on?: string | null;
}
export interface Line {
  type: "LineString";
  coordinates: number[][];
}
export interface Polygon {
  type: "Polygon";
  coordinates: number[][][];
}
export type ProvenanceInput = "left_bank" | "right_bank" | "centreline" | "river_polygon" | "dem" | "water_level" | "route" | "bed";
/** `default` is made by OWD, `edited` is a default the user changed, `user` is the user's own. */
export type Mark = "default" | "edited" | "user";
export interface Provenance {
  source: string;
  date: string;
  notice: string;
  mark: Mark;
  provisional?: boolean;
}
/** A note from opening a design saved in an older format: information, or something to do. */
export interface OpenNote {
  kind: "info" | "action";
  text: string;
}
export interface Snapshot {
  engine_version: string;
  /** What opening an older-format design changed. The `action` notes are in `warnings` too. */
  open_notes?: OpenNote[];
  document: {
    project: {
      title: string;
      created: string;
      crs: { epsg: number; name: string } | null;
      source_crs: Record<string, string> | null;
    };
    inputs: {
      left_bank: Line | null;
      right_bank: Line | null;
      centreline: Line | null;
      river_polygon: Polygon | null;
      dem: { path: string; sha256?: string } | null;
      water_level: { points: number[][] } | null;
      /** The river mouth, where chainage 0 is (spec 0017); absent or null: none stated. */
      mouth?: { point: [number, number]; stated_as: "point" | "downstream" } | null;
      /** The run inputs (spec 0017); absent: no objective, no limits, target concept. */
      run?: RunInputs;
    };
    stages: {
      sizing: StageRecord<SizingSettings, ChannelShape>;
      /** The one design line (spec 0017), with the settings its run used. */
      alignment: StageRecord<AlignmentSettings, DesignLine>;
      optimise: StageRecord<unknown, unknown>;
      /** Refine the line (spec 0034): the window optimiser after the weir search. Absent: never set. */
      refine?: StageRecord<RefineSettings, RefineResults>;
      /** The volumes of the design line (spec 0017: one per run). */
      volumes: StageRecord<unknown, VolumesOption>;
    };
    /** Where each generated or loaded input came from (spec 0012). Absent for a design with none. */
    provenance?: Partial<Record<ProvenanceInput, Provenance>>;
  };
  /** The buildings, points of interest and settlements the design names (BLD-1), by key. */
  feature_inputs?: Partial<Record<FeatureKey, FeatureInputInfo>>;
  /** The structures layer the design names (spec 0030), with its rows when attached; null with none. */
  structures_layer?: import("./structuresLayer").StructuresLayerInfo | null;
  /** True when a bank edit can be undone. */
  can_undo_bank_edit?: boolean;
  /** The terrain memory limit set on this machine, in bytes; null: the default. */
  terrain_limit_bytes?: number | null;
  /** The point the river flows towards for the next bank import, [lon, lat]; null: none. */
  downstream_lon_lat?: [number, number] | null;
  /** The four stages of the chain, in order. The refine stage is not one of them: see `refine_status`. */
  stages: { name: StageName; status: StageState }[];
  /** Where the refine stage stands (spec 0034), switched on or not. */
  refine_status?: StageState;
  /** The stages "Run stale" runs now, in order, as the shell's one run loop decides. After each
   * run the next snapshot says again: running one stage can make a later one due. */
  due: StageName[];
  /** Why the design's Rule Sets cannot be confirmed now (a set no one loaded, a changed file), in the core's words; null when they can (#499). */
  rule_set_problem: string | null;
  file_name: string;
  path: string | null;
  dirty: boolean;
  title: string;
  warnings: string[];
  /** The stage running on a worker now, if any. */
  running: StageName | null;
  /** Every licence notice the inputs in use require (spec 0012). */
  notices?: string[];
  /** Whether the "what fits" answer is current. */
  fits_status?: StageState;
  /** Whether the largest-vessel sweep (spec 0016) is current. */
  envelope_status?: StageState;
  /** What "Start from a river" shows besides the document (spec 0012). */
  reach_view?: ReachView;
  /** The active option (format 0.6): the one the document is the run view of. */
  active_option?: { id: string; name: string } | null;
  /** The preferred option, the one the report and drawings show; null: none preferred. */
  preferred_option?: { id: string; name: string } | null;
  /** Every option, in file order. */
  options?: { id: string; name: string }[];
}
/** The planned route and the files it needs, as the session gives them. */
export interface ReachView {
  route: LonLat[] | null;
  length_m?: number;
  as_drawn?: number;
  jrc_tiles: { name: string; url: string; given: boolean; local?: boolean }[];
  dem_tiles: { name: string; url: string }[];
  has_mask_banks: boolean;
  /** The Overpass server that answered, and what happened when the first did not (#319). */
  route_server?: string | null;
  route_notes?: string[];
  /** The document records a reach this session has not drawn yet (an opened study). */
  restore?: boolean;
  /** The reach's start and end as the session recorded them. */
  start?: LonLat;
  end?: LonLat;
  /** The whole river chosen from the search, when there is one: reaches are cut out of it. */
  river?: { osm_id: string; name: string | null; length_m: number; line: LonLat[] } | null;
  /** Constraint stretches of the answer, by Rule Set choice then vessel class, with their ends in WGS84. */
  fits_stretches: Record<string, Record<string, { kind: string; from: LonLat | null; to: LonLat | null }[]>>;
  /** The sweep's per-kilometre strip (spec 0016): each km of the plan line in WGS84, with the largest
   * size that passes it and its place in the series (`rank` of `sizes`; null where none passes). */
  envelope_strip?: EnvelopeStripRow[];
}
export interface EnvelopeStripRow {
  from_m: number;
  to_m: number;
  largest: string | null;
  rank: number | null;
  sizes: number;
  line: LonLat[];
}
/** One size of the sweep, as the study keeps it (`stages.envelope.results.sizes`). */
export interface EnvelopeSize {
  label: string;
  loa_m: number;
  beam_m: number;
  r_min_m: number;
  bottom_width_straight_m: number;
  passes: boolean;
  stretch_count: number;
  stretches: { kind: string; start_chainage_m: number; end_chainage_m: number; deficit_m: number }[];
  notes?: string[];
}
/** The largest vessel the river allows (spec 0016), as the study keeps it. */
export interface EnvelopeResult {
  label: string;
  notice: string;
  bank_caveat: string;
  rule_set: string;
  draught_m: number;
  length_m: number;
  largest: { label: string; loa_m: number; beam_m: number } | null;
  sizes: EnvelopeSize[];
  per_km: { from_m: number; to_m: number; largest: { label: string } | null }[];
  marks: { id: string; custom: boolean; loa_m: number; beam_m: number; within: boolean }[];
  plan_line?: string;
  plan_line_note?: string;
}
/** One vessel class in the "what fits" answer. */
export interface FitsClass {
  /** Null on the custom vessel's row, which has `custom` and `vessel_label` (spec 0015). */
  vessel_standard_id: string | null;
  custom?: boolean;
  vessel_label?: string;
  class_name: string;
  family: string;
  loa_m: number;
  beam_m: number;
  fits: boolean;
  worst_width_deficit_m: number | null;
  worst_radius_deficit_m: number | null;
  stretch_count: number;
  warnings: string[];
  label: string;
}
/** The Rule Set and set input a "what fits" choice stands for. */
export interface FitsSelection {
  rule_sets: string[];
  set_inputs: { name: string; value: string }[];
}
export interface FitsResult {
  label: string;
  length_m: number;
  rule_sets: { rule_set: string; selection: FitsSelection | null; largest_fitting: string | null; classes: FitsClass[] }[];
}
/** A JSON part of the document the typed snapshot leaves open. */
export const docPart = <T>(snap: Snapshot | null, ...path: string[]): T | undefined =>
  path.reduce<unknown>((v, k) => (v && typeof v === "object" ? (v as Record<string, unknown>)[k] : undefined), snap?.document) as T | undefined;
/** One set input of a Rule Set: its values, with words, and the default (null: the user must choose). */
export interface SetInputChoice {
  name: string;
  label: string;
  values: { value: string; label: string }[];
  default: string | null;
}
export interface RuleSetChoice {
  id: string;
  version: string;
  title: string;
  label: string;
  inputs: SetInputChoice[];
  /** A set loaded from a file in this session, not built in (#499). */
  from_file?: boolean;
}

/** What the picker sends for a set: the bare id for a built-in set, `id@version` for one from a file (a file may share a built-in set's id). */
export const ruleSetKey = (r: { id: string; version: string; from_file?: boolean }) => (r.from_file ? `${r.id}@${r.version}` : r.id);
export interface Choices {
  rule_sets: RuleSetChoice[];
  /** Sets that are always selected (the `owd` checks). */
  always: { id: string; version: string; title: string; label: string }[];
  /** Every class of the shared vessel catalogue a channel can be sized for (spec 0015). */
  vessels: {
    id: string;
    label: string;
    /** The scheme, such as `CEMT-1992`: the picker's group. */
    family: string;
    region: string;
    formation: string;
    loa_m: [number, number];
    beam_m: number;
    draught_nominal_m: number;
    /** One of the 12 classes `owd fits` checks by default. */
    default: boolean;
  }[];
}

export const snapshot = () => invoke<Snapshot>("snapshot");
export const sizingChoices = () => invoke<Choices>("sizing_choices");
/** "Load Rule Set file": ask for a file and load it for the life of the session. `{ loaded: "id@version" }`, or null when the user cancels; rejects with the core's refusal (#499). */
export const loadRuleSetFile = () => invoke<{ loaded: string } | null>("load_rule_set_file");
/** Each of these returns null when the user cancels a dialog. */
export const newFile = () => invoke<Snapshot | null>("new_file");
export const openFile = () => invoke<Snapshot | null>("open_file");
export const save = () => invoke<Snapshot | null>("save");
export const saveAs = () => invoke<Snapshot | null>("save_as");
/** Choose the Rule Sets (empty: keep them) and the set inputs; with a vessel class chosen the channel is sized at once. Rejects with the reason. */
export const setRuleSets = (ids: string[], inputs: Record<string, string>) => invoke<Snapshot>("set_rule_sets", { ids, inputs });
/** Choose the vessel class and draught (as typed; empty is the vessel class's own); the channel is sized at once. Rejects with the reason. */
export const setVessel = (vesselStandardId: string, draught: string) => invoke<Snapshot>("set_vessel", { vesselStandardId, draught });
/** Choose a custom vessel from the form's fields; the channel is sized at once. Rejects with the reason. */
export const setCustomVessel = (fields: CustomFields) => invoke<Snapshot>("set_custom_vessel", { fields });
/** Check a custom vessel's fields: nothing changes. */
export const checkCustomVessel = (fields: CustomFields) => invoke<CustomCheck>("check_custom_vessel", { fields });
export const runStale = () => invoke<Snapshot>("run_stale");
/** Make another option active, by its id: the steps then show its stages. Nothing runs. */
export const activateOption = (option: string) => invoke<Snapshot>("activate_option", { option });

export type LonLat = [number, number];
export interface MapOption {
  id: string;
  name: string;
  method: string;
  line: Line;
  length_m: number;
  radius_ok: boolean;
  r_min_m: number;
  measured_min_radius_m: number;
  tight_bends: { chainage_m: number; radius_m: number; position: LonLat }[];
  ticks: { chainage_m: number; label: string; position: LonLat }[];
}
/** The plan map's geometry, all in WGS84 (the session converts it). */
export interface MapGeometry {
  crs: "EPSG:4326";
  bbox: [number, number, number, number] | null;
  banks: { side: "left" | "right"; line: Line }[];
  centreline: Line | null;
  river_polygon: Polygon | null;
  options: MapOption[];
  /** Step 4's line while step 4b's refined line is the design line (spec 0034); null otherwise. */
  weir_step_line?: Line | null;
}
/** Rejects with the reason when the design has nothing to draw yet. */
export const mapGeometry = () => invoke<MapGeometry>("map_geometry");
/** One constraint stretch on the map: the part of its option's design line between its ends, in WGS84. */
export interface StretchFeature {
  type: "Feature";
  geometry: Line;
  properties: ConstraintStretch & { option_id: string };
}
/** The constraint stretches of every option, as the session exports them (WGS84). */
export interface StretchCollection {
  type: "FeatureCollection";
  screening: string;
  rules_notice: string;
  volumes_status: "not run" | "fresh" | "stale";
  features: StretchFeature[];
}
export const stretchesGeojson = () => invoke<StretchCollection>("stretches_geojson");

/** The DEM hillshade for the offline map: a PNG data URL and its corners (top-left, top-right, bottom-right, bottom-left), or null with no DEM. */
export interface Hillshade {
  url: string;
  corners: [LonLat, LonLat, LonLat, LonLat];
  width: number;
  height: number;
}
export const hillshade = () => invoke<Hillshade | null>("hillshade");
/** The DEM as terrain for the map's 3D view (MAP-2): what the map source needs. Null with no DEM in memory. */
export interface TerrainInfo {
  /** A number that changes with the DEM: the tiles of another number are of another DEM. */
  id: number;
  /** West, south, east and north of the DEM, in degrees. */
  bounds: [number, number, number, number];
  min_m: number;
  max_m: number;
  /** The height drawn where the DEM has no data, and outside it: its lowest height. */
  base_m: number;
  max_zoom: number;
  tile_size: number;
  encoding: "terrarium";
  /** The cut of the channel over this DEM (MAP-5): a number that changes with it, or null for none. */
  cut?: number | null;
}
export const terrainInfo = () => invoke<TerrainInfo | null>("terrain_info");
/** One terrain tile of the ground in a terrain state ("before": the DEM; "after": the DEM with the channel
 * cut into it, MAP-5), a PNG, made in this browser from the DEM in memory. */
export const terrainTile = (z: number, x: number, y: number, state = "before") => invoke<Uint8Array>("terrain_tile", { z, x, y, state });
/** The contour lines of one map tile of the DEM, every `interval` metres (MAP-3): a vector tile, made in
 * this browser from the DEM in memory. No bytes when the tile has no line. */
export const contourTile = (z: number, x: number, y: number, interval: number, state = "before") => invoke<Uint8Array>("contour_tile", { z, x, y, interval, state });
/** The channel of the design line for the map (MAP-5): its edges, or why there are none yet. Derived by
 * the engine from the design; nothing is stored. */
export const channelGeometry = () => invoke<ChannelView | null>("channel_geometry");
/** The cut-depth picture of one map tile (MAP-5): a PNG; no bytes when nothing is cut in the tile. */
export const cutTile = (z: number, x: number, y: number) => invoke<Uint8Array>("cut_tile", { z, x, y });
/** What the cut reads out at a point of the map (MAP-5); null where nothing is cut. */
export const cutAt = (lon: number, lat: number) => invoke<CutAt | null>("cut_at", { lon, lat });
/** The sizes of the placeholder lock and weir (MAP-4), and the rules they come from. A placeholder model, not a design. */
export interface LockModel {
  note: string;
  vessel_length_m: number | null;
  vessel_beam_m: number | null;
  chamber_length_m: number | null;
  chamber_width_m: number | null;
  wall_thickness_m: number;
  wall_freeboard_m: number;
  default_weir_length_m: number;
  rules: string;
}
/** One pool: a stretch of the design line at one water level. */
export interface PoolReach {
  /** The number of weirs below it: pool 0 reaches the mouth (spec 0029). */
  number: number;
  from_m: number;
  to_m: number;
  level_m: number;
  line: LonLat[];
  mid: LonLat;
}
/** One block of the placeholder model: a flat-topped shape. */
export interface ModelPart {
  kind: "weir" | "lock_wall" | "lock_gate" | "lock_chamber";
  ring: LonLat[];
  top_m: number;
}
/** One weir site: where one pool ends and the next begins. Upstream is the higher chainage. */
export interface WeirSite {
  number: number;
  chainage_m: number;
  /** River km from the mouth: the engineer's site's, or where the level steps. */
  river_km: number;
  /** The engineer's weir site it stands on (spec 0029), and that site's use; null without one. */
  site_id: string | null;
  site_use: "fixed" | "candidate" | null;
  /** "Weir 3 · W09 · km 9.9 · lift 1.5 m": its number, site id, river km and lift. */
  label: string;
  position: LonLat;
  bearing_deg: number;
  upstream_level_m: number;
  downstream_level_m: number;
  lift_m: number;
  upstream_pool: number | null;
  downstream_pool: number | null;
  weir_length_m: number;
  clipped_to_river: boolean;
  parts: ModelPart[];
  /** Design-line chainage of the lock (spec 0050): on a straight near the site, or in the cut. */
  lock_chainage_m: number;
  /** The weir's place on the river centreline. */
  weir_position: LonLat;
  /** River km of the weir: where the river's level steps. */
  weir_river_km: number;
  /** The lock stands in a cut-through and the weir on the bypassed loop. */
  cut_through: boolean;
  /** At a cut-through, the thin line from the lock to its weir. */
  link: LonLat[] | null;
  /** Why the site does not fit ("weir does not reach both banks"); null when it fits. */
  warning: string | null;
}
/** The weirs, the locks and the pools of the design, for the map. Empty lists when the design has no pools. */
export interface MapStructures {
  model: LockModel;
  pools: PoolReach[];
  weirs: WeirSite[];
  /** The steps of the water level along the design line: each has its weir (a check the map shows). */
  level_steps: number;
  /** The engineer's weir sites (spec 0029), each saying whether a weir stands on it. */
  sites: SiteMark[];
}
/** One of the engineer's weir sites on the river centreline. */
export interface SiteMark {
  id: string;
  site_use: "fixed" | "candidate";
  river_km: number;
  position: LonLat;
  used: boolean;
}
/** Made by the session on demand from the water level along the design line: nothing of it is in the design file. */
export const mapStructures = () => invoke<MapStructures>("map_structures");
/** The pool water (MAP-4): the ground each pool floods, worked out in this browser from the DEM in memory. */
export interface PoolWaterInfo {
  /** A number that changes with the flood mask: tiles of another number are out of date. */
  id: number;
  /** The time the flood mask took, in milliseconds (0 when it was already made). */
  build_ms: number;
  made: boolean;
  mask: { factor: number; width: number; height: number; cell_m: number; bytes: number; peak_bytes: number; flooded_cells: number };
  /** Each pool's flooded ground, and the part of it outside the river polygon (null with no polygon), in hectares. */
  pools: { number: number; level_m: number; flooded_ha: number; outside_river_ha: number | null }[];
  /** The colour of the water by its depth: `[depth in metres, [red, green, blue, alpha]]`. */
  depth_stops: [number, [number, number, number, number]][];
}
/** Null with no DEM in memory or no pools. The first call for a DEM and its pools makes the flood mask. */
export const poolWaterInfo = () => invoke<PoolWaterInfo | null>("pool_water_info");
/** The water of one map tile, a PNG coloured by depth and clear where dry. */
export const poolWaterTile = (id: number, z: number, x: number, y: number) => invoke<Uint8Array>("pool_water_tile", { id, z, x, y });
/** One terrain tile with the water on it: the pool's level where there is water, the ground elsewhere. */
export const poolSurfaceTile = (id: number, z: number, x: number, y: number, state = "before") => invoke<Uint8Array>("pool_surface_tile", { id, z, x, y, state });
/** What a click on the water reads. Null on dry ground. */
export interface WaterAt {
  pool: number;
  water_level_m: number;
  ground_m: number;
  depth_m: number;
}
export const poolWaterAt = (id: number, lon: number, lat: number) => invoke<WaterAt | null>("pool_water_at", { id, lon, lat });
/** A debug-build test hook: a replacement tile address. Null in release builds. */
export const basemapTiles = () => invoke<string | null>("basemap_tiles");

export type InputRole = "left_bank" | "right_bank" | "centreline" | "river_polygon" | "dem" | FeatureKey | "structures_layer";
/** The feature inputs (BLD-1): files the design names by path and hash, never copies. */
export type FeatureKey = "buildings" | "points_of_interest" | "settlements" | "roads";
export const FEATURE_KEYS: FeatureKey[] = ["buildings", "points_of_interest", "settlements", "roads"];
/** One feature input as the snapshot shows it. */
export interface FeatureInputInfo {
  path: string;
  sha256: string;
  count: number;
  crs: string;
  label: string;
  /** The file is attached: the map and the reports can read it. */
  attached: boolean;
  min_confidence?: number;
  min_area_m2?: number;
  near_cut_m?: number;
  /** Buildings only, when attached: costed, and counted apart. */
  counted?: number;
  below_confidence?: number;
  below_area?: number;
  /** Buildings: the least depth of water that counts one as flooded (the optimise setting). */
  min_depth_m?: number;
}
export const clearFeatures = (key: FeatureKey) => invoke<Snapshot>("clear_features", { key });
/** Remove the structures layer from the design (spec 0030); the file stays where it is. */
export const clearStructuresLayer = () => invoke<Snapshot>("clear_structures_layer");
/** The glTF models the structures layer names, by their path in the layer: the bytes of each one found. */
export const structureModels = () => invoke<Record<string, Uint8Array>>("structure_models");
/** Add a structure (spec 0030), a GeoJSON Feature in WGS84, with an optional glTF model: written to the
 * layer file in the project, the model copied into its models/ folder. */
export const addStructure = (structure: unknown, model: File | null) => invoke<Snapshot>("add_structure", { structure, model });
export const setBuildingFilters = (filters: { min_confidence?: number; min_area_m2?: number; near_cut_m?: number }) => invoke<Snapshot>("set_building_filters", { filters });
/** A feature file as the map draws it: WGS84, each feature numbered `fid` as the session numbers it. */
export interface FeatureMap {
  type: "FeatureCollection";
  features: { type: "Feature"; geometry: { type: string; coordinates: unknown }; properties: Record<string, unknown> & { fid: number; id: string } }[];
}
/** What a click on feature `fid` reads, with the water of pool water `pool` there when given. */
export const featureCard = (key: FeatureKey, fid: number, pool: number | null) => invoke<import("./features").FeatureCard>("feature_card", { key, fid, pool });
/** Which features the map's pool water covers at least `minDepth` deep, and how many by pool. */
export interface FeaturesFlooded {
  fids: number[];
  depths: number[];
  pools: { number: number; flooded: number; counted: number }[];
  min_depth_m: number;
}
export const featuresFlooded = (key: FeatureKey, pool: number, minDepth: number) => invoke<FeaturesFlooded>("features_flooded", { key, pool, minDepth });
/** The buildings and the channel (BLD-1): in the cut, near it, severed; null with no buildings or channel. */
export interface BuildingConflicts {
  taken: number;
  near: number;
  severed: number;
  taken_apart: number;
  near_apart: number;
  severed_apart: number;
  near_cut_m: number;
  from_volumes: boolean;
  fids: { taken: number[]; near: number[]; severed: number[] };
}
export const buildingConflicts = () => invoke<BuildingConflicts | null>("building_conflicts");
/** A bridge a road makes: a road tagged `bridge` that crosses the river. Its deck level is the mean of
 * the ground at its two ends, null with no terrain there. */
export interface RoadBridge {
  fid: number;
  part: number;
  name: string;
  line: LonLat[];
  deck_level_m: number | null;
  ends_ground_m: [number | null, number | null];
  length_m: number;
  width_m: number;
}
export const roadBridges = () => invoke<RoadBridge[]>("road_bridges");
/** A feature file as the map draws it, or null when none is attached. */
export const featureMap = (key: FeatureKey) => invoke<FeatureMap | null>("feature_map", { key });
/** Load one input. With no path the user picks a file (a dropped file is a path on the desktop, a File in a browser); null comes back on cancel. Rejects with the session's reason. */
export const loadInput = (role: InputRole, path?: string | File) => invoke<Snapshot | null>("load_input", { role, path: path ?? null });
/** The water level at the river's start, and optionally a fall per metre (both as typed). */
export const setWater = (level: string, fall: string) => invoke<Snapshot>("set_water", { level, fall });

/** The alignment settings the app reads: the rolling circle's water-aware mode (#494). */
export interface AlignmentSettings {
  rolling_circle?: { use_water?: boolean | null } & Record<string, unknown>;
  /** The river-following line's settings, only those not their default (OPT-4). */
  river_following?: { seed_tolerance_m?: number | null; cut_force?: Record<string, boolean> } & Record<string, unknown>;
}
/** The rolling circle's water-aware mode, as the app offers it: `default` is the setting unset (on when the design has a river polygon). */
export type UseWater = "default" | "true" | "false";
/** The setting for a choice: unset (null), true or false. */
export const useWaterValue = (choice: UseWater): boolean | null => (choice === "default" ? null : choice === "true");
/** The choice for a stored setting. */
export const useWaterChoice = (value: boolean | null | undefined): UseWater => (value == null ? "default" : value ? "true" : "false");
/** Set the rolling circle's water-aware mode in the design (`owd align --use-water`); nothing runs, and a fresh alignment goes stale. Rejects with the reason. */
export const setUseWater = (choice: UseWater) =>
  invoke<Snapshot>("set_alignment_settings", { method: "rolling_circle", settings: { use_water: useWaterValue(choice) } });
/** Optimise settings the app may set. `length_weight`: the cost of one metre of design line, in the units of the cut cost (0 is off). `land_weight`: the cost of one m² of channel footprint outside the river polygon, in m³ of cut per m² (0 is off). `corridor_limit`: hold the pool search inside the corridor (false is off). `flood_cost_per_ha`: the cost of one hectare of land a pool floods outside the river polygon (0 is off). `max_above_bank_m`: the most a pool may stand above bank-full, in metres (null is no limit). */
export interface OptimiseSettings {
  length_weight?: number;
  land_weight?: number;
  corridor_limit?: boolean;
  flood_cost_per_ha?: number;
  max_above_bank_m?: number | null;
  /** Put the seams of a long pool on straights of the baseline (false is off). */
  seams_on_straights?: boolean;
  /** How far a seam may move from the even split, in metres (1,500 by default). */
  seam_window_m?: number;
  /** Let the line pass seams and weir sites through a gate, off the baseline's pose (false is off). */
  free_seams?: boolean;
  /** The straight between a left curve and a right curve, in metres (0 is off). */
  min_straight_m?: number;
  /** The straight through a weir site, in metres; null is two vessel lengths. */
  weir_straight_m?: number | null;
}
/** The refine stage's settings the app sets (spec 0034), flat in `stages.refine.settings`: the switch and
 * the window optimiser's settings. The design stores every window setting once any is set. */
export interface RefineSettings {
  /** On: the quantities measure the refined line. Off (the default): step 4's line. */
  enabled?: boolean;
  /** The preferred window length, and the shortest and longest (metres). */
  window_target_m?: number;
  window_min_m?: number;
  window_max_m?: number;
  /** The least gain to keep a window's change, as a share: 0.01 is 1 %. */
  adopt_threshold?: number;
  /** Polish each window's line after the search. */
  polish?: boolean;
  /** How far the polish may move the line (m); null: half the bottom width, at least 15 m. */
  polish_max_shift_m?: number | null;
  /** The polish's station spacing (m). */
  polish_station_m?: number;
}
/** What the refine stage keeps: its line (method `windows`, the window records in its details). */
export interface RefineResults {
  design_line: {
    details?: {
      n_windows: number;
      n_adopted: number;
      windows?: WindowRow[];
      totals?: { start?: { cost?: number | null; total_m3?: number | null }; result?: { cost?: number | null; total_m3?: number | null } };
    };
  };
  weirs_m: number[];
  pools: number[][];
}
/** Set refine settings in the design (spec 0034), as `owd refine` and `owd refine --off` do: the switch and the window settings. Nothing runs. Rejects with the reason. */
export const setRefineSettings = (settings: RefineSettings) => invoke<Snapshot>("set_refine_settings", { settings });
/** One window of the window optimiser, as the design line's details record it. */
export interface WindowRow {
  id: number;
  pass: number;
  start_m: number;
  end_m: number;
  full_start: { cost: number | null };
  full_found: { cost: number | null } | null;
  gain_pct: number | null;
  adopted: "found" | "polished_start" | "none";
  reason: string;
}
/** A flood setting of the optimise stage the app may set. */
export type FloodSetting = "flood_cost_per_ha" | "max_above_bank_m" | "building_cost";
/** What one pool of the weir cascade floods (`results.cascade.flood.pools`, written when a flood setting is on). */
export interface PoolFlood {
  start_m: number;
  end_m: number;
  level_m: number;
  /** The lift of the weir at the pool's lower end; null below the first weir. */
  lift_m: number | null;
  /** Flooded land outside the river polygon, hectares. */
  flooded_ha: number;
  flood_cost: number;
  /** The water reaches the edge of the flood grid: the hectares are a lower bound. */
  reaches_limit: boolean;
  /** The most the pool stands above bank-full in its reach, metres (bank-full is an estimate from the DEM). */
  max_above_bank_m: number | null;
}
/** The flooded land of the cascade's pools, in total and for each pool. */
export interface CascadeFlood {
  flooded_ha: number;
  flood_cost: number;
  flood_cost_per_ha: number;
  pools: (PoolFlood & { buildings_flooded?: number; settlement_flooded_ha?: number })[];
  /** BLD-1: the buildings the pools flood by the weir search's rule, when buildings are loaded. */
  buildings?: { flooded: number; loaded: number; building_cost: number; cost_per_building: number; min_depth_m: number; flooded_below_confidence: number; flooded_below_area: number; first: { id: string; lon_lat: [number, number]; pool: number }[] };
  settlement_flooded_ha?: number;
}
/** The join settings of the optimise stage that the app sets (OPT-3). */
export type JoinSetting = "seams_on_straights" | "free_seams" | "seam_window_m" | "min_straight_m" | "weir_straight_m";
/** Set optimise settings in the design, as `owd optimise --length-weight` does; nothing runs, and a fresh optimise stage goes stale. Rejects with the reason. */
export const setOptimiseSettings = (settings: OptimiseSettings) => invoke<Snapshot>("set_optimise_settings", { settings });
/** Set the memory a terrain grid may take on this machine, in GiB (empty: the default). Not part of the design. */
export const setTerrainLimit = (gib: string) => invoke<Snapshot>("set_terrain_limit", { gib });
export const setDownstreamPoint = (point: string) => invoke<Snapshot>("set_downstream_point", { point });
/** State the river mouth, `downstream` or `LON,LAT`, as `owd import --mouth` does (spec 0017). The river is turned to run from it when it is at the far end, and the stages that read it go stale. Rejects with the reason. */
export const setMouth = (mouth: string) => invoke<Snapshot>("set_mouth", { mouth });
/** Rename the study (spec 0019). No stage goes stale. Rejects an empty title with the reason. */
export const setTitle = (title: string) => invoke<Snapshot>("set_title", { title });
/** Set the run's objective (`SENSE:MEASURE`), limits (one `MEASURE<=VALUE` a line) and target level, each empty for none, as `owd run-inputs` does (spec 0017). No stage goes stale. Rejects with the reason and its code. */
export const setRunInputs = (objective: string, limits: string, targetLevel: string) => invoke<Snapshot>("set_run_inputs", { objective, limits, targetLevel });
export type RunMethod = "rolling_circle" | "reroute" | "river_following";
/** Set river-following settings in the design (`owd align --method river-following` and its flags); nothing runs, and a fresh alignment goes stale. Rejects with the reason. */
export const setRiverFollowing = (settings: Record<string, unknown>) =>
  invoke<Snapshot>("set_alignment_settings", { method: "river_following", settings });
export type OutputLevel = "concept" | "pre_feasibility" | "feasibility";
export type RunLimit = { measure: string; bound: "at_most" | "at_least"; value: number; currency?: string };
export type RunInputs = { objective?: { measure: string; sense: "minimise" | "maximise" }; limits?: RunLimit[]; target_level?: OutputLevel };
/** The snapshot after a run; `run.outcome` is `done` or `cancelled` (a cancelled run leaves the design as it was). Rejects with the reason. */
export type RunResult = Snapshot & { run: { stage: StageName; outcome: "done" | "cancelled" } };
export const runStage = (stage: StageName, method?: RunMethod) => invoke<RunResult>("run_stage", { stage, method: method ?? null });
export const cancelRun = () => invoke<boolean>("cancel_run");
/** Fetch a Copernicus DEM beside the saved design. */
export const fetchDem = () => invoke<Snapshot>("fetch_dem");

/** One row of the option comparison table. A number the session does not have is null. */
export interface OptionRow {
  id: string;
  name: string;
  method: string;
  dredge_m3: number | null;
  dry_cut_m3: number | null;
  total_m3: number | null;
  tallest_face_m: number | null;
  min_radius_m: number | null;
  r_min_m: number | null;
  /** The design line's own minimum radius against R_min (the `R_min` check), not the river's. */
  radius_ok: boolean | null;
  failed_checks: string[];
  /** The screening verdict after the volumes, and why, in words (#312). */
  verdict?: Verdict | null;
  verdict_reason?: string | null;
}
export interface CheckRow {
  option_id: string;
  option: string;
  check: string;
  passed: boolean;
  detail: string;
}
/** The table and checks list; rows and checks arrive with failures first. */
export interface OptionTable {
  screening: string;
  volumes_status: "not run" | "fresh" | "stale";
  rows: OptionRow[];
  checks: CheckRow[];
  /** What a constraint stretch is and what its dredge and dry cut mean: one wording, from the core. */
  stretch_note?: string;
}
export const optionTable = () => invoke<OptionTable>("option_table");

/** The long section of one option as series along its chainage. A value the session lacks is null. */
export interface LongSection {
  screening: string;
  option_id: string;
  station_m: number;
  chainage_m: number[];
  bed_m: (number | null)[];
  water_level_m: (number | null)[];
  design_invert_m: (number | null)[];
  cut_depth_m: (number | null)[];
  dredge_area_m2: number[];
  excav_area_m2: number[];
  max_face_h_m: number[];
  positions: LonLat[];
}
/** The cross-section at one station: offsets are negative left, positive right of the line. */
export interface CrossSection {
  screening: string;
  chainage_m: number;
  position: LonLat;
  offsets_m: number[];
  terrain_m: (number | null)[];
  wet: boolean[];
  cut_face_m: (number | null)[];
  water_level_m: number;
  design_invert_m: number;
  half_width_m: number;
  depth_m: number;
  model: string;
  dredge_area_m2: number;
  excav_area_m2: number;
  max_face_h_m: number;
  bench_left: boolean;
  bench_right: boolean;
}
/** These three reject with the session's reason (for example: volumes not run, or stale). */
export const longSection = (option: string) => invoke<LongSection>("long_section", { option });
export const crossSection = (option: string, chainage: number) => invoke<CrossSection>("cross_section", { option, chainage });
export const stationNear = (option: string, lon: number, lat: number) => invoke<number>("station_near", { option, lon, lat });

/** Export through the session to a file the user picks. Returns the path, or null when they cancel. Rejects with the reason (for example: no design line yet). */
export const exportFile = (kind: "geojson" | "csv") => invoke<string | null>("export_file", { kind });

/** A drawing sheet as `owd draw` makes it (spec 0004): its number, title and SVG. */
export type SheetPage = { number: string; title: string; svg: string; warnings: string[] };
/** The drawing sheets of an option, from the same builder as `owd draw`. */
export const sheets = (option: string) => invoke<SheetPage[]>("sheets", { option });
/** Write each sheet's PDF of an option; the folder (desktop) or what was saved (web), or null on cancel. */
export const exportSheets = (option: string) => invoke<string | null>("export_sheets", { option });
/** What a report asks for (spec 0014): one kind or `all`, one format or `all`, and document control. */
export type ReportAsk = {
  kind: "screening" | "quantities" | "sections" | "run" | "all";
  format: "pdf" | "html" | "docx" | "all";
  revision: string;
  status: string;
  prepared: string;
  /** ISO 8601, today. */
  date: string;
};
/** Write the reports of the design, from the same builder as `owd report`; the folder (desktop) or
 * what was saved (web), or null on cancel. */
export const exportReport = (option: string | null, ask: ReportAsk) => invoke<string | null>("export_report", { option, ask });
/** The QA overlay of the study's banks over the Sentinel-2 image (spec 0013): a PNG and a KMZ, saved to a
 * folder the user picks (desktop) or as downloads (web). `fromKm`/`toKm` cut the stretch. null on cancel. */
export const exportQaOverlay = (fromKm?: number, toKm?: number) =>
  invoke<string | null>("export_qa_overlay", { fromKm: fromKm ?? null, toKm: toKm ?? null });

// --- the project folder (PROJ-1, web app) -----------------------------------------------------------
/** How one item of a project stands: see `lib/project.ts`. */
export type ProjectItemState = "loaded" | "found" | "changed" | "set" | "missing" | "none";
export interface ProjectItem {
  key: string;
  label: string;
  /** The path from the project folder; null: the text file does not name it. */
  path: string | null;
  state: ProjectItemState;
}
/** The open project folder, for the Project panel. */
export interface ProjectStatus {
  title: string;
  /** The folder's own name (the browser never tells where it is). */
  folder: string;
  design: string | null;
  items: ProjectItem[];
  /** A project read over the web, read only: its address without its token, and every host
   * it reads from. Absent for a folder. */
  web?: { shown: string; hosts: string[] };
}
/** What a folder with no `owd-project.json` holds in the standard places. */
export interface ProjectFound {
  designs: string[];
  dems: string[];
  inputs: { key: string; label: string; path: string }[];
  /** True when there is no choice to make: at most one design and one DEM, and at least one. */
  clear: boolean;
}
/** A folder the user chose. `found` is null when it has its text file; else what was found. */
export interface ProjectLook {
  folder: string;
  title: string | null;
  found: ProjectFound | null;
}
/** Whether this browser can open a folder (Chrome and Edge can). */
export const projectSupported = () => invoke<boolean>("project_supported");
/** Ask for a project folder. null when the user cancels. */
export const projectPick = () => invoke<ProjectLook | null>("project_pick");
/** The project folder remembered on this machine from last time, if any. */
export const projectRemembered = () => invoke<{ title: string; folder: string; web?: boolean } | null>("project_remembered");
/** Go back to the remembered folder; the browser asks for leave again. */
export const projectReopen = () => invoke<ProjectLook | null>("project_reopen");
export const projectForget = () => invoke<void>("project_forget");
/** Write `owd-project.json` into the chosen folder, naming the design and the DEM taken. */
export const projectAdopt = (design: string | null, dem: string | null) => invoke<void>("project_adopt", { design, dem });
/** Open the chosen project: the design and its DEM in one step. `onProgress` gets a line to show.
 * `project_note` says what opening changed in the design, if anything. */
export const projectOpen = (onProgress: (line: string) => void) => invoke<Snapshot & { project_note?: string | null; project_added?: string | null }>("project_open", { onProgress });
export const projectStatus = () => invoke<ProjectStatus | null>("project_status");
/** Load one listed item of the project into the design. */
export const projectLoad = (key: string, onProgress: (line: string) => void) => invoke<Snapshot>("project_load", { key, onProgress });
/** Open a project read over the web, read only: `address` is its folder's or its
 * owd-project.json's. `remember` keeps the address, token and all, in this browser for Reopen. */
export const projectOpenAddress = (address: string, remember: boolean, onProgress: (line: string) => void) =>
  invoke<(Snapshot & { project_note?: string | null }) | null>("project_open_address", { address, remember, onProgress });
/** Open the web project remembered in this browser. */
export const projectReopenWeb = (onProgress: (line: string) => void) => invoke<(Snapshot & { project_note?: string | null }) | null>("project_reopen_web", { onProgress });
/** The project address in the page's own address (`#project=`, or an old link's `?project=`), read
 * once; the history entry is replaced by `#project=` without the token. null: none. */
export const pageProject = () => invoke<string | null>("page_project");
/** The web DEM's numbers: requests, bytes, and the first refusal that stopped it, if any. */
export const webStatus = () => invoke<{ requests: number; bytes: number; retries: number; length: number; etag: string | null; problem: string | null } | null>("web_status");

/** Web only: open the bundled example (a short synthetic river with its DEM). null when the user cancels. */
export const openExample = () => invoke<Snapshot | null>("open_example");

/** One edit to a bank, with its points as `[lon, lat]`: redraw a stretch, or move, add and delete a vertex. */
export type BankEdit =
  | { kind: "splice"; points: LonLat[] }
  | { kind: "move"; index: number; to: LonLat }
  | { kind: "add"; after: number; at: LonLat }
  | { kind: "delete"; index: number };
/** Edit a bank. The session marks it `edited`, rebuilds the polygon and centreline, and makes later stages stale. Rejects with the reason (for example: it would cross the other bank). */
export const editBank = (side: "left_bank" | "right_bank", edit: BankEdit) => invoke<Snapshot>("edit_bank", { side, edit });
/** Undo the last bank edit. */
export const undoBankEdit = () => invoke<Snapshot>("undo_bank_edit");

/** Plan a reach (start, end and via points as [lon, lat]) and start a new study from it. null when the user keeps an unsaved design. */
export const reachRoute = (river: string, start: LonLat, end: LonLat, via: LonLat[]) => invoke<Snapshot | null>("reach_route", { river, start, end, via });
/** Give a JRC occurrence tile the user downloaded (a File in a browser). null on cancel. */
/** One river from the search: "name — region, country", and the OSM object to route. */
export interface RiverHit {
  osm_id: string;
  label: string;
  name: string;
  kind: string;
  region: string | null;
  country: string | null;
  country_code: string | null;
  also: string[];
  bbox: [number, number, number, number];
}
/** The rivers and canals whose name starts with or matches a text (at least 3 letters): Photon as the
 * user types, or Nominatim once (`once`) when Photon fails. */
export const reachSearch = (text: string, country: string, once = false) => invoke<RiverHit[]>("reach_search", { text, country: country.trim() || null, once });
/** Start a new study from a whole river chosen from the search. null when the user keeps an unsaved design. */
export const reachRiver = (osmId: string, also: string[], search: string) => invoke<Snapshot | null>("reach_river", { osmId, also, search });
/** Cut a reach out of the chosen river. null when the user keeps an unsaved design. */
export const reachCut = (start: LonLat, end: LonLat, via: LonLat[]) => invoke<Snapshot | null>("reach_cut", { start, end, via });
/** Draw the reach of an opened study again: its route is planned once more from OSM. */
export const reachRestore = () => invoke<Snapshot>("reach_restore");
export const reachAddTile = (file?: File) => invoke<Snapshot | null>("reach_add_tile", { file: file ?? null });
export type ReachStepName = "banks" | "edge_fit" | "level";
/** Run one step of the reach on the network. Rejects with the reason, or with `cancelled`. */
export const reachStep = (step: ReachStepName, percentile?: number) => invoke<Snapshot>("reach_step", { step, percentile: percentile ?? null });
/** Cancel the reach step that is running: its result is dropped. */
export const reachCancel = () => invoke<void>("reach_cancel");
/** Give the depth of a river with no survey: `[chainage, depth]` points, and a season label. */
/** Give the depth as typed: one depth (or empty) and a table of `chainage_m,depth_m` lines. The shell reads and checks both. */
export const setBed = (depth: string, table: string, season: string) => invoke<Snapshot>("set_bed", { depth, table, season });
/** Answer "what fits" over every vessel class. */
export const runFits = () => invoke<Snapshot>("run_fits");
/** The largest vessel the river allows: the size sweep of spec 0016. */
export const runEnvelope = () => invoke<Snapshot>("run_envelope");
