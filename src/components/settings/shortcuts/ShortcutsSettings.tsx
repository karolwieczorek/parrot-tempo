import React from "react";
import { useTranslation } from "react-i18next";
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

export const ShortcutsSettings: React.FC = () => {
  const { t } = useTranslation();
  return (
    <div className="max-w-3xl w-full mx-auto space-y-3">
      <SettingsGroup
        title={t("settings.shortcuts.title")}
        hint={t("settings.shortcuts.hint")}
      >
        {SHORTCUT_IDS.map((id) => (
          <ShortcutInput key={id} shortcutId={id} />
        ))}
      </SettingsGroup>
      <p className="px-4 text-[13px] leading-snug text-mid-gray">
        {t("settings.shortcuts.note")}
      </p>
    </div>
  );
};
