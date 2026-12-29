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

/** Ten seconds of silence as a WAV file. */
const silence = () => {
  const rate = 8000;
  const samples = rate * 10;
  const wav = Buffer.alloc(44 + samples, 128);
  wav.write("RIFF", 0);
  wav.writeUInt32LE(36 + samples, 4);
  wav.write("WAVEfmt ", 8);
  wav.writeUInt32LE(16, 16);
  wav.writeUInt16LE(1, 20); // PCM
  wav.writeUInt16LE(1, 22); // mono
  wav.writeUInt32LE(rate, 24);
  wav.writeUInt32LE(rate, 28);
  wav.writeUInt16LE(1, 32);
  wav.writeUInt16LE(8, 34);
  wav.write("data", 36);
  wav.writeUInt32LE(samples, 40);
  return `data:audio/wav;base64,${wav.toString("base64")}`;
};

/** History with two recordings that can be played. */
async function openRecordings(page: Page) {
  await mockTauri(page, {
    get_history_entries: entries,
    get_audio_file_path: silence(),
  });
  await page.addInitScript(() => {
    const internals = window as unknown as Record<
      string,
      { platform: string; os_type: string }
    >;
    internals.__TAURI_OS_PLUGIN_INTERNALS__.platform = "windows";
    internals.__TAURI_OS_PLUGIN_INTERNALS__.os_type = "windows";
  });
  await openHistory(page);
}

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

  test("starting a recording pauses the one that is playing", async ({
    page,
  }) => {
    await openRecordings(page);
    const paused = () =>
      page
        .locator("audio")
        .evaluateAll((all) => all.map((a) => (a as HTMLAudioElement).paused));

    await page
      .getByRole("button", { name: "Play", exact: true })
      .first()
      .click();
    await expect.poll(paused).toEqual([false, true]);
    // Once the first button says Pause, only the second one says Play.
    await expect(
      page.getByRole("button", { name: "Pause", exact: true }),
    ).toBeVisible();
    await page.getByRole("button", { name: "Play", exact: true }).click();
    await expect.poll(paused).toEqual([true, false]);
  });

  test("pressing the playhead without moving it doesn't seek", async ({
    page,
  }) => {
    await openRecordings(page);
    await page
      .getByRole("button", { name: "Play", exact: true })
      .first()
      .click();
    const audio = page.locator("audio").first();
    const time = () =>
      audio.evaluate((element) => (element as HTMLAudioElement).currentTime);
    await audio.evaluate((element) => {
      (element as HTMLAudioElement).currentTime = 5;
    });
    await page.getByRole("button", { name: "Pause", exact: true }).click();
    await expect.poll(time).toBeGreaterThanOrEqual(5);

    const slider = page.getByRole("slider").first();
    await slider.dispatchEvent("mousedown");
    await slider.dispatchEvent("mouseup");
    expect(await time()).toBeGreaterThanOrEqual(5);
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
