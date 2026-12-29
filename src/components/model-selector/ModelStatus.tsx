import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { useModelStore } from "../../stores/modelStore";
import DownloadProgressDisplay from "./DownloadProgressDisplay";

interface ModelStateEvent {
  event_type: string;
  error?: string;
}

type Status =
  "ready" | "loading" | "downloading" | "error" | "unloaded" | "none";

const DOT: Record<Status, string> = {
  ready: "bg-green-400",
  loading: "bg-yellow-400 animate-pulse",
  downloading: "bg-logo-primary animate-pulse",
  error: "bg-red-400",
  unloaded: "bg-mid-gray/60",
  none: "bg-red-400",
};

/**
 * Says which voice models are loaded. Nothing is chosen here: each saved
 * language says which model reads it, and a model loads when a text needs it.
 */
const ModelStatus: React.FC = () => {
  const { t } = useTranslation();
  const { models, loadedModels, downloadProgress, downloadStats } =
    useModelStore();
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const unlisten = listen<ModelStateEvent>("model-state-changed", (event) => {
      switch (event.payload.event_type) {
        case "loading_started":
          setLoading(true);
          setError(null);
          break;
        case "loaded":
          setLoading(false);
          setError(null);
          break;
        case "loading_failed":
          setLoading(false);
          setError(event.payload.error || t("modelSelector.loadFailed"));
          break;
        case "unloaded":
          setLoading(false);
          setError(null);
          break;
      }
    });
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, [t]);

  const downloads = Object.values(downloadProgress);
  const loadedNames = loadedModels.map(
    (id) => models.find((model) => model.id === id)?.name ?? id,
  );

  let status: Status;
  let text: string;
  if (downloads.length === 1) {
    const percentage = Math.max(
      0,
      Math.min(100, Math.round(downloads[0].percentage)),
    );
    status = "downloading";
    text = t("modelSelector.downloading", { percentage });
  } else if (downloads.length > 1) {
    status = "downloading";
    text = t("modelSelector.downloadingMultiple", { count: downloads.length });
  } else if (loading) {
    status = "loading";
    text = t("modelSelector.loadingModel");
  } else if (error) {
    status = "error";
    text = error;
  } else if (loadedNames.length > 0) {
    status = "ready";
    text = loadedNames.join(", ");
  } else if (!models.some((model) => model.is_downloaded)) {
    status = "none";
    text = t("modelSelector.noModelDownloadRequired");
  } else {
    status = "unloaded";
    text = t("modelSelector.modelUnloaded");
  }

  return (
    <>
      <div
        data-testid="model-status"
        className="flex items-center gap-2"
        title={
          status === "unloaded"
            ? t("modelSelector.loadsWhenNeeded")
            : t("modelSelector.statusTitle", { status: text })
        }
      >
        <div className={`w-2 h-2 rounded-full ${DOT[status]}`} />
        <span className="max-w-56 truncate">{text}</span>
      </div>

      <DownloadProgressDisplay
        downloadProgress={downloadProgress}
        downloadStats={downloadStats}
      />
    </>
  );
};

export default ModelStatus;
