<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import * as api from "./lib/api";
  import type { ChannelView } from "./lib/channel";
  import type { BuildingConflicts, Choices, CrossSection as CrossSectionData, CustomFields, FitsSelection, FloodSetting, Hillshade, InputRole, LongSection as LongSectionData, LonLat, MapGeometry, MapStructures, OptionTable, ProjectLook, ProjectStatus, RunMethod, Snapshot, StageName, StretchCollection, TerrainInfo } from "./lib/api";
  import ProjectDialog from "./lib/ProjectDialog.svelte";
  import WebProjectDialog from "./lib/WebProjectDialog.svelte";
  import CrossSection from "./lib/CrossSection.svelte";
  import LongSection from "./lib/LongSection.svelte";
  import FloatPanel from "./lib/FloatPanel.svelte";
  import ResultsPanel from "./lib/ResultsPanel.svelte";
  import { takePick } from "./lib/structuresLayer";
  import type { Focus, TabId } from "./lib/results";
  import { currentTheme, optionVar, setTheme, type ThemeChoice } from "./lib/theme";
  import { BASEMAP_TILES } from "./lib/basemap";
  import MapPanel from "./lib/MapPanel.svelte";
  import ImageryControl from "./lib/ImageryControl.svelte";
  import { layerFor, DEFAULT_IMAGERY, type ImageryLayer } from "./lib/imagery";
  import BankEditor from "./lib/BankEditor.svelte";
  import StartFromRiver from "./lib/StartFromRiver.svelte";
  import { cancelledRun, lineOnScreen, plainNote, plainWarning, sectionReason, STAGE_LABEL } from "./lib/words";
  import SheetsView from "./lib/SheetsView.svelte";
  import type * as maplibregl from "maplibre-gl";
  import StepsPanel from "./lib/StepsPanel.svelte";
  import StepBody from "./lib/StepBody.svelte";
  import SettingsWindow from "./lib/SettingsWindow.svelte";
  import SizingForm from "./lib/SizingForm.svelte";
  import { STEPS, activeOption, refineOn, sheetOption, stepNeeds, stepStatus, stepSummary, type Step, type StepNumber } from "./lib/steps";
  import * as settings from "./lib/settings";
  import { platform } from "./lib/platform";
  import markLight from "./assets/owd-mark.svg";
  import markDark from "./assets/owd-mark-reversed-clear.svg";
  import Menu from "./lib/Menu.svelte";
  import MessageBar from "./lib/MessageBar.svelte";
  import StartCard from "./lib/StartCard.svelte";
  import VesselBar from "./lib/VesselBar.svelte";
  import { outsideText, vesselModel, type VesselModel } from "./lib/vessel";
  import { arrivalOrder, ordered, type Message } from "./lib/messages";

  // Display state only: the channel design, its stage status and its results all come from Rust.
  let snap = $state<Snapshot | null>(null);
  let choices = $state<Choices | null>(null);
  let error = $state<string | null>(null);
  let geometry = $state<MapGeometry | null>(null);
  let selectedId = $state<string | null>(null);
  let table = $state<OptionTable | null>(null);
  let longSection = $state<LongSectionData | null>(null);
  let crossSection = $state<CrossSectionData | null>(null);
  let sectionNote = $state<string | null>(null);
  /** The station: a chainage on the selected option's line, set by the slider, a plot click or a map click. */
  let station = $state<number | null>(null);
  let offline = $state(false);
  let hillshade = $state<Hillshade | null>(null);
  let terrain = $state<TerrainInfo | null>(null);
  let channel = $state<ChannelView | null>(null);
  let tiles = $state<string | null>(null);
  let imagery = $state<ImageryLayer>(layerFor(DEFAULT_IMAGERY));
  let imageryNote = $state<string | null>(null);
  let imageryControl = $state<ImageryControl | undefined>();
  let shadeFor: string | null = null;
  let map = $state<maplibregl.Map | undefined>();
  let editingBanks = $state(false);
  /** "Start from a river" (spec 0012) is showing in the left panel. */
  let reachView = $state(false);
  /** The Sheets view over the map and sections (spec 0004): the drawing sheets of the active option. */
  let sheetsView = $state(false);
  /** The sheet the Sheets view opens at, asked for from step 7's list; null: the first. */
  let sheetAsk = $state<{ number: string } | null>(null);
  function openSheet(number: string) {
    sheetAsk = { number };
    sheetsView = true;
  }
  // Closed, the view forgets the sheet asked for: the Sheets button opens it at the first sheet.
  $effect(() => {
    if (!sheetsView) sheetAsk = null;
  });
  /** Set while a map click picks a point of the reach. */
  let reachPicker = $state<((lon: number, lat: number) => void) | undefined>();

  // The map redraws from the session's geometry whenever the design changes. A design with
  // nothing to draw yet (no CRS, no inputs) just shows the empty map.
  $effect(() => {
    void snap?.document;
    api.mapGeometry().then(
      (g) => (geometry = g),
      () => (geometry = null),
    );
  });

  // The constraint stretches, as the session exports them in WGS84, for the map and the table.
  let stretches = $state<StretchCollection | null>(null);
  /** The stretch picked in the table: its option and its place in that option's list. */
  let selectedStretch = $state<{ option: string; index: number } | null>(null);
  $effect(() => {
    void snap?.document;
    api.stretchesGeojson().then(
      (fc) => (stretches = fc),
      () => (stretches = null),
    );
  });
  // A stretch belongs to its option: another option, or a new design, drops the pick.
  $effect(() => {
    if (selectedStretch && selectedStretch.option !== selectedId) selectedStretch = null;
  });

  // A stage running on a worker: which, and the engine's line on how far it has got (spec 0034).
  let busy = $state<StageName | null>(null);
  let progressLine = $state("");
  let notice = $state<string | null>(null);
  /** What opening a project added to the design (BLD-1): normal, so a calm line, not a warning. */
  let projectAdded = $state<string | null>(null);
  let dropTarget = $state<InputRole | null>(null);

  /** Cancel was pressed and the run is stopping. On the web the design then loads again into a new
   * engine, which takes a while with a large DEM; a second Cancel then would end that engine too, so
   * the button waits (#584). */
  let cancelling = $state(false);

  async function run(stage: StageName, method?: RunMethod): Promise<boolean> {
    await flush();
    busy = stage;
    progressLine = "";
    notice = null;
    let next: Awaited<ReturnType<typeof api.runStage>> | undefined;
    // The new design and the end of busy land together, so no step shows its old status in between.
    try {
      next = await guard(() => api.runStage(stage, method));
      if (next) snap = next;
    } finally {
      busy = null;
      cancelling = false;
    }
    if (!next) return false;
    if (next.run.outcome === "cancelled") {
      // A call that was waiting when Cancel ended the engine failed with the bare word; the notice says it all.
      if (error?.startsWith("cancelled")) error = null;
      notice = cancelledRun(stage);
      return false;
    }
    return true;
  }

  async function cancel() {
    if (cancelling) return;
    cancelling = true;
    await guard(() => api.cancelRun());
  }

  /** Run the stages that are due, each on the worker, so it shows progress and can be cancelled.
   * The shell decides what is due (`snap.due`, the session's one run loop); this only steps
   * through its answer, asking again after each run. Stop at the first that does not finish, or
   * if a stage that just finished is still the first due (it would never end). */
  async function runStale() {
    let last: StageName | null = null;
    for (let next = snap?.due[0]; next && next !== last; next = snap?.due[0]) {
      last = next;
      if (!(await run(next))) return;
    }
  }

  const isWeb = platform().kind === "web";

  async function load(role: InputRole, path?: string | File) {
    await fileAction(() => api.loadInput(role, path));
  }

  /** River-following settings (OPT-4): the seed's tolerance, a cut-through forced on or off. */
  async function riverFollowing(settings: Record<string, unknown>) {
    await fileAction(() => api.setRiverFollowing(settings));
  }

  /** The design line the screen draws, and the stage that made it. */
  let lineName = $derived(lineOnScreen(snap?.document, snap?.stages, table?.rows[0]?.name, snap?.refine_status));
  async function exportAs(kind: "geojson" | "csv") {
    await flush();
    notice = null;
    const path = await guard(() => api.exportFile(kind));
    if (path) notice = `Exported to ${path}. The file says "Screening — not for construction".`;
  }

  async function fetchDem() {
    await fileAction(api.fetchDem);
  }

  /** The row under a window position given in CSS pixels, for drag and drop. */
  function rowAt(x: number, y: number): InputRole | null {
    const el = document.elementFromPoint(x, y);
    return (el?.closest("[data-drop-role]")?.getAttribute("data-drop-role") as InputRole | null) ?? null;
  }

  // The map fills the window under the menu bar. The steps panel (spec 0021), the results panel (spec
  // 0023), the profile (the long section) and the cross-section float over it.
  let profileOpen = $state(false);
  let sectionOpen = $state(false);
  /** The Panels menu's button: the focus goes back to it when a panel closes by Escape. */
  let panelsButton = $state<HTMLButtonElement | undefined>();
  let profilePanel = $state<FloatPanel | undefined>();
  let sectionPanel = $state<FloatPanel | undefined>();
  /** A toolbar toggle: show or hide a floating panel. An opened panel takes the focus, so Escape closes it. */
  async function togglePanel(which: "profile" | "section") {
    if (which === "profile") profileOpen = !profileOpen;
    else sectionOpen = !sectionOpen;
    await tick();
    (which === "profile" ? profilePanel : sectionPanel)?.focus();
  }

  // --- the results panel (spec 0023) --------------------------------------------------------------------
  let resultsShown = $state(true);
  let resultsMinimised = $state(false);
  let resultsTab = $state<TabId>("summary");
  /** How far the results panel covers the map from the bottom, when docked there: the map's notes move above it. */
  let resultsInset = $state(0);
  /** Show the results panel at a tab: a step's link to its table. */
  function openResults(tab: TabId) {
    resultsShown = true;
    resultsMinimised = false;
    resultsTab = tab;
  }
  function toggleResults() {
    resultsShown = !resultsShown;
    resultsMinimised = false;
  }
  /** The place a row of the panel stands for: the map flies there and marks it. */
  let focus = $state<Focus | null>(null);
  /** A row picked: fly the map there; with the profile or the section open, move the station there too. */
  function onFocus(f: Focus) {
    focus = { ...f };
    if (f.chainage != null) pickChainage(f.chainage);
  }
  function onSelectStretch(s: { option: string; index: number }, chainage: number) {
    selectedStretch = s;
    pickChainage(chainage);
  }
  // The weirs and pools, and the buildings in the cut, for the summary: asked again whenever the design changes.
  let structures = $state<MapStructures | null>(null);
  let conflicts = $state<BuildingConflicts | null>(null);
  $effect(() => {
    void snap?.document;
    void geometry;
    api.mapStructures().then(
      (m) => (structures = m),
      () => (structures = null),
    );
    api.buildingConflicts().then(
      (c) => (conflicts = c),
      () => (conflicts = null),
    );
  });

  // --- the design vessel in the bends (spec 0024) --------------------------------------------------------
  /** The vessel moving along the design line: worked out once for each line and vessel. The map's geometry
   * is asked for again after every change, so the model is kept while the channel and the line are the same. */
  let vesselKept: { key: string; model: VesselModel | null } | null = null;
  const vessel = $derived.by(() => {
    const path = channel?.geometry?.vessel;
    const line = geometry?.options[0];
    if (!channel || !path || !line) return null;
    const key = `${channel.key}|${line.id}|${line.length_m}|${line.line.coordinates.length}`;
    if (vesselKept?.key !== key) vesselKept = { key, model: vesselModel(path, line.line.coordinates as LonLat[], line.length_m) };
    return vesselKept.model;
  });
  let vesselOpen = $state(false);
  /** The vessel's place (the chainage of its middle), and the stretch it has been along since the control opened. */
  let vesselAt = $state(0);
  let vesselFrom = $state(0);
  let vesselTo = $state(0);
  /** The station the vessel last moved the profile to: a station change from elsewhere moves the vessel. */
  let stationByVessel: number | null = null;
  // A new line or vessel: the vessel goes back to the start and its swept path is cleared.
  $effect(() => {
    const v = vessel;
    untrack(() => {
      vesselAt = vesselFrom = vesselTo = v?.min ?? 0;
    });
  });
  function moveVessel(c: number) {
    if (!vessel) return;
    const at = Math.min(Math.max(c, vessel.min), vessel.max);
    vesselAt = at;
    vesselFrom = Math.min(vesselFrom, at);
    vesselTo = Math.max(vesselTo, at);
    // The slider and the profile and section share the station.
    if (longSection) {
      pickChainage(at);
      stationByVessel = station;
    }
  }
  $effect(() => {
    const s = station;
    if (s == null || s === stationByVessel) return;
    untrack(() => moveVessel(s));
  });
  function toggleVessel() {
    vesselOpen = !vesselOpen;
    if (vesselOpen && vessel) vesselFrom = vesselTo = vesselAt;
  }
  let resultsInput = $derived({ snap, table, line: geometry?.options[0] ?? null, structures, conflicts, swept: outsideText(vessel) });

  // Sizing recomputes live, after a pause in typing (about 150 ms); nothing else reruns by itself.
  const PAUSE_MS = 150;
  let pending: ReturnType<typeof setTimeout> | undefined;
  let queued: (() => Promise<Snapshot>) | undefined;

  async function guard<T>(work: () => Promise<T>): Promise<T | undefined> {
    try {
      error = null;
      return await work();
    } catch (e) {
      error = String(e);
      return undefined;
    }
  }

  /** Send the queued sizing edit now. A refusal keeps the last good result and shows the reason. */
  async function flush() {
    clearTimeout(pending);
    pending = undefined;
    const send = queued;
    queued = undefined;
    if (!send) return;
    // A refused choice keeps the last good channel shape, shows the reason, and leaves the form as typed.
    const next = await guard(send);
    if (next) snap = next;
  }

  function onVessel(vessel: string, draught: string) {
    queued = () => api.setVessel(vessel, draught);
    clearTimeout(pending);
    pending = setTimeout(() => flush(), PAUSE_MS);
  }

  /** "Size" on the custom vessel's fields: a single press, sent at once after any queued edit. */
  async function onCustomVessel(fields: CustomFields) {
    await fileAction(() => api.setCustomVessel(fields));
  }

  /** A Rule Set or set input is a single pick, not typing: send it at once, after any queued edit. */
  async function onRuleSets(ids: string[], inputs: Record<string, string>) {
    await fileAction(() => api.setRuleSets(ids, inputs));
  }

  /** A file action is running (Save of a large design takes a moment). A second press, or Enter on a
   * button that still has focus, must not start another: it would ask for the name again. */
  let fileBusy = $state(false);
  let fileRunning = false;

  async function fileAction(action: () => Promise<Snapshot | null>) {
    if (fileRunning) return;
    fileRunning = true;
    fileBusy = true;
    try {
      await flush();
      const next = await guard(action);
      if (next) snap = next;
      return next;
    } finally {
      fileRunning = false;
      fileBusy = false;
      canPick = detectPick();
    }
  }

  /** What the web version's Save does, said where it is used. */
  const detectPick = () => isWeb && typeof (window as unknown as { showSaveFilePicker?: unknown }).showSaveFilePicker === "function";
  /** Whether the browser has a save dialog; read again after each file action. */
  let canPick = $state(detectPick());
  let SAVE_TITLE = $derived(!isWeb ? "Save the design" : canPick ? "Save the design to a file you choose, with your browser's save dialog" : "Your browser downloads the design to its downloads folder; it does not save in place");
  let SAVE_AS_TITLE = $derived(!isWeb ? "Save the design under another name" : canPick ? "Save the design under a name and place you choose, with your browser's save dialog" : "Asks for a name, then your browser downloads the file to its downloads folder");

  /** A header Save or Save as: let go of the button first (Enter would press it again), then run. */
  async function saveButton(e: MouseEvent | null, action: () => Promise<Snapshot | null>) {
    (e?.currentTarget as HTMLElement | null | undefined)?.blur();
    const inProject = action === api.save ? project : null;
    const saved = await fileAction(action);
    if (saved) projectAdded = null;
    if (saved && isWeb) notice = inProject?.web ? `Saved a copy, ${saved.file_name}, on this computer. The project at ${inProject.web.shown} is read only: nothing was sent to it.` : inProject?.design ? `Saved ${inProject.design} in the project folder "${inProject.folder}".` : canPick ? `Saved ${saved.file_name}.` : `Downloaded ${saved.file_name}: look in your browser's downloads folder.`;
  }

  // --- the project folder (PROJ-1): the design and its DEM from one folder, in one step ---------------
  /** The open project, as the Project panel shows it; null: none. Asked again after every change. */
  let project = $state<ProjectStatus | null>(null);
  /** A folder the user chose that has no owd-project.json yet: the dialog shows what was found. */
  let projectLook = $state<ProjectLook | null>(null);
  /** What opening the project, or loading one of its items, is doing now. */
  let projectProgress = $state<string | null>(null);
  /** The project folder remembered from last time, offered once at the start. */
  let lastProject = $state<{ title: string; folder: string; web?: boolean } | null>(null);
  /** The dialog of Open project from a web address. */
  let webDialog = $state(false);
  /** The first refusal of the web project's reading (an expired share link, a file that changed),
   * shown once as one plain line. */
  let webProblemShown = $state<string | null>(null);
  /** Chrome and Edge can open a folder; Firefox and Safari cannot. */
  const canProject = isWeb && typeof (window as unknown as { showDirectoryPicker?: unknown }).showDirectoryPicker === "function";
  const NO_PROJECT = "This browser cannot open a folder: Chrome and Edge can. Use Open for the design and Load… for the DEM.";
  $effect(() => {
    void snap;
    if (!isWeb || !snap) return;
    api.projectStatus().then(
      (p) => (project = p),
      () => (project = null),
    );
  });

  /** Open project, or Reopen: look into the folder, then open it, or show what was found. */
  async function chooseProject(look: () => Promise<ProjectLook | null>) {
    if (fileRunning) return;
    await flush();
    notice = null;
    const chosen = await guard(look);
    if (!chosen) return;
    lastProject = null;
    if (chosen.found) projectLook = chosen;
    else await loadProject();
  }
  /** Open the chosen project: its design and its DEM in one step, with a line of progress. */
  async function loadProject() {
    projectLook = null;
    await openDoc(async () => {
      projectProgress = "Opening the project…";
      try {
        const next = await api.projectOpen((line) => (projectProgress = line));
        if (next.project_note) notice = next.project_note;
        projectAdded = next.project_added ?? null;
        return next;
      } finally {
        projectProgress = null;
      }
    });
  }
  /** Open a project from a web address, read only, with a line of progress. */
  async function openWebProject(open: (say: (line: string) => void) => Promise<(Snapshot & { project_note?: string | null }) | null>) {
    webDialog = false;
    lastProject = null;
    webProblemShown = null;
    await openDoc(async () => {
      projectProgress = "Opening the project…";
      try {
        const next = await open((line) => (projectProgress = line));
        if (next?.project_note) notice = next.project_note;
        return next;
      } finally {
        projectProgress = null;
      }
    });
  }
  /** One plain line for a refusal of the web project's reading: an expired share link says only that. */
  const webLine = (p: string) => (p.includes("this share link has expired: ask for a new one") ? "This share link has expired: ask for a new one." : p);
  // While a web project is open, a refusal of its reading (a map tile, a section) is said once, as one
  // line, rather than left as holes in the map.
  $effect(() => {
    if (!isWeb || !project?.web) return;
    const timer = setInterval(() => {
      api.webStatus().then(
        (s) => {
          if (s?.problem && s.problem !== webProblemShown) {
            webProblemShown = s.problem;
            error = webLine(s.problem);
          }
        },
        () => {},
      );
    }, 1500);
    return () => clearInterval(timer);
  });
  /** "Use these and write owd-project.json". */
  async function adoptProject(design: string | null, dem: string | null) {
    const written = await guard(async () => {
      await api.projectAdopt(design, dem);
      return true;
    });
    if (!written) {
      projectLook = null;
      return;
    }
    await loadProject();
    if (!error) notice = [`Wrote owd-project.json into the project folder.`, notice].filter(Boolean).join(" ");
  }
  /** A Load button of the Project panel. */
  async function loadProjectItem(key: string) {
    await fileAction(async () => {
      try {
        return await api.projectLoad(key, (line) => (projectProgress = line));
      } finally {
        projectProgress = null;
      }
    });
  }

  /** The warnings the user dismissed, and whether the older-format row is dismissed or open. A
   * different design starts with all of them shown again. */
  let dismissedWarnings = $state<string[]>([]);
  let openInfoDismissed = $state(false);
  let shownWarnings = $derived((snap?.warnings ?? []).filter((w) => !dismissedWarnings.includes(w)));
  /** A structures layer edited outside OWD (spec 0030): its own note, not one about an older format. */
  const STRUCTURES_CHANGED = "The structures changed";
  let openInfo = $derived((snap?.open_notes ?? []).filter((n) => n.kind === "info" && !n.text.startsWith(STRUCTURES_CHANGED)));
  let structuresChanged = $derived((snap?.open_notes ?? []).find((n) => n.text.startsWith(STRUCTURES_CHANGED))?.text ?? null);
  /** True when opening also left something to do: then the row does not say "Nothing was lost". */
  let openHasActions = $derived((snap?.open_notes ?? []).some((n) => n.kind === "action"));
  function freshNotes() {
    dismissedWarnings = [];
    openInfoDismissed = false;
  }

  // --- the one message bar (spec 0020): every error, warning and note, newest first -------------------
  let messages = $derived.by<Message[]>(() => {
    const list: Message[] = [];
    if (error) list.push({ key: `error:${error}`, kind: "error", text: plainWarning(webLine(error)), testid: "error" });
    if (notice) list.push({ key: `notice:${notice}`, kind: "note", text: notice, testid: "notice" });
    if (projectAdded) list.push({ key: `added:${projectAdded}`, kind: "note", text: projectAdded, testid: "project-added" });
    if (imageryNote) list.push({ key: `imagery:${imageryNote}`, kind: "warning", text: imageryNote, testid: "imagery-note" });
    for (const w of shownWarnings) list.push({ key: `warning:${w}`, kind: "warning", text: plainWarning(w), testid: "warning" });
    if (structuresChanged && !openInfoDismissed) list.push({ key: `structures:${structuresChanged}`, kind: "note", text: plainNote(structuresChanged), testid: "structures-changed" });
    if (openInfo.length && !openInfoDismissed) {
      const text = `Opened from an older format.${openHasActions ? "" : " Nothing was lost."}`;
      list.push({ key: "open-info", kind: "note", text, testid: "open-info", details: openInfo.map((n) => plainNote(n.text)) });
    }
    return list;
  });
  /** The keys in the order they came, newest first; kept between changes, not state. */
  let arrived: string[] = [];
  let shownMessages = $derived.by(() => {
    arrived = arrivalOrder(arrived, messages.map((m) => m.key));
    return ordered(arrived, messages);
  });
  function dismiss(m: Message) {
    if (m.testid === "error") error = null;
    else if (m.testid === "notice") notice = null;
    else if (m.testid === "project-added") projectAdded = null;
    else if (m.testid === "imagery-note") imageryNote = null;
    else if (m.testid === "open-info" || m.testid === "structures-changed") openInfoDismissed = true;
    else if (m.testid === "warning") dismissedWarnings = [...dismissedWarnings, m.key.slice("warning:".length)];
  }
  function dismissAll() {
    for (const m of shownMessages) dismiss(m);
  }

  // --- the start card (spec 0018, web app): the ways to start, while no design is open ----------------
  /** The card may show: at the start, and again after New. A design opening, Escape or Close shut it. */
  let startOpen = $state(isWeb);
  /** No design is open: none of the river inputs is loaded. (A reload brings the last design back with a
   * file name, so the name does not count.) */
  let blank = $derived(!!snap && (["left_bank", "right_bank", "centreline", "river_polygon", "dem", "water_level"] as const).every((k) => snap!.document.inputs[k] == null));
  let startShowing = $derived(startOpen && blank && !reachView);
  /** The part of the map the results panel covers at the bottom: the profile and the section start above it. */
  let below = $derived(resultsShown && !startShowing ? resultsInset : 0);
  function startFromRiver() {
    reachView = !reachView;
    if (reachView) {
      startOpen = false;
      // "Start from a river" is one way to make the data: step 1 shows it.
      stepOpen = 1;
      stepsShown = true;
      stepsMinimised = false;
    }
  }
  function openProjectButton() {
    if (canProject) chooseProject(api.projectPick);
    else notice = NO_PROJECT;
  }
  /** Show another option of the design: it becomes the active one. Nothing runs. */
  async function switchOption(id: string) {
    const next = await guard(() => api.activateOption(id));
    if (next) snap = next;
  }
  /** Reopen the project of last time: a folder (the browser asks again) or a web address. */
  function reopenLast() {
    if (lastProject?.web) openWebProject(api.projectReopenWeb);
    else chooseProject(api.projectReopen);
  }
  function forgetProject() {
    api.projectForget().catch(() => {}).finally(() => (lastProject = null));
  }

  // --- the study's name (spec 0019): click it to rename the study ---------------------------------------
  let renaming = $state(false);
  let titleInput = $state<HTMLInputElement | undefined>();
  async function startRename() {
    renaming = true;
    await tick();
    titleInput?.select();
  }
  async function rename() {
    if (!renaming) return;
    const title = titleInput?.value ?? "";
    renaming = false;
    if (title.trim() !== snap?.document.project.title) await fileAction(() => api.setTitle(title));
  }
  function renameKey(e: KeyboardEvent) {
    if (e.key === "Enter") rename();
    else if (e.key === "Escape") {
      e.stopPropagation();
      renaming = false;
    }
  }

  /** A snapshot from "Start from a river": a new study keeps no selection from the old one. */
  function openDocDone(next: Snapshot) {
    if (next.document.project.title !== snap?.document.project.title) {
      selectedId = null;
      station = null;
      freshNotes();
    }
    snap = next;
  }

  /** New and Open start a different study: its first option (a failing one, if any) is selected, not the old selection. */
  async function openDoc(action: () => Promise<Snapshot | null>) {
    if (fileRunning) return;
    fileRunning = true;
    fileBusy = true;
    try {
      await flush();
      // A new design starts an empty message list (spec 0020).
      notice = null;
      projectAdded = null;
      const next = await guard(action);
      if (!next) return;
      selectedId = null;
      station = null;
      freshNotes();
      snap = next;
      // New brings the start card back; any other design closes it (spec 0018).
      startOpen = isWeb && action === api.newFile;
    } finally {
      fileRunning = false;
      fileBusy = false;
      canPick = detectPick();
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && startShowing) {
      startOpen = false;
      return;
    }
    if (!(e.metaKey || e.ctrlKey)) return;
    const k = e.key.toLowerCase();
    if (k === "s") {
      e.preventDefault();
      saveButton(null, e.shiftKey ? api.saveAs : api.save);
    } else if (k === "o") {
      e.preventDefault();
      openDoc(api.openFile);
    } else if (k === "n") {
      e.preventDefault();
      openDoc(api.newFile);
    }
  }

  // The option table and checks list come from the session too, and refresh with every change.
  $effect(() => {
    void snap?.document;
    api.optionTable().then(
      (t) => {
        table = t;
        // Keep the selection while its option exists; otherwise select the first row (a failure, if any).
        if (!t.rows.some((r) => r.id === selectedId)) selectedId = t.rows[0]?.id ?? null;
      },
      () => (table = null),
    );
  });

  // The long section of the selected option, drawn from the station walk the volumes summed. It is
  // asked for again whenever the design or the selection changes; a refusal says why instead.
  let sectionRequest = 0;
  $effect(() => {
    const id = selectedId;
    void snap?.document;
    const mine = ++sectionRequest;
    if (!id) {
      longSection = null;
      crossSection = null;
      return;
    }
    api.longSection(id).then(
      (ls) => {
        if (mine !== sectionRequest) return;
        longSection = ls;
        sectionNote = null;
        if (station == null || station > ls.chainage_m[ls.chainage_m.length - 1]) station = ls.chainage_m[0];
      },
      (e) => {
        if (mine !== sectionRequest) return;
        longSection = null;
        crossSection = null;
        sectionNote = sectionReason(String(e), snap?.stages);
      },
    );
  });

  // The cross-section at the station. It is asked for when the slider settles, not at every step
  // of its travel: one section can take a while (a station with no stored profile is cut again on
  // the DEM). The panel says it is working meanwhile, and a refusal says why. Latest request wins.
  const CROSS_SETTLE_MS = 200;
  let crossRequest = 0;
  let crossBusy = $state(false);
  let crossNote = $state<string | null>(null);
  $effect(() => {
    const id = selectedId;
    const at = station;
    void longSection;
    // With both panels hidden nothing shows a section: none is asked for.
    if (!id || at == null || !longSection || !(profileOpen || sectionOpen)) {
      crossBusy = false;
      return;
    }
    const mine = ++crossRequest;
    crossBusy = true;
    const settle = setTimeout(() => {
      api.crossSection(id, at).then(
        (cs) => {
          if (mine !== crossRequest) return;
          crossSection = cs;
          crossNote = null;
          crossBusy = false;
        },
        (e) => {
          if (mine !== crossRequest) return;
          crossSection = null;
          crossNote = String(e).replace(/^Error:\s*/, "");
          crossBusy = false;
        },
      );
    }, CROSS_SETTLE_MS);
    return () => clearTimeout(settle);
  });

  /** The slider moves between the stations the session drew. */
  let stationIndex = $derived(longSection && station != null ? longSection.chainage_m.findIndex((c) => c >= station! - 1e-9) : 0);
  function slide(i: number) {
    if (longSection) station = longSection.chainage_m[i];
  }
  function pickChainage(c: number) {
    if (longSection) station = longSection.chainage_m.reduce((best, x) => (Math.abs(x - c) < Math.abs(best - c) ? x : best));
  }
  /** How near the design line a map click must be to count as a click on it, in screen pixels. */
  const LINE_REACH_PX = 10;
  /** True when a map point is on the design line as the map draws it. */
  function onDesignLine(lon: number, lat: number): boolean {
    if (!map) return false;
    try {
      const p = map.project([lon, lat]);
      const layers = ["options", "options-casing", "ticks"].filter((id) => map!.getLayer(id));
      const box: [maplibregl.PointLike, maplibregl.PointLike] = [[p.x - LINE_REACH_PX, p.y - LINE_REACH_PX], [p.x + LINE_REACH_PX, p.y + LINE_REACH_PX]];
      return layers.length > 0 && map.queryRenderedFeatures(box, { layers }).length > 0;
    } catch {
      return false;
    }
  }
  /** A map click. On the design line: go to the nearest station and show both panels. Elsewhere it
   * moves the station only while a panel shows it; with both hidden the map is left alone. */
  async function pickPoint(lon: number, lat: number) {
    if (takePick(lon, lat)) return;
    if (!selectedId || !longSection) return;
    const onLine = onDesignLine(lon, lat);
    if (!onLine && !(profileOpen || sectionOpen)) return;
    const c = await guard(() => api.stationNear(selectedId!, lon, lat));
    if (c == null) return;
    station = c;
    if (onLine) {
      profileOpen = true;
      sectionOpen = true;
    }
  }

  /** An option's colour (a CSS reference to its token): its place in the design's list, which is the order the map draws. */
  const indexOf = (id: string) => Math.max(geometry?.options.findIndex((o) => o.id === id) ?? 0, 0);
  const colourOf = (id: string) => optionVar(indexOf(id));

  // The hillshade is drawn once by the Rust side, and only when the imagery is offline. A new DEM
  // reference clears it.
  $effect(() => {
    const key = snap?.document.inputs.dem ? `${snap.document.inputs.dem.path}:${snap.document.inputs.dem.sha256}` : null;
    if (key !== shadeFor) {
      shadeFor = null;
      hillshade = null;
    }
    if (offline && shadeFor === null) {
      shadeFor = key ?? "";
      api.hillshade().then(
        (h) => (hillshade = h),
        () => (hillshade = null),
      );
    }
  });

  // The DEM as terrain for the 3D view (MAP-2). The engine knows which DEM is in memory: it is asked
  // after every snapshot (the answer is kept there, so asking is cheap), and the map is given a new
  // answer only when it changes. The desktop app has no tile path yet: it says so on the button.
  const TERRAIN_NOTE = isWeb ? null : "3D: in the web app only for now";
  $effect(() => {
    void snap;
    if (!isWeb || !snap) return;
    api.terrainInfo().then(
      (t) => {
        if (JSON.stringify(t) !== JSON.stringify(untrack(() => terrain))) terrain = t;
      },
      () => {},
    );
  });

  // The channel and its cut for the map (MAP-5): derived by the engine from the design, asked for after
  // every snapshot (the engine keeps its answer until the design changes), and given to the map only
  // when it changes. The desktop app has no path for it yet: its ticks say so.
  $effect(() => {
    void snap;
    if (!isWeb || !snap) return;
    api.channelGeometry().then(
      (c) => {
        if (c?.key !== untrack(() => channel)?.key) channel = c;
      },
      () => {},
    );
  });

  onMount(() => {
    const undo: (() => void)[] = [];
    // Outside the Tauri window (a browser test of the desktop build) these have nothing to listen to.
    platform()
      .onProgress((p) => (progressLine = p.line))
      .then((un) => undo.push(un))
      .catch(() => {});
    platform()
      .onFileDrop((e) => {
        if (e.type === "leave") dropTarget = null;
        else if (e.type === "over") dropTarget = rowAt(e.x, e.y);
        else {
          const role = rowAt(e.x, e.y);
          dropTarget = null;
          // A GeoTIFF is the DEM wherever it lands; vector data must land on its own row.
          if (/\.tiff?$/i.test(e.name)) load("dem", e.file);
          else if (role) load(role, e.file);
          else error = "Drop the file on the row it belongs to: left bank, right bank, river polygon, centreline, buildings, places or settlements.";
        }
      })
      .then((un) => undo.push(un))
      .catch(() => {});
    guard(async () => {
      tiles = (await api.basemapTiles()) ?? BASEMAP_TILES;
      choices = await api.sizingChoices();
      snap = await api.snapshot();
      // A project named in the page's own address (`#project=`, a shared link) opens at once.
      if (isWeb) {
        const given = await api.pageProject();
        if (given) await openWebProject((say) => api.projectOpenAddress(given, false, say));
      }
    });
    // The project of last time, if this browser kept it: offered, never opened by itself.
    if (isWeb) api.projectRemembered().then((last) => (lastProject = project ? null : last)).catch(() => {});
    return () => undo.forEach((u) => u());
  });

  /** The key of the custom vessel's row in the "what fits" answer, which has no class id. */
  const CUSTOM_ROW = "custom";

  /** "Use this vessel": choose the answer's Rule Set and size the channel for the class, then back to today's flow (alignment, then volumes). */
  async function useVessel(choice: string, selection: FitsSelection | null, vesselStandardId: string) {
    await flush();
    if (selection) {
      const inputs = Object.fromEntries(selection.set_inputs.map((i) => [i.name, i.value]));
      const chosen = await guard(() => api.setRuleSets(selection.rule_sets, inputs));
      if (!chosen) return;
      snap = chosen;
    }
    // The custom vessel's row (spec 0015) sizes the design's own custom vessel again.
    const stored = snap?.document.stages.sizing.settings?.custom_vessel;
    const custom = vesselStandardId === CUSTOM_ROW && stored;
    const next = await guard(() => (custom ? api.setCustomVessel(api.customFields(custom)) : api.setVessel(vesselStandardId, "")));
    if (!next) return;
    snap = next;
    reachView = false;
    const named = custom ? (next.document.stages.sizing.results?.vessel_label ?? "the custom vessel") : vesselStandardId;
    notice = `Vessel set: ${named} under ${choice}. Next: run the alignment, then the volumes.`;
  }

  // --- the steps panel (spec 0021) and the step settings windows (spec 0022) ---------------------------
  let stepOpen = $state<StepNumber | null>(1);
  let stepsMinimised = $state(false);
  let stepsShown = $state(true);
  /** How far the steps panel covers the map from the left, when docked there: the map's notes move past it. */
  let stepsInset = $state(0);
  /** The method the next design line run uses: step 3's main choice. */
  let alignMethod = $state<RunMethod>("rolling_circle");
  const statusOf = (s: Step) => stepStatus(s, snap, table, busy);
  const summaryOf = (s: Step) => stepSummary(s, snap, table);
  const needsOf = (s: Step) => stepNeeds(s, snap);
  async function toggleSteps() {
    stepsShown = !stepsShown;
    stepsMinimised = false;
  }

  /** The one settings window open: a step's, or the active option's (spec 0028); null: none. */
  let settingsFor = $state<StepNumber | "option" | null>(null);
  let settingsReturn = $state<HTMLElement | null>(null);
  function openSettings(which: StepNumber | "option", button: HTMLElement) {
    heldSizing = {};
    settingsReturn = button;
    // A different window replaces the open one: made anew, so its held values start from the design.
    settingsFor = null;
    tick().then(() => (settingsFor = which));
  }
  let dataFields = $derived(settings.dataFields(snap));
  let stored = $derived({
    1: settings.dataValues(snap),
    3: settings.alignmentValues(snap),
    4: settings.optimiseValues(snap?.document.stages.optimise.settings),
    "4b": settings.refineValues(snap?.document.stages.refine?.settings),
    option: settings.runValues(snap),
  });
  let gears = $derived<Partial<Record<StepNumber, boolean>>>({
    1: settings.anyNotDefault(dataFields, stored[1]),
    2: settings.sizingNotDefault(snap),
    3: settings.anyNotDefault(settings.ALIGNMENT_FIELDS, stored[3]),
    4: settings.anyNotDefault(settings.OPTIMISE_FIELDS, stored[4]),
    "4b": settings.anyNotDefault(settings.REFINE_FIELDS, stored["4b"]),
  });
  /** Step 4b's switch, in its row (spec 0034): sent at once; nothing runs. */
  let switches = $derived({
    "4b": { on: refineOn(snap), label: "Refine the line after the weirs", disabled: busy !== null || fileBusy, onChange: (on: boolean) => fileAction(() => api.setRefineSettings({ enabled: on })) },
  });
  let optionDot = $derived(settings.anyNotDefault(settings.RUN_FIELDS, stored.option));

  /** Send held changes one call at a time; stop at the first refusal (its reason is in the message bar). */
  async function sendAll(calls: (() => Promise<Snapshot>)[]): Promise<boolean> {
    for (const call of calls) if (!(await fileAction(call))) return false;
    return true;
  }
  function applyData(held: settings.Values): Promise<boolean> {
    const was = stored[1];
    const calls: (() => Promise<Snapshot>)[] = [];
    const t = (id: string) => held[id] as string;
    if (t("water-level") !== was["water-level"] || t("water-fall") !== was["water-fall"]) {
      // An unchanged fall goes as the design holds it, exactly, not as the field rounds it.
      const fall = t("water-fall") === was["water-fall"] ? settings.exactFall(snap) : t("water-fall");
      calls.push(() => api.setWater(t("water-level"), fall));
    }
    if (t("river-mouth") !== was["river-mouth"]) calls.push(() => api.setMouth(t("river-mouth")));
    if (t("downstream-point") !== was["downstream-point"]) calls.push(() => api.setDownstreamPoint(t("downstream-point")));
    if (t("terrain-limit") !== was["terrain-limit"]) calls.push(() => api.setTerrainLimit(t("terrain-limit")));
    return sendAll(calls);
  }
  function applyAlignment(held: settings.Values): Promise<boolean> {
    const was = stored[3];
    const calls: (() => Promise<Snapshot>)[] = [];
    if (held["use-water"] !== was["use-water"]) calls.push(() => api.setUseWater(held["use-water"] as api.UseWater));
    const tol = (held["rf-tolerance"] as string).trim();
    if (tol !== was["rf-tolerance"]) calls.push(() => api.setRiverFollowing({ seed_tolerance_m: tol === "" ? null : Number(tol) }));
    return sendAll(calls);
  }
  function applyOptimise(held: settings.Values): Promise<boolean> {
    const patch = settings.optimisePatch(held, stored[4]);
    return sendAll(Object.keys(patch).length ? [() => api.setOptimiseSettings(patch)] : []);
  }
  function applyRefine(held: settings.Values): Promise<boolean> {
    const patch = settings.refinePatch(held, stored["4b"]);
    return sendAll(Object.keys(patch).length ? [() => api.setRefineSettings(patch)] : []);
  }
  function applyRun(held: settings.Values): Promise<boolean> {
    if (settings.changed(settings.RUN_FIELDS, held, stored.option).length === 0) return Promise.resolve(true);
    return sendAll([() => api.setRunInputs(held["run-objective"] as string, held["run-limits"] as string, held["run-target-level"] as string)]);
  }

  // Step 2's window holds the Rule Sets and the vessel as the sizing form gives them, until Apply.
  let heldSizing = $state<{ sets?: [string[], Record<string, string>]; vessel?: [string, string]; custom?: CustomFields }>({});
  function holdSets(ids: string[], inputs: Record<string, string>) {
    const was = heldSizing.sets;
    heldSizing.sets = [ids.length ? ids : (was?.[0] ?? []), { ...(was?.[1] ?? {}), ...inputs }];
  }
  function holdVessel(vessel: string, draught: string) {
    heldSizing.custom = undefined;
    heldSizing.vessel = [vessel, draught];
  }
  function holdCustom(fields: CustomFields) {
    heldSizing.vessel = undefined;
    heldSizing.custom = fields;
  }
  /** Reset step 2: each set input back to its default, the draught back to the vessel class's own. */
  function resetSizing() {
    const s = snap?.document.stages.sizing.settings;
    const keys = (s?.rule_sets ?? [])
      .filter((r) => r.id !== "owd")
      .map((r) => {
        const listed = choices?.rule_sets.find((c) => c.id === r.id && c.version === r.version);
        return listed ? api.ruleSetKey(listed) : `${r.id}@${r.version}`;
      });
    heldSizing = { sets: [keys, {}], ...(s?.vessel_standard_id ? { vessel: [s.vessel_standard_id, ""] as [string, string] } : {}) };
  }
  function applySizing(): Promise<boolean> {
    const h = heldSizing;
    const calls: (() => Promise<Snapshot>)[] = [];
    if (h.sets) calls.push(() => api.setRuleSets(h.sets![0], h.sets![1]));
    if (h.vessel) calls.push(() => api.setVessel(h.vessel![0], h.vessel![1]));
    if (h.custom) calls.push(() => api.setCustomVessel(h.custom!));
    return sendAll(calls);
  }

  let theme = $state<ThemeChoice>(currentTheme());

  let anyStale = $derived((snap?.due.length ?? 0) > 0);
</script>

<svelte:window onkeydown={onKey} />

{#snippet sizingChoices()}
  <SizingForm {snap} {choices} part="choices" onRuleSets={holdSets} onVessel={holdVessel} onCustomVessel={holdCustom} onChoices={(c) => (choices = c)} />
  {#if heldSizing.sets || heldSizing.vessel || heldSizing.custom}<p class="held" data-testid="sizing-held">Held until Apply.</p>{/if}
{/snippet}

<div class="shell">
  <!-- The menu bar (spec 0019): the study's name, File, Panels and Run; Imagery, Settings and "?" at the right. -->
  <header data-testid="menu-bar">
    <span class="brand"><img class="mark-light" src={markLight} alt="OWD" /><img class="mark-dark" src={markDark} alt="OWD" /></span>
    {#if snap}
      <span class="study" data-testid="study">
        {#if renaming}
          <input bind:this={titleInput} class="title-input" data-testid="study-title-input" aria-label="Study name" value={snap.document.project.title} onkeydown={renameKey} onblur={rename} />
        {:else}
          <button class="title" data-testid="study-title" title="Rename the study" onclick={startRename}>{snap.document.project.title}</button>
        {/if}
        <span class="file" data-testid="file-label">{snap.file_name}{#if snap.dirty} <span class="dirty" data-testid="unsaved">(unsaved)</span>{/if}</span>
      </span>
    {/if}
    <Menu label="File" testid="file-menu">
      <button role="menuitem" data-testid="new" onclick={() => openDoc(api.newFile)}>New<span class="key">Ctrl+N</span></button>
      {#if isWeb}<button role="menuitem" data-testid="open-project" disabled={fileBusy} aria-disabled={!canProject} title={canProject ? "Open a project folder: OWD reads its owd-project.json, opens the design and loads the DEM in one step. Nothing is uploaded." : NO_PROJECT} onclick={openProjectButton}>{canProject ? "Open project" : "Open project (Chrome or Edge only)"}</button>{/if}
      {#if isWeb}<button role="menuitem" data-testid="open-web-project" disabled={fileBusy} title="Open a project from a web address (a bucket or a CDN): read only, the DEM read a part at a time. Nothing is sent to it." onclick={() => (webDialog = true)}>Open from address</button>{/if}
      {#if isWeb && lastProject && !project}<button role="menuitem" data-testid="menu-reopen-project" disabled={fileBusy} onclick={reopenLast}>Reopen {lastProject.title}</button>{/if}
      <button role="menuitem" data-testid="open" onclick={() => openDoc(api.openFile)}>Open<span class="key">Ctrl+O</span></button>
      {#if isWeb}<button role="menuitem" data-testid="open-example" onclick={() => openDoc(api.openExample)} title="A short synthetic river with its DEM">Open the example</button>{/if}
      <button role="menuitemcheckbox" data-testid="start-from-river" aria-checked={reachView} onclick={startFromRiver} title="Make a study's inputs from open data for a river reach">Start from a river</button>
      <button role="menuitem" disabled={fileBusy} data-testid="save" title={SAVE_TITLE} onclick={(e) => saveButton(e, api.save)}>Save<span class="key">Ctrl+S</span></button>
      <button role="menuitem" disabled={fileBusy} data-testid="save-as" title={SAVE_AS_TITLE} onclick={(e) => saveButton(e, api.saveAs)}>Save as<span class="key">Ctrl+Shift+S</span></button>
      <hr data-testid="file-divider" />
      <button role="menuitem" data-testid="export-geojson" disabled={!(table?.rows.length)} onclick={() => exportAs("geojson")} title="Design line options as GeoJSON (WGS84), with their checks">Export GeoJSON</button>
      <button role="menuitem" data-testid="export-csv" disabled={!(table?.rows.length)} onclick={() => exportAs("csv")} title="The quantity table as CSV">Export CSV</button>
    </Menu>
    <Menu label="Panels" testid="panels-menu" bind:button={panelsButton}>
      <button role="menuitemcheckbox" aria-checked={stepsShown} data-testid="steps-toggle" onclick={toggleSteps} title="Show or hide the steps panel over the map">Steps</button>
      <button role="menuitemcheckbox" aria-checked={resultsShown} data-testid="results-toggle" onclick={toggleResults} title="Show or hide the results panel over the map">Results</button>
      <button role="menuitemcheckbox" aria-checked={profileOpen} data-testid="profile-toggle" onclick={() => togglePanel("profile")} title="Show or hide the profile (the long section) over the map">Profile</button>
      <button role="menuitemcheckbox" aria-checked={sectionOpen} data-testid="section-toggle" onclick={() => togglePanel("section")} title="Show or hide the cross-section at the station over the map">Section</button>
      <button role="menuitemcheckbox" aria-checked={vesselOpen && !!vessel} data-testid="vessel-toggle" disabled={!vessel} onclick={toggleVessel} title={vessel ? "Show or hide the design vessel moving along the design line, with its swept path" : "The vessel needs a vessel (step 2) and a design line (step 3)"}>Vessel</button>
      <button role="menuitemcheckbox" aria-checked={sheetsView} data-testid="sheets-toggle" disabled={!(table?.rows.length)} onclick={() => (sheetsView = !sheetsView)} title="The drawing sheets of the active option, as owd draw makes them">Sheets</button>
    </Menu>
    {#if busy}
      <span class="running" data-testid="run-step">Running {STAGE_LABEL[busy] ?? busy}…</span>
      <button data-testid="run-cancel" onclick={cancel}>Cancel</button>
    {:else}
      <button class="primary" data-testid="run-button" disabled={!anyStale} onclick={runStale} title={anyStale ? "Run the steps that are out of date, in order" : "No step is out of date"}>{anyStale ? "Run" : "Up to date"}</button>
    {/if}
    <span class="grow"></span>
    {#if tiles}<ImageryControl bind:this={imageryControl} openTiles={tiles} bind:layer={imagery} bind:note={imageryNote} />{/if}
    <Menu label="Settings" testid="settings-menu" align="right">
      <label class="line theme">
        Theme
        <select aria-label="Theme" data-testid="theme-select" bind:value={theme} onchange={() => setTheme(theme)}>
          <option value="auto">Auto</option>
          <option value="light">Light</option>
          <option value="dark">Dark</option>
        </select>
      </label>
    </Menu>
    <Menu label="?" testid="help-menu" title="About this app" align="right">
      {#if snap}<span class="line" data-testid="engine-version">Engine {snap.engine_version}</span>{/if}
      {#if isWeb}<span class="line" data-testid="web-label">{project?.web ? `Web version: reading from ${project.web.hosts.join(", ")}; nothing is sent to it.` : "Web version: runs in this browser, nothing is uploaded."} <a href="/owd/docs#install">Get the desktop app</a></span>{/if}
    </Menu>
  </header>
  <div class="narrow" data-testid="narrow-note">OWD is made for screens 1280 px wide and up. In this window you can look at the map; nothing else is promised.</div>

  <MessageBar messages={shownMessages} progress={projectProgress} onDismiss={dismiss} onDismissAll={dismissAll} />

  <div class="body">
    <section class="main">
      {#if sheetsView}<SheetsView option={selectedId} study={sheetOption(snap)?.id ?? null} at={sheetAsk} onNotice={(m) => (notice = m)} onError={(m) => (error = m)} />{/if}
      <div class="maparea" data-testid="map-area">
      <div class="mapbox" style:--steps-inset="{stepsShown ? stepsInset : 0}px" style:--results-inset="{below}px">
        {#if tiles}<MapPanel {geometry} {selectedId} {stretches} {selectedStretch} {hillshade} {terrain} {channel} terrainNote={TERRAIN_NOTE} {imagery} onImageryFail={(src) => imageryControl?.fail(src)} stationPosition={profileOpen || sectionOpen ? (crossSection?.position ?? null) : null} onPick={editingBanks ? undefined : reachView && reachPicker ? reachPicker : pickPoint} onReady={(m) => (map = m)} bind:offline features={snap?.feature_inputs} structuresLayer={snap?.structures_layer ?? null} {focus} vessel={vesselOpen && vessel ? { model: vessel, at: vesselAt, from: vesselFrom, to: vesselTo } : null} />{/if}
        <BankEditor {map} {geometry} {snap} onSnap={(next) => (snap = next)} bind:active={editingBanks} />
        {#if startShowing}
          <StartCard {canProject} lastProject={project ? null : lastProject} busy={fileBusy} onProject={() => chooseProject(api.projectPick)} onRiver={startFromRiver} onExample={() => openDoc(api.openExample)} onReopen={reopenLast} onForget={forgetProject} onOpenFile={() => openDoc(api.openFile)} onClose={() => (startOpen = false)} />
        {/if}
        {#if stepsShown}
          <StepsPanel bind:open={stepOpen} bind:minimised={stepsMinimised} bind:inset={stepsInset} status={statusOf} summary={summaryOf} needs={needsOf} {gears} {switches} onGear={(n, button) => openSettings(n, button)} onHide={() => (stepsShown = false)} onOptionGear={(button) => openSettings("option", button)} {optionDot} option={activeOption(snap)} options={snap?.options ?? []} onOption={switchOption} busy={busy !== null} startOnly={startShowing}>
            {#snippet body(step: Step)}
              {#if step.n === 1 && reachView}
                <StartFromRiver {map} {snap} onSnap={(next) => openDocDone(next)} onError={(m) => (error = m)} onUseVessel={useVessel} bind:picker={reachPicker} />
              {:else}
                <StepBody {step} {snap} {choices} {table} {busy} {dropTarget} {lineName} bind:method={alignMethod} {onVessel} onLoad={(r) => load(r)} onFetch={fetchDem} onFeatureAction={(a) => fileAction(a)} {project} onProjectLoad={loadProjectItem} {indexOf} {selectedId} onSelect={(id) => (selectedId = id)} onResults={openResults} sheetsOpen={sheetsView} onSheets={() => (sheetsView = !sheetsView)} onSheet={openSheet} isOpen={stepOpen === step.n} onExport={exportAs} onNotice={(m) => (notice = m)} onError={(m) => (error = m)} />
              {/if}
            {/snippet}
            {#snippet actions(step: Step)}
              {#if step.stage && step.waits}
                <p class="step-run">
                  {#if busy === step.stage}
                    <button data-testid="cancel-{step.stage}" disabled={cancelling} onclick={cancel}>Cancel</button>
                    <span class="progress" role="status" data-testid="progress">{cancelling ? "Stopping the run and bringing the design back as it was. With a large DEM this takes a while." : `Running ${step.name.toLowerCase()}${progressLine ? `: ${progressLine}` : "…"}`}</span>
                  {:else}
                    <button class="primary" data-testid="run-{step.stage}" disabled={busy !== null || stepNeeds(step, snap) !== null || (step.stage === "refine" && !refineOn(snap))} onclick={() => run(step.stage!, step.stage === "alignment" ? alignMethod : undefined)}>Run</button>
                  {/if}
                </p>
              {/if}
            {/snippet}
          </StepsPanel>
        {/if}
        {#if vesselOpen && vessel && !startShowing}
          <VesselBar min={vessel.min} max={vessel.max} at={vesselAt} onMove={moveVessel} onClose={() => (vesselOpen = false)} />
        {/if}
        {#if resultsShown && !startShowing}
          <ResultsPanel bind:active={resultsTab} bind:minimised={resultsMinimised} bind:inset={resultsInset} left={stepsShown ? stepsInset : 0} input={resultsInput} busy={busy !== null} centreline={(geometry?.centreline?.coordinates ?? null) as LonLat[] | null} {selectedId} {stretches} {selectedStretch} {onSelectStretch} onForce={riverFollowing} {onFocus} onHide={() => (resultsShown = false)} />
        {/if}
      </div>
      {#if profileOpen}
        <FloatPanel bind:this={profilePanel} id="profile" title="Profile" place={(w, h) => ({ x: 12, y: h - below - 260 - 56, w: Math.min(560, w * 0.5 - 18), h: 260 })} onClose={() => (profileOpen = false)} returnFocus={panelsButton}>
          <div class="longbox">
            {#if longSection}
              <LongSection data={longSection} {station} colour={selectedId ? colourOf(selectedId) : "var(--ink)"} onPick={pickChainage} />
            {:else}
              <p class="slot" data-testid="section-note">{sectionNote ?? "Run volumes to see the long section."}</p>
            {/if}
          </div>
        </FloatPanel>
      {/if}
      {#if sectionOpen}
        <FloatPanel bind:this={sectionPanel} id="section" title="Cross-section" place={(w, h) => { const pw = Math.min(520, w * 0.5 - 18); return { x: w - pw - 12, y: h - below - 300 - 56, w: pw, h: 300 }; }} onClose={() => (sectionOpen = false)} returnFocus={panelsButton}>
          <label class="slider">
            Station
            <input
              type="range"
              data-testid="station-slider"
              aria-label="Station"
              min="0"
              max={Math.max((longSection?.chainage_m.length ?? 1) - 1, 0)}
              step="1"
              disabled={!longSection}
              value={stationIndex < 0 ? 0 : stationIndex}
              oninput={(e) => slide(Number(e.currentTarget.value))}
            />
          </label>
          <div class="csbody">
            {#if !longSection && sectionNote}
              <p class="slot" data-testid="cross-note">{sectionNote}</p>
            {:else}
              <CrossSection section={crossSection} busy={crossBusy} note={crossNote} colour={selectedId ? colourOf(selectedId) : "var(--ink)"} />
            {/if}
          </div>
        </FloatPanel>
      {/if}
      {#if settingsFor === "option"}
        <SettingsWindow title="Design: objective and limits" fields={settings.RUN_FIELDS} stored={stored.option} busy={busy !== null || fileBusy} onApply={applyRun} onClose={() => (settingsFor = null)} returnFocus={settingsReturn} />
      {:else if settingsFor === 1}
        <SettingsWindow title="1 Project and data: settings" fields={dataFields} stored={stored[1]} busy={busy !== null || fileBusy} onApply={applyData} onClose={() => (settingsFor = null)} returnFocus={settingsReturn} />
      {:else if settingsFor === 2}
        <SettingsWindow title="2 Vessel and channel: settings" fields={[]} stored={{}} busy={busy !== null || fileBusy} onApply={async () => true} onClose={() => (settingsFor = null)} returnFocus={settingsReturn} extra={{ body: sizingChoices, changed: Object.values(heldSizing).some((v) => v !== undefined), reset: resetSizing, apply: applySizing }} />
      {:else if settingsFor === 3}
        <SettingsWindow title="3 Design line: settings" fields={settings.ALIGNMENT_FIELDS} stored={stored[3]} method={alignMethod} busy={busy !== null || fileBusy} onApply={applyAlignment} onClose={() => (settingsFor = null)} returnFocus={settingsReturn} />
      {:else if settingsFor === 4}
        <SettingsWindow title="4 Weirs and pools: settings" fields={settings.OPTIMISE_FIELDS} stored={stored[4]} method="lattice" busy={busy !== null || fileBusy} onApply={applyOptimise} onClose={() => (settingsFor = null)} returnFocus={settingsReturn} />
      {:else if settingsFor === "4b"}
        <SettingsWindow title="4b Refine the line: settings" fields={settings.REFINE_FIELDS} stored={stored["4b"]} method="windows" busy={busy !== null || fileBusy} onApply={applyRefine} onClose={() => (settingsFor = null)} returnFocus={settingsReturn} />
      {/if}
      </div>
    </section>
  </div>

  {#if webDialog}<WebProjectDialog busy={fileBusy} onOpen={(address, remember) => openWebProject((say) => api.projectOpenAddress(address, remember, say))} onClose={() => (webDialog = false)} />{/if}
  {#if projectLook}<ProjectDialog look={projectLook} busy={fileBusy} onUse={adoptProject} onClose={() => (projectLook = null)} />{/if}

  <footer data-testid="status-line">Screening — not for construction{#if isWeb && project?.web}<span class="source" data-testid="web-source"> · Reading from {project.web.hosts.join(" and ")}; nothing is sent to it.</span>{/if}</footer>
</div>

<style>
  .shell { display: flex; flex-direction: column; height: 100vh; }
  /* One row, never wrapping: below 1280 px the study's name is cut short, the menus keep their place. */
  header { display: flex; flex-wrap: nowrap; gap: var(--sp-2); align-items: center; height: 44px; box-sizing: border-box; padding: 0 var(--sp-3); border-bottom: var(--lw-thin) solid var(--ink); background: var(--paper); white-space: nowrap; }
  header > :global(*) { flex: none; }
  .brand { display: flex; align-items: center; margin-right: var(--sp-1); }
  .brand img { height: 26px; }
  .mark-dark { display: none; }
  .grow { flex: 1 1 0; min-width: 0; }
  header > .study { flex: 0 1 auto; min-width: 60px; display: flex; gap: var(--sp-2); align-items: baseline; overflow: hidden; margin-right: var(--sp-2); }
  .study .title { min-width: 0; max-width: 28ch; padding: 2px 4px; overflow: hidden; text-overflow: ellipsis; border-color: transparent; background: transparent; font-weight: 600; }
  .study .title:hover { border-color: var(--rule-strong); }
  .title-input { width: 24ch; font-weight: 600; }
  .study .file { min-width: 0; overflow: hidden; text-overflow: ellipsis; color: var(--ink-3); font-size: var(--fs-12); }
  .dirty { color: var(--warn); font-weight: 600; }
  .running { font-size: var(--fs-12); color: var(--ink-2); }
  .theme { display: flex; gap: var(--sp-2); align-items: center; }
  .theme select { padding: 2px 6px; font-size: var(--fs-12); }
  .narrow { padding: 3px var(--sp-3); font-size: var(--fs-12); background: var(--surface); color: var(--ink-2); border-bottom: var(--lw-thin) solid var(--rule); }
  @media (min-width: 1280px) {
    .narrow { display: none; }
  }
  .body { flex: 1; display: flex; min-height: 0; }
  /* The map fills the window; the panels float over it. */
  .body > .main { flex: 1; min-width: 0; overflow: hidden; position: relative; display: flex; flex-direction: column; }
  .maparea { flex: 1; min-height: 120px; position: relative; overflow: hidden; }
  .mapbox { position: absolute; inset: 0; }
  .longbox { flex: 1; min-width: 0; min-height: 0; overflow: hidden; }
  .csbody { flex: 1; min-height: 0; min-width: 0; }
  .slider { display: flex; gap: var(--sp-2); align-items: center; padding: var(--sp-1) var(--sp-2); font-size: var(--fs-12); color: var(--ink-3); }
  .slider input { flex: 1; accent-color: var(--ink); }
  .step-run { display: flex; gap: var(--sp-2); align-items: center; margin: var(--sp-3) 0 0; }
  .progress { font-size: var(--fs-12); color: var(--ink-3); }
  .held { margin: var(--sp-2) 0 0; font-size: var(--fs-12); color: var(--ink-3); }
  .slot { color: var(--ink-3); font-style: italic; margin: var(--sp-2) 10px; font-size: var(--fs-13); }
  footer { padding: var(--sp-1) var(--sp-3); background: var(--accent); color: var(--accent-ink); font: 600 var(--fs-12) var(--font-ui); letter-spacing: 0.04em; }

  /* The reversed mark shows on the dark theme: chosen by the OS, or by data-theme. */
  :global(:root[data-theme="dark"]) .mark-light { display: none; }
  :global(:root[data-theme="dark"]) .mark-dark { display: block; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .mark-light { display: none; }
    :global(:root:not([data-theme="light"])) .mark-dark { display: block; }
  }
</style>
