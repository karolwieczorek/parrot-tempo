import React, { useState, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { commands } from "@/bindings";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { SettingContainer } from "../../ui/SettingContainer";
import { Button } from "../../ui/Button";
import { DirectorySetting } from "../DirectorySetting";

const SOURCE_REPO = "github.com/karolwieczorek/parrot-tempo";

// The projects Parrot Tempo is built on, nearest first, then the voice models
// it can download.
const ACKNOWLEDGMENTS = [
  {
    id: "parrot",
    url: "https://github.com/rishiskhare/parrot",
    button: "button",
  },
  { id: "handy", url: "https://github.com/cjpais/Handy", button: "button" },
  {
    id: "supertonic",
    url: "https://huggingface.co/supertone-oss-archive/supertonic-3",
    button: "buttonHuggingFace",
  },
] as const;

export const AboutSettings: React.FC = () => {
  const { t } = useTranslation();
  const [version, setVersion] = useState("");

  useEffect(() => {
    const fetchVersion = async () => {
      try {
        const appVersion = await getVersion();
        setVersion(appVersion);
      } catch (error) {
        console.error("Failed to get app version:", error);
      }
    };

    fetchVersion();
  }, []);

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup title={t("settings.about.title")}>
        <SettingContainer
          title={t("settings.about.version.title")}
          description={t("settings.about.version.description")}
        >
          {/* eslint-disable-next-line i18next/no-literal-string */}
          {version && <span className="text-sm font-mono">v{version}</span>}
        </SettingContainer>

        <SettingContainer
          title={t("settings.about.sourceCode.title")}
          description={t("settings.about.sourceCode.description")}
          subtitle={SOURCE_REPO}
        >
          <Button
            variant="primary"
            size="md"
            onClick={() => openUrl(`https://${SOURCE_REPO}`)}
          >
            {t("settings.about.sourceCode.button")}
          </Button>
        </SettingContainer>

        <DirectorySetting
          title={t("settings.about.appDataDirectory.title")}
          description={t("settings.about.appDataDirectory.description")}
          loadPath={commands.getAppDirPath}
          open={commands.openAppDataDir}
        />
        <DirectorySetting
          title={t("settings.debug.logDirectory.title")}
          description={t("settings.debug.logDirectory.description")}
          loadPath={commands.getLogDirPath}
          open={commands.openLogDir}
        />
      </SettingsGroup>

      <SettingsGroup title={t("settings.about.acknowledgments.title")}>
        {ACKNOWLEDGMENTS.map(({ id, url, button }) => (
          <SettingContainer
            key={id}
            title={t(`settings.about.acknowledgments.${id}.title`)}
            subtitle={t(`settings.about.acknowledgments.${id}.description`)}
          >
            <Button variant="secondary" size="md" onClick={() => openUrl(url)}>
              {t(`settings.about.acknowledgments.${button}`)}
            </Button>
          </SettingContainer>
        ))}
      </SettingsGroup>
    </div>
  );
};
