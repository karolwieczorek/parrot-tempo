import React from "react";
import { useTranslation } from "react-i18next";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { TtsSpeed } from "../TtsSpeed";
import { ShowOverlay } from "../ShowOverlay";
import { OutputDeviceSelector } from "../OutputDeviceSelector";
import { StartHidden } from "../StartHidden";
import { AutostartToggle } from "../AutostartToggle";
import { ModelUnloadTimeoutSetting } from "../ModelUnloadTimeout";
import { LogLevelSelector } from "../debug";
import { ModelSettingsCard } from "./ModelSettingsCard";

export const GeneralSettings: React.FC = () => {
  const { t } = useTranslation();
  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup title={t("settings.general.groups.speech")}>
        <TtsSpeed />
        <ShowOverlay />
      </SettingsGroup>
      {/* Language and voice stay here until the Languages page takes them. */}
      <ModelSettingsCard />
      <SettingsGroup title={t("settings.sound.title")}>
        <OutputDeviceSelector />
      </SettingsGroup>
      <SettingsGroup title={t("settings.general.groups.app")}>
        <StartHidden />
        <AutostartToggle />
        <ModelUnloadTimeoutSetting />
        <LogLevelSelector />
      </SettingsGroup>
    </div>
  );
};
