import React, { useEffect, useId, useRef } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { Button } from "../../ui/Button";

interface LicenseDialogProps {
  open: boolean;
  modelName: string;
  /** The full license text, or null while it loads. */
  text: string | null;
  /** Accepts the license and starts the download. Without it the dialog only shows the text. */
  onAccept?: () => void;
  onClose: () => void;
}

/**
 * Shows a model's license over the whole window. With `onAccept` it asks for
 * acceptance before a download; Escape, Cancel and a click outside decline.
 */
export const LicenseDialog: React.FC<LicenseDialogProps> = ({
  open,
  modelName,
  text,
  onAccept,
  onClose,
}) => {
  const { t } = useTranslation();
  const titleId = useId();
  const textId = useId();
  const dialogRef = useRef<HTMLDivElement>(null);

  // Focus starts on Cancel or Close (its autoFocus), so Enter never accepts by
  // accident, and goes back to where it was when the dialog closes.
  useEffect(() => {
    if (!open) return;
    const previous = document.activeElement as HTMLElement | null;
    return () => previous?.focus();
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        onClose();
        return;
      }
      if (event.key !== "Tab") return;
      // Keep Tab inside the dialog: the license text and the buttons.
      const stops = dialogRef.current?.querySelectorAll<HTMLElement>(
        "button:not(:disabled), [tabindex='0']",
      );
      if (!stops || stops.length === 0) return;
      const first = stops[0];
      const last = stops[stops.length - 1];
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", handleKeyDown);
    return () => document.removeEventListener("keydown", handleKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  return createPortal(
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={onAccept ? undefined : textId}
        className="flex max-h-full w-full max-w-[640px] flex-col rounded-xl border border-mid-gray/30 bg-background p-5 shadow-xl cursor-default"
      >
        <h2 id={titleId} className="text-lg font-semibold">
          {t("settings.models.license.title", { modelName })}
        </h2>
        {onAccept && (
          <p className="mt-2 text-sm text-text/90">
            {t("settings.models.license.intro", { modelName })}
          </p>
        )}
        <div
          id={textId}
          tabIndex={0}
          className="mt-3 min-h-[120px] flex-1 overflow-y-auto rounded-lg border border-mid-gray/20 bg-mid-gray/5 p-3 text-xs leading-relaxed whitespace-pre-wrap select-text cursor-text focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary"
        >
          {text ?? t("settings.models.license.loading")}
        </div>
        <div className="mt-5 flex justify-end gap-2">
          <Button
            autoFocus
            variant="secondary"
            className="focus-visible:ring-2 focus-visible:ring-logo-primary"
            onClick={onClose}
          >
            {onAccept
              ? t("settings.models.license.cancel")
              : t("settings.models.license.close")}
          </Button>
          {onAccept && (
            <Button
              variant="primary"
              className="focus-visible:ring-2 focus-visible:ring-logo-primary"
              onClick={onAccept}
              disabled={text === null}
            >
              {t("settings.models.license.accept")}
            </Button>
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
};
