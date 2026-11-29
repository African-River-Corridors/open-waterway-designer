// Step 7, Drawings and report (spec 0031; part a: the sheet list; part b: Make report, Download all sheets
// and the exports): the built web app in headless Chrome, served like the live site. Run by e2e/run-web.sh. Each test is one acceptance check of the spec, named
// by its number. The data is the synthetic web example.
import { after, afterEach, before, describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";
import { execFileSync } from "node:child_process";
import { launch, pick } from "./browser.mjs";
import { serve } from "./web-server.mjs";
import { item, press } from "./menu.mjs";

const here = import.meta.dirname;
const FIXTURES = path.resolve(here, "../../examples/web");
const DIST = path.resolve(here, "../dist-web-test");

let origin, server;
const sessions = [];
/** Start Chrome on the app, the GPU off: no test here draws the map. */
async function start() {
  const b = await launch({ webgl: false });
  sessions.push(b);
  await b.url(`${origin}/owd/app`);
  await until(b, "the app", async () => (await exists(b, "file-label")) && (await exists(b, "web-label")));
  return b;
}
const until = (b, what, check, timeout = 60000) => b.waitUntil(check, { timeout, interval: 150, timeoutMsg: `timed out waiting for: ${what}` });
const tid = (b, id) => b.$(`[data-testid="${id}"]`);
const text = async (b, id) => (await tid(b, id)).getText();
/** The words of an element as written, whatever case its style shows them in. */
const words = (b, id) => b.execute((i) => document.querySelector(`[data-testid="${i}"]`).textContent.trim(), id);
const exists = async (b, id) => (await tid(b, id)).isExisting();
const shown = async (b, id) => (await exists(b, id)) && (await (await tid(b, id)).isDisplayed());

/** Open step 7 by its row. */
const step7 = async (b) => {
  if ((await (await tid(b, "step-7-button")).getAttribute("aria-expanded")) !== "true") await (await tid(b, "step-7-button")).click();
  await until(b, "step 7 open", async () => shown(b, "step7-drawings"));
};
/** Each row of step 7's list: its sheet number, its words, and whether its preview drew. */
const rows = (b) =>
  b.execute(() =>
    [...document.querySelectorAll("[data-testid=step7-sheet]")].map((r) => {
      const img = r.querySelector("[data-testid=step7-preview]");
      return { number: r.getAttribute("data-number"), text: r.textContent.trim(), drawn: !!img && img.complete && img.naturalWidth > 0 };
    }),
  );
/** The sheet the Sheets view shows, and the tab it marks. */
const onSheet = (b) =>
  b.execute(() => ({
    sheet: document.querySelector("[data-testid=sheet]")?.getAttribute("data-number") ?? null,
    tab: document.querySelector("[data-testid=sheet-tab][aria-pressed=true] .number")?.textContent.trim() ?? null,
  }));
/** Open a design through the browser's file chooser. */
async function openFile(b, file) {
  await pick(b, () => press(b, "open"), file);
  await until(b, "the design", async () => (await text(b, "file-label")).includes(path.basename(file)));
}
const openExample = async (b) => {
  await press(b, "open-example");
  await until(b, "the example", async () => (await text(b, "file-label")).includes("river-example.owd"));
  await until(b, "the option table", async () => (await b.$$("[data-testid=option-row]")).length === 1);
};

const NOTICE = "Screening — not for construction";
/** Keep the files the page saves instead of letting the browser save them: each download's name and bytes. */
const catchDownloads = (b) =>
  b.execute(() => {
    const blobs = new Map();
    const make = URL.createObjectURL;
    URL.createObjectURL = (blob) => {
      const url = make.call(URL, blob);
      blobs.set(url, blob);
      return url;
    };
    window.__saved = [];
    const click = HTMLAnchorElement.prototype.click;
    HTMLAnchorElement.prototype.click = function () {
      const blob = this.download && blobs.get(this.href);
      if (!blob) return click.call(this);
      window.__saved.push({ name: this.download, read: blob.arrayBuffer() });
    };
  });
/** The files saved since `catchDownloads`, as {name, bytes}. */
async function saved(b) {
  const files = await b.execute(() =>
    Promise.all(window.__saved.map(async (f) => ({ name: f.name, b64: btoa(Array.from(new Uint8Array(await f.read), (c) => String.fromCharCode(c)).join("")) }))),
  );
  return files.map((f) => ({ name: f.name, bytes: Buffer.from(f.b64, "base64") }));
}
const clearSaved = (b) => b.execute(() => (window.__saved = []));
/** The words of a Word file (a zip): its XML parts inflated, the tags taken out. */
function docxText(buf) {
  const out = [];
  const head = Buffer.from([0x50, 0x4b, 0x03, 0x04]);
  for (let at = buf.indexOf(head); at >= 0; at = buf.indexOf(head, at + 4)) {
    const [method, size, nameLen, extra] = [buf.readUInt16LE(at + 8), buf.readUInt32LE(at + 18), buf.readUInt16LE(at + 26), buf.readUInt16LE(at + 28)];
    const name = buf.toString("utf8", at + 30, at + 30 + nameLen);
    if (!name.endsWith(".xml")) continue;
    const data = buf.subarray(at + 30 + nameLen + extra, at + 30 + nameLen + extra + size);
    out.push(method === 8 ? zlib.inflateRawSync(data).toString("utf8") : data.toString("utf8"));
  }
  return out.join("\n").replace(/<[^>]+>/g, "");
}
/** The words of a PDF by pdftotext, when the machine has it; null when it has not. */
function pdfText(buf) {
  try {
    return execFileSync("pdftotext", ["-", "-"], { input: buf }).toString("utf8");
  } catch {
    return null;
  }
}
/** Make a report from step 7 in one format; the files it saved. */
async function makeReport(b, format) {
  await clearSaved(b);
  await (await item(b, "step7-report-format")).selectByAttribute("value", format);
  await (await tid(b, "step7-make-report")).click();
  await until(b, `the ${format} report`, async () => (await b.execute(() => window.__saved.length)) > 0, 240000);
  await until(b, "the notice", async () => (await exists(b, "notice")) && (await text(b, "notice")).includes(`.${format}.`));
  return saved(b);
}

before(async () => {
  ({ server, origin } = await serve(DIST));
});
afterEach(async () => {
  while (sessions.length) await sessions.pop().deleteSession().catch(() => {});
});
after(async () => {
  for (const b of sessions) await b.deleteSession().catch(() => {});
  server?.close();
});

describe("step 7, Drawings and report (spec 0031)", () => {
  it("0031-1: each sheet has a row and a preview; the heading names the option", async () => {
    const b = await start();
    await openExample(b);
    await step7(b);
    assert.equal(await words(b, "step7-heading"), "Drawings of Option 1");
    await until(b, "the sheet rows", async () => (await rows(b)).length > 0, 240000);
    await until(b, "the previews", async () => (await rows(b)).every((r) => r.drawn));
    const list = await rows(b);
    assert.ok(list.every((r) => r.number && r.text.startsWith(r.number) && r.text.length > r.number.length), JSON.stringify(list));
    // The same sheets as the Sheets view, in the same order.
    await press(b, "sheets-toggle");
    await until(b, "the sheet tabs", async () => (await b.$$("[data-testid=sheet-tab]")).length > 0, 240000);
    const tabs = await b.execute(() => [...document.querySelectorAll("[data-testid=sheet-tab] .number")].map((n) => n.textContent.trim()));
    assert.deepEqual(list.map((r) => r.number), tabs);
    assert.equal(await exists(b, "error"), false);
  });

  it("0031-2: a click on a row opens the Sheets view at that sheet", async () => {
    const b = await start();
    await openExample(b);
    await step7(b);
    await until(b, "the sheet rows", async () => (await rows(b)).length > 0, 240000);
    const list = await rows(b);
    assert.ok(list.length > 1, `the example draws more than one sheet: ${list.length}`);
    const [first, last] = [list[0].number, list[list.length - 1].number];
    assert.equal(await exists(b, "sheets-view"), false);
    await (await b.$(`[data-testid=step7-sheet][data-number="${last}"]`)).click();
    await until(b, "the sheet", async () => (await onSheet(b)).sheet === last, 240000);
    assert.deepEqual(await onSheet(b), { sheet: last, tab: last });
    // Closed and opened again by the Sheets button: the first sheet, as before step 7 had its list.
    await press(b, "sheets-toggle");
    await until(b, "the view to close", async () => !(await exists(b, "sheets-view")));
    await press(b, "sheets-toggle");
    await until(b, "the first sheet", async () => (await onSheet(b)).sheet === first, 240000);
    assert.equal(await exists(b, "error"), false);
  });

  it("0031-1: the heading names the option by the name the design file gives it", async () => {
    // The example with its one option renamed: the heading follows the file, not a fixed word.
    const doc = JSON.parse(fs.readFileSync(path.join(FIXTURES, "river-example.owd"), "utf8"));
    doc.options[0].name = "Wide cut";
    const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-step7-")), "renamed.owd");
    fs.writeFileSync(file, JSON.stringify(doc, null, 2));
    const b = await start();
    await openFile(b, file);
    await step7(b);
    assert.equal(await words(b, "step7-heading"), "Drawings of Wide cut");
    assert.equal(await exists(b, "error"), false);
  });

  it("0031-1: with no design line, the heading still names the option and the list asks for step 3", async () => {
    const doc = JSON.parse(fs.readFileSync(path.join(FIXTURES, "river-example.owd"), "utf8"));
    const empty = { settings: null, results: null, depends_on: null, engine_version: null };
    const stages = doc.options[0].stages;
    for (const k of ["alignment", "optimise", "volumes"]) stages[k] = { ...empty };
    const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-step7-")), "no-line.owd");
    fs.writeFileSync(file, JSON.stringify(doc, null, 2));
    const b = await start();
    await openFile(b, file);
    await step7(b);
    assert.equal(await words(b, "step7-heading"), "Drawings of Option 1");
    assert.equal(await text(b, "step7-sheets-note"), "Run step 3 for a design line: the sheets draw it.");
    assert.equal((await rows(b)).length, 0);
  });

  it("0031-3: Make report as PDF, HTML and Word: each downloads, and each says it is a screening", async () => {
    const b = await start();
    await openExample(b);
    await step7(b);
    await catchDownloads(b);
    // The screening report first; it says what it holds, and every format has its place in the list.
    assert.equal(await (await tid(b, "step7-report-kind")).getValue(), "screening");
    assert.match(await words(b, "step7-report-holds"), /^The screening report of design line .+, in full\. It says "Screening — not for construction" on every page\.$/);
    const formats = await b.execute(() => [...document.querySelectorAll("[data-testid=step7-report-format] option")].map((o) => o.textContent.trim()));
    assert.deepEqual(formats, ["PDF", "HTML", "Word"]);
    assert.equal(await exists(b, "step7-format-limit"), false, "the browser makes all three formats");

    const [pdf] = await makeReport(b, "pdf");
    assert.match(pdf.name, /^owd-.+-sr\.pdf$/);
    assert.equal(pdf.bytes.subarray(0, 5).toString(), "%PDF-");
    const pdfWords = pdfText(pdf.bytes);
    if (pdfWords != null) assert.ok(pdfWords.includes(NOTICE), "the PDF says it is a screening");
    assert.equal(await text(b, "notice"), `Report made: ${pdf.name}. It says "${NOTICE}".`);

    const [html] = await makeReport(b, "html");
    assert.match(html.name, /^owd-.+-sr\.html$/);
    assert.ok(html.bytes.toString("utf8").includes(NOTICE), "the HTML says it is a screening");

    const [docx] = await makeReport(b, "docx");
    assert.match(docx.name, /^owd-.+-sr\.docx$/);
    assert.ok(docxText(docx.bytes).includes(NOTICE), "the Word file says it is a screening");
    assert.equal(await exists(b, "error"), false);
  });

  it("0031-6: Export GeoJSON and CSV in step 7 give the same files as the File menu's buttons", async () => {
    const b = await start();
    await openExample(b);
    await catchDownloads(b);
    const both = async (geojson, csv) => {
      await clearSaved(b);
      await press(b, csv);
      await until(b, "the CSV", async () => (await b.execute(() => window.__saved.length)) === 1);
      await press(b, geojson);
      await until(b, "the GeoJSON", async () => (await b.execute(() => window.__saved.length)) === 2);
      return saved(b);
    };
    const menu = await both("export-geojson", "export-csv");
    await step7(b);
    const step = await both("step7-export-geojson", "step7-export-csv");
    assert.deepEqual(step.map((f) => f.name), menu.map((f) => f.name));
    assert.match(step[0].name, /\.csv$/);
    assert.match(step[1].name, /\.geojson$/);
    for (const [i, f] of step.entries()) assert.ok(f.bytes.equals(menu[i].bytes), `${f.name} is the same file`);
    assert.match(await text(b, "notice"), /^Exported to .*\.geojson\. The file says "Screening — not for construction"\.$/);
    assert.equal(await exists(b, "error"), false);
  });

  it("0031 part b: Download all sheets gives each sheet as a PDF, and says it is not one joined file", async () => {
    const b = await start();
    await openExample(b);
    await step7(b);
    await until(b, "the sheet rows", async () => (await rows(b)).length > 0, 240000);
    const list = await rows(b);
    assert.equal(await words(b, "step7-sheets-pdf-note"), "One PDF per sheet, as owd draw writes them. One joined PDF needs new engine work.");
    await catchDownloads(b);
    await (await tid(b, "step7-download-sheets")).click();
    await until(b, "the sheets' PDFs", async () => (await exists(b, "notice")) && /^Sheets made as PDF: /.test(await text(b, "notice")), 240000);
    const files = await saved(b);
    assert.equal(files.length, list.length, "one PDF per sheet");
    assert.ok(files.every((f) => f.name.endsWith(".pdf") && f.bytes.subarray(0, 5).toString() === "%PDF-"), JSON.stringify(files.map((f) => f.name)));
    assert.equal(await text(b, "notice"), `Sheets made as PDF: ${list.length} PDFs. Each says "${NOTICE}".`);
    assert.equal(await exists(b, "error"), false);
  });

  it("0031 part b: with no design line, the sheets and the exports say why they are shut; the report is open", async () => {
    const doc = JSON.parse(fs.readFileSync(path.join(FIXTURES, "river-example.owd"), "utf8"));
    const empty = { settings: null, results: null, depends_on: null, engine_version: null };
    const stages = doc.options[0].stages;
    for (const k of ["alignment", "optimise", "volumes"]) stages[k] = { ...empty };
    const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "owd-web-step7-")), "no-line.owd");
    fs.writeFileSync(file, JSON.stringify(doc, null, 2));
    const b = await start();
    await openFile(b, file);
    await step7(b);
    const shut = async (id) => !(await (await tid(b, id)).isEnabled());
    assert.equal(await shut("step7-make-report"), false);
    assert.equal(await shut("step7-download-sheets"), true);
    assert.equal(await shut("step7-export-geojson"), true);
    assert.equal(await shut("step7-export-csv"), true);
    assert.equal(await text(b, "step7-sheets-why"), "Run step 3 for a design line: the sheets draw it.");
    assert.equal(await text(b, "step7-exports-why"), "Run step 3 for a design line: the exports hold it.");
  });
});
