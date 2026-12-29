import { test, expect } from "@playwright/test";
import { mockTauri, invokeCalls, emitEvent } from "./tauri-mock";

const sections = [
  "General",
  "Shortcuts",
  "Languages",
  "Models",
  "History",
  "About",
];

test.describe("Settings UI (mocked Tauri backend)", () => {
  test.beforeEach(async ({ page }) => {
    await mockTauri(page);
  });

  test("main window renders and loads settings from the backend", async ({
    page,
  }) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));

    await page.goto("/");
    for (const section of sections) {
      await expect(
        page.getByText(section, { exact: true }).first(),
      ).toBeVisible();
    }

    const calls = await invokeCalls(page);
    expect(calls.map((c) => c.cmd)).toContain("get_app_settings");
    expect(errors).toEqual([]);
  });

  test("every sidebar section renders without crashing", async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));

    await page.goto("/");
    for (const section of sections) {
      await page.getByText(section, { exact: true }).first().click();
      await expect(page.locator("#root")).not.toBeEmpty();
    }
    expect(errors).toEqual([]);
  });

  test("the sidebar lists the tabs in order, without Advanced", async ({
    page,
  }) => {
    await page.goto("/");
    await expect(page.getByTestId("sidebar-tab")).toHaveText(sections);
  });

  test("General holds the settings that were on Advanced", async ({ page }) => {
    await page.goto("/");
    for (const setting of [
      "Speech Speed",
      "Show Overlay",
      "Output Device",
      "Start Hidden",
      "Launch on Startup",
      "Unload Model",
      "Log Level",
    ]) {
      await expect(page.getByText(setting, { exact: true })).toBeVisible();
    }
    await expect(page.getByText("The pill player while reading")).toBeVisible();
    // No longer settings: the tray icon is always shown, update checks are off.
    await expect(page.getByText("Show Tray Icon")).toHaveCount(0);
    await expect(page.getByText(/check for updates/i)).toHaveCount(0);
    // Language and voice are on the Languages page now.
    await expect(page.getByText("Kokoro-82M Settings")).toHaveCount(0);
    await expect(page.getByText("Voice", { exact: true })).toHaveCount(0);
    await expect(page.getByText("Language", { exact: true })).toHaveCount(0);
  });

  test("a speed chosen in the tray menu or the player shows on General", async ({
    page,
  }) => {
    await page.goto("/");
    await expect(page.getByRole("button", { name: "1.0x" })).toBeVisible();
    await emitEvent(page, "tts-speed-changed", 1.5);
    await expect(page.getByRole("button", { name: "1.5x" })).toBeVisible();
    await expect(page.getByRole("button", { name: "1.0x" })).toHaveCount(0);
  });

  test("every page opens at its top", async ({ page }) => {
    // Too short for General, so it scrolls.
    await page.setViewportSize({ width: 680, height: 300 });
    await page.goto("/");
    const content = page.getByTestId("page-content");
    await expect(page.getByText("Speech Speed")).toBeVisible();
    await content.evaluate((element) => element.scrollTo(0, 150));
    expect(await content.evaluate((element) => element.scrollTop)).toBe(150);

    await page.getByText("Shortcuts", { exact: true }).first().click();
    await expect(page.getByTestId("shortcut-keys").first()).toBeAttached();
    expect(await content.evaluate((element) => element.scrollTop)).toBe(0);
  });

  test("Shortcuts holds the shortcut controls", async ({ page }) => {
    await page.goto("/");
    await expect(page.getByTestId("shortcut-keys")).toHaveCount(0);
    await page.getByText("Shortcuts", { exact: true }).first().click();
    await expect(page.getByTestId("shortcut-keys")).toHaveCount(5);
  });

  test("About links to this fork and credits Parrot and Handy", async ({
    page,
  }) => {
    await page.goto("/");
    await page.getByText("About", { exact: true }).first().click();
    await expect(
      page.getByText("github.com/karolwieczorek/parrot-tempo"),
    ).toBeVisible();
    await expect(
      page.getByText("Parrot Tempo is a fork of Parrot by Rishi Khare."),
    ).toBeVisible();
    await expect(
      page.getByText("Parrot is a fork of Handy by CJ Pais."),
    ).toBeVisible();
    await expect(
      page.getByRole("button", { name: "View on GitHub" }),
    ).toHaveCount(3);
  });
});
