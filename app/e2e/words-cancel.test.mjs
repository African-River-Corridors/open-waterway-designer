// What the user reads after Cancel (#584): what stopped, that the design is as it was, and what to do
// next, never the bare word "cancelled". No browser. Run: node --test e2e/words-cancel.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { cancelledRun, plainWarning } from "../src/lib/words.ts";

describe("the words after Cancel", () => {
  it("a run that was cancelled names its step, says the design is as it was, and what to do next", () => {
    assert.equal(cancelledRun("optimise"), "Step 4, Weirs and pools, was cancelled. The design is as it was before you pressed Run. Press Run to start it again.");
    assert.equal(cancelledRun("refine"), "Step 4b, Refine the line, was cancelled. The design is as it was before you pressed Run. Press Run to start it again.");
  });
  it("the engine's bare word, and its word for a river step, read as a sentence", () => {
    const plain = "Cancelled: the work stopped before it finished, and the design is as it was. Start it again when you are ready.";
    assert.equal(plainWarning("cancelled"), plain);
    assert.equal(plainWarning("cancelled: the design is as it was"), plain);
  });
  it("any other message is left as it is", () => {
    assert.equal(plainWarning("not a design"), "not a design");
  });
});
