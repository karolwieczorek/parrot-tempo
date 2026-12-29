import { test, expect, type Page } from "@playwright/test";
import { mockTauri, invokeCalls, defaultSettings } from "./tauri-mock";

const entry = (id: number, text: string) => ({
  id,
  file_name: `parrot-${id}.wav`,
  timestamp: 1_700_000_000 + id,
  saved: false,
  text,
});

const entries = [entry(2, "Second reading"), entry(1, "First reading")];

async function openHistory(page: Page) {
  await page.goto("/");
  await page.getByText("History", { exact: true }).first().click();
  await expect(page.getByText("Keep History")).toBeVisible();
}

const keepHistory = (page: Page) =>
  page.getByRole("checkbox", { name: "Keep History" });

const historyCalls = async (page: Page) =>
  (await invokeCalls(page)).filter((c) => c.cmd === "set_history_enabled");

test.describe("History page", () => {
  test("turning history off asks first and Cancel keeps it on", async ({
    page,
  }) => {
    await mockTauri(page, { get_history_entries: entries });
    await openHistory(page);
    await expect(page.getByText("Second reading")).toBeVisible();
    await expect(keepHistory(page)).toBeChecked();

    // The checkbox is visually hidden behind the drawn switch, and it stays
    // checked until the question is answered.
    await keepHistory(page).click({ force: true });
    const dialog = page.getByRole("alertdialog");
    await expect(dialog).toContainText("Turn off history?");
    await expect(dialog).toContainText(
      "This deletes 2 saved readings and their audio files. From now on, nothing you read is saved.",
    );

    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(dialog).toHaveCount(0);
    await expect(keepHistory(page)).toBeChecked();
    expect(await historyCalls(page)).toEqual([]);
  });

  test("confirming turns history off in the backend", async ({ page }) => {
    await mockTauri(page, { get_history_entries: [entries[0]] });
    await openHistory(page);

    await keepHistory(page).click({ force: true });
    const dialog = page.getByRole("alertdialog");
    await expect(dialog).toContainText(
      "This deletes 1 saved reading and its audio file.",
    );
    await dialog.getByRole("button", { name: "Delete and turn off" }).click();

    await expect(dialog).toHaveCount(0);
    await expect(keepHistory(page)).not.toBeChecked();
    expect(await historyCalls(page)).toEqual([
      { cmd: "set_history_enabled", args: { enabled: false } },
    ]);
  });

  test("the switch goes back on when the backend can't delete", async ({
    page,
  }) => {
    await mockTauri(page, {
      get_history_entries: entries,
      set_history_enabled: { __error: "database is locked" },
    });
    await openHistory(page);

    await keepHistory(page).click({ force: true });
    await page
      .getByRole("alertdialog")
      .getByRole("button", { name: "Delete and turn off" })
      .click();

    await expect(page.getByText("Couldn't turn off history.")).toBeVisible();
    await expect(keepHistory(page)).toBeChecked();
  });

  test("a reading that can't be deleted says so", async ({ page }) => {
    await mockTauri(page, {
      get_history_entries: entries,
      delete_history_entry: { __error: "database is locked" },
    });
    await openHistory(page);
    await page.getByTitle("Delete").first().click();
    await expect(page.locator("[data-sonner-toast]")).toBeVisible();
    await expect(page.getByText("Second reading")).toBeVisible();
  });

  test("history that is off says so and turns on without asking", async ({
    page,
  }) => {
    await mockTauri(page, {
      get_app_settings: { ...defaultSettings, history_enabled: false },
    });
    await openHistory(page);
    await expect(
      page.getByText("History is off. Nothing you read is saved."),
    ).toBeVisible();
    await expect(keepHistory(page)).not.toBeChecked();

    await keepHistory(page).check({ force: true });
    await expect(page.getByRole("alertdialog")).toHaveCount(0);
    await expect(keepHistory(page)).toBeChecked();
    expect(await historyCalls(page)).toEqual([
      { cmd: "set_history_enabled", args: { enabled: true } },
    ]);
  });
});
