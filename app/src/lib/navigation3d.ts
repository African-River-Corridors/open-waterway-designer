// Easier 3D navigation (spec 0027): turn and tilt about the point clicked, Reset view, Fit the study and
// the keys. Only the 3D view uses these; the flat map keeps the map's own right-drag turn about its middle.
import * as maplibregl from "maplibre-gl";
import type { MapGeometry } from "./api";

/** The keys the "?" on the map lists, in its order: what is pressed, and what it does. */
export const VIEW_KEYS: [string, string][] = [
  ["Right-drag or Ctrl+drag", "turn and tilt about the point under the cursor"],
  ["Arrows", "move"],
  ["Shift + ← →", "turn"],
  ["Shift + ↑ ↓", "tilt"],
  ["+ −", "zoom in and out"],
  ["Home", "fit the study"],
  ["N", "north up, no tilt"],
];

/** Degrees turned and tilted for each pixel dragged: the map's own rates, so the drag feels the same. */
const TURN_PER_PX = 0.8;
const TILT_PER_PX = 0.5;

/** The study's line: the design line shown, or the river (its centreline, banks or polygon) when there is
 * no design line yet. Empty with nothing drawn. */
export function studyLine(g: MapGeometry | null, selected: string | null): [number, number][] {
  if (!g) return [];
  const o = g.options.find((x) => x.id === selected) ?? g.options[0];
  const pts = o?.line.coordinates ?? g.centreline?.coordinates ?? (g.banks.length ? g.banks.flatMap((b) => b.line.coordinates) : (g.river_polygon?.coordinates[0] ?? []));
  return pts.filter((p) => Number.isFinite(p[0]) && Number.isFinite(p[1])).map((p) => [p[0], p[1]]);
}

/** Frame `pts` inside the map less `pad`, at the map's tilt and bearing as they are. On a tilted map the
 * near end is drawn larger than the far end, so the box the map works out is a first guess: the line is
 * then measured on the screen, centred and scaled until it fits. */
export function fitLine(m: maplibregl.Map, pts: [number, number][], pad: { top: number; right: number; bottom: number; left: number }, maxZoom = 16) {
  if (!pts.length) return;
  const bearing = m.getBearing();
  const pitch = m.getPitch();
  const lons = pts.map((p) => p[0]);
  const lats = pts.map((p) => p[1]);
  const first = m.cameraForBounds([[Math.min(...lons), Math.min(...lats)], [Math.max(...lons), Math.max(...lats)]], { padding: pad, bearing, maxZoom });
  m.jumpTo({ ...first, bearing, pitch });
  const c = m.getCanvas();
  const box = { l: pad.left, r: c.clientWidth - pad.right, t: pad.top, b: c.clientHeight - pad.bottom };
  if (box.r - box.l < 10 || box.b - box.t < 10) return;
  const extent = () => {
    const xy = pts.map((p) => m.project(p));
    const xs = xy.map((q) => q.x);
    const ys = xy.map((q) => q.y);
    return { x0: Math.min(...xs), x1: Math.max(...xs), y0: Math.min(...ys), y1: Math.max(...ys) };
  };
  const inside = (e: ReturnType<typeof extent>) => e.x0 >= box.l && e.x1 <= box.r && e.y0 >= box.t && e.y1 <= box.b;
  for (let i = 0; i < 8; i++) {
    const e = extent();
    const scale = Math.min((box.r - box.l) / Math.max(e.x1 - e.x0, 1), (box.b - box.t) / Math.max(e.y1 - e.y0, 1));
    if (inside(e) && scale < 1.15) break;
    m.panBy([(e.x0 + e.x1) / 2 - (box.l + box.r) / 2, (e.y0 + e.y1) / 2 - (box.t + box.b) / 2], { animate: false });
    // A little short of the full step, so the line ends inside the box rather than on its edge.
    m.jumpTo({ zoom: Math.min(maxZoom, m.getZoom() + Math.log2(scale) - 0.05) });
  }
  // Whatever the tilt: never leave a part of the line out of view.
  for (let i = 0; i < 40 && !inside(extent()) && m.getZoom() > m.getMinZoom(); i++) m.jumpTo({ zoom: m.getZoom() - 0.25 });
}

/** North up and no tilt, at the same centre and zoom. */
export const resetView = (m: maplibregl.Map) => m.easeTo({ bearing: 0, pitch: 0, duration: 400 });

/** A key pressed in a field is the field's, never the map's. */
export function isTyping(target: EventTarget | null) {
  const el = target as HTMLElement | null;
  return !!el && (el.isContentEditable || ["INPUT", "SELECT", "TEXTAREA"].includes(el.tagName));
}

/** In 3D (`on()`), a right-drag or a Ctrl-drag turns and tilts the view about the ground under the cursor
 * where the drag starts; that ground stays where it is on the screen. The map's own drag turn, about the
 * middle of the map, is switched off while `on()`. Home fits the study and N resets the view; the map's
 * own keys do the rest. Returns a function that takes the handlers off. */
export function orbitControls(m: maplibregl.Map, on: () => boolean, fit: () => void) {
  const box = m.getCanvasContainer();
  let drag: { at: maplibregl.Point; ground: maplibregl.LngLat; x: number; y: number; bearing: number; pitch: number } | null = null;

  /** Turn and tilt to `bearing` and `pitch`, then put the ground of the drag back under its pixel. */
  function orbit(bearing: number, pitch: number) {
    if (!drag) return;
    m.jumpTo({ bearing, pitch: Math.max(m.getMinPitch(), Math.min(m.getMaxPitch(), pitch)) });
    // The map keeps its centre on the ground, so a move changes the height there: correct a few times.
    for (let i = 0; i < 4; i++) {
      const now = m.project(drag.ground);
      if (Math.hypot(now.x - drag.at.x, now.y - drag.at.y) < 0.5) break;
      m.panBy([now.x - drag.at.x, now.y - drag.at.y], { animate: false });
    }
  }
  const down = (e: MouseEvent) => {
    if (!on() || !(e.button === 2 || (e.button === 0 && e.ctrlKey))) return;
    const r = box.getBoundingClientRect();
    const at = new maplibregl.Point(e.clientX - r.left, e.clientY - r.top);
    // Above the horizon there is no ground: turn about the middle of the map instead.
    const ground = m.unproject(at);
    const middle = new maplibregl.Point(m.getCanvas().clientWidth / 2, m.getCanvas().clientHeight / 2);
    const onGround = Number.isFinite(ground.lng) && Number.isFinite(ground.lat);
    drag = { at: onGround ? at : middle, ground: onGround ? ground : m.getCenter(), x: e.clientX, y: e.clientY, bearing: m.getBearing(), pitch: m.getPitch() };
    e.preventDefault();
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  };
  const move = (e: MouseEvent) => {
    if (!drag) return;
    orbit(drag.bearing + (e.clientX - drag.x) * TURN_PER_PX, drag.pitch + (e.clientY - drag.y) * TILT_PER_PX);
  };
  const up = () => {
    drag = null;
    window.removeEventListener("mousemove", move);
    window.removeEventListener("mouseup", up);
  };
  // In 3D the right button is the turn's, not the browser's menu.
  const menu = (e: MouseEvent) => on() && e.preventDefault();
  const key = (e: KeyboardEvent) => {
    if (!on() || e.altKey || e.ctrlKey || e.metaKey || isTyping(e.target)) return;
    if (e.key === "Home") fit();
    else if (e.key === "n" || e.key === "N") resetView(m);
    else return;
    e.preventDefault();
  };
  box.addEventListener("mousedown", down);
  box.addEventListener("contextmenu", menu);
  box.addEventListener("keydown", key);
  return () => {
    up();
    box.removeEventListener("mousedown", down);
    box.removeEventListener("contextmenu", menu);
    box.removeEventListener("keydown", key);
  };
}
