import React, { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { listen } from "@tauri-apps/api/event";
import { GripVertical, X } from "lucide-react";
import { toast } from "sonner";
import {
  commands,
  type EngineType,
  type LanguagesView,
  type Result,
  type SavedLanguageView,
} from "@/bindings";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ToggleSwitch } from "../../ui/ToggleSwitch";
import { languageName } from "../../../lib/utils/languageName";

/**
 * "af_heart" -> "Heart": Kokoro voice ids are `<language><gender>_<name>`.
 * Supertonic's are a gender and a number: "F1" -> "Female 1".
 */
const voiceLabel = (t: TFunction, voice: string): string => {
  const numbered = /^([FM])(\d+)$/.exec(voice);
  if (numbered) {
    const key = numbered[1] === "F" ? "female" : "male";
    return t(`settings.languages.voices.${key}`, { number: numbered[2] });
  }
  const name = voice.slice(voice.indexOf("_") + 1);
  return name.charAt(0).toUpperCase() + name.slice(1);
};

/** An engine's name: "Supertonic 3". */
const engineName = (t: TFunction, engine: EngineType): string =>
  t(`settings.languages.engines.${engine}`, engine);

/** A language's name: "system" is "Use System Language". */
const nameOf = (t: TFunction, code: string, name: string): string =>
  t(`settings.languages.names.${code}`, name);

const BADGE = "px-1.5 rounded-full border text-[11px] font-semibold leading-4";

/**
 * What the page shows, from the backend. A change made in the tray menu
 * arrives as an event, and the model says which voices it has once it has
 * loaded.
 */
const useLanguages = () => {
  const { t } = useTranslation();
  const [view, setView] = useState<LanguagesView | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(
    () => commands.getLanguages().then(setView).catch(console.error),
    [],
  );

  useEffect(() => {
    let stopped = false;
    // An event that arrives first is newer than the answer to the question.
    let heardEvent = false;
    const unlisten = Promise.all([
      listen<LanguagesView>("languages-changed", (event) => {
        heardEvent = true;
        if (!stopped) setView(event.payload);
      }),
      listen("model-state-changed", () => {
        if (!stopped) void load();
      }),
    ]);
    commands
      .getLanguages()
      .then((loaded) => {
        if (!stopped && !heardEvent) setView(loaded);
      })
      .catch(console.error);

    return () => {
      stopped = true;
      void unlisten.then((stops) => stops.forEach((stop) => stop()));
    };
  }, [load]);

  /** Runs a change. A refused one says so and shows what is saved. */
  const change = useCallback(
    async (run: () => Promise<Result<LanguagesView, string>>) => {
      setBusy(true);
      try {
        const result = await run();
        if (result.status === "error") throw new Error(result.error);
        setView(result.data);
      } catch (error) {
        console.error("Languages not changed:", error);
        toast.error(t("settings.languages.errors.failed"));
        await load();
      } finally {
        setBusy(false);
      }
    },
    [load, t],
  );

  return { view, busy, change };
};

interface LanguageRowProps {
  row: SavedLanguageView;
  systemLocale: string;
  /** More than one engine is installed, so each row says which reads it. */
  showEngine: boolean;
  isDefault: boolean;
  inUse: boolean;
  canRemove: boolean;
  canMove: boolean;
  busy: boolean;
  dragging: boolean;
  rowRef: (element: HTMLDivElement | null) => void;
  onGrab: (event: React.PointerEvent<HTMLButtonElement>) => void;
  onStep: (delta: -1 | 1) => void;
  onEngine: (engine: EngineType) => void;
  onVoice: (voice: string) => void;
  onRemove: () => void;
}

/**
 * One saved language: its handle, name and code, the engine that reads it
 * where there is a choice, its voice and its remove button.
 */
const LanguageRow: React.FC<LanguageRowProps> = ({
  row,
  systemLocale,
  showEngine,
  isDefault,
  inUse,
  canRemove,
  canMove,
  busy,
  dragging,
  rowRef,
  onGrab,
  onStep,
  onEngine,
  onVoice,
  onRemove,
}) => {
  const { t, i18n } = useTranslation();
  const name = nameOf(t, row.code, row.name);
  const engine = engineName(t, row.engine);
  // The engine is chosen where more than one installed engine reads the
  // language, and named where the others are read by another.
  const chooseEngine = row.engine_installed && row.engines.length > 1;

  // Under the name: the code, or why the system's language reads in another.
  let tag: string = row.tag;
  if (row.fallback) {
    const fallback = row.fallback;
    tag = systemLocale
      ? t("settings.languages.systemFallback", {
          locale: systemLocale,
          language: languageName(systemLocale.split("-")[0], i18n.language),
          fallback,
        })
      : t("settings.languages.systemUnknown", { fallback });
  }
  if (showEngine && row.engine_installed && !chooseEngine) {
    tag = `${tag} · ${engine}`;
  }

  return (
    <div
      ref={rowRef}
      data-testid={`language-row-${row.code}`}
      className={`flex items-center gap-2 ps-2 pe-3 py-2 transition-colors ${
        dragging ? "bg-logo-primary/15" : ""
      }`}
    >
      <button
        type="button"
        data-testid="language-handle"
        aria-label={t("settings.languages.move", { language: name })}
        title={t("settings.languages.moveTitle")}
        disabled={!canMove}
        className={`shrink-0 p-1 rounded-md text-mid-gray touch-none ${
          canMove
            ? "cursor-grab active:cursor-grabbing hover:text-text hover:bg-mid-gray/10"
            : "opacity-40"
        }`}
        onPointerDown={onGrab}
        onKeyDown={(event) => {
          if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
          event.preventDefault();
          onStep(event.key === "ArrowUp" ? -1 : 1);
        }}
      >
        <GripVertical className="w-4 h-4" />
      </button>
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
          <h3 className="text-sm font-medium">{name}</h3>
          {isDefault && (
            <span
              data-testid="language-default"
              title={t("settings.languages.defaultTitle")}
              className={`${BADGE} border-background-ui text-green-700 dark:text-logo-primary`}
            >
              {t("settings.languages.default")}
            </span>
          )}
          {inUse && (
            <span
              data-testid="language-in-use"
              title={t("settings.languages.inUseTitle")}
              className={`${BADGE} border-mid-gray/60 text-text/70`}
            >
              {t("settings.languages.inUse")}
            </span>
          )}
        </div>
        <p
          data-testid="language-tag"
          className="mt-0.5 text-[13px] leading-snug text-mid-gray"
        >
          {tag}
        </p>
        {!row.engine_installed && (
          <p
            data-testid="language-engine-missing"
            role="status"
            className="mt-0.5 text-[13px] leading-snug text-red-600 dark:text-red-400"
          >
            {t("settings.languages.engineMissing", { engine })}
          </p>
        )}
      </div>
      {chooseEngine && (
        <div data-testid="language-engine" className="shrink-0">
          <Dropdown
            options={row.engines.map((option) => ({
              value: option,
              label: engineName(t, option),
            }))}
            selectedValue={row.engine}
            onSelect={(value) => {
              const chosen = row.engines.find((option) => option === value);
              if (chosen) onEngine(chosen);
            }}
            disabled={busy}
            placeholder={engine}
            buttonClassName="w-[8rem]"
            ariaLabel={t("settings.languages.engineFor", { language: name })}
          />
        </div>
      )}
      <span className="shrink-0 text-[13px] text-mid-gray">
        {t("settings.languages.voice")}
      </span>
      <div data-testid="language-voice" className="shrink-0">
        <Dropdown
          options={row.voices.map((voice) => ({
            value: voice,
            label: voiceLabel(t, voice),
          }))}
          selectedValue={row.voice}
          onSelect={onVoice}
          disabled={busy || !row.engine_installed}
          placeholder={voiceLabel(t, row.voice)}
          buttonClassName="w-[8.5rem]"
          ariaLabel={t("settings.languages.voiceFor", { language: name })}
        />
      </div>
      <button
        type="button"
        data-testid="language-remove"
        aria-label={t("settings.languages.remove", { language: name })}
        title={
          canRemove
            ? t("settings.languages.remove", { language: name })
            : t("settings.languages.removeLast")
        }
        disabled={!canRemove || busy}
        className={`shrink-0 p-1 rounded-md border border-transparent transition-colors ${
          canRemove
            ? "text-text/70 cursor-pointer hover:text-red-400 hover:bg-red-500/10"
            : "text-text/25 cursor-not-allowed"
        }`}
        onClick={onRemove}
      >
        <X className="w-4 h-4" />
      </button>
    </div>
  );
};

export const LanguagesSettings: React.FC = () => {
  const { t } = useTranslation();
  const { view, busy, change } = useLanguages();
  // While a row is dragged: the order it shows, and the row.
  const [dragOrder, setDragOrder] = useState<string[] | null>(null);
  const [dragged, setDragged] = useState<string | null>(null);
  const [toAdd, setToAdd] = useState<string | null>(null);
  const rows = useRef(new Map<string, HTMLDivElement>());
  // Ends a drag that is under way.
  const endDrag = useRef<(() => void) | null>(null);
  // The row whose handle gets the focus back once it has moved.
  const refocus = useRef<string | null>(null);

  useEffect(() => () => endDrag.current?.(), []);

  useEffect(() => {
    if (!refocus.current) return;
    rows.current
      .get(refocus.current)
      ?.querySelector<HTMLElement>('[data-testid="language-handle"]')
      ?.focus();
    refocus.current = null;
  }, [view]);

  if (!view) return null;

  const savedCodes = view.saved.map((row) => row.code);
  const shown = dragOrder
    ? dragOrder
        .map((code) => view.saved.find((row) => row.code === code))
        .filter((row): row is SavedLanguageView => row !== undefined)
    : view.saved;
  // The handles stay enabled while a change is saved, so the one that has
  // the keyboard focus keeps it.
  const canMove = view.saved.length > 1;

  /** Saves a new order, and keeps showing it until it is saved. */
  const reorder = async (codes: string[]) => {
    if (codes.join() !== savedCodes.join()) {
      setDragOrder(codes);
      await change(() => commands.reorderLanguages(codes));
    }
    setDragOrder(null);
  };

  const grab =
    (code: string) => (event: React.PointerEvent<HTMLButtonElement>) => {
      if (event.button !== 0 || !canMove || busy) return;
      event.preventDefault();
      let order = savedCodes;
      setDragged(code);
      setDragOrder(order);

      // The dragged row takes the place of the row the pointer is on, once
      // it is past that row's middle: rows of unequal height don't swap back.
      const move = (pointer: PointerEvent) => {
        const from = order.indexOf(code);
        const to = order.findIndex((other, index) => {
          const box = rows.current.get(other)?.getBoundingClientRect();
          if (!box || index === from) return false;
          const middle = box.top + box.height / 2;
          return index > from
            ? pointer.clientY > middle && pointer.clientY < box.bottom
            : pointer.clientY < middle && pointer.clientY >= box.top;
        });
        if (to === -1) return;
        const next = order.filter((other) => other !== code);
        next.splice(to, 0, code);
        order = next;
        setDragOrder(next);
      };
      const stop = () => {
        window.removeEventListener("pointermove", move);
        window.removeEventListener("pointerup", drop);
        window.removeEventListener("pointercancel", cancel);
        endDrag.current = null;
        setDragged(null);
      };
      const drop = () => {
        stop();
        void reorder(order);
      };
      const cancel = () => {
        stop();
        setDragOrder(null);
      };
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", drop);
      window.addEventListener("pointercancel", cancel);
      endDrag.current = cancel;
    };

  /** Moves a row one place up or down, for the arrow keys. */
  const step = (code: string) => (delta: -1 | 1) => {
    const from = savedCodes.indexOf(code);
    const to = from + delta;
    if (!canMove || busy || to < 0 || to >= savedCodes.length) return;
    const next = savedCodes.filter((other) => other !== code);
    next.splice(to, 0, code);
    refocus.current = code;
    void reorder(next);
  };

  const addable = view.addable.map((option) => ({
    value: option.code,
    label: nameOf(t, option.code, option.name),
  }));
  const selectedToAdd = addable.some((option) => option.value === toAdd)
    ? toAdd
    : (addable[0]?.value ?? null);

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup title={t("settings.languages.language")}>
        <ToggleSwitch
          checked={view.auto_detect}
          onChange={(enabled) =>
            change(() => commands.setAutoDetectLanguage(enabled))
          }
          disabled={busy}
          label={t("settings.languages.autoDetect.label")}
          subtitle={t("settings.languages.autoDetect.subtitle")}
          description={t("settings.languages.autoDetect.description")}
          tooltipPosition="bottom"
        />
      </SettingsGroup>
      <div className="space-y-3">
        <SettingsGroup
          title={t("settings.languages.saved.title")}
          hint={t("settings.languages.saved.hint")}
        >
          {shown.map((row, index) => (
            <LanguageRow
              key={row.code}
              row={row}
              systemLocale={view.system_locale}
              showEngine={view.installed.length > 1}
              isDefault={index === 0}
              inUse={!view.auto_detect && row.code === view.in_use}
              canRemove={view.saved.length > 1}
              canMove={canMove}
              busy={busy}
              dragging={dragged === row.code}
              rowRef={(element) => {
                if (element) rows.current.set(row.code, element);
                else rows.current.delete(row.code);
              }}
              onGrab={grab(row.code)}
              onStep={step(row.code)}
              onEngine={(engine) => {
                if (engine === row.engine) return;
                void change(() => commands.setLanguageEngine(row.code, engine));
              }}
              onVoice={(voice) => {
                if (voice === row.voice) return;
                void change(() => commands.setLanguageVoice(row.code, voice));
              }}
              onRemove={() => change(() => commands.removeLanguage(row.code))}
            />
          ))}
          <div className="flex items-center gap-2 px-4 py-2">
            <div data-testid="language-to-add">
              <Dropdown
                options={addable}
                selectedValue={selectedToAdd}
                onSelect={setToAdd}
                disabled={busy || addable.length === 0}
                placeholder={t("settings.languages.allAdded")}
                buttonClassName="w-[12.5rem]"
                ariaLabel={t("settings.languages.addLabel")}
              />
            </div>
            <Button
              variant="secondary"
              disabled={busy || !selectedToAdd}
              onClick={() => {
                if (!selectedToAdd) return;
                void change(() => commands.addLanguage(selectedToAdd));
              }}
            >
              {t("settings.languages.add")}
            </Button>
          </div>
        </SettingsGroup>
        <p
          data-testid="languages-note"
          className="px-4 text-[13px] leading-snug text-mid-gray"
        >
          {view.system_locale
            ? t("settings.languages.note", { locale: view.system_locale })
            : t("settings.languages.noteUnknown")}
          {!view.installed.includes("Supertonic") &&
            ` ${t("settings.languages.noteSupertonic")}`}
        </p>
      </div>
    </div>
  );
};
