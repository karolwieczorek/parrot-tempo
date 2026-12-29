import { create } from "zustand";
import { subscribeWithSelector } from "zustand/middleware";
import type {
  AppSettings as Settings,
  AudioDevice,
  LogLevel,
  Result,
  ShortcutBinding,
  ShortcutError,
} from "@/bindings";
import { commands } from "@/bindings";
import { listen } from "@tauri-apps/api/event";

/** A shortcut change the backend refused. Nothing was saved. */
export class ShortcutChangeError extends Error {
  constructor(public readonly reason: ShortcutError) {
    super(`Shortcut change refused: ${reason.kind}`);
  }
}

interface SettingsStore {
  settings: Settings | null;
  defaultSettings: Settings | null;
  isLoading: boolean;
  isUpdating: Record<string, boolean>;
  outputDevices: AudioDevice[];

  // Actions
  initialize: () => Promise<void>;
  loadDefaultSettings: () => Promise<void>;
  updateSetting: <K extends keyof Settings>(
    key: K,
    value: Settings[K],
  ) => Promise<void>;
  resetSetting: (key: keyof Settings) => Promise<void>;
  refreshSettings: () => Promise<void>;
  refreshOutputDevices: () => Promise<void>;
  // Each throws a ShortcutChangeError when the backend refuses.
  updateBinding: (id: string, binding: string) => Promise<void>;
  setBindingEnabled: (id: string, enabled: boolean) => Promise<void>;
  resetBinding: (id: string) => Promise<void>;
  getSetting: <K extends keyof Settings>(key: K) => Settings[K] | undefined;
  isUpdatingKey: (key: string) => boolean;

  // Internal state setters
  setSettings: (settings: Settings | null) => void;
  setDefaultSettings: (defaultSettings: Settings | null) => void;
  setLoading: (loading: boolean) => void;
  setUpdating: (key: string, updating: boolean) => void;
  setOutputDevices: (devices: AudioDevice[]) => void;
}

let listensForSpeed = false;

// Note: Default settings are now fetched from Rust via commands.getDefaultSettings()
// This ensures platform-specific defaults (like overlay_position, shortcuts) work correctly

const DEFAULT_AUDIO_DEVICE: AudioDevice = {
  index: "default",
  name: "Default",
  is_default: true,
};

const settingUpdaters: {
  [K in keyof Settings]?: (value: Settings[K]) => Promise<unknown>;
} = {
  start_hidden: (value) => commands.changeStartHiddenSetting(value as boolean),
  autostart_enabled: (value) =>
    commands.changeAutostartSetting(value as boolean),
  selected_output_device: (value) =>
    commands.setSelectedOutputDevice(
      (value as string) === "Default" || value === null
        ? "default"
        : (value as string),
    ),
  history_retention_period: (value) =>
    commands.updateHistoryRetentionPeriod(value as string),
  overlay_position: (value) =>
    commands.changeOverlayPositionSetting(value as string),
  model_unload_timeout: (value) =>
    commands.changeModelUnloadTimeoutSetting(value as string),
  history_limit: (value) => commands.updateHistoryLimit(value as number),
  // Throws when the backend refuses, so the switch goes back.
  history_enabled: async (value) => {
    const result = await commands.setHistoryEnabled(value as boolean);
    if (result.status === "error") throw new Error(result.error);
  },
  log_level: (value) => commands.setLogLevel(value as LogLevel),
  tts_speed: (value) => commands.changeTtsSpeedSetting(value as number),
};

/**
 * Runs a shortcut command and puts the binding it returns in the store.
 * Throws a ShortcutChangeError, and leaves the store alone, when refused.
 */
const applyBindingChange = async (
  id: string,
  run: () => Promise<Result<ShortcutBinding, ShortcutError>>,
) => {
  const { setUpdating } = useSettingsStore.getState();
  const updateKey = `binding_${id}`;
  setUpdating(updateKey, true);
  try {
    const result = await run();
    if (result.status === "error") {
      throw new ShortcutChangeError(result.error);
    }
    useSettingsStore.setState((state) => ({
      settings: state.settings
        ? {
            ...state.settings,
            bindings: { ...state.settings.bindings, [id]: result.data },
          }
        : null,
    }));
  } finally {
    setUpdating(updateKey, false);
  }
};

export const useSettingsStore = create<SettingsStore>()(
  subscribeWithSelector((set, get) => ({
    settings: null,
    defaultSettings: null,
    isLoading: true,
    isUpdating: {},
    outputDevices: [],

    // Internal setters
    setSettings: (settings) => set({ settings }),
    setDefaultSettings: (defaultSettings) => set({ defaultSettings }),
    setLoading: (isLoading) => set({ isLoading }),
    setUpdating: (key, updating) =>
      set((state) => ({
        isUpdating: { ...state.isUpdating, [key]: updating },
      })),
    setOutputDevices: (outputDevices) => set({ outputDevices }),

    // Getters
    getSetting: (key) => get().settings?.[key],
    isUpdatingKey: (key) => get().isUpdating[key] || false,

    // Load settings from store
    refreshSettings: async () => {
      try {
        const result = await commands.getAppSettings();
        if (result.status === "ok") {
          const settings = result.data;
          const normalizedSettings: Settings = {
            ...settings,
            selected_output_device:
              settings.selected_output_device ?? "Default",
          };
          set({ settings: normalizedSettings, isLoading: false });
        } else {
          console.error("Failed to load settings:", result.error);
          set({ isLoading: false });
        }
      } catch (error) {
        console.error("Failed to load settings:", error);
        set({ isLoading: false });
      }
    },

    // Load output devices
    refreshOutputDevices: async () => {
      try {
        // The backend list already starts with the "Default" device.
        const result = await commands.getAvailableOutputDevices();
        if (result.status === "ok") {
          set({ outputDevices: result.data });
        } else {
          set({ outputDevices: [DEFAULT_AUDIO_DEVICE] });
        }
      } catch (error) {
        console.error("Failed to load output devices:", error);
        set({ outputDevices: [DEFAULT_AUDIO_DEVICE] });
      }
    },

    // Update a specific setting
    updateSetting: async <K extends keyof Settings>(
      key: K,
      value: Settings[K],
    ) => {
      const { settings, setUpdating } = get();
      const updateKey = String(key);
      const originalValue = settings?.[key];

      setUpdating(updateKey, true);

      try {
        set((state) => ({
          settings: state.settings ? { ...state.settings, [key]: value } : null,
        }));

        const updater = settingUpdaters[key];
        if (updater) {
          await updater(value);
        } else if (key !== "bindings") {
          console.warn(`No handler for setting: ${String(key)}`);
        }
      } catch (error) {
        console.error(`Failed to update setting ${String(key)}:`, error);
        if (settings) {
          set({ settings: { ...settings, [key]: originalValue } });
        }
      } finally {
        setUpdating(updateKey, false);
      }
    },

    // Reset a setting to its default value
    resetSetting: async (key) => {
      const { defaultSettings } = get();
      if (defaultSettings) {
        const defaultValue = defaultSettings[key];
        if (defaultValue !== undefined) {
          await get().updateSetting(key, defaultValue as Settings[typeof key]);
        }
      }
    },

    // Gives an action new keys
    updateBinding: (id, binding) =>
      applyBindingChange(id, () => commands.changeBinding(id, binding)),

    // Switches an action's shortcut on or off
    setBindingEnabled: (id, enabled) =>
      applyBindingChange(id, () => commands.setBindingEnabled(id, enabled)),

    // Gives an action its default keys back
    resetBinding: (id) =>
      applyBindingChange(id, () => commands.resetBinding(id)),

    // Load default settings from Rust
    loadDefaultSettings: async () => {
      try {
        const result = await commands.getDefaultSettings();
        if (result.status === "ok") {
          set({ defaultSettings: result.data });
        } else {
          console.error("Failed to load default settings:", result.error);
        }
      } catch (error) {
        console.error("Failed to load default settings:", error);
      }
    },

    // Initialize everything
    initialize: async () => {
      const { refreshSettings, loadDefaultSettings } = get();

      // The tray menu and the player change the speed too. Several components
      // call initialize, so listen only once.
      if (!listensForSpeed) {
        listensForSpeed = true;
        listen<number>("tts-speed-changed", (event) =>
          set((state) => ({
            settings: state.settings
              ? { ...state.settings, tts_speed: event.payload }
              : null,
          })),
        ).catch(console.error);
      }

      // Output devices are loaded by App.tsx once onboarding completes.
      await Promise.all([loadDefaultSettings(), refreshSettings()]);
    },
  })),
);
