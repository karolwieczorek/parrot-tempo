import React from "react";
import { useTranslation } from "react-i18next";
import { Check, Download, Globe, ScrollText, Trash2 } from "lucide-react";
import type { ModelInfo } from "@/bindings";
import { formatModelSize } from "../../lib/utils/format";
import { languageName } from "../../lib/utils/languageName";
import Badge from "../ui/Badge";
import { Button } from "../ui/Button";

export type ModelCardStatus = "downloadable" | "downloading" | "installed";

interface ModelCardProps {
  model: ModelInfo;
  variant?: "default" | "featured";
  status?: ModelCardStatus;
  disabled?: boolean;
  /** The model is in memory. */
  loaded?: boolean;
  /**
   * The names of the saved languages the model reads, on an installed model.
   * Empty: it reads none of them.
   */
  reads?: string[];
  onDownload?: (modelId: string) => void;
  onDelete?: (modelId: string) => void;
  onCancel?: (modelId: string) => void;
  /** Shows "View license" on an installed model that came with a license. */
  onViewLicense?: (modelId: string) => void;
  downloadProgress?: number;
  downloadSpeed?: number; // MB/s
  showRecommended?: boolean;
}

const ModelCard: React.FC<ModelCardProps> = ({
  model,
  variant = "default",
  status = "downloadable",
  disabled = false,
  loaded = false,
  reads,
  onDownload,
  onDelete,
  onCancel,
  onViewLicense,
  downloadProgress,
  downloadSpeed,
  showRecommended = true,
}) => {
  const { t, i18n } = useTranslation();
  const isFeatured = variant === "featured";

  const languageText =
    model.supported_languages.length === 1
      ? t("modelSelector.capabilities.languageOnly", {
          language: languageName(model.supported_languages[0], i18n.language),
        })
      : t("modelSelector.capabilities.multiLanguage");
  // Only a download starts from the card: nothing is selected, since each
  // saved language says which model reads it.
  const isClickable = status === "downloadable" && !!onDownload;

  const baseClasses =
    "flex flex-col rounded-xl px-4 py-3 gap-2 text-left transition-all duration-200";

  const getVariantClasses = () => {
    if (isFeatured) {
      return "border-2 border-logo-primary/25 bg-logo-primary/5";
    }
    return "border-2 border-mid-gray/20";
  };

  const getInteractiveClasses = () => {
    if (!isClickable) return "";
    if (disabled) return "opacity-50 cursor-not-allowed";
    return "cursor-pointer hover:border-logo-primary/50 hover:bg-logo-primary/5 hover:shadow-lg hover:scale-[1.01] active:scale-[0.99] group";
  };

  const handleClick = () => {
    if (!isClickable || disabled) return;
    onDownload?.(model.id);
  };

  const isInstalled = status === "installed";
  const showViewLicense =
    isInstalled && model.requires_license_acceptance && !!onViewLicense;
  const showDelete = isInstalled && !!onDelete;

  const handleViewLicense = (e: React.MouseEvent) => {
    e.stopPropagation();
    onViewLicense?.(model.id);
  };

  const handleDelete = (e: React.MouseEvent) => {
    e.stopPropagation();
    onDelete?.(model.id);
  };

  return (
    <div
      onClick={handleClick}
      onKeyDown={(e) => {
        if (e.key === "Enter" && isClickable) handleClick();
      }}
      role={isClickable ? "button" : undefined}
      tabIndex={isClickable ? 0 : undefined}
      className={[baseClasses, getVariantClasses(), getInteractiveClasses()]
        .filter(Boolean)
        .join(" ")}
    >
      {/* Top section: name/description + score bars */}
      <div className="flex justify-between items-center w-full">
        <div className="flex flex-col items-start flex-1 min-w-0">
          <div className="flex items-center gap-3 flex-wrap">
            <h3
              className={`text-base font-semibold text-text ${isClickable ? "group-hover:text-logo-primary" : ""} transition-colors`}
            >
              {model.name}
            </h3>
            {showRecommended && model.is_recommended && (
              <Badge variant="primary">{t("onboarding.recommended")}</Badge>
            )}
            {isInstalled && loaded && (
              <span
                data-testid="model-loaded"
                title={t("modelSelector.loadedTitle")}
              >
                <Badge variant="secondary">
                  <Check className="w-3 h-3 mr-1" />
                  {t("modelSelector.loaded")}
                </Badge>
              </span>
            )}
          </div>
          <p className="text-text/60 text-sm leading-relaxed">
            {model.description}
          </p>
          {isInstalled && reads && (
            <p
              data-testid="model-reads"
              className="mt-1 text-[13px] leading-snug text-text/70"
            >
              {reads.length > 0
                ? t("settings.models.reads", { languages: reads.join(", ") })
                : t("settings.models.readsNone")}
            </p>
          )}
        </div>
        {(model.accuracy_score > 0 || model.speed_score > 0) && (
          <div className="hidden sm:grid grid-cols-[auto_4rem] items-center gap-x-2 gap-y-1 ml-4 shrink-0">
            <p className="text-xs text-text/60 text-right whitespace-nowrap">
              {t("onboarding.modelCard.accuracy")}
            </p>
            <div className="h-1.5 bg-mid-gray/20 rounded-full overflow-hidden">
              <div
                className="h-full bg-logo-primary rounded-full"
                style={{ width: `${model.accuracy_score * 100}%` }}
              />
            </div>
            <p className="text-xs text-text/60 text-right whitespace-nowrap">
              {t("onboarding.modelCard.speed")}
            </p>
            <div className="h-1.5 bg-mid-gray/20 rounded-full overflow-hidden">
              <div
                className="h-full bg-logo-primary rounded-full"
                style={{ width: `${model.speed_score * 100}%` }}
              />
            </div>
          </div>
        )}
      </div>

      <hr className="w-full border-mid-gray/20" />

      {/* Bottom row: tags + action buttons (full width) */}
      <div className="flex items-center gap-3 w-full -mb-0.5 mt-0.5 h-5">
        {model.supported_languages.length > 0 && (
          <div
            className="flex items-center gap-1 text-xs text-text/50"
            title={
              model.supported_languages.length === 1
                ? t("modelSelector.capabilities.singleLanguage")
                : t("modelSelector.capabilities.languageSelection")
            }
          >
            <Globe className="w-3.5 h-3.5" />
            <span>{languageText}</span>
          </div>
        )}
        {status === "downloadable" && (
          <span className="flex items-center gap-1.5 ml-auto text-xs text-text/50">
            <Download className="w-3.5 h-3.5" />
            <span>{formatModelSize(Number(model.size_mb))}</span>
          </span>
        )}
        {(showViewLicense || showDelete) && (
          <div className="flex items-center gap-1 ml-auto">
            {showViewLicense && (
              <Button
                variant="ghost"
                size="sm"
                onClick={handleViewLicense}
                onKeyDown={(e) => e.stopPropagation()}
                className="flex items-center gap-1.5 text-text/60 hover:text-text"
              >
                <ScrollText className="w-3.5 h-3.5" />
                <span>{t("settings.models.license.view")}</span>
              </Button>
            )}
            {showDelete && (
              <Button
                variant="ghost"
                size="sm"
                onClick={handleDelete}
                title={t("modelSelector.deleteModel", {
                  modelName: model.name,
                })}
                className="flex items-center gap-1.5 text-logo-primary/85 hover:text-logo-primary hover:bg-logo-primary/10"
              >
                <Trash2 className="w-3.5 h-3.5" />
                <span>{t("common.delete")}</span>
              </Button>
            )}
          </div>
        )}
      </div>

      {/* Download progress */}
      {status === "downloading" && downloadProgress !== undefined && (
        <div className="w-full mt-3">
          <div className="w-full h-1.5 bg-mid-gray/20 rounded-full overflow-hidden">
            <div
              className="h-full bg-logo-primary rounded-full transition-all duration-300"
              style={{ width: `${downloadProgress}%` }}
            />
          </div>
          <div className="flex items-center justify-between text-xs mt-1">
            <span className="text-text/50">
              {t("modelSelector.downloading", {
                percentage: Math.round(downloadProgress),
              })}
            </span>
            <div className="flex items-center gap-2">
              {downloadSpeed !== undefined && downloadSpeed > 0 && (
                <span className="tabular-nums text-text/50">
                  {t("modelSelector.downloadSpeed", {
                    speed: downloadSpeed.toFixed(1),
                  })}
                </span>
              )}
              {onCancel && (
                <Button
                  variant="danger-ghost"
                  size="sm"
                  onClick={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    onCancel(model.id);
                  }}
                  aria-label={t("modelSelector.cancelDownload")}
                >
                  {t("modelSelector.cancel")}
                </Button>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
};

export default ModelCard;
