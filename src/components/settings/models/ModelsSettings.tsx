import React, { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { ask } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import type { ModelCardStatus } from "@/components/onboarding";
import { ModelCard } from "@/components/onboarding";
import { useModelStore } from "@/stores/modelStore";
import {
  commands,
  type LanguagesView,
  type ModelInfo,
  type SavedLanguageView,
} from "@/bindings";
import { LicenseDialog } from "./LicenseDialog";

/** The license dialog: asking before a download, or only showing the text. */
interface LicensePrompt {
  modelId: string;
  mode: "accept" | "view";
  /** null while the text loads. */
  text: string | null;
}

export const ModelsSettings: React.FC = () => {
  const { t } = useTranslation();
  // The saved languages: each says which engine, so which model, reads it.
  const [saved, setSaved] = useState<SavedLanguageView[]>([]);
  const [licensePrompt, setLicensePrompt] = useState<LicensePrompt | null>(
    null,
  );
  const {
    models,
    loadedModels,
    downloadingModels,
    downloadProgress,
    downloadStats,
    loading,
    downloadModel,
    cancelDownload,
    deleteModel,
  } = useModelStore();

  // The saved languages change on the Languages page, in the tray menu and
  // when a model is downloaded or deleted; each change arrives as an event.
  useEffect(() => {
    let stopped = false;
    let heardEvent = false;
    const unlisten = listen<LanguagesView>("languages-changed", (event) => {
      heardEvent = true;
      if (!stopped) setSaved(event.payload.saved);
    });
    commands
      .getLanguages()
      .then((view) => {
        if (!stopped && !heardEvent) setSaved(view.saved);
      })
      .catch(console.error);
    return () => {
      stopped = true;
      void unlisten.then((stop) => stop());
    };
  }, []);

  /** The names of the saved languages `model` reads. */
  const readBy = (model: ModelInfo): string[] =>
    saved
      .filter((row) => row.engine_installed && row.engine === model.engine_type)
      .map((row) => t(`settings.languages.names.${row.code}`, row.name));

  const getModelStatus = (modelId: string): ModelCardStatus => {
    if (modelId in downloadingModels) {
      return "downloading";
    }
    const model = models.find((m) => m.id === modelId);
    if (model?.is_downloaded) {
      return "installed";
    }
    return "downloadable";
  };

  const handleModelDelete = async (modelId: string) => {
    const model = models.find((m) => m.id === modelId);
    const modelName = model?.name || modelId;
    const reads = model ? readBy(model) : [];

    const confirmed = await ask(
      reads.length > 0
        ? t("settings.models.deleteReadingConfirm", {
            modelName,
            languages: reads.join(", "),
          })
        : t("settings.models.deleteConfirm", { modelName }),
      {
        title: t("settings.models.deleteTitle"),
        kind: "warning",
      },
    );

    if (confirmed) {
      try {
        await deleteModel(modelId);
      } catch (err) {
        console.error(`Failed to delete model ${modelId}:`, err);
      }
    }
  };

  const openLicense = async (modelId: string, mode: LicensePrompt["mode"]) => {
    setLicensePrompt({ modelId, mode, text: null });
    try {
      const result = await commands.getModelLicense(modelId);
      if (result.status === "ok" && result.data !== null) {
        const text = result.data;
        setLicensePrompt((current) =>
          current?.modelId === modelId ? { ...current, text } : current,
        );
        return;
      }
      console.error(`No license text for ${modelId}`);
    } catch (err) {
      console.error(`Failed to load the license of ${modelId}:`, err);
    }
    // Without the text there is nothing to accept or to show.
    setLicensePrompt((current) =>
      current?.modelId === modelId ? null : current,
    );
  };

  // A first download of a model with a license goes through the license
  // dialog. Once its LICENSE is on disk, a resume or repair downloads directly.
  const handleModelDownload = (modelId: string) => {
    const model = models.find((m) => m.id === modelId);
    if (model?.requires_license_acceptance && !model.license_installed) {
      void openLicense(modelId, "accept");
      return;
    }
    void downloadModel(modelId);
  };

  const handleLicenseAccept = () => {
    if (!licensePrompt || licensePrompt.text === null) return;
    const { modelId } = licensePrompt;
    setLicensePrompt(null);
    void downloadModel(modelId, true);
  };

  const handleModelCancel = async (modelId: string) => {
    try {
      await cancelDownload(modelId);
    } catch (err) {
      console.error(`Failed to cancel download for ${modelId}:`, err);
    }
  };

  // Split models into downloaded and available sections
  const { downloadedModels, availableModels } = useMemo(() => {
    const downloaded: ModelInfo[] = [];
    const available: ModelInfo[] = [];

    for (const model of models) {
      if (model.is_downloaded || model.id in downloadingModels) {
        downloaded.push(model);
      } else {
        available.push(model);
      }
    }

    // The catalog comes in no order: the recommended model first, then by
    // name.
    const byName = (a: ModelInfo, b: ModelInfo) =>
      Number(b.is_recommended) - Number(a.is_recommended) ||
      a.name.localeCompare(b.name);
    downloaded.sort(byName);
    available.sort(byName);

    return {
      downloadedModels: downloaded,
      availableModels: available,
    };
  }, [models, downloadingModels]);

  if (loading) {
    return (
      <div className="max-w-3xl w-full mx-auto">
        <div className="flex items-center justify-center py-16">
          <div className="w-8 h-8 border-2 border-logo-primary border-t-transparent rounded-full animate-spin" />
        </div>
      </div>
    );
  }

  const renderCard = (model: ModelInfo) => (
    <ModelCard
      key={model.id}
      model={model}
      status={getModelStatus(model.id)}
      loaded={loadedModels.includes(model.id)}
      reads={readBy(model)}
      onDownload={handleModelDownload}
      onViewLicense={(modelId) => void openLicense(modelId, "view")}
      onDelete={handleModelDelete}
      onCancel={handleModelCancel}
      downloadProgress={downloadProgress[model.id]?.percentage}
      downloadSpeed={downloadStats[model.id]?.speed}
      showRecommended={false}
    />
  );

  return (
    <div className="max-w-3xl w-full mx-auto space-y-4">
      <div className="mb-4">
        <h1 className="text-xl font-semibold mb-2">
          {t("settings.models.title")}
        </h1>
        <p className="text-sm text-text/60">
          {t("settings.models.description")}
        </p>
      </div>
      <div className="space-y-6">
        {downloadedModels.length > 0 && (
          <div className="space-y-3">
            <h2 className="text-sm font-medium text-text/60">
              {t("settings.models.yourModels")}
            </h2>
            {downloadedModels.map(renderCard)}
          </div>
        )}

        {availableModels.length > 0 && (
          <div className="space-y-3">
            <h2 className="text-sm font-medium text-text/60">
              {t("settings.models.availableModels")}
            </h2>
            {availableModels.map(renderCard)}
          </div>
        )}
      </div>
      <LicenseDialog
        open={licensePrompt !== null}
        modelName={
          models.find((m) => m.id === licensePrompt?.modelId)?.name ?? ""
        }
        text={licensePrompt?.text ?? null}
        onAccept={
          licensePrompt?.mode === "accept" ? handleLicenseAccept : undefined
        }
        onClose={() => setLicensePrompt(null)}
      />
    </div>
  );
};
