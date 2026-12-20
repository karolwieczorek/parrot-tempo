import React, { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { ask } from "@tauri-apps/plugin-dialog";
import type { ModelCardStatus } from "@/components/onboarding";
import { ModelCard } from "@/components/onboarding";
import { useModelStore } from "@/stores/modelStore";
import { commands, type ModelInfo } from "@/bindings";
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
  const [switchingModelId, setSwitchingModelId] = useState<string | null>(null);
  const [licensePrompt, setLicensePrompt] = useState<LicensePrompt | null>(
    null,
  );
  const {
    models,
    currentModel,
    downloadingModels,
    downloadProgress,
    downloadStats,
    loading,
    downloadModel,
    cancelDownload,
    selectModel,
    deleteModel,
  } = useModelStore();

  const getModelStatus = (modelId: string): ModelCardStatus => {
    if (modelId in downloadingModels) {
      return "downloading";
    }
    if (switchingModelId === modelId) {
      return "switching";
    }
    if (modelId === currentModel) {
      return "active";
    }
    const model = models.find((m) => m.id === modelId);
    if (model?.is_downloaded) {
      return "available";
    }
    return "downloadable";
  };

  const handleModelSelect = async (modelId: string) => {
    setSwitchingModelId(modelId);
    try {
      await selectModel(modelId);
    } finally {
      setSwitchingModelId(null);
    }
  };

  const handleModelDelete = async (modelId: string) => {
    const model = models.find((m) => m.id === modelId);
    const modelName = model?.name || modelId;
    const isActive = modelId === currentModel;

    const confirmed = await ask(
      isActive
        ? t("settings.models.deleteActiveConfirm", { modelName })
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

    // Active model first
    downloaded.sort((a, b) => {
      if (a.id === currentModel) return -1;
      if (b.id === currentModel) return 1;
      return 0;
    });

    return {
      downloadedModels: downloaded,
      availableModels: available,
    };
  }, [models, downloadingModels, currentModel]);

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
      onSelect={handleModelSelect}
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
