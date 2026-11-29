// The launcher every web test file starts Chrome with (browser.mjs). Run by e2e/run-web.sh. A Chrome that
// fails to start must not leave its chromedriver running: a driver left behind kept its test file from
// ending after its last test.
import { after, describe, it } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { launch } from "./browser.mjs";

/** The process ids of this test process's own children: the drivers it started, and nothing else. */
const children = () => {
  try {
    return execFileSync("pgrep", ["-P", String(process.pid)], { encoding: "utf8" }).split("\n").filter(Boolean).map(Number);
  } catch {
    return [];
  }
};
/** Wait (up to 10 s) until this process has no children left. */
async function noChildren() {
  for (let i = 0; i < 100 && children().length; i++) await new Promise((r) => setTimeout(r, 100));
  return children();
}

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "owd-e2e-launch-"));
// A child a failed test left behind is stopped by its own process id, so this file still ends.
after(() => {
  for (const pid of children()) {
    try {
      process.kill(pid, "SIGKILL");
    } catch {}
  }
  fs.rmSync(tmp, { recursive: true, force: true });
});

describe("the Chrome launcher", () => {
  let version;

  it("a Chrome that starts and is closed leaves no driver running", async () => {
    const b = await launch({ webgl: false });
    version = b.capabilities.browserVersion;
    assert.ok(children().length > 0, "the launcher started a driver");
    await b.deleteSession();
    assert.deepEqual(await noChildren(), [], "the driver ended with its Chrome");
  });

  it("a Chrome that fails to start rejects, and its driver has ended", async () => {
    // A stand-in for Chrome: it gives the real Chrome's version (so the driver for it is chosen, as for a
    // real start), then exits at once when the driver starts it.
    const fake = path.join(tmp, "chrome");
    fs.writeFileSync(fake, `#!/bin/sh\n[ "$1" = --version ] && { echo "Google Chrome ${version}"; exit 0; }\nexit 1\n`, { mode: 0o755 });
    let driver;
    await assert.rejects(
      launch({ webgl: false, binary: fake }).catch((e) => {
        driver = e.driverPID;
        throw e;
      }),
    );
    assert.deepEqual(children(), [], "no driver is left running");
    assert.ok(driver, "the error names the driver the launcher started");
    assert.throws(() => process.kill(driver, 0), { code: "ESRCH" }, "the driver has ended");
  });

  it("a Chrome whose driver ends with the session open leaves no process and no folder", async () => {
    // The folders the leftover check in run-web.sh counts. A Chrome that outlives its driver wrote its
    // profile again after the folder was removed, and chromedriver's scoped_dir for the session stayed.
    const counted = () => fs.readdirSync(os.tmpdir()).filter((f) => f.startsWith("owd-e2e-chrome-") || f.startsWith("org.chromium.Chromium.scoped_dir."));
    const before = new Set(counted());
    const b = await launch({ webgl: false });
    const [dir] = counted().filter((f) => !before.has(f) && f.startsWith("owd-e2e-chrome-"));
    assert.ok(dir, "the Chrome has a folder of its own");
    for (const pid of children()) process.kill(pid, "SIGKILL");
    await b.deleteSession().catch(() => {});
    assert.throws(() => execFileSync("pgrep", ["-f", "--", path.join(os.tmpdir(), dir)]), { status: 1 }, "no process runs on the Chrome's folder");
    assert.deepEqual(counted().filter((f) => !before.has(f)), [], "the Chrome left no folder");
  });
});
