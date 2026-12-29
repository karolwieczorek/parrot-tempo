import { test, expect } from "@playwright/test";
import {
  mockTauri,
  defaultSettings,
  invokeCalls,
  languagesView,
  savedLanguage,
  supertonicLanguage,
} from "./tauri-mock";

const model = (overrides: Record<string, unknown>) => ({
  description: "",
  filename: "",
  url: null,
  size_mb: 115,
  is_downloaded: false,
  is_downloading: false,
  partial_size: 0,
  is_directory: true,
  engine_type: "Kokoro",
  accuracy_score: 0.8,
  speed_score: 0.85,
  is_recommended: false,
  supported_languages: ["en"],
  is_custom: false,
  components: [],
  ...overrides,
});

const models = [
  model({
    id: "kokoro",
    name: "Kokoro-82M",
    description: "Fast and accurate",
    is_downloaded: true,
    is_recommended: true,
  }),
];

async function openModels(page: import("@playwright/test").Page) {
  await page.goto("/");
  await page.getByText("Models", { exact: true }).first().click();
  await expect(page.getByText("Kokoro-82M").first()).toBeVisible();
}

test.describe("Models page", () => {
  test("lists Kokoro without Piper, search or Hugging Face import", async ({
    page,
  }) => {
    await mockTauri(page, {
      get_available_models: models,
    });
    await openModels(page);
    await expect(page.getByPlaceholder("Search models")).toHaveCount(0);
    await expect(page.getByTestId("hf-add-form")).toHaveCount(0);
    await expect(page.getByText("Add from Hugging Face")).toHaveCount(0);

    const calls = await invokeCalls(page);
    expect(calls.map((c) => c.cmd)).not.toContain("refresh_model_catalog");
  });

  test("no model is active: each says which saved languages it reads", async ({
    page,
  }) => {
    const supertonic = model({
      id: "supertonic-3",
      name: "Supertonic 3",
      engine_type: "Supertonic",
      is_downloaded: true,
      requires_license_acceptance: true,
      license_installed: true,
    });
    await mockTauri(page, {
      get_available_models: [supertonic, ...models],
      get_loaded_models: ["kokoro"],
      // An old settings file still names an active model.
      get_app_settings: { ...defaultSettings, selected_model: "supertonic-3" },
      get_languages: languagesView(
        [
          savedLanguage("system"),
          savedLanguage("es"),
          supertonicLanguage("pl", "Polish"),
        ],
        { installed: ["Kokoro", "Supertonic"] },
      ),
    });
    await openModels(page);

    await expect(
      page.getByText(
        "Each voice model reads the languages it supports. Which model reads a language is chosen on the Languages page, and a model loads when a text needs it.",
      ),
    ).toBeVisible();
    await expect(page.getByText("Active", { exact: true })).toHaveCount(0);
    // The recommended model first, each with the saved languages it reads.
    await expect(page.getByTestId("model-reads")).toHaveText([
      "Reads: Use System Language, Spanish",
      "Reads: Polish",
    ]);
    // Kokoro is in memory; a click on a downloaded model selects nothing.
    await expect(page.getByTestId("model-loaded")).toHaveCount(1);
    await page.getByText("Supertonic 3", { exact: true }).first().click();
    await page.getByText("Fast and accurate").click();

    // The footer says what is loaded and offers no choice.
    const status = page.getByTestId("model-status");
    await expect(status).toHaveText("Kokoro-82M");
    await status.click();
    await expect(page.getByRole("option")).toHaveCount(0);

    const cmds = (await invokeCalls(page)).map((c) => c.cmd);
    expect(cmds).not.toContain("set_active_model");
    expect(cmds).not.toContain("get_current_model");
  });

  test("a model that reads no saved language says so, and none loaded shows", async ({
    page,
  }) => {
    await mockTauri(page, {
      get_available_models: models,
      get_languages: languagesView([
        {
          ...supertonicLanguage("pl", "Polish", []),
          engine_installed: false,
          voices: [],
        },
      ]),
    });
    await openModels(page);
    await expect(page.getByTestId("model-reads")).toHaveText(
      "Reads none of your saved languages",
    );
    await expect(page.getByTestId("model-loaded")).toHaveCount(0);
    await expect(page.getByTestId("model-status")).toHaveText(
      "No model loaded",
    );
  });
});
