import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { getKeyName, formatKeyCombination } from "../../lib/utils/keyboard";
import { ResetButton } from "../ui/ResetButton";
import { SettingContainer } from "../ui/SettingContainer";
import { Switch } from "../ui/Switch";
import { useSettings } from "../../hooks/useSettings";
import { useOsType } from "../../hooks/useOsType";
import { ShortcutChangeError } from "../../stores/settingsStore";
import { commands } from "@/bindings";
import { toast } from "sonner";

interface ShortcutInputProps {
  shortcutId: string;
  /** The shortcut is on, but Windows or another app holds its keys. */
  unavailable?: boolean;
}

/** The modifier names getKeyName produces. They go first in a shortcut. */
const MODIFIERS = ["ctrl", "shift", "alt", "option", "command", "super"];

const SLOT_BASE =
  "min-w-[7.5rem] px-2 py-1 text-sm font-semibold text-center rounded-md border";
const SLOT_IDLE =
  "cursor-pointer hover:bg-logo-primary/10 hover:border-logo-primary";

/** Modifiers first, then the other key, in the order they were pressed. */
const toShortcut = (keys: string[]): string =>
  [...keys]
    .sort((a, b) => {
      const aIsModifier = MODIFIERS.includes(a.toLowerCase());
      const bIsModifier = MODIFIERS.includes(b.toLowerCase());
      if (aIsModifier && !bIsModifier) return -1;
      if (!aIsModifier && bIsModifier) return 1;
      return 0;
    })
    .join("+");

/** Says why the backend refused to give an action the keys `keys`. */
const refusalMessage = (t: TFunction, error: unknown, keys: string): string => {
  const reason = error instanceof ShortcutChangeError ? error.reason : null;
  const shown = formatKeyCombination(keys);
  switch (reason?.kind) {
    case "used_by_action":
      return t("settings.shortcuts.errors.usedByAction", {
        keys: shown,
        action: t(
          `settings.shortcuts.actions.${reason.action}.name`,
          reason.action,
        ),
      });
    case "unavailable":
      return t("settings.shortcuts.errors.unavailable", { keys: shown });
    case "invalid":
      return t("settings.shortcuts.errors.invalid", { keys: shown });
    default:
      return t("settings.shortcuts.errors.failed");
  }
};

/**
 * One action's row on the Shortcuts page: its keys (click to record new
 * ones), a reset button and the switch that turns the shortcut on or off.
 */
export const ShortcutInput: React.FC<ShortcutInputProps> = ({
  shortcutId,
  unavailable = false,
}) => {
  const { t } = useTranslation();
  const {
    getSetting,
    updateBinding,
    setBindingEnabled,
    resetBinding,
    isUpdating,
    isLoading,
  } = useSettings();
  const [isRecording, setIsRecording] = useState(false);
  // The keys pressed since recording began, for the slot to show.
  const [recordedKeys, setRecordedKeys] = useState<string[]>([]);
  const slotRef = useRef<HTMLButtonElement>(null);
  const osType = useOsType();

  useEffect(() => {
    // Only listen while recording
    if (!isRecording) return;

    // Kept outside React state, so a key that follows at once sees them.
    let pressed: string[] = [];
    const recorded: string[] = [];
    // Set once recording ends or its keys are being saved: nothing counts
    // after that.
    let done = false;

    // Ends recording and gives every shortcut its keys back.
    const finish = async () => {
      done = true;
      setIsRecording(false);
      setRecordedKeys([]);
      await commands.resumeShortcuts().catch(console.error);
    };

    const handleKeyDown = (e: KeyboardEvent) => {
      if (done) return;
      const plainEscape =
        e.key === "Escape" &&
        !e.ctrlKey &&
        !e.shiftKey &&
        !e.altKey &&
        !e.metaKey;
      if (plainEscape && pressed.length === 0) {
        void finish();
        return;
      }
      e.preventDefault();
      if (e.repeat) return;

      const key = getKeyName(e, osType);
      if (!pressed.includes(key)) pressed.push(key);
      if (!recorded.includes(key)) {
        recorded.push(key);
        setRecordedKeys([...recorded]);
      }
    };

    const handleKeyUp = async (e: KeyboardEvent) => {
      if (done) return;
      e.preventDefault();

      const key = getKeyName(e, osType);
      pressed = pressed.filter((k) => k !== key);
      // Once every key is released, the keys pressed since recording began
      // are the shortcut.
      if (pressed.length > 0 || recorded.length === 0) return;

      done = true;
      const newShortcut = toShortcut(recorded);
      try {
        // A refused change saves nothing, so the old keys stay.
        await updateBinding(shortcutId, newShortcut);
      } catch (error) {
        console.error(`Shortcut '${shortcutId}' not changed:`, error);
        toast.error(refusalMessage(t, error, newShortcut));
      } finally {
        await finish();
      }
    };

    // Clicking elsewhere, or leaving the window, cancels recording.
    const handleClickOutside = (e: MouseEvent) => {
      if (done) return;
      const element = slotRef.current;
      if (element && !element.contains(e.target as Node)) {
        void finish();
      }
    };
    const handleBlur = () => {
      if (!done) void finish();
    };

    window.addEventListener("keydown", handleKeyDown);
    window.addEventListener("keyup", handleKeyUp);
    window.addEventListener("click", handleClickOutside);
    window.addEventListener("blur", handleBlur);

    return () => {
      done = true;
      window.removeEventListener("keydown", handleKeyDown);
      window.removeEventListener("keyup", handleKeyUp);
      window.removeEventListener("click", handleClickOutside);
      window.removeEventListener("blur", handleBlur);
    };
  }, [isRecording, shortcutId, updateBinding, osType, t]);

  // Settings loading always adds missing default bindings, so `binding` only
  // stays undefined until settings have loaded.
  const binding = (getSetting("bindings") || {})[shortcutId];
  if (isLoading || !binding) return null;

  const startRecording = async () => {
    if (isRecording) return;
    // Every shortcut lets go of its keys, so the window sees them all and no
    // action fires while they are recorded.
    await commands.suspendShortcuts().catch(console.error);
    setRecordedKeys([]);
    setIsRecording(true);
  };

  const name = t(`settings.shortcuts.actions.${shortcutId}.name`, binding.name);
  const subtitle = t(`settings.shortcuts.actions.${shortcutId}.subtitle`, "");
  const hasKeys = binding.current_binding.trim() !== "";
  const isOn = hasKeys && binding.enabled !== false;
  const busy = isUpdating(`binding_${shortcutId}`);
  // Only a shortcut that is on can fail to work.
  const isTaken = unavailable && isOn;

  const handleToggle = async (enabled: boolean) => {
    try {
      await setBindingEnabled(shortcutId, enabled);
    } catch (error) {
      console.error(`Shortcut '${shortcutId}' not switched:`, error);
      toast.error(refusalMessage(t, error, binding.current_binding));
    }
  };

  const handleReset = async () => {
    try {
      await resetBinding(shortcutId);
    } catch (error) {
      console.error(`Shortcut '${shortcutId}' not reset:`, error);
      toast.error(refusalMessage(t, error, binding.default_binding));
    }
  };

  let slotLabel: string;
  let slotClass: string;
  if (isRecording) {
    slotLabel =
      recordedKeys.length === 0
        ? t("settings.shortcuts.pressKeys")
        : formatKeyCombination(recordedKeys.join("+"));
    slotClass = "border-logo-primary bg-logo-primary/30";
  } else if (!hasKeys) {
    slotLabel = t("settings.shortcuts.notSet");
    slotClass = `border-dashed border-mid-gray/60 text-text/45 ${SLOT_IDLE}`;
  } else if (!isOn) {
    slotLabel = formatKeyCombination(binding.current_binding);
    slotClass = `bg-mid-gray/5 border-mid-gray/40 text-text/45 ${SLOT_IDLE}`;
  } else if (isTaken) {
    slotLabel = formatKeyCombination(binding.current_binding);
    slotClass = `bg-amber-500/10 border-amber-500 ${SLOT_IDLE}`;
  } else {
    slotLabel = formatKeyCombination(binding.current_binding);
    slotClass = `bg-mid-gray/10 border-mid-gray/80 ${SLOT_IDLE}`;
  }

  return (
    <SettingContainer
      title={name}
      description={t(
        `settings.shortcuts.actions.${shortcutId}.description`,
        binding.description,
      )}
      subtitle={
        isTaken ? (
          <span
            role="status"
            data-testid="shortcut-taken"
            className="text-amber-600 dark:text-amber-400"
          >
            {t("settings.shortcuts.taken")}
          </span>
        ) : (
          subtitle || undefined
        )
      }
    >
      <div
        className="flex items-center gap-2 min-h-7"
        data-testid={`shortcut-row-${shortcutId}`}
        data-state={
          !hasKeys ? "unset" : isTaken ? "taken" : isOn ? "on" : "off"
        }
      >
        <button
          ref={slotRef}
          type="button"
          data-testid="shortcut-keys"
          aria-label={t("settings.shortcuts.change", { action: name })}
          className={`${SLOT_BASE} ${slotClass}`}
          onClick={startRecording}
        >
          {slotLabel}
        </button>
        <ResetButton
          onClick={handleReset}
          disabled={
            busy ||
            isRecording ||
            binding.current_binding === binding.default_binding
          }
        />
        <span
          className="inline-flex"
          title={hasKeys ? undefined : t("settings.shortcuts.needsKeys")}
        >
          <Switch
            checked={isOn}
            onChange={handleToggle}
            disabled={busy || isRecording || !hasKeys}
            ariaLabel={t("settings.shortcuts.switch", { action: name })}
          />
        </span>
      </div>
    </SettingContainer>
  );
};
