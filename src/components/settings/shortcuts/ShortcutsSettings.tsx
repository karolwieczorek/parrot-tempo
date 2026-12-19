import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { commands } from "@/bindings";
import { ShortcutInput } from "../ShortcutInput";
import { SettingsGroup } from "../../ui/SettingsGroup";

/** The actions that can have a shortcut, in the order they are listed. */
const SHORTCUT_IDS = [
  "speak",
  "play_pause",
  "stop",
  "read_clipboard",
  "read_last",
];

/**
 * The actions whose shortcut is on but doesn't work, because Windows or
 * another app holds its keys. Asked for when the page opens, then kept up
 * to date by the backend's event.
 */
const useUnavailableShortcuts = (): string[] => {
  const [unavailable, setUnavailable] = useState<string[]>([]);

  useEffect(() => {
    let stopped = false;
    // An event that arrives first is newer than the answer to the question.
    let heardEvent = false;
    const unlisten = listen<string[]>("shortcuts-unavailable", (event) => {
      heardEvent = true;
      if (!stopped) setUnavailable(event.payload ?? []);
    });
    commands
      .getUnavailableShortcuts()
      .then((ids) => {
        if (!stopped && !heardEvent) setUnavailable(ids ?? []);
      })
      .catch(console.error);

    return () => {
      stopped = true;
      void unlisten.then((stop) => stop());
    };
  }, []);

  return unavailable;
};

export const ShortcutsSettings: React.FC = () => {
  const { t } = useTranslation();
  const unavailable = useUnavailableShortcuts();
  return (
    <div className="max-w-3xl w-full mx-auto space-y-3">
      <SettingsGroup
        title={t("settings.shortcuts.title")}
        hint={t("settings.shortcuts.hint")}
      >
        {SHORTCUT_IDS.map((id) => (
          <ShortcutInput
            key={id}
            shortcutId={id}
            unavailable={unavailable.includes(id)}
          />
        ))}
      </SettingsGroup>
      <p className="px-4 text-[13px] leading-snug text-mid-gray">
        {t("settings.shortcuts.note")}
      </p>
    </div>
  );
};
