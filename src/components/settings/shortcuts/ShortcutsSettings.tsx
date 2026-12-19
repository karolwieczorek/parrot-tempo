import React from "react";
import { useTranslation } from "react-i18next";
import { ShortcutInput } from "../ShortcutInput";
import { SettingsGroup } from "../../ui/SettingsGroup";

export const ShortcutsSettings: React.FC = () => {
  const { t } = useTranslation();
  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup title={t("settings.shortcuts.title")}>
        <ShortcutInput shortcutId="speak" />
        <ShortcutInput shortcutId="play_pause" allowDisable={true} />
      </SettingsGroup>
    </div>
  );
};
