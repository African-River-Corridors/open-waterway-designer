// The menu bar (spec 0019) keeps its items in closed menus, the steps panel (spec 0021) keeps each
// step's controls in its closed step, and the results panel (spec 0023) keeps each table in its tab. A
// test that presses an item opens its menu, its step or its tab first, as a user would: the nearest
// [data-menu], opened by its [data-menu-button]; the nearest [data-step], opened by its
// [data-step-button]; or the nearest [data-tab-body], opened by its [data-tab-button].

/** The element with this test id, its menu or its step opened first when the element sits in a closed one. */
export async function item(b, id) {
  const el = await b.$(`[data-testid="${id}"]`);
  await el.waitForExist({ timeout: 10000 });
  if (!(await el.isDisplayed())) {
    await b.execute((id) => {
      const el = document.querySelector(`[data-testid="${id}"]`);
      const body = el?.closest("[data-step-body]");
      const pane = el?.closest("[data-tab-body]");
      if (body?.hidden) body.closest("[data-step]")?.querySelector("[data-step-button]")?.click();
      else if (pane && !pane.checkVisibility()) document.querySelector(`[data-tab-button="${pane.getAttribute("data-tab-body")}"]`)?.click();
      else el?.closest("[data-menu]")?.querySelector("[data-menu-button]")?.click();
    }, id);
    await el.waitForDisplayed({ timeout: 5000 });
  }
  return el;
}

/** Press the item with this test id, opening its menu first. */
export async function press(b, id) {
  await (await item(b, id)).click();
}

/** Step the one message bar (spec 0020) to the message with this test id; false when it is not in the list. */
export async function showMessage(b, id) {
  const has = async (t) => (await b.$(`[data-testid="${t}"]`)).isExisting();
  await (await b.$('[data-testid="message-bar"]')).waitForExist({ timeout: 10000 });
  // From the newest, older and older, until the message shows or the list ends.
  while (!(await (await b.$('[data-testid="message-prev"]')).getAttribute("disabled"))) await (await b.$('[data-testid="message-prev"]')).click();
  while (!(await has(id))) {
    const next = await b.$('[data-testid="message-next"]');
    if (await next.getAttribute("disabled")) return false;
    await next.click();
  }
  return true;
}

/** Set fields of a settings window (spec 0022) and Apply: open the window by its gear (opening the gear's
 * step first), type or tick each field, then Apply and wait for the window to close. `values` maps a
 * field's test id to text, or to true or false for a tick box. */
export async function applySettings(b, gear, values) {
  await (await item(b, gear)).click();
  const panel = await b.$('[data-testid="settings-panel"]');
  await panel.waitForDisplayed({ timeout: 10000 });
  for (const [id, value] of Object.entries(values)) {
    const el = await b.$(`[data-testid="settings-panel"] [data-testid="${id}"]`);
    if (typeof value === "boolean") {
      if ((await el.isSelected()) !== value) await el.click();
    } else {
      // A list takes a change; a text field takes input, as typing gives it.
      await b.execute((id, v) => {
        const f = document.querySelector(`[data-testid="settings-panel"] [data-testid="${id}"]`);
        f.value = v;
        f.dispatchEvent(new Event(f.tagName === "SELECT" ? "change" : "input", { bubbles: true }));
      }, id, value);
    }
  }
  await (await b.$('[data-testid="settings-apply"]')).click();
  // The window closes when the design takes the changes; a refusal leaves it open, with the reason in the message bar.
  await b.waitUntil(async () => !(await panel.isExisting()) || (await (await b.$('[data-testid="error"]')).isExisting()), { timeout: 60000, interval: 150, timeoutMsg: "timed out waiting for the settings to apply" });
}

/** Open the step (spec 0021) or the results tab (spec 0023) that holds the element with this test id, when
 * it is closed. True when it did. */
export async function reveal(b, id) {
  return b.execute((id) => {
    const el = document.querySelector(`[data-testid="${id}"]`);
    const pane = el?.closest("[data-tab-body]");
    if (pane && !pane.checkVisibility()) {
      document.querySelector(`[data-tab-button="${pane.getAttribute("data-tab-body")}"]`)?.click();
      return true;
    }
    const body = el?.closest("[data-step-body]");
    if (!body?.hidden) return false;
    body.closest("[data-step]")?.querySelector("[data-step-button]")?.click();
    return true;
  }, id);
}
