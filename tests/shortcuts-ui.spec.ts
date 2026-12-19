import { test, expect, type Page } from "@playwright/test";
import { mockTauri, invokeCalls, defaultSettings } from "./tauri-mock";

const ids = ["speak", "play_pause", "stop", "read_clipboard", "read_last"];
type ActionId = keyof typeof defaultSettings.bindings;

const row = (page: Page, id: string) => page.getByTestId(`shortcut-row-${id}`);
const keys = (page: Page, id: string) =>
  row(page, id).getByTestId("shortcut-keys");
const toggle = (page: Page, id: string) => row(page, id).getByRole("checkbox");
const reset = (page: Page, id: string) =>
  row(page, id).getByRole("button", { name: "Reset to default" });

/** The binding the backend answers with after a change. */
const changed = (id: ActionId, change: object) => ({
  ...defaultSettings.bindings[id],
  ...change,
});

/** Settings where one binding differs from a new install. */
const settingsWith = (id: ActionId, change: object) => ({
  ...defaultSettings,
  bindings: { ...defaultSettings.bindings, [id]: changed(id, change) },
});

async function openShortcuts(page: Page, overrides = {}) {
  await mockTauri(page, overrides);
  await page.goto("/");
  await page
    .getByTestId("sidebar-tab")
    .filter({ hasText: "Shortcuts" })
    .click();
  await expect(keys(page, "speak")).toBeVisible();
}

const callsTo = async (page: Page, cmd: string) =>
  (await invokeCalls(page)).filter((c) => c.cmd === cmd).map((c) => c.args);

const commandOrder = async (page: Page) =>
  (await invokeCalls(page))
    .map((c) => c.cmd)
    .filter((cmd) => /binding|^(suspend|resume)_shortcuts$/.test(cmd));

test.describe("Shortcuts page", () => {
  test("lists the five actions in order, with the hint and the note", async ({
    page,
  }) => {
    await openShortcuts(page);
    const rows = page.locator('[data-testid^="shortcut-row-"]');
    await expect(rows).toHaveCount(5);
    expect(
      await rows.evaluateAll((all) =>
        all.map((r) => r.getAttribute("data-testid")),
      ),
    ).toEqual(ids.map((id) => `shortcut-row-${id}`));
    for (const name of [
      "Read selection",
      "Play / pause",
      "Stop",
      "Read clipboard",
      "Read last text again",
    ]) {
      await expect(
        page.getByRole("heading", { name, exact: true }),
      ).toBeVisible();
    }
    await expect(
      page.getByText("Press again while reading to stop"),
    ).toBeVisible();
    await expect(page.getByText("click a shortcut to change it")).toBeVisible();
    await expect(
      page.getByText(
        "Shortcuts work in every app. A switched-off shortcut keeps its keys but does nothing until you switch it on again.",
      ),
    ).toBeVisible();
  });

  test("shows a shortcut that is on, one that is off and one without keys", async ({
    page,
  }) => {
    await openShortcuts(page);

    await expect(row(page, "speak")).toHaveAttribute("data-state", "on");
    await expect(keys(page, "speak")).toHaveText("Ctrl + Space");
    await expect(toggle(page, "speak")).toBeChecked();

    // Off: the keys are still shown, greyed.
    await expect(row(page, "play_pause")).toHaveAttribute("data-state", "off");
    await expect(keys(page, "play_pause")).toHaveText("Alt + P");
    await expect(keys(page, "play_pause")).toHaveClass(/text-text\/45/);
    await expect(keys(page, "speak")).not.toHaveClass(/text-text\/45/);
    await expect(toggle(page, "play_pause")).not.toBeChecked();
    await expect(toggle(page, "play_pause")).toBeEnabled();

    // No keys: a dashed slot, and a switch that can't be used.
    for (const id of ["stop", "read_clipboard", "read_last"]) {
      await expect(row(page, id)).toHaveAttribute("data-state", "unset");
      await expect(keys(page, id)).toHaveText("Not set");
      await expect(keys(page, id)).toHaveClass(/border-dashed/);
      await expect(toggle(page, id)).not.toBeChecked();
      await expect(toggle(page, id)).toBeDisabled();
    }
  });

  test("a shortcut whose keys another app holds says it isn't working", async ({
    page,
  }) => {
    await openShortcuts(page, {
      get_app_settings: settingsWith("play_pause", { enabled: true }),
      // Stop is listed too, but it has no keys: nothing to warn about.
      get_unavailable_shortcuts: ["speak", "stop"],
    });
    const warning = "Not working: Windows or another app is using these keys.";

    await expect(row(page, "speak")).toHaveAttribute("data-state", "taken");
    await expect(page.getByTestId("shortcut-taken")).toHaveText([warning]);
    await expect(keys(page, "speak")).toHaveText("Ctrl + Space");
    await expect(keys(page, "speak")).toHaveClass(/border-amber-500/);
    // It is still on, and can be given other keys or switched off.
    await expect(toggle(page, "speak")).toBeChecked();
    await expect(toggle(page, "speak")).toBeEnabled();

    await expect(row(page, "play_pause")).toHaveAttribute("data-state", "on");
    await expect(keys(page, "play_pause")).not.toHaveClass(/border-amber-500/);
    await expect(row(page, "stop")).toHaveAttribute("data-state", "unset");
  });

  test("a shortcut that works shows no warning", async ({ page }) => {
    await openShortcuts(page);
    await expect(page.getByTestId("shortcut-taken")).toHaveCount(0);
    await expect(
      page.getByText("Press again while reading to stop"),
    ).toBeVisible();
    expect(
      (await callsTo(page, "get_unavailable_shortcuts")).length,
    ).toBeGreaterThan(0);
  });

  test("switching a shortcut on asks the backend and keeps its keys", async ({
    page,
  }) => {
    await openShortcuts(page, {
      set_binding_enabled: changed("play_pause", { enabled: true }),
    });
    await toggle(page, "play_pause").click({ force: true });
    await expect(row(page, "play_pause")).toHaveAttribute("data-state", "on");
    await expect(keys(page, "play_pause")).toHaveText("Alt + P");
    expect(await callsTo(page, "set_binding_enabled")).toEqual([
      { id: "play_pause", enabled: true },
    ]);
  });

  test("switching Read selection off keeps its keys, greyed", async ({
    page,
  }) => {
    await openShortcuts(page, {
      set_binding_enabled: changed("speak", { enabled: false }),
    });
    await expect(page.getByText("to read aloud")).toContainText("Ctrl + Space");
    await toggle(page, "speak").click({ force: true });
    await expect(row(page, "speak")).toHaveAttribute("data-state", "off");
    await expect(keys(page, "speak")).toHaveText("Ctrl + Space");
    await expect(keys(page, "speak")).toHaveClass(/text-text\/45/);
    expect(await callsTo(page, "set_binding_enabled")).toEqual([
      { id: "speak", enabled: false },
    ]);
    // The tray icon still reads the selection, and the sidebar says so.
    await expect(
      page.getByText("Click the tray icon to read aloud"),
    ).toBeVisible();
  });

  test("a switch the backend refuses stays off and says why", async ({
    page,
  }) => {
    await openShortcuts(page, {
      set_binding_enabled: { __error: { kind: "unavailable" } },
    });
    await toggle(page, "play_pause").click({ force: true });
    await expect(
      page.getByText(
        "Alt + P is taken by Windows or another app. The shortcut wasn't changed.",
      ),
    ).toBeVisible();
    await expect(row(page, "play_pause")).toHaveAttribute("data-state", "off");
    await expect(toggle(page, "play_pause")).not.toBeChecked();
  });

  test("recording keys for an action without keys sets them", async ({
    page,
  }) => {
    await openShortcuts(page, {
      change_binding: changed("stop", {
        current_binding: "ctrl+shift+x",
        enabled: true,
      }),
    });
    await keys(page, "stop").click();
    await expect(keys(page, "stop")).toHaveText("Press keys...");
    // Every shortcut lets go of its keys while they are recorded.
    expect(await commandOrder(page)).toEqual(["suspend_shortcuts"]);

    await page.keyboard.down("Control");
    await page.keyboard.down("Shift");
    await expect(keys(page, "stop")).toHaveText("Ctrl + Shift");
    await page.keyboard.down("x");
    await page.keyboard.up("x");
    await page.keyboard.up("Shift");
    await page.keyboard.up("Control");

    await expect(keys(page, "stop")).toHaveText("Ctrl + Shift + X");
    await expect(row(page, "stop")).toHaveAttribute("data-state", "on");
    await expect(toggle(page, "stop")).toBeChecked();
    expect(await callsTo(page, "change_binding")).toEqual([
      { id: "stop", binding: "ctrl+shift+x" },
    ]);
    expect(await commandOrder(page)).toEqual([
      "suspend_shortcuts",
      "change_binding",
      "resume_shortcuts",
    ]);
  });

  test("keys of another action are refused and the old keys stay", async ({
    page,
  }) => {
    await openShortcuts(page, {
      change_binding: { __error: { kind: "used_by_action", action: "speak" } },
    });
    await keys(page, "play_pause").click();
    await page.keyboard.press("Control+Space");

    await expect(
      page.getByText(
        "Ctrl + Space is already used by Read selection. The shortcut wasn't changed.",
      ),
    ).toBeVisible();
    await expect(keys(page, "play_pause")).toHaveText("Alt + P");
    await expect(row(page, "play_pause")).toHaveAttribute("data-state", "off");
    expect(await callsTo(page, "change_binding")).toEqual([
      { id: "play_pause", binding: "ctrl+space" },
    ]);
    // Recording is over, so the shortcuts work again.
    expect((await commandOrder(page)).at(-1)).toBe("resume_shortcuts");
  });

  test("keys Windows or another app holds are refused and the old keys stay", async ({
    page,
  }) => {
    await openShortcuts(page, {
      change_binding: { __error: { kind: "unavailable" } },
    });
    await keys(page, "speak").click();
    await page.keyboard.press("Alt+Shift+F9");

    await expect(
      page.getByText(
        "Alt + Shift + F9 is taken by Windows or another app. The shortcut wasn't changed.",
      ),
    ).toBeVisible();
    await expect(keys(page, "speak")).toHaveText("Ctrl + Space");
    await expect(row(page, "speak")).toHaveAttribute("data-state", "on");
  });

  test("modifiers alone are refused with advice", async ({ page }) => {
    await openShortcuts(page, {
      change_binding: { __error: { kind: "invalid" } },
    });
    await keys(page, "stop").click();
    await page.keyboard.press("Control");

    await expect(
      page.getByText(
        "Ctrl can't be a shortcut. Use one key, with or without Ctrl, Alt, Shift or Win.",
      ),
    ).toBeVisible();
    await expect(keys(page, "stop")).toHaveText("Not set");
  });

  test("Escape and a click elsewhere cancel recording", async ({ page }) => {
    await openShortcuts(page);
    await keys(page, "speak").click();
    await expect(keys(page, "speak")).toHaveText("Press keys...");
    await page.keyboard.press("Escape");
    await expect(keys(page, "speak")).toHaveText("Ctrl + Space");

    await keys(page, "speak").click();
    await expect(keys(page, "speak")).toHaveText("Press keys...");
    await page.getByText("click a shortcut to change it").click();
    await expect(keys(page, "speak")).toHaveText("Ctrl + Space");

    expect(await callsTo(page, "change_binding")).toEqual([]);
    expect(await commandOrder(page)).toEqual([
      "suspend_shortcuts",
      "resume_shortcuts",
      "suspend_shortcuts",
      "resume_shortcuts",
    ]);
  });

  test("reset gives the default keys back", async ({ page }) => {
    await openShortcuts(page, {
      get_app_settings: settingsWith("speak", {
        current_binding: "ctrl+shift+s",
      }),
      reset_binding: defaultSettings.bindings.speak,
    });
    await expect(keys(page, "speak")).toHaveText("Ctrl + Shift + S");
    // Nothing to reset where the keys are the default ones.
    await expect(reset(page, "play_pause")).toBeDisabled();
    await expect(reset(page, "stop")).toBeDisabled();

    await reset(page, "speak").click();
    await expect(keys(page, "speak")).toHaveText("Ctrl + Space");
    await expect(reset(page, "speak")).toBeDisabled();
    expect(await callsTo(page, "reset_binding")).toEqual([{ id: "speak" }]);
  });

  test("reset of an action without default keys shows Not set again", async ({
    page,
  }) => {
    await openShortcuts(page, {
      get_app_settings: settingsWith("stop", {
        current_binding: "alt+s",
        enabled: true,
      }),
      reset_binding: defaultSettings.bindings.stop,
    });
    await expect(row(page, "stop")).toHaveAttribute("data-state", "on");
    await reset(page, "stop").click();
    await expect(keys(page, "stop")).toHaveText("Not set");
    await expect(row(page, "stop")).toHaveAttribute("data-state", "unset");
    await expect(toggle(page, "stop")).toBeDisabled();
  });

  test("a reset the backend refuses keeps the keys and says why", async ({
    page,
  }) => {
    await openShortcuts(page, {
      get_app_settings: settingsWith("speak", {
        current_binding: "ctrl+shift+s",
      }),
      reset_binding: { __error: { kind: "used_by_action", action: "stop" } },
    });
    await reset(page, "speak").click();
    await expect(
      page.getByText(
        "Ctrl + Space is already used by Stop. The shortcut wasn't changed.",
      ),
    ).toBeVisible();
    await expect(keys(page, "speak")).toHaveText("Ctrl + Shift + S");
  });
});
