// Cancel ends the worker on purpose (#584). Until the page swaps in a new host, a call on the ended
// host must fail at once, never wait for a worker that will not answer: a call left waiting keeps the
// app's file actions busy for good. A stand-in worker, so no browser. Run: node --test e2e/host-cancel.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { Host } from "../src/lib/platform/host.ts";

/** A worker that never answers: what a terminated worker does. */
class SilentWorker {
  sent = [];
  ended = false;
  onmessage = null;
  onerror = null;
  onmessageerror = null;
  postMessage(m) {
    this.sent.push(m);
  }
  terminate() {
    this.ended = true;
  }
}

/** Settles with the call's outcome, or "still waiting" after a short wait. */
const outcome = (p) =>
  Promise.race([
    p.then(
      (v) => ({ ok: v }),
      (e) => ({ failed: e }),
    ),
    new Promise((r) => setTimeout(() => r("still waiting"), 50)),
  ]);

describe("a host ended by Cancel", () => {
  it("fails a call made after the end at once, with the reason given, and posts nothing", async () => {
    const worker = new SilentWorker();
    const h = new Host(() => worker, () => {}, () => {});
    h.end("cancelled");
    assert.deepEqual(await outcome(h.rpc("snapshot")), { failed: "cancelled" });
    assert.equal(worker.sent.length, 0, "nothing is posted to an ended worker");
  });

  it("fails the waiting calls and every later one, however many", async () => {
    const worker = new SilentWorker();
    const h = new Host(() => worker, () => {}, () => {});
    const waiting = h.rpc("run_stage");
    h.end("cancelled");
    assert.deepEqual(await outcome(waiting), { failed: "cancelled" });
    for (const m of ["snapshot", "set_refine_settings", "open_text"]) assert.deepEqual(await outcome(h.rpc(m)), { failed: "cancelled" });
  });
});
