// The one message bar's list (spec 0020), no browser. Run: node --test e2e/messages.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { arrivalOrder, ordered, worstKind } from "../src/lib/messages.ts";

const msg = (key, kind = "warning") => ({ key, kind, text: key, testid: key });

describe("arrivalOrder", () => {
  it("puts new messages first, newest on top, and keeps the given order within one arrival", () => {
    assert.deepEqual(arrivalOrder([], ["a", "b", "c"]), ["a", "b", "c"]);
    assert.deepEqual(arrivalOrder(["a", "b", "c"], ["a", "b", "c", "d"]), ["d", "a", "b", "c"]);
  });
  it("drops a message that is gone and keeps the rest in place", () => {
    assert.deepEqual(arrivalOrder(["d", "a", "b"], ["a", "b"]), ["a", "b"]);
    assert.deepEqual(arrivalOrder(["d", "a", "b"], []), []);
  });
  it("counts a message given twice once", () => {
    assert.deepEqual(arrivalOrder([], ["a", "a", "b"]), ["a", "b"]);
    assert.deepEqual(ordered(["a"], [msg("a"), msg("a")]).length, 1);
  });
  it("leaves the order alone when nothing changed", () => {
    const before = ["b", "a"];
    assert.deepEqual(arrivalOrder(before, ["a", "b"]), ["b", "a"]);
  });
});

describe("ordered", () => {
  it("lists the messages in the order given, skipping keys with no message", () => {
    const list = ordered(["c", "x", "a"], [msg("a"), msg("c")]);
    assert.deepEqual(list.map((m) => m.key), ["c", "a"]);
  });
});

describe("worstKind", () => {
  it("is the worst kind still in the list: error, then warning, then note", () => {
    assert.equal(worstKind([]), null);
    assert.equal(worstKind([msg("a", "note")]), "note");
    assert.equal(worstKind([msg("a", "note"), msg("b", "warning")]), "warning");
    assert.equal(worstKind([msg("a", "warning"), msg("b", "error"), msg("c", "note")]), "error");
  });
});
