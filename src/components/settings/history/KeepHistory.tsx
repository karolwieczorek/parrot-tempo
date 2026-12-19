import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import type { HistoryRetentionPeriod } from "@/bindings";
import { useSettings } from "../../../hooks/useSettings";
import { ConfirmDialog } from "../../ui/ConfirmDialog";
import { Dropdown } from "../../ui/Dropdown";
import { SettingContainer } from "../../ui/SettingContainer";
import { Switch } from "../../ui/Switch";

const COUNT_LIMITS = [3, 10, 25, 100];
const COUNT_PREFIX = "count:";

interface KeepHistoryProps {
  /** How many readings are saved now, for the turn-off question. */
  entryCount: number;
}

/**
 * Whether history is kept, and how much. "Last N" options set history_limit
 * with the preserve_limit period; the others set the period. Turning the
 * switch off asks first, because it deletes every saved reading.
 */
export const KeepHistory: React.FC<KeepHistoryProps> = ({ entryCount }) => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const [confirmOpen, setConfirmOpen] = useState(false);

  const enabled = getSetting("history_enabled") ?? true;
  const period = getSetting("history_retention_period") ?? "preserve_limit";
  const limit = getSetting("history_limit") ?? 3;
  const selected =
    period === "preserve_limit" ? `${COUNT_PREFIX}${limit}` : period;
  const switching = isUpdating("history_enabled");

  // A stored limit outside the list (set with the old number field) still shows.
  const limits = COUNT_LIMITS.includes(limit)
    ? COUNT_LIMITS
    : [...COUNT_LIMITS, limit].sort((a, b) => a - b);

  const options = [
    ...limits.map((count) => ({
      value: `${COUNT_PREFIX}${count}`,
      label: t("settings.history.keep.keepLast", { count }),
    })),
    { value: "days3", label: t("settings.history.keep.days3") },
    { value: "weeks2", label: t("settings.history.keep.weeks2") },
    { value: "months3", label: t("settings.history.keep.months3") },
    { value: "never", label: t("settings.history.keep.forever") },
  ];

  const handleSelect = async (value: string) => {
    if (value.startsWith(COUNT_PREFIX)) {
      await updateSetting(
        "history_limit",
        Number(value.slice(COUNT_PREFIX.length)),
      );
      await updateSetting("history_retention_period", "preserve_limit");
    } else {
      await updateSetting(
        "history_retention_period",
        value as HistoryRetentionPeriod,
      );
    }
  };

  const handleToggle = (on: boolean) => {
    if (on) {
      void updateSetting("history_enabled", true);
    } else {
      setConfirmOpen(true);
    }
  };

  const turnOff = async () => {
    await updateSetting("history_enabled", false);
    setConfirmOpen(false);
    // The store puts the switch back on when the backend couldn't delete.
    if (getSetting("history_enabled") !== false) {
      toast.error(t("settings.history.turnOff.failed"));
    }
  };

  return (
    <>
      <SettingContainer
        title={t("settings.history.keep.title")}
        description={t("settings.history.keep.tooltip")}
        subtitle={
          <>
            <span className="block">{t("settings.history.keep.saves")}</span>
            <span className="block">{t("settings.history.keep.off")}</span>
          </>
        }
        tooltipPosition="bottom"
      >
        <div className="flex items-center space-x-3">
          {/* Narrower than a dropdown usually is, to leave the text room. */}
          <Dropdown
            className="[&>button]:min-w-[150px]"
            options={options}
            selectedValue={selected}
            onSelect={handleSelect}
            disabled={
              !enabled ||
              isUpdating("history_limit") ||
              isUpdating("history_retention_period")
            }
          />
          <Switch
            checked={enabled}
            onChange={handleToggle}
            disabled={switching}
            ariaLabel={t("settings.history.keep.title")}
          />
        </div>
      </SettingContainer>
      <ConfirmDialog
        open={confirmOpen}
        title={t("settings.history.turnOff.title")}
        message={t("settings.history.turnOff.message", { count: entryCount })}
        cancelLabel={t("settings.history.turnOff.cancel")}
        confirmLabel={t("settings.history.turnOff.confirm")}
        destructive
        busy={switching}
        onConfirm={turnOff}
        onCancel={() => setConfirmOpen(false)}
      />
    </>
  );
};
