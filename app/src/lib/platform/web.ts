// The browser adapter: the owd-web WebAssembly session, in a Web Worker on this page. No server sees a
// design or a DEM. Where the desktop opens a dialog or writes a file, the browser picks a file or
// downloads one. A run that is cancelled ends the worker, and a new worker starts from the design as
// it was before the run. Errors thrown by the session are strings; they become rejected promises.
import { Host as WorkerHost } from "./host";
import type { FileDropEvent, Platform, ReachProgress, StageProgress } from "./types";
import { PROJECT_FILE, allowed, forget, handleFolder, itemState, listing, readAll, remember, remembered, type DirHandleLike, type ProjectFolder } from "../project";
import { pageAddress, queryWithoutProject, readBody, type WebFile, type WebPlan } from "../webProject";

/** The design worker, and the requests waiting on it (host.ts). */
const newHost = (onProgress: (p: StageProgress) => void, onReach: (p: ReachProgress) => void) => new WorkerHost(() => new Worker(new URL("./worker.ts", import.meta.url), { type: "module" }), onProgress, onReach);
type Host = WorkerHost;

const LAST_DESIGN = "owd.lastDesign";
const DEFAULT_NAME = "waterway-design.owd";
const EXAMPLE = "river-example.owd";
const EXAMPLE_DEM = "river-dem.tif";
const DISCARD = "The channel design has unsaved changes. Discard them?";

/** Storage may be missing or throw (private window, blocked site data): every use is guarded. */
function readKey(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}
function writeKey(key: string, value: string) {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    /* not remembered */
  }
}

const CANCELLED = "cancelled";

function download(name: string, data: BlobPart, type: string) {
  const url = URL.createObjectURL(new Blob([data], { type }));
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  a.style.display = "none";
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
}

/** Ask for a file with the browser's picker. null when the user cancels. */
function pickFile(accept: string): Promise<File | null> {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = accept;
    input.dataset.testid = "file-picker";
    // Present but out of sight, so a test can fill it in.
    input.style.cssText = "position:fixed;left:0;top:0;width:1px;height:1px;opacity:0;";
    const done = (file: File | null) => {
      input.remove();
      resolve(file);
    };
    input.addEventListener("change", () => done(input.files?.[0] ?? null));
    input.addEventListener("cancel", () => done(null));
    document.body.append(input);
    input.click();
  });
}

/** The part of a FileSystemFileHandle that saving uses. */
type SaveHandle = { name: string; createWritable: () => Promise<{ write: (t: string) => Promise<void>; close: () => Promise<void> }> };

/** The feature inputs (BLD-1), by their key in the design and in `owd-project.json`. */
const FEATURE_KEYS: string[] = ["buildings", "points_of_interest", "settlements", "roads"];
const FEATURE_WORDS: Record<string, string> = { buildings: "buildings", points_of_interest: "places", settlements: "settlements", roads: "roads" };

const bytesOf = async (file: File) => new Uint8Array(await file.arrayBuffer());

/** What `owd-project.json` says, as the engine read it (`project_read`). */
interface ProjectInfo {
  title: string | null;
  design: string | null;
  dem: string | null;
  items: { key: string; label: string; path: string | null }[];
}
/** The project folder that is open: the folder, and its text file as read. */
interface OpenProject {
  folder: ProjectFolder;
  info: ProjectInfo;
}
/** A project read over the web, read only: what its text file names, each file's address (in
 * memory only: an address may carry a token), and which of the files are there. */
interface OpenWeb {
  plan: WebPlan;
  present: Record<string, boolean>;
}
/** A DEM the worker reads over the web, by range: kept so a restart can open it again. */
type WebDem = { url: string };
const NO_FOLDER_ACCESS = "The browser did not let OWD into the folder. Use Open project, choose the folder again and allow editing.";
/** A write into the folder; a refusal by the browser is said in plain words. */
async function writeIn(folder: ProjectFolder, path: string, data: string | Uint8Array) {
  try {
    await folder.write(path, data);
  } catch (e) {
    if (e instanceof DOMException && (e.name === "NotAllowedError" || e.name === "SecurityError")) throw NO_FOLDER_ACCESS;
    throw `cannot write ${path} into the project folder "${folder.name}": ${e instanceof Error ? e.message : String(e)}`;
  }
}

export async function createWebPlatform(): Promise<Platform> {
  const progressHandlers = new Set<(p: StageProgress) => void>();
  const onProgress = (p: StageProgress) => progressHandlers.forEach((h) => h(p));
  const reachHandlers = new Set<(p: ReachProgress) => void>();
  const onReach = (p: ReachProgress) => reachHandlers.forEach((h) => h(p));
  let host = newHost(onProgress, onReach);
  await host.rpc("ping");

  /** The DEM the session holds, kept so a restart can give it back: the file itself, never its
   * bytes. The worker reads only the blocks it needs from it (COG-1), so a large sectioned DEM is
   * never loaded whole. */
  let dem: Blob | WebDem | null = null;
  /** The feature files the session holds (BLD-1: buildings, points of interest, settlements), kept so a
   * restart can attach them again: the path or name the session recorded them under, and the file. */
  let features: Record<string, { name: string; file: Blob }> = {};
  /** The structures layer the session holds (spec 0030), kept so a restart attaches it again. */
  let structuresFile: { name: string; file: Blob } | null = null;
  /** The Rule Set files loaded in this session, kept so a restart loads them again (#499). */
  const ruleSetTexts: string[] = [];
  /** Whether the design has unsaved changes, as the last snapshot said (or as it was before a restart). */
  let dirty = false;
  let carriedDirty = false;
  /** The run or network step under way. It is running from the press, while the design is first saved
   * for a restart; `started` once the work is in the worker, so Cancel then ends the worker. A Cancel
   * before that only marks it, and the work never starts. */
  let running: { stage: string; cancelled: boolean; started: boolean } | null = null;
  /** Cancel what is running: end the worker if the work is in it; if not, the work sees the mark and stops. */
  function cancelRunning() {
    if (!running) return false;
    running.cancelled = true;
    if (running.started) host.end(CANCELLED);
    return true;
  }

  const json = async <T>(method: string, ...args: unknown[]): Promise<T> => JSON.parse(await host.rpc<string>(method, ...args)) as T;

  /** The project folder that is open (PROJ-1), and the one chosen but not opened yet. */
  let project: OpenProject | null = null;
  let chosen: { folder: ProjectFolder; info: ProjectInfo | null } | null = null;
  /** The project read over the web that is open, read only. */
  let web: OpenWeb | null = null;
  /** The name the design is saved under: in a project, its path from the project folder, so the
   * design names its DEM from its own folder (`../terrain/x.tif`). */
  const docName = (snap: { file_name: string }) => project?.info.design ?? web?.plan.design?.path ?? snap.file_name;

  /** A snapshot: note its title and unsaved flag, and remember the design for a reload. */
  function follow<T extends { dirty: boolean; title: string; file_name: string }>(snap: T): T {
    if (carriedDirty) snap.dirty = true;
    dirty = snap.dirty;
    try {
      document.title = snap.title;
    } catch {
      /* no document title to set */
    }
    const name = docName(snap);
    host
      .rpc<string>("save_text", name)
      .then((text) => writeKey(LAST_DESIGN, JSON.stringify({ name, text })))
      .catch(() => {});
    return snap;
  }
  const change = async <T extends { dirty: boolean; title: string; file_name: string }>(method: string, ...args: unknown[]) => follow(await json<T>(method, ...args));

  const fileName = (snap: { file_name: string }) => (/\.owd$/.test(snap.file_name) ? snap.file_name : DEFAULT_NAME);
  const confirmDiscard = () => !dirty || window.confirm(DISCARD);

  /** The file the browser's save dialog gave us, so Save writes to it again without asking (File System Access). */
  let handle: SaveHandle | null = null;
  const canPick = () => typeof (window as unknown as { showSaveFilePicker?: unknown }).showSaveFilePicker === "function";

  async function writeTo(h: SaveHandle, text: string) {
    const w = await h.createWritable();
    await w.write(text);
    await w.close();
  }

  /** Save with the browser's save dialog. null when the user cancels it. */
  async function pickSave(suggested: string): Promise<SaveHandle | null> {
    try {
      return await (window as unknown as { showSaveFilePicker: (o: unknown) => Promise<SaveHandle> }).showSaveFilePicker({
        suggestedName: suggested,
        types: [{ description: "Channel design", accept: { "application/json": [".owd"] } }],
      });
    } catch (e) {
      if (e instanceof DOMException && e.name === "AbortError") return null;
      throw e;
    }
  }

  async function saveNamed(name: string, to?: SaveHandle) {
    const text = await host.rpc<string>("save_text", name);
    if (to) {
      await writeTo(to, text);
      handle = to;
    } else {
      handle = null;
      download(name, text, "application/json");
    }
    carriedDirty = false;
    return change("saved", name);
  }

  /** Save as: the browser's save dialog where there is one (it asks for the name), else a name prompt and a download. */
  async function saveAsChosen(current: string) {
    if (canPick()) {
      const h = await pickSave(current);
      if (!h) return null;
      project = null; // a copy somewhere else: it is no longer the project's design
      return saveNamed(/\.owd$/.test(h.name) ? h.name : `${h.name}.owd`, h);
    }
    const name = window.prompt("File name (the browser will download it)", current);
    if (name === null || name.trim() === "") return null;
    const clean = name.trim();
    project = null;
    return saveNamed(/\.owd$/.test(clean) ? clean : `${clean}.owd`);
  }

  /** Save the project's design back into the project folder. */
  async function saveInProject(p: OpenProject) {
    const path = p.info.design!;
    await writeIn(p.folder, path, await host.rpc<string>("save_text", path));
    handle = null;
    carriedDirty = false;
    return change("saved", path);
  }

  /** Give the user the files OWD made. In a project they go into `exports/` of the folder; else
   * the browser downloads them. Returns where they went, in words. */
  async function deliver(files: [string, BlobPart, string][], count?: string): Promise<string | null> {
    if (!files.length) return null;
    const p = project;
    if (!p) {
      for (const [name, data, type] of files) download(name, data, type);
      return count ?? files.map(([name]) => name).join(", ");
    }
    const paths: string[] = [];
    for (const [name, data] of files) {
      const path = await host.rpc<string>("project_export_path", name);
      await writeIn(p.folder, path, data as string | Uint8Array);
      paths.push(path);
    }
    return `${count ? `${count} in exports/` : paths.join(", ")} in the project folder "${p.folder.name}"`;
  }

  const canPickFolder = () => typeof (window as unknown as { showDirectoryPicker?: unknown }).showDirectoryPicker === "function";

  /** Look into a folder the user chose: its text file as the engine reads it, or, with no text
   * file, what the standard places hold. The folder is kept until it is opened. */
  async function look(folder: ProjectFolder) {
    const file = await folder.read(PROJECT_FILE);
    if (file) {
      const info = await json<ProjectInfo>("project_read", await file.text());
      chosen = { folder, info };
      return { folder: folder.name, title: info.title, found: null };
    }
    chosen = { folder, info: null };
    return { folder: folder.name, title: null, found: await json("project_find", JSON.stringify(await listing(folder))) };
  }

  /** Ask for a folder with the browser's folder dialog. null when the user cancels it. */
  async function pickProject() {
    if (!canPickFolder()) throw "This browser cannot open a folder: Chrome and Edge can. Use Open for the design and Load… for the DEM.";
    if (!confirmDiscard()) return null;
    let dir: DirHandleLike;
    try {
      dir = await (window as unknown as { showDirectoryPicker: (o: unknown) => Promise<DirHandleLike> }).showDirectoryPicker({ mode: "readwrite", id: "owd-project" });
    } catch (e) {
      if (e instanceof DOMException && e.name === "AbortError") return null;
      throw e;
    }
    return look(handleFolder(dir));
  }

  /** The folder remembered from last time; the browser asks the user for leave again. */
  async function reopenProject() {
    const last = await remembered();
    if (!last?.handle) throw "No project folder is remembered in this browser. Use Open project.";
    if (!confirmDiscard()) return null;
    if (!(await allowed(last.handle, true))) throw NO_FOLDER_ACCESS;
    return look(handleFolder(last.handle));
  }

  /** Write `owd-project.json` into the chosen folder, which has none: the design and the DEM the
   * user took, and the inputs found under their standard names. */
  async function adoptProject(design: string | null, dem: string | null) {
    if (!chosen) throw "Choose a project folder first.";
    const { folder } = chosen;
    if (await folder.read(PROJECT_FILE)) throw `${PROJECT_FILE} is already in the folder: OWD does not overwrite it.`;
    const text = await host.rpc<string>("project_adopt", JSON.stringify(await listing(folder)), folder.name, design ?? undefined, dem ?? undefined);
    await writeIn(folder, PROJECT_FILE, text);
    chosen = { folder, info: await json<ProjectInfo>("project_read", text) };
  }

  /** Open the chosen project: its design, and the DEM it names, in one step. */
  async function openProject(say: (line: string) => void) {
    if (!chosen?.info) throw "Choose a project folder first.";
    const { folder, info } = chosen;
    if (!info.design) throw `${PROJECT_FILE} names no design: add "design": "design/<name>.owd" to it.`;
    const designFile = await folder.read(info.design);
    if (!designFile) throw `The project names the design ${info.design}, but that file is not in the folder "${folder.name}".`;
    const text = await designFile.text();
    const demFile = info.dem ? await folder.read(info.dem) : null;
    say(demFile ? "Loading the design and the DEM…" : "Loading the design…");
    const before = project;
    project = { folder, info };
    try {
      let snap = await change<{ dirty: boolean; title: string; file_name: string; project_note?: string | null; project_added?: string | null }>("open_project_file", info.design, text, demFile ? info.dem : undefined, demFile ?? undefined);
      dem = demFile;
      features = {};
      // The buildings, points of interest and settlements the project names (BLD-1): attached when the
      // design names them (a file that changed keeps its warning), loaded when it names none.
      const notes: string[] = snap.project_note ? [snap.project_note] : [];
      // The inputs the project added to the design: normal, so said in one calm line, not a warning.
      const added: string[] = [];
      for (const key of FEATURE_KEYS) {
        const path = info.items.find((i) => i.key === key)?.path;
        const file = path ? await folder.read(path) : null;
        if (!path || !file) continue;
        say(`Loading ${path}…`);
        const named = !!(await json<{ document: { inputs: Record<string, unknown> } }>("snapshot")).document.inputs[key];
        try {
          snap = await change(named ? "attach_features" : "load_features", key, path, await readAll(file));
          features[key] = { name: path, file };
          if (!named) added.push(FEATURE_WORDS[key] ?? key);
        } catch (e) {
          if (!named) notes.push(`${path} was not loaded: ${String(e)}`);
          snap = await change("snapshot");
        }
      }
      // The structures layer the design names (spec 0030), from its path in the folder. A layer edited since
      // the design saw it is read too, and the session says the structures changed.
      structuresFile = null;
      if ((snap as unknown as { document?: { inputs?: Record<string, unknown> } }).document?.inputs?.structures_layer) {
        // A layer outside the project has no place here (the session warns of it); a layer that will
        // not read is said in a note. Either way the rest of the project opens.
        const where = (await json<{ layer: string | null }>("structures_paths")).layer;
        if (where) {
          try {
            const file = await folder.read(where);
            if (file) {
              say(`Loading ${where}…`);
              snap = await change("attach_structures_layer", where, await readAll(file));
              structuresFile = { name: where, file };
            }
          } catch (e) {
            notes.push(`${where} was not loaded: ${String(e)}`);
            snap = await change("snapshot");
          }
        }
      }
      snap.project_note = notes.length ? notes.join(" ") : null;
      snap.project_added = added.length ? `The project added ${added.length} input${added.length === 1 ? "" : "s"} to the design (${added.join(", ")}). Save to keep ${added.length === 1 ? "it" : "them"}.` : null;
      handle = null;
      carriedDirty = false;
      chosen = null;
      if (folder.handle) await remember({ handle: folder.handle as DirHandleLike, title: info.title ?? folder.name, folder: folder.name });
      web = null;
      return snap;
    } catch (e) {
      project = before;
      throw e;
    }
  }

  /** The open project for the panel: each item the text file names, and how it stands. */
  async function projectStatus() {
    const w = web;
    if (w) {
      const snap = await json<{ document: { inputs: Record<string, unknown> } }>("snapshot");
      const inputs = snap.document.inputs;
      const inDesign = (key: string) => (key === "design" ? true : key === "dem" ? !!inputs.dem && dem !== null : key === "water_pools" ? !!inputs.water_level : !!inputs[key]);
      const items = w.plan.items.map(({ key, label, path }) => ({ key, label, path, state: itemState(key, path, !!w.present[key], inDesign(key)) }));
      return { title: w.plan.title ?? w.plan.shown, folder: w.plan.shown, design: w.plan.design?.path ?? null, items, web: { shown: w.plan.shown, hosts: w.plan.hosts } };
    }
    const p = project;
    if (!p) return null;
    const snap = await json<{ warnings: string[]; document: { inputs: Record<string, unknown> } }>("snapshot");
    const inputs = snap.document.inputs;
    const demChanged = snap.warnings.some((w) => w.includes("has changed since its hash was recorded"));
    const attached = (snap as unknown as { feature_inputs?: Record<string, { attached: boolean }> }).feature_inputs ?? {};
    const inDesign = (key: string) => (key === "design" ? true : key === "dem" ? !!inputs.dem && dem !== null : key === "water_pools" ? !!inputs.water_level : FEATURE_KEYS.includes(key) ? !!attached[key]?.attached : !!inputs[key]);
    const items = [];
    for (const item of p.info.items) {
      const there = item.path ? (await p.folder.read(item.path)) !== null : false;
      // A feature file the design names but could not attach from the folder is another file.
      const changed = FEATURE_KEYS.includes(item.key) ? !!inputs[item.key] && !attached[item.key]?.attached : demChanged;
      items.push({ ...item, state: itemState(item.key, item.path, there, inDesign(item.key), changed) });
    }
    return { title: p.info.title ?? p.folder.name, folder: p.folder.name, design: p.info.design, items };
  }

  /** Load one item of the open project into the design, through the same calls as Load…. */
  async function projectLoad(key: string, say: (line: string) => void) {
    const w = web;
    if (w) {
      const f = w.plan.items.find((i) => i.key === key);
      if (!f?.url) throw "The project does not name that file.";
      if (key === "dem") {
        say(`Opening the DEM from ${w.plan.host}…`);
        const snap = await change("load_dem_url", f.path, f.url);
        dem = { url: f.url };
        return snap;
      }
      const bytes = await getFile(f as WebFile);
      if (!bytes) throw `${f.path} is not at ${f.shown}.`;
      if (key === "water_pools") return change("set_water_pools", new TextDecoder().decode(bytes));
      return change("load_input", key, f.path!.split("/").pop(), bytes, undefined);
    }
    const p = project;
    const path = p?.info.items.find((i) => i.key === key)?.path;
    if (!p || !path) throw "The project does not name that file.";
    const file = await p.folder.read(path);
    if (!file) throw `${path} is not in the project folder "${p.folder.name}".`;
    if (key === "dem") {
      say("Loading the DEM…");
      const snap = await change("load_dem_file", path, file);
      dem = file;
      return snap;
    }
    if (key === "water_pools") return change("set_water_pools", await file.text());
    if (FEATURE_KEYS.includes(key)) {
      say(`Loading ${path}…`);
      const snap = await change("load_features", key, path, await readAll(file));
      features[key] = { name: path, file };
      return snap;
    }
    return change("load_input", key, path.split("/").pop(), await readAll(file), undefined);
  }

  /** Bring back the design as it stood before a run, in a new worker. */
  async function restart(before: { name: string; text: string; dem: Blob | WebDem | null; dirty: boolean }) {
    host = newHost(onProgress, onReach);
    await host.rpc("ping");
    dem = before.dem;
    for (const text of ruleSetTexts) await host.rpc("load_rule_set_text", text);
    if (before.dem && !(before.dem instanceof Blob)) await host.rpc("open_text_url", before.name, before.text, before.dem.url);
    else await host.rpc("open_text_file", before.name, before.text, before.dem ?? undefined);
    for (const [key, f] of Object.entries(features)) await host.rpc("attach_features", key, f.name, await readAll(f.file)).catch(() => {});
    if (structuresFile) await host.rpc("attach_structures_layer", structuresFile.name, await readAll(structuresFile.file)).catch(() => {});
    carriedDirty = before.dirty;
  }

  // --- a project read over the web: read only; nothing is ever sent to it ------------------
  /** One file of a web project, whole, with progress: null when it is not there (404). Asked by the
   * page with an ordinary GET; the browser takes gzip and brotli as the server gives them. A refusal
   * is the engine's plain words, the address shown without its token. */
  async function getFile(f: WebFile, say?: (done: number, total: number | null) => void): Promise<Uint8Array | null> {
    let r: Response;
    try {
      r = await fetch(f.url, { credentials: "same-origin", cache: "no-cache" });
    } catch {
      throw await host.rpc<string>("remote_message", f.url, 0);
    }
    if (r.status === 404 || r.status === 410) return null;
    if (!r.ok) throw await host.rpc<string>("remote_message", f.url, r.status);
    return readBody(r, say);
  }

  /** Whether a file of a web project is there: one request for its first byte. Only a 404 (or 410)
   * says it is not. Any other refusal (a host that is down, a server error, no CORS rule) is left to
   * the reading of the file itself, which says why: the DEM is then opened and refused in plain
   * words, never taken as missing. */
  async function there(f: WebFile): Promise<boolean> {
    try {
      const r = await fetch(f.url, { credentials: "same-origin", cache: "no-cache", headers: { Range: "bytes=0-0" } });
      await r.body?.cancel().catch(() => {});
      return r.status !== 404 && r.status !== 410;
    } catch {
      return true;
    }
  }

  /** The words of a reading of the design: megabytes, with the total when the server says it. */
  const designProgress = (say: (line: string) => void) => {
    let last = -1;
    return (done: number, total: number | null) => {
      const mb = Math.floor(done / 1048576);
      if (mb === last) return;
      last = mb;
      say(total ? `Reading the design: ${mb} of ${Math.ceil(total / 1048576)} MB` : `Reading the design: ${mb} MB`);
    };
  };

  /** Open the project at `address` (its folder, or its owd-project.json), read only: the text file,
   * the design (with progress), then the DEM by range (never downloaded whole). `keep` remembers the
   * address, token and all, in this browser for Reopen; without it an address with a token is not
   * remembered at all. */
  async function openAddress(address: string, keep: boolean, say: (line: string) => void, ask = true) {
    if (ask && !confirmDiscard()) return null;
    const first = await json<WebPlan>("remote_project", address);
    say(`Reading ${PROJECT_FILE} from ${first.host}…`);
    const pf = await getFile({ path: PROJECT_FILE, url: first.project_file, shown: `${first.shown}${PROJECT_FILE}` });
    if (!pf) throw `There is no ${PROJECT_FILE} at ${first.shown}: give the address of the project folder or of its ${PROJECT_FILE}.`;
    const plan = await json<WebPlan>("remote_project", address, new TextDecoder().decode(pf));
    if (!plan.design) throw `The ${PROJECT_FILE} at ${plan.shown} names no design: it needs "design": "design/<name>.owd".`;
    const present: Record<string, boolean> = {};
    await Promise.all(plan.items.filter((i) => i.url && i.key !== "design").map(async (i) => (present[i.key] = await there(i as WebFile))));
    const designBytes = await getFile(plan.design, designProgress(say));
    if (!designBytes) throw `The project names the design ${plan.design.path}, but it is not at ${plan.design.shown}.`;
    present.design = true;
    const demThere = plan.dem && present.dem !== false ? plan.dem : null;
    say(demThere ? `Opening the DEM from ${plan.host}: only the parts the map and the stages need are read…` : "Opening the design…");
    const snap = await change<{ dirty: boolean; title: string; file_name: string }>("open_project_url", plan.design.path, new TextDecoder().decode(designBytes), demThere?.path ?? undefined, demThere?.url ?? undefined);
    web = { plan, present };
    project = null;
    chosen = null;
    dem = demThere ? { url: demThere.url } : null;
    handle = null;
    carriedDirty = false;
    // Reopen: an address with a token only when the user asked; a public one always.
    if (keep || !plan.token) await remember({ title: plan.title ?? plan.shown, folder: plan.shown, address: keep ? address : plan.shown });
    return snap;
  }

  /** The words Run says with a web project open: a run changes the design, and the project is read only. */
  const readOnlyRun = (w: OpenWeb) => `This project is read from ${w.plan.hosts.join(" and ")} and is read only: OWD does not run it here. To run it, copy the project folder to this computer and open it with Open project.`;

  /** The words Save says with a web project open, and asks with. */
  const readOnlySave = (w: OpenWeb) => `This project is read from ${w.plan.hosts.join(" and ")}: it is read only, and OWD never sends anything to it. Save a copy of the design to this computer?`;

  async function runStage(stage: string, method: string | null) {
    if (web) throw readOnlyRun(web);
    const mine = { stage, cancelled: false, started: false };
    running = mine;
    try {
      const snap = await json<{ file_name: string; dirty: boolean }>("snapshot");
      const before = { name: docName(snap), text: await host.rpc<string>("save_text", docName(snap)), dem, dirty: snap.dirty || carriedDirty };
      // Cancelled before the run began: the worker never changed the design.
      if (mine.cancelled) return { ...(await change<{ dirty: boolean; title: string; file_name: string }>("snapshot")), run: { stage, outcome: "cancelled" } };
      mine.started = true;
      try {
        const result = await json<{ dirty: boolean; title: string; file_name: string }>("run_stage", stage, method ?? undefined);
        carriedDirty = false;
        return follow(result);
      } catch (e) {
        // Cancel ended the worker; so can a stage that stopped unexpectedly. Either way the design is as it was.
        let alive = true;
        if (!mine.cancelled) await host.rpc("ping").catch(() => (alive = false));
        if (mine.cancelled || !alive) {
          await restart(before);
          const back = await change<{ dirty: boolean; title: string; file_name: string }>("snapshot");
          if (mine.cancelled) return { ...back, run: { stage, outcome: "cancelled" } };
          throw "the stage stopped unexpectedly: the design is as it was";
        }
        throw e;
      }
    } finally {
      if (running === mine) running = null;
    }
  }

  /** Where the reach sources are: empty is the public services; a test points them at recordings.
   * `?photon=URL` and `?nominatim=URL` on the page name another river search server, and
   * `?overpass=URL,URL` the Overpass servers, asked in that order (#319). */
  let reachAt = (() => {
    try {
      const q = new URLSearchParams(window.location.search);
      const at: Record<string, string> = {};
      for (const k of ["photon", "nominatim", "overpass"]) if (q.get(k)) at[k] = q.get(k)!;
      return Object.keys(at).length ? JSON.stringify(at) : "";
    } catch {
      return "";
    }
  })();

  /** One reach step in the worker. Cancel ends the worker, as for a stage, and the design comes back as it was. */
  /** Network work in the worker (a route, a reach step). Cancel ends the worker, as for a stage, and
   * the design comes back as it was. */
  async function network(method: string, ...args: unknown[]) {
    const mine = { stage: method, cancelled: false, started: false };
    running = mine;
    try {
      const snap = await json<{ file_name: string; dirty: boolean }>("snapshot");
      const before = { name: docName(snap), text: await host.rpc<string>("save_text", docName(snap)), dem, dirty: snap.dirty || carriedDirty };
      if (mine.cancelled) throw "cancelled: the design is as it was";
      mine.started = true;
      try {
        const result = await change<{ dirty: boolean; title: string; file_name: string }>(method, ...args);
        carriedDirty = false;
        return result;
      } catch (e) {
        if (mine.cancelled) {
          await restart(before);
          throw "cancelled: the design is as it was";
        }
        throw e;
      }
    } finally {
      if (running === mine) running = null;
    }
  }

  async function loadInput(role: string, given: unknown) {
    const file = given instanceof File ? given : await pickFile(role === "dem" ? ".tif,.tiff" : ".geojson,.json,.gpkg");
    if (!file) return null;
    if (FEATURE_KEYS.includes(role)) {
      const snap = await change("load_features", role, file.name, await readAll(file));
      features[role] = { name: file.name, file };
      return snap;
    }
    if (role === "structures_layer") {
      const snap = await change("load_structures_layer", file.name, await readAll(file));
      structuresFile = { name: file.name, file };
      return snap;
    }
    if (role === "dem") {
      // The file itself goes to the worker, which reads the blocks it needs (COG-1).
      const snap = await change("load_dem_file", file.name, file);
      dem = file;
      return snap;
    }
    const bytes = await bytesOf(file);
    return change("load_input", role, file.name, bytes, undefined);
  }

  async function openExample() {
    if (!confirmDiscard()) return null;
    const base = import.meta.env.BASE_URL;
    const [text, tif] = await Promise.all([fetch(`${base}examples/${EXAMPLE}`).then((r) => (r.ok ? r.text() : Promise.reject(`cannot load the example (${r.status})`))), fetch(`${base}examples/${EXAMPLE_DEM}`).then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(`cannot load the example DEM (${r.status})`)))]);
    // A server that does not have the example answers with the page: say so, not "not valid JSON".
    if (text.trimStart().startsWith("<")) throw `cannot load the example: the server sent a page in place of ${base}examples/${EXAMPLE}`;
    dem = new Blob([tif]);
    features = {};
    handle = null;
    project = null;
    web = null;
    carriedDirty = false;
    return change("open_text_file", EXAMPLE, text, dem);
  }

  const commands: Record<string, (args: Record<string, unknown>) => Promise<unknown>> = {
    snapshot: () => change("snapshot"),
    sizing_choices: () => json("sizing_choices"),
    load_rule_set_file: async () => {
      const file = await pickFile(".json");
      if (!file) return null;
      const text = await file.text();
      const loaded = await host.rpc<string>("load_rule_set_text", text);
      if (!ruleSetTexts.includes(text)) ruleSetTexts.push(text);
      return { loaded };
    },
    new_file: async () => {
      if (!confirmDiscard()) return null;
      dem = null;
      features = {};
      handle = null;
      project = null;
      web = null;
      carriedDirty = false;
      return change("new_design");
    },
    open_file: async () => {
      if (!confirmDiscard()) return null;
      const file = await pickFile(".owd");
      if (!file) return null;
      const text = await file.text();
      dem = null;
      features = {};
      handle = null;
      project = null;
      web = null;
      carriedDirty = false;
      return change("open_text", file.name, text, undefined);
    },
    save: async () => {
      // A web project is read only: Save offers a copy on this computer, and says why.
      if (web) return window.confirm(readOnlySave(web)) ? saveAsChosen(fileName(await json("snapshot"))) : null;
      if (project?.info.design) return saveInProject(project);
      const name = fileName(await json("snapshot"));
      if (handle) return saveNamed(handle.name, handle);
      return canPick() ? saveAsChosen(name) : saveNamed(name);
    },
    save_as: async () => saveAsChosen(fileName(await json("snapshot"))),
    set_rule_sets: (a) => change("set_rule_sets", JSON.stringify(a.ids), JSON.stringify(a.inputs)),
    set_vessel: (a) => change("set_vessel", a.vesselStandardId, a.draught),
    set_custom_vessel: (a) => change("set_custom_vessel", JSON.stringify(a.fields)),
    check_custom_vessel: (a) => json("check_custom_vessel", JSON.stringify(a.fields)),
    stretches_geojson: () => json("stretches_geojson"),
    run_stale: () => (web ? Promise.reject(readOnlyRun(web)) : change("run_stale")),
    activate_option: (a) => change("activate_option", a.option),
    map_geometry: () => json("map_geometry"),
    option_table: () => json("option_table"),
    hillshade: () => json("hillshade"),
    // The 3D view (MAP-2): the DEM's terrain tiles are made in the worker, from the DEM in memory.
    terrain_info: () => json("terrain_info"),
    terrain_tile: (a) => host.rpc("terrain_tile", a.state ?? "before", a.z, a.x, a.y),
    // The channel and its cut (MAP-5): derived in the worker from the design and the DEM in memory.
    channel_geometry: () => json("channel_geometry"),
    cut_tile: (a) => host.rpc("cut_tile", a.z, a.x, a.y),
    cut_at: (a) => json("cut_at", a.lon, a.lat),
    // Contours (MAP-3): traced in the worker from the same DEM, a vector tile for each map tile.
    contour_tile: (a) => host.rpc("contour_tile", a.state ?? "before", a.z, a.x, a.y, a.interval),
    // Weirs, locks and pools (MAP-4): the list is made by the session; the pool water is worked out in the
    // worker from the DEM in memory, and its tiles are made there too.
    map_structures: () => json("map_structures"),
    pool_water_info: () => json("pool_water_info"),
    pool_water_tile: (a) => host.rpc("pool_water_tile", a.id, a.z, a.x, a.y),
    pool_surface_tile: (a) => host.rpc("pool_surface_tile", a.id, a.state ?? "before", a.z, a.x, a.y),
    pool_water_at: (a) => json("pool_water_at", a.id, a.lon, a.lat),
    long_section: (a) => json("long_section", a.option),
    sheets: (a) => json("sheets", a.option),
    export_sheets: async (a) => {
      // each sheet's PDF, as `owd draw` names it; the browser saves them as downloads
      const pdfs = await host.rpc<[string, Uint8Array][]>("sheet_pdfs", a.option);
      return deliver(pdfs.map(([name, bytes]) => [name, bytes as BlobPart, "application/pdf"]), `${pdfs.length} PDF${pdfs.length === 1 ? "" : "s"}`);
    },
    export_report: async (a) => {
      // each report file, as `owd report` names it; the browser saves them as downloads
      const files = await host.rpc<[string, Uint8Array][]>("report_files", a.option ?? undefined, JSON.stringify(a.ask));
      const types: Record<string, string> = {
        pdf: "application/pdf",
        html: "text/html",
        docx: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
      };
      return deliver(files.map(([name, bytes]) => [name, bytes as BlobPart, types[name.split(".").pop() ?? ""] ?? "application/octet-stream"]));
    },
    export_qa_overlay: async (a) => {
      // the QA overlay's PNG and KMZ (spec 0013), drawn in the worker from the scenes; saved as downloads
      const files = await host.rpc<[string, Uint8Array][]>("qa_overlay", a.fromKm ?? undefined, a.toKm ?? undefined, reachAt);
      return deliver(files.map(([name, bytes]) => [name, bytes as BlobPart, name.endsWith(".kmz") ? "application/vnd.google-earth.kmz" : "image/png"]));
    },
    cross_section: (a) => json("cross_section", a.option, a.chainage),
    station_near: (a) => host.rpc("station_near", a.option, a.lon, a.lat),
    load_input: (a) => loadInput(a.role as string, a.path),
    clear_features: async (a) => {
      delete features[a.key as string];
      return change("clear_features", a.key);
    },
    set_building_filters: (a) => change("set_building_filters", JSON.stringify(a.filters ?? {})),
    clear_structures_layer: async () => {
      structuresFile = null;
      return change("clear_structures_layer");
    },
    structure_models: async () => {
      // In a project the models are read from its folder; a layer loaded alone has none to read.
      const p = project;
      const out: Record<string, Uint8Array> = {};
      if (!p) return out;
      const { models } = await json<{ models: Record<string, string> }>("structures_paths");
      for (const [name, where] of Object.entries(models)) {
        const file = await p.folder.read(where).catch(() => null);
        if (file) out[name] = await readAll(file);
      }
      return out;
    },
    add_structure: async (a) => {
      const p = project;
      if (!p) throw "Open a project folder to add a structure: OWD writes it into the project's structures layer, and its model into models/.";
      const model = a.model instanceof File ? a.model : null;
      const bytes = model ? await readAll(model) : undefined;
      const w = await json<{ layer_path: string; layer_text: string; model_path: string | null }>("add_structure", JSON.stringify(a.structure), model?.name ?? undefined, bytes);
      // The model first and the layer last: the design records the layer only when both are written,
      // so a failed write leaves the design as it was.
      if (w.model_path && bytes) await writeIn(p.folder, w.model_path, bytes);
      await writeIn(p.folder, w.layer_path, w.layer_text);
      const snap = await change("structure_written", w.layer_path, w.layer_text);
      structuresFile = { name: w.layer_path, file: new Blob([w.layer_text]) };
      return snap;
    },
    feature_map: (a) => json("feature_map", a.key),
    building_conflicts: () => json("building_conflicts"),
    road_bridges: () => json("road_bridges"),
    feature_card: (a) => json("feature_card", a.key, a.fid, (a.pool as number | null) ?? undefined),
    features_flooded: (a) => json("features_flooded", a.key, a.pool, a.minDepth),
    set_water: (a) => change("set_water", a.level, a.fall),
    set_alignment_settings: (a) => change("set_alignment_settings", a.method, JSON.stringify(a.settings)),
    set_optimise_settings: (a) => change("set_optimise_settings", JSON.stringify(a.settings)),
    set_refine_settings: (a) => change("set_refine_settings", JSON.stringify(a.settings)),
    set_terrain_limit: (a) => change("set_terrain_limit", (a.gib as string) ?? ""),
    set_downstream_point: (a) => change("set_downstream_point", (a.point as string) ?? ""),
    set_mouth: (a) => change("set_mouth", (a.mouth as string) ?? ""),
    set_title: (a) => change("set_title", (a.title as string) ?? ""),
    set_run_inputs: (a) => change("set_run_inputs", (a.objective as string) ?? "", (a.limits as string) ?? "", (a.targetLevel as string) ?? ""),
    edit_bank: (a) => change("edit_bank", a.side, JSON.stringify(a.edit)),
    undo_bank_edit: () => change("undo_bank_edit"),
    run_stage: (a) => runStage(a.stage as string, (a.method as string | null) ?? null),
    cancel_run: async () => cancelRunning(),
    fetch_dem: () => Promise.reject("Fetching a DEM is not offered in the browser: load a GeoTIFF instead."),
    basemap_tiles: async () => null,
    reach_route: async (a) => {
      if (!confirmDiscard()) return null;
      carriedDirty = false;
      project = null;
      web = null;
      return network("reach_route", a.river ?? "", JSON.stringify({ start: a.start, end: a.end, via: a.via ?? [] }), reachAt);
    },
    reach_search: (a) => json("reach_search", a.text ?? "", a.country ?? "", a.once === true, reachAt),
    reach_river: async (a) => {
      if (!confirmDiscard()) return null;
      carriedDirty = false;
      project = null;
      web = null;
      return network("reach_river", a.osmId, JSON.stringify(a.also ?? []), (a.search as string) ?? "", reachAt);
    },
    reach_cut: async (a) => {
      if (!(await host.rpc<boolean>("reach_route_only")) && !confirmDiscard()) return null;
      carriedDirty = false;
      return change("reach_cut", JSON.stringify({ start: a.start, end: a.end, via: a.via ?? [] }));
    },
    reach_restore: () => network("reach_restore", reachAt),
    reach_add_tile: async (a) => {
      const file = a.file instanceof File ? a.file : await pickFile(".tif,.tiff");
      if (!file) return null;
      return change("reach_add_tile", file.name, await bytesOf(file));
    },
    reach_step: (a) => network("reach_step", a.step as string, (a.percentile as number | null) ?? undefined, reachAt),
    reach_cancel: async () => {
      cancelRunning();
    },
    set_bed: (a) => change("set_bed", (a.depth as string) ?? "", (a.table as string) ?? "", (a.season as string) ?? ""),
    run_fits: () => change("run_fits"),
    run_envelope: () => change("run_envelope"),
    open_example: openExample,
    export_file: async (a) => {
      const kind = a.kind as string;
      if (kind !== "geojson" && kind !== "csv") throw `\`${kind}\` is not an export: use geojson or csv`;
      const snap = await json<{ file_name: string }>("snapshot");
      const base = fileName(snap).replace(/\.owd$/, "");
      const text = await host.rpc<string>(kind === "geojson" ? "export_geojson" : "export_csv");
      return deliver([[`${base}.${kind}`, text, kind === "geojson" ? "application/geo+json" : "text/csv"]]);
    },
    // The project folder (PROJ-1): the folder is read and written here; its text file is the engine's.
    project_supported: async () => canPickFolder(),
    project_pick: pickProject,
    project_remembered: async () => {
      const last = await remembered();
      return last ? { title: last.title, folder: last.folder, web: !!last.address } : null;
    },
    project_reopen: reopenProject,
    // A project read over the web.
    project_open_address: (a) => openAddress(String(a.address ?? ""), a.remember === true, typeof a.onProgress === "function" ? (a.onProgress as (line: string) => void) : () => {}),
    project_reopen_web: async (a) => {
      const last = await remembered();
      if (!last?.address) throw "No project address is remembered in this browser.";
      return openAddress(last.address, last.address !== last.folder, typeof a.onProgress === "function" ? (a.onProgress as (line: string) => void) : () => {});
    },
    /** The project named in the page's own address (`#project=`, or an old link's `?project=`), read
     * once. The history entry is replaced at once, before anything is asked, with no project in it, then
     * with `#project=` and the address without its token: neither the address bar nor the history keeps
     * the token, and an old link moves to the fragment, which no request holds. */
    page_project: async () => {
      const search = window.location.search;
      const given = pageAddress(search, window.location.hash);
      if (!given) return null;
      const tidy = (shown: string) => {
        try {
          const h = shown ? `#project=${encodeURIComponent(shown)}` : "";
          window.history.replaceState(window.history.state, "", `${window.location.pathname}${queryWithoutProject(search)}${h}`);
        } catch {
          /* no history to tidy */
        }
      };
      tidy("");
      tidy((await json<WebPlan>("remote_project", given)).shown);
      return given;
    },
    web_status: () => json("web_status"),
    project_forget: async () => {
      await forget();
    },
    project_adopt: (a) => adoptProject((a.design as string | null) ?? null, (a.dem as string | null) ?? null),
    project_open: (a) => openProject(typeof a.onProgress === "function" ? (a.onProgress as (line: string) => void) : () => {}),
    project_status: projectStatus,
    project_load: (a) => projectLoad(a.key as string, typeof a.onProgress === "function" ? (a.onProgress as (line: string) => void) : () => {}),
  };

  // Bring back the last design, if there is one. Any failure leaves the empty design.
  try {
    const raw = readKey(LAST_DESIGN);
    if (raw) {
      const last = JSON.parse(raw) as { name: string; text: string };
      await host.rpc("open_text", last.name, last.text, undefined);
    }
  } catch {
    /* ignore: the empty design stays */
  }

  window.addEventListener("beforeunload", (e) => {
    if (dirty) {
      e.preventDefault();
      e.returnValue = "";
    }
  });

  const platform: Platform = {
    kind: "web",
    call: (command, args) => {
      const run = commands[command];
      return (run ? run(args ?? {}) : Promise.reject(`\`${command}\` is not available in the browser`)) as Promise<never>;
    },
    onReachProgress: async (handler) => {
      reachHandlers.add(handler);
      return () => reachHandlers.delete(handler);
    },
    onProgress: async (handler) => {
      progressHandlers.add(handler);
      return () => progressHandlers.delete(handler);
    },
    onFileDrop: async (handler: (e: FileDropEvent) => void) => {
      const over = (e: DragEvent) => {
        if (!e.dataTransfer?.types.includes("Files")) return;
        e.preventDefault();
        handler({ type: "over", x: e.clientX, y: e.clientY });
      };
      const leave = (e: DragEvent) => {
        if (e.relatedTarget === null) handler({ type: "leave" });
      };
      const drop = (e: DragEvent) => {
        const file = e.dataTransfer?.files[0];
        if (!file) return;
        e.preventDefault();
        handler({ type: "drop", x: e.clientX, y: e.clientY, name: file.name, file });
      };
      window.addEventListener("dragover", over);
      window.addEventListener("dragleave", leave);
      window.addEventListener("drop", drop);
      return () => {
        window.removeEventListener("dragover", over);
        window.removeEventListener("dragleave", leave);
        window.removeEventListener("drop", drop);
      };
    },
  };
  // The smoke test reads results through this, and points the reach sources at recorded answers;
  // only a build in test mode has it.
  if (import.meta.env.MODE === "test") {
    commands.set_reach_endpoints = async (a) => {
      reachAt = JSON.stringify(a.endpoints ?? {});
    };
    (window as unknown as { __owdPlatform: Platform }).__owdPlatform = platform;
  }
  return platform;
}
