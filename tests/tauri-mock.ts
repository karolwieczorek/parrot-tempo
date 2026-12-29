import type { Page } from "@playwright/test";

const binding = (id: string, name: string, keys: string, enabled: boolean) => ({
  id,
  name,
  description: "",
  default_binding: keys,
  current_binding: keys,
  enabled,
});

// A new install: Read selection is on, play/pause has keys but is off, the
// other actions have no keys.
export const defaultSettings = {
  auto_detect_language: true,
  autostart_enabled: false,
  bindings: {
    speak: binding("speak", "Read selection", "ctrl+space", true),
    play_pause: binding("play_pause", "Play / pause", "alt+p", false),
    stop: binding("stop", "Stop", "", false),
    read_clipboard: binding("read_clipboard", "Read clipboard", "", false),
    read_last: binding("read_last", "Read last text again", "", false),
  },
  chosen_language: null,
  history_enabled: true,
  history_limit: 3,
  history_retention_period: "preserve_limit",
  languages: [{ code: "system", voice: null }],
  log_level: "debug",
  model_unload_timeout: "never",
  overlay_position: "none",
  selected_output_device: null,
  start_hidden: false,
  tts_speed: 1.0,
};

const VOICES: Record<string, string[]> = {
  "en-US": ["af_heart", "af_bella", "am_michael", "am_puck"],
  "en-GB": ["bf_emma", "bm_george", "bm_lewis"],
  es: ["ef_dora", "em_alex", "em_santa"],
  fr: ["ff_siwis"],
  hi: ["hf_alpha", "hm_omega"],
  it: ["if_sara", "im_nicola"],
  ja: ["jf_alpha", "jf_nezumi", "jm_kumo"],
  "pt-BR": ["pf_dora", "pm_alex"],
  zh: ["zf_xiaobei", "zm_yunxi"],
};

const LANGUAGE_NAMES: Record<string, string> = {
  system: "Use System Language",
  "en-US": "English (US)",
  "en-GB": "English (UK)",
  es: "Spanish",
  fr: "French",
  hi: "Hindi",
  it: "Italian",
  ja: "Japanese",
  "pt-BR": "Portuguese (Brazil)",
  zh: "Mandarin",
};

export type Engine = "Kokoro" | "Supertonic";

/** Supertonic's voices: each reads every language Supertonic reads. */
export const SUPERTONIC_VOICES = [
  "F1",
  "F2",
  "F3",
  "F4",
  "F5",
  "M1",
  "M2",
  "M3",
  "M4",
  "M5",
];

/**
 * A saved language's row as the backend describes it, on US English Windows
 * with only Kokoro installed.
 */
export const savedLanguage = (code: string, voice?: string) => {
  const language = code === "system" ? "en-US" : code;
  return {
    code,
    name: LANGUAGE_NAMES[code],
    tag: language,
    fallback: null as string | null,
    engine: "Kokoro" as Engine,
    engines: ["Kokoro"] as Engine[],
    engine_installed: true,
    voice: voice ?? VOICES[language][0],
    voices: VOICES[language],
  };
};

/** A row Supertonic reads, with both engines installed. */
export const supertonicLanguage = (
  code: string,
  name: string,
  engines: Engine[] = ["Supertonic"],
  voice = "F1",
) => ({
  code,
  name,
  tag: code,
  fallback: null as string | null,
  engine: "Supertonic" as Engine,
  engines,
  engine_installed: true,
  voice,
  voices: SUPERTONIC_VOICES,
});

/** What the backend answers for the Languages page with these saved rows. */
export const languagesView = (
  saved: ReturnType<typeof savedLanguage>[],
  change: object = {},
) => ({
  auto_detect: true,
  in_use: saved[0].code,
  system_locale: "en-US",
  saved,
  addable: Object.entries(LANGUAGE_NAMES)
    .filter(([code]) => !saved.some((row) => row.code === code))
    .map(([code, name]) => ({ code, name })),
  installed: ["Kokoro"] as Engine[],
  ...change,
});

export type InvokeCall = { cmd: string; args: unknown };

// The window globals the Tauri JS API reads, plus __invokeCalls for assertions.
type MockWindow = Window & Record<string, unknown>;

/**
 * Installs a fake Tauri IPC layer so the React UI can run in a plain browser.
 * Every invoke is recorded on `window.__invokeCalls` for assertions.
 */
export async function mockTauri(
  page: Page,
  overrides: Record<string, unknown> = {},
) {
  await page.addInitScript(
    ({ settings, languages, overrides }) => {
      const calls: { cmd: string; args: unknown }[] = [];
      const callbacks = new Map<number, unknown>();
      const listeners: { event: string; handler: number }[] = [];
      let nextId = 1;
      const responses: Record<string, unknown> = {
        get_app_settings: settings,
        get_default_settings: settings,
        has_any_models_available: true,
        get_unavailable_shortcuts: [],
        get_languages: languages,
        get_keyboard_implementation: "tauri",
        "plugin:app|version": "0.0.0-test",
        "plugin:app|name": "Parrot",
        ...overrides,
      };
      const listLike = /(devices|models|entries|voices|languages|list)$/;

      const mockWindow = window as unknown as MockWindow;
      mockWindow.__invokeCalls = calls;
      mockWindow.__emit = (event: string, payload: unknown) => {
        for (const listener of listeners.filter((l) => l.event === event)) {
          const callback = callbacks.get(listener.handler);
          (callback as (e: unknown) => void)({ event, payload, id: 0 });
        }
      };
      mockWindow.__TAURI_OS_PLUGIN_INTERNALS__ = {
        platform: "linux",
        os_type: "linux",
        family: "unix",
        arch: "x86_64",
        version: "6.0.0",
        exe_extension: "",
        eol: "\n",
      };
      mockWindow.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
        unregisterListener: () => {},
      };
      mockWindow.__TAURI_INTERNALS__ = {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { windowLabel: "main", label: "main" },
        },
        transformCallback: (cb: unknown) => {
          const id = nextId++;
          callbacks.set(id, cb);
          return id;
        },
        unregisterCallback: (id: number) => callbacks.delete(id),
        convertFileSrc: (path: string) => path,
        invoke: async (cmd: string, args: unknown) => {
          calls.push({ cmd, args });
          if (cmd in responses) {
            const response = responses[cmd];
            if (
              response &&
              typeof response === "object" &&
              "__error" in response
            )
              throw response.__error;
            return response;
          }
          if (cmd === "plugin:event|listen") {
            listeners.push(args as { event: string; handler: number });
            return nextId++;
          }
          const name = cmd.split("|").pop() ?? cmd;
          if (name.startsWith("get_") && listLike.test(name)) return [];
          return null;
        },
      };
    },
    {
      settings: defaultSettings,
      // A new install: only "Use System Language".
      languages: languagesView([savedLanguage("system")]),
      overrides,
    },
  );
}

/** Sends an event from the backend to the page. */
export async function emitEvent(page: Page, event: string, payload: unknown) {
  await page.evaluate(
    ([event, payload]) =>
      (
        (window as unknown as MockWindow).__emit as (
          event: unknown,
          payload: unknown,
        ) => void
      )(event, payload),
    [event, payload],
  );
}

export async function invokeCalls(page: Page): Promise<InvokeCall[]> {
  return page.evaluate(
    () => (window as unknown as MockWindow).__invokeCalls as InvokeCall[],
  );
}
