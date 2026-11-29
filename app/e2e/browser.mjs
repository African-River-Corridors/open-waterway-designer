// The headless Chrome the web tests drive, and the file chooser they fill in. One launcher for every web
// test file, so a local run starts Chrome as CI does.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { startWebDriver } from "@wdio/utils";
import { remote } from "webdriverio";

/** The keys a test presses (webdriverio's), so a test file needs nothing from webdriverio itself. */
export { Key } from "webdriverio";

/** CI's Linux Chrome draws WebGL in software (SwiftShader). These flags make Chrome on a Mac do the same,
 * so the map, the 3D terrain and the pixel checks see what CI sees. */
export const CHROME_ARGS = ["--headless=new", "--no-sandbox", "--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"];
/** A Chrome with no WebGL, for a test file that drives the panels and needs no map drawn. */
const NO_GPU_ARGS = ["--headless=new", "--no-sandbox", "--disable-gpu"];

const binary = process.env.CHROME_BINARY ?? (fs.existsSync("/Applications/Google Chrome.app") ? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" : undefined);

/** The capabilities for one Chrome: CI's flags (or, with `webgl: false`, the GPU off and no WebGL), the
 * window `size` (width,height), then any `args` added to them, and any other Chrome options (such as
 * `prefs`) as given. */
export function chrome({ size = "1500,950", args = [], webgl = true, ...options } = {}) {
  return {
    browserName: "chrome",
    "wdio:enforceWebDriverClassic": true,
    "goog:chromeOptions": { ...(binary ? { binary } : {}), args: [...(webgl ? CHROME_ARGS : NO_GPU_ARGS), `--window-size=${size}`, ...args], ...options },
  };
}

/** The folders of the Chromes still open, each with its driver's process id once started. Each Chrome has a
 * folder of its own: its profile, and the temp folder its chromedriver and it write to. Without its own
 * profile, each Chrome leaves one org.chromium.Chromium.scoped_dir.* folder (10 to 100 MB) in the temp
 * folder; they filled the disk. chromedriver also keeps a scoped_dir in its temp folder for each session,
 * and removes it only when the session ends cleanly. */
const profiles = new Map();
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
/** Whether a process of the Chrome on folder `dir` is still running: the folder is on each one's command line. */
const running = (dir) => {
  try {
    execFileSync("pgrep", ["-f", "--", dir]);
    return true;
  } catch {
    return false;
  }
};
/** Wait (up to 5 s) for the Chrome on folder `dir` to end, then stop what is left of it (up to 5 s more). A
 * Chrome that outlives its driver writes its profile again after the folder is removed. Only processes on
 * this folder are stopped, so no other Chrome is touched. */
async function endChrome(dir) {
  for (let i = 0; i < 50 && running(dir); i++) await pause(100);
  if (!running(dir)) return;
  try {
    execFileSync("pkill", ["-KILL", "-f", "--", dir]);
  } catch {}
  for (let i = 0; i < 50 && running(dir); i++) await pause(100);
}
/** Remove a Chrome's folder. A Chrome still closing may write into it for a moment: try again then. */
const removeProfile = (dir) => {
  profiles.delete(dir);
  try {
    fs.rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  } catch (e) {
    console.error(`e2e: could not remove the Chrome profile ${dir}: ${e.message}`);
  }
};
// A test file that ends without its teardown (a crash, a time limit) still ends its own drivers and the
// Chromes on its own profiles (found by the folder, so no other Chrome is touched), then removes the folders.
process.on("exit", () => {
  for (const [dir, driver] of profiles) {
    if (driver) {
      try {
        process.kill(driver);
      } catch {}
    }
    try {
      execFileSync("pkill", ["-f", "--", dir]);
    } catch {}
    // Chrome writes to its folder while it closes: wait for it (up to 10 s), then remove the folder.
    for (let i = 0; i < 100 && running(dir); i++) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 100);
    removeProfile(dir);
  }
});

/** Stop a chromedriver this launcher started, by its own process handle, and wait (up to 5 s, then kill
 * it) until it has ended. */
async function stopDriver(driver) {
  if (driver.exitCode !== null || driver.signalCode !== null) return;
  const ended = new Promise((resolve) => driver.once("exit", resolve));
  driver.kill();
  const timer = setTimeout(() => driver.kill("SIGKILL"), 5000);
  await ended;
  clearTimeout(timer);
}

/** Start one Chrome (see `chrome`) with a folder of its own: its profile, and the temp folder of its driver
 * and of Chrome. The caller closes it with `deleteSession`, which also stops the driver, waits for the
 * Chrome to end (stopping it if it does not) and removes the folder, whether the session ends cleanly or
 * not. The launcher starts the chromedriver itself, so it holds the driver's process: a Chrome that fails
 * to start stops that driver before the call rejects (the error's `driverPID` names it). A driver left
 * running kept its test file from ending after its last test. */
export async function launch(options = {}) {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "owd-e2e-chrome-"));
  profiles.set(folder, null);
  const [profile, tmp] = ["profile", "tmp"].map((f) => path.join(folder, f));
  for (const f of [profile, tmp]) fs.mkdirSync(f);
  const capabilities = chrome({ ...options, args: [...(options.args ?? []), `--user-data-dir=${profile}`] });
  // The driver's options go to the driver only, not into the session the page sees.
  const driverOptions = { spawnOpts: { env: { ...process.env, NODE_OPTIONS: "", TMPDIR: tmp } } };
  const where = { capabilities: { ...capabilities, "wdio:chromedriverOptions": driverOptions } };
  let driver, b;
  try {
    driver = await startWebDriver(where);
    profiles.set(folder, driver.pid);
    const { "wdio:chromedriverOptions": _, ...session } = where.capabilities;
    b = await remote({ logLevel: "warn", strictSelectors: false, hostname: where.hostname, port: where.port, capabilities: session });
  } catch (e) {
    if (driver) {
      await stopDriver(driver);
      e.driverPID = driver.pid;
    }
    await endChrome(folder);
    removeProfile(folder);
    throw e;
  }
  b.overwriteCommand("deleteSession", async function (end, ...args) {
    try {
      return await end(...args);
    } finally {
      await stopDriver(driver);
      await endChrome(folder);
      removeProfile(folder);
    }
  });
  return b;
}

/** Wait until the map, if the page has one, has drawn everything it has. In software WebGL the map compiles
 * each new layer's shaders and resizes its canvas on the page's main thread, for seconds after a file loads
 * (longer on a busy machine); a click made then waits behind that work. The page is marked once and asked
 * for one more frame; each poll is short, and the map may take the whole `timeout` to go idle after the
 * mark, however long one frame takes. A page loaded again since the mark is marked again. */
export async function settled(b, timeout = 60000) {
  await b.execute(() => {
    delete window.__owdSettled;
  });
  const idle = () =>
    b.execute(() => {
      const m = window.__owdMap;
      if (!m) return true;
      if (window.__owdSettled === undefined) {
        window.__owdSettled = false;
        m.once("idle", () => {
          window.__owdSettled = true;
        });
        m.triggerRepaint();
      }
      return window.__owdSettled;
    });
  await b.waitUntil(idle, { timeout, interval: 150, timeoutMsg: "timed out waiting for: the map to settle" });
}

/** Load a file through the browser's file chooser, as a user does. Headless Chrome would cancel the
 * chooser, so the page is stopped from opening it and its input is filled in. `button` is the button that
 * asks for the file (an element, or the promise `b.$` or `item` gives), or a function that asks for it
 * another way (a key press). The test waits for the button to be ready and the page to be free before it
 * asks; the app then adds the chooser's input at once. */
export async function pick(b, button, file) {
  await b.execute(() => {
    HTMLInputElement.prototype.click = function () {};
  });
  let what = "a key press";
  if (typeof button === "function") {
    await settled(b);
    await button();
  } else {
    const el = await button;
    what = `a click on ${el.selector}`;
    await el.waitForEnabled({ timeout: 60000, timeoutMsg: `timed out waiting for: ${el.selector} to be enabled` });
    await settled(b);
    await el.click();
  }
  const picker = await b.$('[data-testid="file-picker"]');
  await picker.waitForExist({ timeout: 5000, timeoutMsg: `timed out waiting for: the file chooser after ${what}` });
  await picker.setValue(file);
}
