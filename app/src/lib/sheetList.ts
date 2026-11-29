// Step 7's sheet list (spec 0031, part a): one row and a small preview per drawing sheet, under a
// heading that names the option. A click opens the Sheets view at that sheet. Pure: no Svelte, no
// session, so the rules are tested without a browser.
import type { SheetPage } from "./api";
import type { StudyOption } from "./steps";

export interface SheetRow {
  number: string;
  title: string;
  /** The sheet as an image, for the preview. */
  preview: string;
  /** How many warnings the builder gave for the sheet. */
  warnings: number;
  /** What the row's button says to a screen reader. */
  label: string;
}

/** The list's heading: the option the sheets come from, or none. */
export const sheetHeading = (option: StudyOption | null) => (option ? `Drawings of ${option.name}` : "Drawings");

/** The sheet's SVG as an image source. An image keeps the sheet's ids to itself, so many previews and the
 * Sheets view never clash; it needs the SVG namespace to draw. */
export function previewSrc(svg: string): string {
  const own = /^<svg\b[^>]*\bxmlns=/.test(svg) ? svg : svg.replace(/^<svg\b/, '<svg xmlns="http://www.w3.org/2000/svg"');
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(own)}`;
}

/** One row per sheet, in the builder's order; none before the sheets are drawn. */
export const sheetRows = (pages: SheetPage[] | null): SheetRow[] =>
  (pages ?? []).map((p) => ({ number: p.number, title: p.title, preview: previewSrc(p.svg), warnings: p.warnings.length, label: `Open sheet ${p.number}, ${p.title}, in the Sheets view` }));

/** The line under the heading while there are no rows to show; null once there are. `line` is the
 * design line the sheets draw. */
export function sheetNote(s: { line: string | null; pages: SheetPage[] | null; error: string | null }): string | null {
  if (!s.line) return "Run step 3 for a design line: the sheets draw it.";
  if (s.error) return s.error;
  if (!s.pages) return "Drawing the sheets…";
  return s.pages.length ? null : "The option has no sheets to draw.";
}

/** Where the Sheets view opens: the sheet asked for, or the first when it is gone or none was asked. */
export function sheetAt(pages: SheetPage[], number: string | null): number {
  const i = number == null ? -1 : pages.findIndex((p) => p.number === number);
  return Math.max(0, i);
}
