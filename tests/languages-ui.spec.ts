import { test, expect, type Page } from "@playwright/test";
import {
  mockTauri,
  invokeCalls,
  languagesView,
  savedLanguage,
  supertonicLanguage,
  type Engine,
} from "./tauri-mock";

const system = savedLanguage("system");
const british = savedLanguage("en-GB", "bf_emma");
const spanish = savedLanguage("es");
const japanese = savedLanguage("ja");
/** The saved languages most tests start from. */
const four = [system, british, spanish, japanese];

const row = (page: Page, code: string) =>
  page.getByTestId(`language-row-${code}`);
const rows = (page: Page) => page.locator('[data-testid^="language-row-"]');
const handle = (page: Page, code: string) =>
  row(page, code).getByTestId("language-handle");
const engine = (page: Page, code: string) =>
  row(page, code).getByTestId("language-engine").getByRole("button").first();
const voice = (page: Page, code: string) =>
  row(page, code).getByTestId("language-voice").getByRole("button").first();
const remove = (page: Page, code: string) =>
  row(page, code).getByTestId("language-remove");
const toAdd = (page: Page) =>
  page.getByTestId("language-to-add").getByRole("button").first();
const autoDetect = (page: Page) =>
  page.getByRole("checkbox", { name: "Auto-detect language" });
const options = (page: Page) => page.getByRole("option");

/** The saved languages' codes, from top to bottom. */
const order = (page: Page) =>
  rows(page).evaluateAll((all) =>
    all.map((r) => r.getAttribute("data-testid")?.replace("language-row-", "")),
  );

async function openLanguages(page: Page, overrides = {}) {
  await mockTauri(page, overrides);
  await page.goto("/");
  await page
    .getByTestId("sidebar-tab")
    .filter({ hasText: "Languages" })
    .click();
  await expect(rows(page).first()).toBeVisible();
}

const callsTo = async (page: Page, cmd: string) =>
  (await invokeCalls(page)).filter((c) => c.cmd === cmd).map((c) => c.args);

test.describe("Languages page", () => {
  test("a new install has auto-detect on and only Use System Language", async ({
    page,
  }) => {
    await openLanguages(page);

    await expect(autoDetect(page)).toBeChecked();
    await expect(
      page.getByText(
        "Reads each text in the matching saved language. If unsure, uses the first one.",
      ),
    ).toBeVisible();
    await expect(
      page.getByText("in tray menu order, drag to reorder"),
    ).toBeVisible();

    await expect(rows(page)).toHaveCount(1);
    await expect(row(page, "system")).toContainText("Use System Language");
    await expect(
      row(page, "system").getByTestId("language-default"),
    ).toHaveText("Default");
    // The Windows language it stands for, and that language's default voice.
    await expect(row(page, "system").getByTestId("language-tag")).toHaveText(
      "en-US",
    );
    await expect(voice(page, "system")).toHaveText("Heart");
    await expect(page.getByTestId("language-in-use")).toHaveCount(0);

    await expect(page.getByTestId("languages-note")).toHaveText(
      "Use System Language follows Windows (here en-US). The languages of the installed voice models can be added. Each language is read by one of the voice models that read it. Supertonic 3, in Models, reads 24 more languages, such as German, Polish and Korean.",
    );
    // With one engine installed there is nothing to choose or to name.
    await expect(page.getByTestId("language-engine")).toHaveCount(0);
  });

  test("the languages that can be added are the backend's ones not saved yet", async ({
    page,
  }) => {
    await openLanguages(page);
    await expect(toAdd(page)).toHaveText("English (US)");
    await toAdd(page).click();
    await expect(options(page)).toHaveText([
      "English (US)",
      "English (UK)",
      "Spanish",
      "French",
      "Hindi",
      "Italian",
      "Japanese",
      "Portuguese (Brazil)",
      "Mandarin",
    ]);
  });

  test("saved languages are listed in order, each with its own voices", async ({
    page,
  }) => {
    await openLanguages(page, { get_languages: languagesView(four) });

    expect(await order(page)).toEqual(["system", "en-GB", "es", "ja"]);
    await expect(rows(page).locator("h3")).toHaveText([
      "Use System Language",
      "English (UK)",
      "Spanish",
      "Japanese",
    ]);
    await expect(page.getByTestId("language-tag")).toHaveText([
      "en-US",
      "en-GB",
      "es",
      "ja",
    ]);
    // Only the first one is the default.
    await expect(page.getByTestId("language-default")).toHaveCount(1);
    await expect(
      row(page, "system").getByTestId("language-default"),
    ).toBeVisible();
    await expect(voice(page, "en-GB")).toHaveText("Emma");
    await expect(voice(page, "es")).toHaveText("Dora");

    await voice(page, "es").click();
    await expect(options(page)).toHaveText(["Dora", "Alex", "Santa"]);
    await page.keyboard.press("Escape");
    await voice(page, "ja").click();
    await expect(options(page)).toHaveText(["Alpha", "Nezumi", "Kumo"]);

    // The saved ones are no longer offered.
    await page.keyboard.press("Escape");
    await toAdd(page).click();
    await expect(options(page)).toHaveText([
      "English (US)",
      "French",
      "Hindi",
      "Italian",
      "Portuguese (Brazil)",
      "Mandarin",
    ]);
  });

  test("choosing a voice sets that language's voice", async ({ page }) => {
    await openLanguages(page, {
      get_languages: languagesView(four),
      set_language_voice: languagesView([
        system,
        british,
        savedLanguage("es", "em_alex"),
        japanese,
      ]),
    });
    await voice(page, "es").click();
    await page.getByRole("option", { name: "Alex", exact: true }).click();
    await expect(voice(page, "es")).toHaveText("Alex");
    await expect(voice(page, "en-GB")).toHaveText("Emma");
    expect(await callsTo(page, "set_language_voice")).toEqual([
      { code: "es", voice: "em_alex" },
    ]);
  });

  test("turning auto-detect off makes the first language the one in use", async ({
    page,
  }) => {
    await openLanguages(page, {
      get_languages: languagesView(four),
      set_auto_detect_language: languagesView(four, { auto_detect: false }),
    });
    // The checkbox is visually hidden behind the drawn switch.
    await autoDetect(page).click({ force: true });
    await expect(autoDetect(page)).not.toBeChecked();
    await expect(page.getByTestId("language-in-use")).toHaveCount(1);
    await expect(row(page, "system").getByTestId("language-in-use")).toHaveText(
      "In use",
    );
    expect(await callsTo(page, "set_auto_detect_language")).toEqual([
      { enabled: false },
    ]);
  });

  test("a language chosen in the tray menu is shown as the one in use", async ({
    page,
  }) => {
    await openLanguages(page, {
      get_languages: languagesView(four, { auto_detect: false, in_use: "ja" }),
    });
    await expect(autoDetect(page)).not.toBeChecked();
    await expect(row(page, "ja").getByTestId("language-in-use")).toBeVisible();
    await expect(page.getByTestId("language-in-use")).toHaveCount(1);
    // The first one is still the default for when auto-detect is on again.
    await expect(
      row(page, "system").getByTestId("language-default"),
    ).toBeVisible();
  });

  test("adding a language puts it at the end of the list", async ({ page }) => {
    await openLanguages(page, {
      add_language: languagesView([system, savedLanguage("fr")]),
    });
    await toAdd(page).click();
    await page.getByRole("option", { name: "French", exact: true }).click();
    await expect(toAdd(page)).toHaveText("French");
    await page.getByRole("button", { name: "Add language" }).click();

    expect(await order(page)).toEqual(["system", "fr"]);
    await expect(voice(page, "fr")).toHaveText("Siwis");
    expect(await callsTo(page, "add_language")).toEqual([{ code: "fr" }]);
    // French is saved now: the next one on the list is offered.
    await expect(toAdd(page)).toHaveText("English (US)");
  });

  test("removing a language takes it off the list", async ({ page }) => {
    await openLanguages(page, {
      get_languages: languagesView(four),
      remove_language: languagesView([system, spanish, japanese]),
    });
    await remove(page, "en-GB").click();
    expect(await order(page)).toEqual(["system", "es", "ja"]);
    expect(await callsTo(page, "remove_language")).toEqual([{ code: "en-GB" }]);
  });

  test("the last language cannot be removed", async ({ page }) => {
    await openLanguages(page, { get_languages: languagesView([japanese]) });
    await expect(remove(page, "ja")).toBeDisabled();
    await expect(remove(page, "ja")).toHaveAttribute(
      "title",
      "At least one language has to stay",
    );
    // With one language there is nothing to reorder either.
    await expect(handle(page, "ja")).toBeDisabled();
    // Use System Language was removed, so it can be added again.
    await expect(toAdd(page)).toHaveText("Use System Language");
  });

  test("with two languages either can be removed", async ({ page }) => {
    await openLanguages(page, {
      get_languages: languagesView([system, japanese]),
    });
    await expect(remove(page, "system")).toBeEnabled();
    await expect(remove(page, "ja")).toBeEnabled();
  });

  test("dragging a language reorders the list", async ({ page }) => {
    const reordered = [japanese, system, british, spanish];
    await openLanguages(page, {
      get_languages: languagesView(four),
      reorder_languages: languagesView(reordered),
    });
    const from = (await handle(page, "ja").boundingBox())!;
    const to = (await row(page, "system").boundingBox())!;
    await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
    await page.mouse.down();
    // On its way up the row takes the place of each row it passes.
    await page.mouse.move(from.x + 4, to.y + to.height * 1.25, { steps: 8 });
    expect(await order(page)).toEqual(["system", "ja", "en-GB", "es"]);
    await page.mouse.move(from.x + 4, to.y + 4, { steps: 8 });
    expect(await order(page)).toEqual(["ja", "system", "en-GB", "es"]);
    // Nothing is saved until the row is dropped.
    expect(await callsTo(page, "reorder_languages")).toEqual([]);
    await page.mouse.up();

    expect(await callsTo(page, "reorder_languages")).toEqual([
      { codes: ["ja", "system", "en-GB", "es"] },
    ]);
    expect(await order(page)).toEqual(["ja", "system", "en-GB", "es"]);
    // The first language is the default one.
    await expect(row(page, "ja").getByTestId("language-default")).toBeVisible();
    await expect(page.getByTestId("language-default")).toHaveCount(1);
  });

  test("a language dropped where it was saves nothing", async ({ page }) => {
    await openLanguages(page, { get_languages: languagesView(four) });
    const from = (await handle(page, "es").boundingBox())!;
    await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
    await page.mouse.down();
    await page.mouse.move(from.x + 6, from.y + 6, { steps: 3 });
    await page.mouse.up();
    expect(await order(page)).toEqual(["system", "en-GB", "es", "ja"]);
    expect(await callsTo(page, "reorder_languages")).toEqual([]);
  });

  test("the arrow keys move a language up and down", async ({ page }) => {
    await openLanguages(page, {
      get_languages: languagesView(four),
      reorder_languages: languagesView([system, spanish, british, japanese]),
    });
    await handle(page, "es").focus();
    await page.keyboard.press("ArrowUp");
    expect(await order(page)).toEqual(["system", "es", "en-GB", "ja"]);
    expect(await callsTo(page, "reorder_languages")).toEqual([
      { codes: ["system", "es", "en-GB", "ja"] },
    ]);
    // The handle keeps the focus, so it can be moved on.
    await expect(handle(page, "es")).toBeFocused();

    // The first one can't go further up.
    await handle(page, "system").focus();
    await page.keyboard.press("ArrowUp");
    expect((await callsTo(page, "reorder_languages")).length).toBe(1);
  });

  test("each language is read by an engine, chosen where two read it", async ({
    page,
  }) => {
    const both = { installed: ["Kokoro", "Supertonic"] };
    const engines: Engine[] = ["Kokoro", "Supertonic"];
    const spanishByKokoro = { ...spanish, engines };
    const polish = supertonicLanguage("pl", "Polish");
    const mandarin = savedLanguage("zh");
    const saved = [spanishByKokoro, polish, mandarin];
    await openLanguages(page, {
      get_languages: languagesView(saved, both),
      set_language_engine: languagesView(
        [
          supertonicLanguage("es", "Spanish", ["Kokoro", "Supertonic"]),
          polish,
          mandarin,
        ],
        both,
      ),
      set_language_voice: languagesView(
        [
          supertonicLanguage("es", "Spanish", ["Kokoro", "Supertonic"], "M3"),
          polish,
          mandarin,
        ],
        both,
      ),
    });
    // Supertonic 3 is installed: the note doesn't point at it.
    await expect(page.getByTestId("languages-note")).not.toContainText(
      "Supertonic 3",
    );
    // Polish and Mandarin have one engine each, named under the language.
    await expect(row(page, "pl").getByTestId("language-engine")).toHaveCount(0);
    await expect(row(page, "pl").getByTestId("language-tag")).toHaveText(
      "pl · Supertonic 3",
    );
    await expect(row(page, "zh").getByTestId("language-tag")).toHaveText(
      "zh · Kokoro",
    );
    await expect(voice(page, "pl")).toHaveText("Female 1");

    // Spanish is read by either.
    await expect(row(page, "es").getByTestId("language-tag")).toHaveText("es");
    await expect(engine(page, "es")).toHaveText("Kokoro");
    await expect(voice(page, "es")).toHaveText("Dora");
    await engine(page, "es").click();
    await expect(options(page)).toHaveText(["Kokoro", "Supertonic 3"]);
    await page
      .getByRole("option", { name: "Supertonic 3", exact: true })
      .click();
    expect(await callsTo(page, "set_language_engine")).toEqual([
      { code: "es", engine: "Supertonic" },
    ]);
    await expect(engine(page, "es")).toHaveText("Supertonic 3");
    await expect(voice(page, "es")).toHaveText("Female 1");

    await voice(page, "es").click();
    await expect(options(page)).toHaveText([
      "Female 1",
      "Female 2",
      "Female 3",
      "Female 4",
      "Female 5",
      "Male 1",
      "Male 2",
      "Male 3",
      "Male 4",
      "Male 5",
    ]);
    await page.getByRole("option", { name: "Male 3", exact: true }).click();
    expect(await callsTo(page, "set_language_voice")).toEqual([
      { code: "es", voice: "M3" },
    ]);
    await expect(voice(page, "es")).toHaveText("Male 3");
  });

  test("a language whose engine isn't installed says so and can be removed", async ({
    page,
  }) => {
    const polish = {
      ...supertonicLanguage("pl", "Polish", [], "M2"),
      engine_installed: false,
      voices: [],
    };
    await openLanguages(page, {
      get_languages: languagesView([system, polish]),
      remove_language: languagesView([system]),
    });
    await expect(
      row(page, "pl").getByTestId("language-engine-missing"),
    ).toHaveText(
      "Supertonic 3 isn't installed, so texts in this language can't be read. Download it in Models.",
    );
    await expect(
      row(page, "system").getByTestId("language-engine-missing"),
    ).toHaveCount(0);
    // Its voice is kept and shown, and can't be changed for now.
    await expect(voice(page, "pl")).toHaveText("Male 2");
    await expect(voice(page, "pl")).toBeDisabled();
    await expect(row(page, "pl").getByTestId("language-engine")).toHaveCount(0);
    await expect(row(page, "pl").getByTestId("language-tag")).toHaveText("pl");

    await remove(page, "pl").click();
    expect(await order(page)).toEqual(["system"]);
  });

  test("a system language no installed engine reads says what reads instead", async ({
    page,
  }) => {
    const polish = {
      ...savedLanguage("system"),
      tag: "pl-PL",
      fallback: "English (US)",
    };
    await openLanguages(page, {
      get_languages: languagesView([polish], { system_locale: "pl-PL" }),
    });
    await expect(row(page, "system").getByTestId("language-tag")).toHaveText(
      "pl-PL · no installed voice model reads Polish, so this reads in English (US)",
    );
    await expect(voice(page, "system")).toHaveText("Heart");
    await expect(page.getByTestId("languages-note")).toContainText(
      "Use System Language follows Windows (here pl-PL).",
    );
  });

  test("a change the backend refuses says so and shows what is saved", async ({
    page,
  }) => {
    await openLanguages(page, {
      get_languages: languagesView(four),
      remove_language: { __error: "This language isn't saved" },
    });
    await remove(page, "es").click();
    await expect(
      page.getByText("Couldn't change the languages. Please try again."),
    ).toBeVisible();
    expect(await order(page)).toEqual(["system", "en-GB", "es", "ja"]);
    // The page asked the backend again for what is saved.
    expect((await callsTo(page, "get_languages")).length).toBeGreaterThan(1);
  });
});
