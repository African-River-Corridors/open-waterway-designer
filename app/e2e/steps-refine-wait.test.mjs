// Step 5 with step 4b switched on (#584): the quantities run the refine stage first, and it starts from
// step 4's weirs and pools. Until step 4 has run, step 5 says why it cannot run. No browser.
// Run: node --test e2e/steps-refine-wait.test.mjs
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { STEPS, stepNeeds } from "../src/lib/steps.ts";

const S = (n) => STEPS.find((s) => s.n === n);
/** A design with a design line from step 3; `weirs`: step 4 has run; `refine`: 4b is switched on. */
const snapOf = ({ weirs, refine }) => ({
  stages: [],
  document: {
    inputs: { centreline: { coordinates: [] } },
    stages: {
      alignment: { results: { id: "a" } },
      optimise: { results: weirs ? { design_line: { id: "p" } } : null },
      refine: { settings: { enabled: refine } },
    },
  },
});

describe("step 5 with step 4b on", () => {
  it("waits on 4b while step 4 has not run, and says so", () => {
    assert.equal(stepNeeds(S(5), snapOf({ weirs: false, refine: true })), "Waits on step 4b, which needs the weirs and pools: run step 4, or switch 4b off");
  });
  it("can run once step 4 has run, or with 4b off", () => {
    assert.equal(stepNeeds(S(5), snapOf({ weirs: true, refine: true })), null);
    assert.equal(stepNeeds(S(5), snapOf({ weirs: false, refine: false })), null);
  });
});
