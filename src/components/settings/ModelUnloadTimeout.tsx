import React from "react";
import { useTranslation } from "react-i18next";
import { useSettings } from "../../hooks/useSettings";
import { type ModelUnloadTimeout } from "@/bindings";
import { Dropdown } from "../ui/Dropdown";
import { SettingContainer } from "../ui/SettingContainer";

export const ModelUnloadTimeoutSetting: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();

  const timeoutOptions = [
    {
      value: "never" as ModelUnloadTimeout,
      label: t("settings.general.modelUnload.options.never"),
    },
    {
      value: "immediately" as ModelUnloadTimeout,
      label: t("settings.general.modelUnload.options.immediately"),
    },
    {
      value: "min_2" as ModelUnloadTimeout,
      label: t("settings.general.modelUnload.options.min2"),
    },
    {
      value: "min_5" as ModelUnloadTimeout,
      label: t("settings.general.modelUnload.options.min5"),
    },
    {
      value: "min_10" as ModelUnloadTimeout,
      label: t("settings.general.modelUnload.options.min10"),
    },
    {
      value: "min_15" as ModelUnloadTimeout,
      label: t("settings.general.modelUnload.options.min15"),
    },
    {
      value: "hour_1" as ModelUnloadTimeout,
      label: t("settings.general.modelUnload.options.hour1"),
    },
  ];

  const currentValue = getSetting("model_unload_timeout") ?? "never";

  // The 5-second option is listed only when it's already selected, so a
  // stored value still shows correctly.
  const options =
    currentValue === "sec_5"
      ? [
          ...timeoutOptions,
          {
            value: "sec_5" as ModelUnloadTimeout,
            label: t("settings.general.modelUnload.options.sec5"),
          },
        ]
      : timeoutOptions;

  return (
    <SettingContainer
      title={t("settings.general.modelUnload.title")}
      description={t("settings.general.modelUnload.description")}
    >
      <Dropdown
        options={options}
        selectedValue={currentValue}
        onSelect={(value) =>
          updateSetting("model_unload_timeout", value as ModelUnloadTimeout)
        }
        disabled={isUpdating("model_unload_timeout")}
      />
    </SettingContainer>
  );
};
