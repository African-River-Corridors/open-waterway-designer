// Step 7's actions (spec 0031, part b), no browser: Make report, Download all sheets and the two exports.
// What each offers, when each is open, and what it says while it runs and when it is done.
// Run: node --test e2e/step7-actions.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { NOTICE, REPORT_FORMATS, REPORT_KINDS, SHEETS_NOTE, doneNote, formatLimit, reportAsk, reportHolds, runningNote, step7Actions } from "../src/lib/step7Actions.ts";

const ready = { design: true, line: "opt-1", rows: 1, busy: false, running: null };

describe("Make report", () => {
  it("offers PDF, HTML and Word, in that order", () => {
    assert.deepEqual(REPORT_FORMATS.map((f) => f.value), ["pdf", "html", "docx"]);
    assert.deepEqual(REPORT_FORMATS.map((f) => f.label), ["PDF", "HTML", "Word"]);
  });
  it("offers the screening report first, then the other three", () => {
    assert.deepEqual(REPORT_KINDS.map((k) => k.value), ["screening", "quantities", "sections", "run"]);
    assert.equal(REPORT_KINDS[0].label, "Screening report");
  });
  it("asks for one kind in one format, as a draft at revision A, dated today", () => {
    assert.deepEqual(reportAsk({ kind: "screening", format: "html" }, new Date("2026-11-28T15:00:00Z")), {
      kind: "screening",
      format: "html",
      revision: "A",
      status: "draft",
      prepared: "",
      date: "2026-11-28",
    });
  });
  it("says what the report holds: the design line it reports, in full", () => {
    assert.equal(reportHolds("Option 1", "screening"), "The screening report of design line Option 1, in full. It says \"Screening — not for construction\" on every page.");
    assert.equal(reportHolds(null, "quantities"), "The quantity schedule of the design. It says \"Screening — not for construction\" on every page.");
  });
  it("says it is running, and in which format", () => {
    assert.equal(runningNote("report", "docx"), "Making the Word report…");
    assert.equal(runningNote("report", "pdf"), "Making the PDF report…");
  });
  it("says where the file went, and that it is a screening", () => {
    assert.equal(doneNote("report", "owd-x-sr.pdf"), `Report made: owd-x-sr.pdf. It says "${NOTICE}".`);
  });
  it("is open with a design, with or without a design line", () => {
    assert.deepEqual(step7Actions(ready).report, { enabled: true, why: null });
    assert.deepEqual(step7Actions({ ...ready, line: null, rows: 0 }).report, { enabled: true, why: null });
  });
  it("is shut with no design", () => {
    assert.deepEqual(step7Actions({ ...ready, design: false, line: null, rows: 0 }).report, { enabled: false, why: "Open a design first." });
  });
});

describe("what the browser can make", () => {
  it("is all three formats in the browser and on the desktop: the engine makes them in both", () => {
    for (const f of ["pdf", "html", "docx"]) {
      assert.equal(formatLimit(f, "web"), null, f);
      assert.equal(formatLimit(f, "desktop"), null, f);
    }
  });
});

describe("Download all sheets", () => {
  it("needs a design line: the sheets draw it", () => {
    assert.deepEqual(step7Actions(ready).sheets, { enabled: true, why: null });
    assert.deepEqual(step7Actions({ ...ready, line: null }).sheets, { enabled: false, why: "Run step 3 for a design line: the sheets draw it." });
  });
  it("says plainly that it gives one PDF per sheet, not one joined file", () => {
    assert.equal(SHEETS_NOTE, "One PDF per sheet, as owd draw writes them. One joined PDF needs new engine work.");
  });
  it("says it is running, and where the files went", () => {
    assert.equal(runningNote("sheets"), "Making the sheets' PDFs…");
    assert.equal(doneNote("sheets", "5 PDFs"), `Sheets made as PDF: 5 PDFs. Each says "${NOTICE}".`);
  });
});

describe("the exports", () => {
  it("need a design line's quantity table, as the File menu's buttons do", () => {
    assert.deepEqual(step7Actions(ready).geojson, { enabled: true, why: null });
    assert.deepEqual(step7Actions(ready).csv, { enabled: true, why: null });
    const none = step7Actions({ ...ready, rows: 0 });
    assert.deepEqual(none.geojson, { enabled: false, why: "Run step 3 for a design line: the exports hold it." });
    assert.deepEqual(none.csv, none.geojson);
  });
});

describe("one action at a time", () => {
  it("shuts every action while one runs", () => {
    const a = step7Actions({ ...ready, running: "report" });
    for (const k of ["report", "sheets", "geojson", "csv"]) assert.equal(a[k].enabled, false, k);
    assert.equal(a.sheets.why, "Wait for the report to finish.");
  });
  it("shuts every action while a step runs", () => {
    const a = step7Actions({ ...ready, busy: true });
    for (const k of ["report", "sheets", "geojson", "csv"]) assert.deepEqual(a[k], { enabled: false, why: "Wait for the step that is running." }, k);
  });
});
