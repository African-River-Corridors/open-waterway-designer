// Step 7's sheet list (spec 0031, part a), no browser: the heading, the rows, the note and the sheet a
// click opens. Run: node --test e2e/sheet-list.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { activeOption, sheetOption } from "../src/lib/steps.ts";
import { previewSrc, sheetAt, sheetHeading, sheetNote, sheetRows } from "../src/lib/sheetList.ts";

const SVG = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 420 297"><rect width="420" height="297"/></svg>';
const pages = [
  { number: "OWD-101", title: "Plan", svg: SVG, warnings: [] },
  { number: "OWD-201", title: "Long section", svg: SVG, warnings: ["the long section is clipped"] },
  { number: "OWD-301", title: "Cross-sections, ch 0 to 400", svg: SVG, warnings: [] },
];
const wide = { id: "wide", name: "Wide cut" };
const narrow = { id: "narrow", name: "Narrow cut" };
const snap = { document: { inputs: {}, stages: {} }, active_option: wide, preferred_option: null };

describe("the option step 7 works on", () => {
  it("is the active option as the session names it, the same one the option picker names", () => {
    assert.deepEqual(activeOption(snap), wide);
    assert.deepEqual(sheetOption(snap), wide);
  });
  it("is the preferred option when one is preferred", () => {
    const preferred = { ...snap, preferred_option: narrow };
    assert.deepEqual(activeOption(preferred), wide);
    assert.deepEqual(sheetOption(preferred), narrow);
  });
  it("is none with no design open", () => {
    assert.equal(activeOption(null), null);
    assert.equal(sheetOption(null), null);
  });
});

describe("the heading", () => {
  it("names the option the sheets come from", () => assert.equal(sheetHeading(wide), "Drawings of Wide cut"));
  it("names no option when there is none", () => assert.equal(sheetHeading(null), "Drawings"));
});

describe("the rows", () => {
  it("are one per sheet, in the builder's order, with the number, the title and a preview", () => {
    const rows = sheetRows(pages);
    assert.deepEqual(rows.map((r) => r.number), ["OWD-101", "OWD-201", "OWD-301"]);
    assert.deepEqual(rows.map((r) => r.title), ["Plan", "Long section", "Cross-sections, ch 0 to 400"]);
    assert.ok(rows.every((r) => r.preview.startsWith("data:image/svg+xml")));
    assert.equal(rows[0].label, "Open sheet OWD-101, Plan, in the Sheets view");
  });
  it("say how many warnings a sheet has", () => assert.deepEqual(sheetRows(pages).map((r) => r.warnings), [0, 1, 0]));
  it("are none before the sheets are drawn", () => assert.deepEqual(sheetRows(null), []));
});

describe("the preview", () => {
  it("is the sheet's own SVG as an image, so its ids never clash with the Sheets view's", () => {
    assert.equal(decodeURIComponent(previewSrc(SVG).split(",").slice(1).join(",")), SVG);
  });
  it("gains the SVG namespace when the builder left it out, so the image draws", () => {
    const src = decodeURIComponent(previewSrc('<svg viewBox="0 0 1 1"></svg>').split(",").slice(1).join(","));
    assert.equal(src, '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"></svg>');
  });
});

describe("the note under the heading", () => {
  it("asks for a design line when there is none", () => assert.equal(sheetNote({ line: null, pages: null, error: null }), "Run step 3 for a design line: the sheets draw it."));
  it("says the sheets are being drawn", () => assert.equal(sheetNote({ line: "a", pages: null, error: null }), "Drawing the sheets…"));
  it("says when there is nothing to draw", () => assert.equal(sheetNote({ line: "a", pages: [], error: null }), "The option has no sheets to draw."));
  it("gives the builder's error", () => assert.equal(sheetNote({ line: "a", pages: null, error: "no DEM" }), "no DEM"));
  it("is none once the sheets are there", () => assert.equal(sheetNote({ line: "a", pages, error: null }), null));
});

describe("a click on a row", () => {
  it("opens the Sheets view at that sheet", () => assert.equal(sheetAt(pages, "OWD-201"), 1));
  it("opens the first sheet when the sheet is gone (the design changed)", () => assert.equal(sheetAt(pages, "OWD-999"), 0));
  it("opens the first sheet when no sheet was asked for", () => assert.equal(sheetAt(pages, null), 0));
});
