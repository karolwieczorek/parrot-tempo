use crate::settings::{get_settings, write_settings};
use anyhow::Result;
use futures_util::StreamExt;
use log::{debug, info, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub enum EngineType {
    Kokoro,
    Supertonic,
}

/// The license file a model that needs license acceptance ships with. It is
/// the model's first component, so it lands before any weights do.
pub const LICENSE_FILENAME: &str = "LICENSE";

/// Supertonic 3's license (BigScience OpenRAIL-M), byte for byte the `LICENSE`
/// file of the pinned revision.
const SUPERTONIC_LICENSE: &str = include_str!("../../licenses/supertonic-3/LICENSE");

/// A single file that must be downloaded as part of a multi-file model.
#[derive(Debug, Clone, Serialize, Type)]
pub struct ModelComponent {
    /// Download URL for this file.
    pub url: String,
    /// Filename within the model directory once downloaded.
    pub filename: String,
    /// Approximate file size in MB (used for progress display).
    pub size_mb: u64,
    /// Lowercase hex SHA-256 of the file, checked after each download when set.
    pub sha256: Option<String>,
    /// Older files this one supersedes. The model stays usable while they're
    /// present, and they're deleted once this file is downloaded.
    pub replaces: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Directory name under the models directory.
    pub filename: String,
    pub size_mb: u64,
    pub is_downloaded: bool,
    pub is_downloading: bool,
    pub partial_size: u64,
    pub engine_type: EngineType,
    pub accuracy_score: f32,  // 0.0 to 1.0, higher is more accurate
    pub speed_score: f32,     // 0.0 to 1.0, higher is faster
    pub is_recommended: bool, // Whether this is the recommended model for new users
    pub supported_languages: Vec<String>, // Languages this model supports
    /// The model's weights come under a license the user has to accept before
    /// the first download. `get_model_license` returns its text.
    pub requires_license_acceptance: bool,
    /// The model's `LICENSE` file is on disk: the license was accepted for the
    /// files that are there, so a download resumes or repairs without asking.
    pub license_installed: bool,
    /// The files that make up the model, each downloaded into the model directory.
    pub components: Vec<ModelComponent>,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct DownloadProgress {
    pub model_id: String,
    pub downloaded: u64,
    pub total: u64,
    pub percentage: f64,
}

pub struct ModelManager {
    app_handle: AppHandle,
    models_dir: PathBuf,
    available_models: Mutex<HashMap<String, ModelInfo>>,
    cancel_flags: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
}

impl ModelManager {
    pub fn new(app_handle: &AppHandle) -> Result<Self> {
        // Create models directory in app data
        let models_dir = app_handle
            .path()
            .app_data_dir()
            .map_err(|e| anyhow::anyhow!("Failed to get app data dir: {}", e))?
            .join("models");

        if !models_dir.exists() {
            fs::create_dir_all(&models_dir)?;
        }

        let mut available_models = HashMap::new();
        for model in [kokoro_model(), supertonic_model()] {
            available_models.insert(model.id.clone(), model);
        }

        let manager = Self {
            app_handle: app_handle.clone(),
            models_dir,
            available_models: Mutex::new(available_models),
            cancel_flags: Arc::new(Mutex::new(HashMap::new())),
        };

        // Runs before anything loads a model, so no file here is in use.
        remove_graph_caches(&manager.models_dir);
        for model in manager.get_available_models() {
            remove_superseded_files(&manager.model_dir(&model), &model.components);
        }

        // Check which models are already downloaded
        manager.update_download_status()?;

        // Auto-select a model if none is currently selected
        manager.auto_select_model_if_needed()?;

        Ok(manager)
    }

    pub fn get_available_models(&self) -> Vec<ModelInfo> {
        let models = self.available_models.lock().unwrap();
        models.values().cloned().collect()
    }

    pub fn model_dir(&self, model: &ModelInfo) -> PathBuf {
        self.models_dir.join(&model.filename)
    }

    pub fn get_model_info(&self, model_id: &str) -> Option<ModelInfo> {
        let models = self.available_models.lock().unwrap();
        models.get(model_id).cloned()
    }

    /// The text of the license a model's weights come under, bundled with the
    /// app. `None` for a model that needs no license acceptance.
    pub fn license_text(&self, model_id: &str) -> Option<&'static str> {
        self.get_model_info(model_id)
            .as_ref()
            .and_then(bundled_license)
    }

    fn update_download_status(&self) -> Result<()> {
        // A model is downloading while its download holds a cancel flag that
        // hasn't been set.
        let downloading: HashSet<String> = self
            .cancel_flags
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, cancel)| !cancel.load(Ordering::Relaxed))
            .map(|(id, _)| id.clone())
            .collect();
        let mut models = self.available_models.lock().unwrap();

        for model in models.values_mut() {
            model.is_downloading = downloading.contains(&model.id);
            // Ready when every component, or an older file it replaces, is on disk.
            let model_dir = self.models_dir.join(&model.filename);
            model.is_downloaded = is_installed(model, &model_dir);
            model.license_installed = license_installed(model, &model_dir);
            // Combined size of any in-progress component downloads.
            model.partial_size = model
                .components
                .iter()
                .map(|c| {
                    model_dir
                        .join(format!("{}.partial", c.filename))
                        .metadata()
                        .map(|m| m.len())
                        .unwrap_or(0)
                })
                .sum();
        }

        Ok(())
    }

    fn auto_select_model_if_needed(&self) -> Result<()> {
        let mut settings = get_settings(&self.app_handle);

        // Clear stale selection: selected model is set but doesn't exist
        // in available_models (e.g. deleted custom model file)
        if !settings.selected_model.is_empty() {
            let models = self.available_models.lock().unwrap();
            let exists = models.contains_key(&settings.selected_model);
            drop(models);

            if !exists {
                info!(
                    "Selected model '{}' not found in available models, clearing selection",
                    settings.selected_model
                );
                settings.selected_model = String::new();
                write_settings(&self.app_handle, settings.clone());
            }
        }

        // If no model is selected, pick the first downloaded one
        if settings.selected_model.is_empty() {
            // Find the first available (downloaded) model
            let models = self.available_models.lock().unwrap();
            // The recommended model wins when several are downloaded.
            if let Some(available_model) = models
                .values()
                .filter(|model| model.is_downloaded)
                .max_by_key(|model| model.is_recommended)
            {
                info!(
                    "Auto-selecting model: {} ({})",
                    available_model.id, available_model.name
                );

                // Update settings with the selected model
                let mut updated_settings = settings;
                updated_settings.selected_model = available_model.id.clone();
                write_settings(&self.app_handle, updated_settings);

                info!("Successfully auto-selected model: {}", available_model.id);
            }
        }

        Ok(())
    }

    /// Downloads the model's missing files. `license_accepted` says the user
    /// accepted the model's license for this download; a model that needs
    /// acceptance is refused without it unless its `LICENSE` is already on disk.
    pub async fn download_model(&self, model_id: &str, license_accepted: bool) -> Result<()> {
        let model_info = {
            let models = self.available_models.lock().unwrap();
            models.get(model_id).cloned()
        };

        let model_info =
            model_info.ok_or_else(|| anyhow::anyhow!("Model not found: {}", model_id))?;

        if model_info.components.is_empty() {
            anyhow::bail!("{model_id} has no files to download");
        }

        let model_dir = self.models_dir.join(&model_info.filename);
        check_license_accepted(&model_info, &model_dir, license_accepted)?;
        // Single cancellation flag shared across all component downloads
        let (download, cancel_flag) = self.begin_download(model_id)?;
        fs::create_dir_all(&model_dir)?;

        let client = reqwest::Client::new();
        // Estimate total bytes from declared sizes; used for progress display.
        let total_size_estimate: u64 = model_info
            .components
            .iter()
            .map(|c| c.size_mb * 1024 * 1024)
            .sum();
        // Accumulates bytes from already-completed components.
        let mut prior_bytes: u64 = 0;

        for component in &model_info.components {
            let final_path = model_dir.join(&component.filename);
            let partial_path = model_dir.join(format!("{}.partial", component.filename));

            // Skip components that are already fully downloaded.
            if final_path.exists() {
                prior_bytes += final_path
                    .metadata()
                    .map(|m| m.len())
                    .unwrap_or(component.size_mb * 1024 * 1024);
                continue;
            }

            // Components may live in subdirectories of the model directory.
            if let Some(parent) = final_path.parent() {
                fs::create_dir_all(parent)?;
            }

            // Resume from partial file if one exists.
            let mut component_resume: u64 = if partial_path.exists() {
                let size = partial_path.metadata()?.len();
                info!(
                    "Resuming component {} from byte {}",
                    component.filename, size
                );
                size
            } else {
                info!(
                    "Downloading component {} from {}",
                    component.filename, component.url
                );
                0
            };

            let mut request = client.get(&component.url);
            if component_resume > 0 {
                request = request.header("Range", format!("bytes={}-", component_resume));
            }
            let mut response = request.send().await?;

            // If server ignored our Range request and returned 200, restart fresh.
            if component_resume > 0 && response.status() == reqwest::StatusCode::OK {
                warn!(
                    "Server doesn't support range requests for {}, restarting",
                    component.filename
                );
                drop(response);
                let _ = fs::remove_file(&partial_path);
                component_resume = 0;
                response = client.get(&component.url).send().await?;
            }

            if !response.status().is_success()
                && response.status() != reqwest::StatusCode::PARTIAL_CONTENT
            {
                return Err(anyhow::anyhow!(
                    "Failed to download {}: HTTP {}",
                    component.filename,
                    response.status()
                ));
            }

            // Expected total bytes for this component (partial content + already downloaded).
            let component_total: u64 = component_resume
                + response
                    .content_length()
                    .unwrap_or(component.size_mb * 1024 * 1024);
            let mut component_downloaded: u64 = component_resume;
            let mut stream = response.bytes_stream();

            let mut file = if component_resume > 0 {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&partial_path)?
            } else {
                std::fs::File::create(&partial_path)?
            };

            // Emit initial progress for this component
            let _ = self.app_handle.emit(
                "model-download-progress",
                &DownloadProgress {
                    model_id: model_id.to_string(),
                    downloaded: prior_bytes + component_downloaded,
                    total: total_size_estimate,
                    percentage: if total_size_estimate > 0 {
                        ((prior_bytes + component_downloaded) as f64 / total_size_estimate as f64)
                            * 100.0
                    } else {
                        0.0
                    },
                },
            );

            let mut last_emit = Instant::now();
            let throttle_duration = Duration::from_millis(100);

            while let Some(chunk) = stream.next().await {
                if cancel_flag.load(Ordering::Relaxed) {
                    drop(file);
                    info!("Download cancelled for: {}", model_id);
                    return Ok(());
                }

                let chunk = chunk?;
                file.write_all(&chunk)?;
                component_downloaded += chunk.len() as u64;

                if last_emit.elapsed() >= throttle_duration {
                    let global_downloaded = prior_bytes + component_downloaded;
                    let _ = self.app_handle.emit(
                        "model-download-progress",
                        &DownloadProgress {
                            model_id: model_id.to_string(),
                            downloaded: global_downloaded,
                            total: total_size_estimate,
                            percentage: if total_size_estimate > 0 {
                                (global_downloaded as f64 / total_size_estimate as f64) * 100.0
                            } else {
                                0.0
                            },
                        },
                    );
                    last_emit = Instant::now();
                }
            }

            file.flush()?;
            drop(file);

            // Verify the file is complete.
            if component_total > 0 {
                let actual = partial_path.metadata()?.len();
                if actual != component_total {
                    let _ = fs::remove_file(&partial_path);
                    return Err(anyhow::anyhow!(
                        "Download of {} incomplete: expected {} bytes, got {}",
                        component.filename,
                        component_total,
                        actual
                    ));
                }
            }

            if let Some(expected) = &component.sha256 {
                let path = partial_path.clone();
                let actual =
                    tauri::async_runtime::spawn_blocking(move || file_sha256(&path)).await??;
                if !actual.eq_ignore_ascii_case(expected) {
                    let _ = fs::remove_file(&partial_path);
                    return Err(anyhow::anyhow!(
                        "Checksum mismatch for {}: expected sha256 {}, got {}",
                        component.filename,
                        expected,
                        actual
                    ));
                }
                info!("Verified {} (sha256 {})", component.filename, actual);
            }

            // Atomically promote the partial file to its final name.
            fs::rename(&partial_path, &final_path)?;
            prior_bytes += component_downloaded;
            info!("Downloaded component: {}", component.filename);
        }

        // Emit 100% progress
        let _ = self.app_handle.emit(
            "model-download-progress",
            &DownloadProgress {
                model_id: model_id.to_string(),
                downloaded: prior_bytes,
                total: prior_bytes,
                percentage: 100.0,
            },
        );

        // Mark as complete
        {
            let mut models = self.available_models.lock().unwrap();
            if let Some(model) = models.get_mut(model_id) {
                model.is_downloaded = true;
                model.license_installed = model.requires_license_acceptance;
                model.partial_size = 0;
            }
        }
        drop(download);

        let _ = self.app_handle.emit("model-download-complete", model_id);
        info!(
            "Successfully downloaded all components for model: {}",
            model_id
        );
        Ok(())
    }

    /// Claims the model's download slot. Fails if the model is already
    /// downloading; the slot is released when the returned guard is dropped.
    fn begin_download(&self, model_id: &str) -> Result<(DownloadSlot<'_>, Arc<AtomicBool>)> {
        let cancel_flag = Arc::new(AtomicBool::new(false));
        {
            let mut flags = self.cancel_flags.lock().unwrap();
            if flags.contains_key(model_id) {
                anyhow::bail!("{model_id} is already downloading");
            }
            flags.insert(model_id.to_string(), cancel_flag.clone());
        }
        if let Some(model) = self.available_models.lock().unwrap().get_mut(model_id) {
            model.is_downloading = true;
        }
        let slot = DownloadSlot {
            manager: self,
            model_id: model_id.to_string(),
        };
        Ok((slot, cancel_flag))
    }

    /// Downloads newer files for installed models that only have the older
    /// files they replace, then deletes the older files. Models keep working
    /// on the older files until then.
    pub async fn download_replacements(&self) {
        let pending: Vec<ModelInfo> = self
            .get_available_models()
            .into_iter()
            .filter(|model| {
                let dir = self.model_dir(model);
                model.components.iter().any(|c| {
                    !dir.join(&c.filename).exists()
                        && c.replaces.iter().any(|old| dir.join(old).exists())
                })
            })
            .collect();

        for model in pending {
            info!("Downloading a newer version of {}", model.id);
            // Never counts as acceptance: an installed model has its LICENSE.
            if let Err(e) = self.download_model(&model.id, false).await {
                warn!("Couldn't download a newer version of {}: {}", model.id, e);
                continue;
            }
            remove_superseded_files(&self.model_dir(&model), &model.components);
        }
    }

    pub fn delete_model(&self, model_id: &str) -> Result<()> {
        debug!("ModelManager: delete_model called for: {}", model_id);

        let model_info = {
            let models = self.available_models.lock().unwrap();
            models.get(model_id).cloned()
        };

        let model_info =
            model_info.ok_or_else(|| anyhow::anyhow!("Model not found: {}", model_id))?;

        debug!("ModelManager: Found model info: {:?}", model_info);

        // Component files, and any in-progress `.partial` files, live in the
        // model's directory.
        let model_dir = self.models_dir.join(&model_info.filename);
        if !model_dir.is_dir() {
            return Err(anyhow::anyhow!("No model files found to delete"));
        }
        info!("Deleting model directory at: {:?}", model_dir);
        // Takes the LICENSE along, so the next download asks for acceptance.
        fs::remove_dir_all(&model_dir)?;

        self.update_download_status()?;

        // Emit event to notify UI
        let _ = self.app_handle.emit("model-deleted", model_id);

        Ok(())
    }

    pub fn cancel_download(&self, model_id: &str) -> Result<()> {
        debug!("ModelManager: cancel_download called for: {}", model_id);

        // Set the cancellation flag to stop the download loop
        {
            let flags = self.cancel_flags.lock().unwrap();
            if let Some(flag) = flags.get(model_id) {
                flag.store(true, Ordering::Relaxed);
                info!("Cancellation flag set for: {}", model_id);
            } else {
                warn!("No active download found for: {}", model_id);
            }
        }

        // Update state immediately for UI responsiveness
        {
            let mut models = self.available_models.lock().unwrap();
            if let Some(model) = models.get_mut(model_id) {
                model.is_downloading = false;
            }
        }

        // Update download status to reflect current state
        self.update_download_status()?;

        // Emit cancellation event so all UI components can clear their state
        let _ = self.app_handle.emit("model-download-cancelled", model_id);

        info!("Download cancellation initiated for: {}", model_id);
        Ok(())
    }
}

/// Marks a model as downloading until dropped, however the download ends.
struct DownloadSlot<'a> {
    manager: &'a ModelManager,
    model_id: String,
}

impl Drop for DownloadSlot<'_> {
    fn drop(&mut self) {
        self.manager
            .cancel_flags
            .lock()
            .unwrap()
            .remove(&self.model_id);
        if let Some(model) = self
            .manager
            .available_models
            .lock()
            .unwrap()
            .get_mut(&self.model_id)
        {
            model.is_downloading = false;
        }
    }
}

/// Kokoro-82M v1.0: onnx-community's 8-bit weight export, and the voice
/// pack from thewh1teagle/kokoro-onnx.
fn kokoro_model() -> ModelInfo {
    ModelInfo {
        id: "kokoro".to_string(),
        name: "Kokoro-82M".to_string(),
        description: "Fast and accurate".to_string(),
        filename: "kokoro".to_string(),
        size_mb: 197,
        is_downloaded: false,
        is_downloading: false,
        partial_size: 0,
        engine_type: EngineType::Kokoro,
        accuracy_score: 0.80,
        speed_score: 0.85,
        is_recommended: true,
        supported_languages: kokoro_languages(),
        requires_license_acceptance: false,
        license_installed: false,
        components: vec![
            ModelComponent {
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/1939ad2a8e416c0acfeecc08a694d14ef25f2231/onnx/model_uint8.onnx".to_string(),
                filename: "kokoro-v1.0.uint8.onnx".to_string(),
                size_mb: 170,
                sha256: Some(
                    "6607a397d77b8514065420b7c1e7320117f7aabfdb45ce15f0050c5b0fe75aea".to_string(),
                ),
                replaces: vec!["kokoro-quant-convinteger.onnx".to_string()],
            },
            ModelComponent {
                url: "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/voices-v1.0.bin".to_string(),
                filename: "voices-v1.0.bin".to_string(),
                size_mb: 27,
                sha256: Some(
                    "bca610b8308e8d99f32e6fe4197e7ec01679264efed0cac9140fe9c29f1fbf7d".to_string(),
                ),
                replaces: Vec::new(),
            },
        ],
    }
}

/// Supertonic 3 from supertone-oss-archive/supertonic-3, pinned to one
/// revision because the project is archived upstream. Files keep the
/// repository's layout (`onnx/`, `voice_styles/`). The weights are
/// OpenRAIL-M, so `LICENSE` comes first and the download needs acceptance.
fn supertonic_model() -> ModelInfo {
    const REVISION: &str = "aafc6e32416a594460b32413efc49d7fe4ce6d46";
    // (path in the repository and in the model directory, size in MB, SHA-256)
    const FILES: [(&str, u64, &str); 17] = [
        (
            LICENSE_FILENAME,
            0,
            "0d944a9110fed9a9602d60e0423a272903e7bd21ab060490774efc77c2275e9f",
        ),
        (
            "onnx/tts.json",
            0,
            "42078d3aef1cd43ab43021f3c54f47d2d75ceb4e75f627f118890128b06a0d09",
        ),
        (
            "onnx/unicode_indexer.json",
            0,
            "9bf7346e43883a81f8645c81224f786d43c5b57f3641f6e7671a7d6c493cb24f",
        ),
        (
            "voice_styles/F1.json",
            0,
            "bbdec6ee00231c2c742ad05483df5334cab3b52fda3ba38e6a07059c4563dbc2",
        ),
        (
            "voice_styles/F2.json",
            0,
            "7c722c6a72707b1a77f035d67f0d1351ba187738e06f7683e8c72b1df3477fc6",
        ),
        (
            "voice_styles/F3.json",
            0,
            "12f6ef2573baa2defa1128069cb59f203e3ab67c92af77b42df8a0e3a2f7c6ab",
        ),
        (
            "voice_styles/F4.json",
            0,
            "c2fa764c1225a76dfc3e2c73e8aa4f70d9ee48793860eb34c295fff01c2e032b",
        ),
        (
            "voice_styles/F5.json",
            0,
            "45966e73316415626cf41a7d1c6f3b4c70dbc1ba2bee5c1978ef0ce33244fc8d",
        ),
        (
            "voice_styles/M1.json",
            0,
            "e35604687f5d23694b8e91593a93eec0e4eca6c0b02bb8ed69139ab2ea6b0a5b",
        ),
        (
            "voice_styles/M2.json",
            0,
            "b76cbf62bac707c710cf0ae5aba5e31eea1a6339a9734bfae33ab98499534a50",
        ),
        (
            "voice_styles/M3.json",
            0,
            "ea1ac35ccb91b0d7ecad533a2fbd0eec10c91513d8951e3b25fbba99954e159b",
        ),
        (
            "voice_styles/M4.json",
            0,
            "ca8eefad4fcd989c9379032ff3e50738adc547eeb5e221b82593a6d7b3bac303",
        ),
        (
            "voice_styles/M5.json",
            0,
            "dd22b92740314321f8ae11c5e87f8dd60d060f15dd3a632b5adf77f471f77af2",
        ),
        (
            "onnx/duration_predictor.onnx",
            4,
            "c3eb91414d5ff8a7a239b7fe9e34e7e2bf8a8140d8375ffb14718b1c639325db",
        ),
        (
            "onnx/text_encoder.onnx",
            35,
            "c7befd5ea8c3119769e8a6c1486c4edc6a3bc8365c67621c881bbb774b9902ff",
        ),
        (
            "onnx/vocoder.onnx",
            97,
            "085de76dd8e8d5836d6ca66826601f615939218f90e519f70ee8a36ed2a4c4ba",
        ),
        (
            "onnx/vector_estimator.onnx",
            245,
            "883ac868ea0275ef0e991524dc64f16b3c0376efd7c320af6b53f5b780d7c61c",
        ),
    ];

    ModelInfo {
        id: "supertonic-3".to_string(),
        name: "Supertonic 3".to_string(),
        description: "Reads 31 languages with 10 voices".to_string(),
        filename: "supertonic-3".to_string(),
        size_mb: 383,
        is_downloaded: false,
        is_downloading: false,
        partial_size: 0,
        engine_type: EngineType::Supertonic,
        accuracy_score: 0.0,
        speed_score: 0.0,
        is_recommended: false,
        supported_languages: supertonic_languages(),
        requires_license_acceptance: true,
        license_installed: false,
        components: FILES
            .iter()
            .map(|(path, size_mb, sha256)| ModelComponent {
                url: format!(
                    "https://huggingface.co/supertone-oss-archive/supertonic-3/resolve/{REVISION}/{path}"
                ),
                filename: path.to_string(),
                size_mb: *size_mb,
                sha256: Some(sha256.to_string()),
                replaces: Vec::new(),
            })
            .collect(),
    }
}

/// The bundled text of the license a model needs accepted, if it needs one.
fn bundled_license(model: &ModelInfo) -> Option<&'static str> {
    if !model.requires_license_acceptance {
        return None;
    }
    match model.engine_type {
        EngineType::Supertonic => Some(SUPERTONIC_LICENSE),
        EngineType::Kokoro => None,
    }
}

/// True when the model needs license acceptance and its `LICENSE` is on disk.
fn license_installed(model: &ModelInfo, model_dir: &Path) -> bool {
    model.requires_license_acceptance && model_dir.join(LICENSE_FILENAME).is_file()
}

/// Ready when every component, or an older file it replaces, is on disk. The
/// `LICENSE` of a model that needs acceptance is one of them, and is checked
/// by name too, so weights without it never count as installed.
fn is_installed(model: &ModelInfo, model_dir: &Path) -> bool {
    !model.components.is_empty()
        && model
            .components
            .iter()
            .all(|c| component_present(model_dir, c))
        && (!model.requires_license_acceptance || license_installed(model, model_dir))
}

/// Refuses to download a model that needs license acceptance unless this call
/// carries it. With `LICENSE` on disk the license was accepted for the files
/// already there, so resuming or repairing them needs no new acceptance.
fn check_license_accepted(
    model: &ModelInfo,
    model_dir: &Path,
    license_accepted: bool,
) -> Result<()> {
    if model.requires_license_acceptance
        && !license_accepted
        && !license_installed(model, model_dir)
    {
        anyhow::bail!(
            "{} can only be downloaded after its license is accepted",
            model.name
        );
    }
    Ok(())
}

/// True when the component's file, or an older file it replaces, is on disk.
fn component_present(model_dir: &Path, component: &ModelComponent) -> bool {
    model_dir.join(&component.filename).exists()
        || component
            .replaces
            .iter()
            .any(|old| model_dir.join(old).exists())
}

/// Deletes the older files a component replaces once the component itself is
/// on disk. A file that can't be deleted is retried on the next start.
fn remove_superseded_files(model_dir: &Path, components: &[ModelComponent]) {
    for component in components {
        if !model_dir.join(&component.filename).exists() {
            continue;
        }
        for old in &component.replaces {
            let path = model_dir.join(old);
            if !path.exists() {
                continue;
            }
            match fs::remove_file(&path) {
                Ok(()) => info!("Removed {:?}, replaced by {}", path, component.filename),
                Err(e) => warn!("Couldn't remove {:?}: {}", path, e),
            }
        }
    }
}

/// Deletes `*-optimized.onnx` graph caches that earlier versions wrote into
/// model directories.
fn remove_graph_caches(models_dir: &Path) {
    let Ok(dirs) = fs::read_dir(models_dir) else {
        return;
    };
    for dir in dirs.flatten().map(|entry| entry.path()) {
        let Ok(files) = fs::read_dir(&dir) else {
            continue;
        };
        for path in files.flatten().map(|entry| entry.path()) {
            let is_cache = path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with("-optimized.onnx"));
            if !is_cache {
                continue;
            }
            match fs::remove_file(&path) {
                Ok(()) => info!("Removed unused graph cache {:?}", path),
                Err(e) => warn!("Couldn't remove graph cache {:?}: {}", path, e),
            }
        }
    }
}

/// Lowercase hex SHA-256 of a file.
fn file_sha256(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    std::io::copy(&mut File::open(path)?, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

pub(crate) fn kokoro_languages() -> Vec<String> {
    [
        "en", "en-gb", "es", "fr", "hi", "it", "ja", "pt", "zh-Hans", "zh-Hant", "yue",
    ]
    .iter()
    .map(|l| l.to_string())
    .collect()
}

/// The 31 languages Supertonic 3 reads, by the codes it takes.
pub(crate) fn supertonic_languages() -> Vec<String> {
    [
        "en", "ko", "ja", "ar", "bg", "cs", "da", "de", "el", "es", "et", "fi", "fr", "hi", "hr",
        "hu", "id", "it", "lt", "lv", "nl", "pl", "pt", "ro", "ru", "sk", "sl", "sv", "tr", "uk",
        "vi",
    ]
    .iter()
    .map(|l| l.to_string())
    .collect()
}

#[cfg(test)]
mod license_tests {
    use super::*;

    /// A fresh, empty model directory for one test.
    fn test_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("parrot-license-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Writes an empty file for every component except those named in `skip`.
    fn write_components(dir: &Path, model: &ModelInfo, skip: &[&str]) {
        for c in &model.components {
            if skip.contains(&c.filename.as_str()) {
                continue;
            }
            let path = dir.join(&c.filename);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"").unwrap();
        }
    }

    #[test]
    fn a_fresh_download_is_refused_without_acceptance() {
        let dir = test_dir("fresh");
        let model = supertonic_model();
        let refused = check_license_accepted(&model, &dir, false);
        let accepted = check_license_accepted(&model, &dir, true);
        fs::remove_dir_all(&dir).unwrap();
        assert!(refused.is_err());
        assert!(accepted.is_ok());
    }

    #[test]
    fn a_model_directory_that_was_never_created_is_refused_too() {
        let dir = test_dir("missing").join("not-there");
        assert!(check_license_accepted(&supertonic_model(), &dir, false).is_err());
    }

    #[test]
    fn a_model_without_a_license_downloads_without_acceptance() {
        let dir = test_dir("kokoro");
        let result = check_license_accepted(&kokoro_model(), &dir, false);
        fs::remove_dir_all(&dir).unwrap();
        assert!(result.is_ok());
    }

    #[test]
    fn resuming_with_the_license_on_disk_needs_no_acceptance() {
        let dir = test_dir("resume");
        let model = supertonic_model();
        // A cancelled download: LICENSE landed first, weights are partial.
        fs::write(dir.join(LICENSE_FILENAME), SUPERTONIC_LICENSE).unwrap();
        fs::create_dir_all(dir.join("onnx")).unwrap();
        fs::write(dir.join("onnx/vocoder.onnx.partial"), b"half").unwrap();
        let result = check_license_accepted(&model, &dir, false);
        let installed = is_installed(&model, &dir);
        fs::remove_dir_all(&dir).unwrap();
        assert!(result.is_ok());
        assert!(!installed);
    }

    #[test]
    fn repairing_an_install_that_kept_its_license_needs_no_acceptance() {
        let dir = test_dir("repair");
        let model = supertonic_model();
        write_components(&dir, &model, &["voice_styles/F1.json"]);
        let installed = is_installed(&model, &dir);
        let result = check_license_accepted(&model, &dir, false);
        fs::remove_dir_all(&dir).unwrap();
        assert!(!installed);
        assert!(result.is_ok());
    }

    #[test]
    fn partial_files_without_the_license_still_need_acceptance() {
        let dir = test_dir("partial-no-license");
        let model = supertonic_model();
        fs::write(dir.join(format!("{LICENSE_FILENAME}.partial")), b"Big").unwrap();
        let result = check_license_accepted(&model, &dir, false);
        fs::remove_dir_all(&dir).unwrap();
        assert!(result.is_err());
    }

    #[test]
    fn model_files_without_the_license_are_not_installed() {
        let dir = test_dir("no-license");
        let model = supertonic_model();
        write_components(&dir, &model, &[LICENSE_FILENAME]);
        let without = is_installed(&model, &dir);
        let needs_acceptance = check_license_accepted(&model, &dir, false).is_err();
        fs::write(dir.join(LICENSE_FILENAME), SUPERTONIC_LICENSE).unwrap();
        let with = is_installed(&model, &dir);
        fs::remove_dir_all(&dir).unwrap();
        assert!(!without);
        assert!(needs_acceptance);
        assert!(with);
    }

    #[test]
    fn deleting_the_model_files_brings_the_acceptance_back() {
        let dir = test_dir("delete");
        let model = supertonic_model();
        write_components(&dir, &model, &[]);
        let installed = is_installed(&model, &dir);
        // What `delete_model` does to the model directory.
        fs::remove_dir_all(&dir).unwrap();
        assert!(installed);
        assert!(!dir.join(LICENSE_FILENAME).exists());
        assert!(!license_installed(&model, &dir));
        assert!(check_license_accepted(&model, &dir, false).is_err());
    }

    #[test]
    fn the_bundled_license_is_the_file_that_gets_downloaded() {
        use sha2::{Digest, Sha256};
        let model = supertonic_model();
        let bundled = bundled_license(&model).expect("Supertonic 3 bundles its license");
        let license = &model.components[0];
        assert_eq!(license.filename, LICENSE_FILENAME);
        assert_eq!(
            license.sha256.as_deref(),
            Some(format!("{:x}", Sha256::digest(bundled.as_bytes())).as_str())
        );
    }

    #[test]
    fn every_model_that_needs_acceptance_bundles_its_license_first() {
        for model in [kokoro_model(), supertonic_model()] {
            assert_eq!(
                bundled_license(&model).is_some(),
                model.requires_license_acceptance,
                "{}",
                model.id
            );
            if model.requires_license_acceptance {
                assert_eq!(model.components[0].filename, LICENSE_FILENAME);
                assert!(
                    !model.is_recommended,
                    "onboarding offers recommended models"
                );
            }
        }
    }

    #[test]
    fn supertonic_files_are_pinned() {
        let model = supertonic_model();
        assert_eq!(model.components.len(), 17);
        assert_eq!(model.supported_languages.len(), 31);
        for c in &model.components {
            assert!(
                c.url.starts_with(
                    "https://huggingface.co/supertone-oss-archive/supertonic-3/resolve/aafc6e32416a594460b32413efc49d7fe4ce6d46/"
                ),
                "{}",
                c.url
            );
            assert!(c.url.ends_with(&c.filename));
            let hash = c.sha256.as_ref().expect("files are pinned by hash");
            assert_eq!(hash.len(), 64, "{}", c.filename);
            assert!(hash.chars().all(|ch| ch.is_ascii_hexdigit()));
        }
    }
}

#[cfg(test)]
mod file_tests {
    use super::*;

    /// A fresh, empty directory for one test.
    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("parrot-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn component(filename: &str, replaces: &[&str]) -> ModelComponent {
        ModelComponent {
            url: String::new(),
            filename: filename.to_string(),
            size_mb: 0,
            sha256: None,
            replaces: replaces.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn hashes_files_with_sha256() {
        let dir = test_dir("sha256");
        let path = dir.join("abc.txt");
        fs::write(&path, b"abc").unwrap();
        let hash = file_sha256(&path).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            hash,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn every_kokoro_file_has_a_sha256() {
        for c in kokoro_model().components {
            let hash = c.sha256.expect("built-in files are pinned by hash");
            assert_eq!(hash.len(), 64, "{}", c.filename);
            assert!(hash.chars().all(|ch| ch.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn a_replaced_file_keeps_its_component_present() {
        let dir = test_dir("present");
        let new = component("new.onnx", &["old.onnx"]);
        let missing = !component_present(&dir, &new);
        fs::write(dir.join("old.onnx"), b"").unwrap();
        let via_old = component_present(&dir, &new);
        fs::remove_dir_all(&dir).unwrap();
        assert!(missing);
        assert!(via_old);
    }

    #[test]
    fn superseded_files_go_only_once_the_new_file_exists() {
        let dir = test_dir("superseded");
        let components = [component("new.onnx", &["old.onnx"])];
        fs::write(dir.join("old.onnx"), b"").unwrap();
        remove_superseded_files(&dir, &components);
        let kept_without_new = dir.join("old.onnx").exists();
        fs::write(dir.join("new.onnx"), b"").unwrap();
        remove_superseded_files(&dir, &components);
        let removed_with_new = !dir.join("old.onnx").exists();
        fs::remove_dir_all(&dir).unwrap();
        assert!(kept_without_new);
        assert!(removed_with_new);
    }

    #[test]
    fn removes_graph_caches_and_keeps_models() {
        let models_dir = test_dir("graph-caches");
        let kokoro = models_dir.join("kokoro");
        fs::create_dir_all(&kokoro).unwrap();
        for name in ["kokoro-optimized.onnx", "model.onnx", "voices-v1.0.bin"] {
            fs::write(kokoro.join(name), b"").unwrap();
        }
        fs::write(models_dir.join("piper-voices.json"), b"{}").unwrap();
        remove_graph_caches(&models_dir);
        let mut left: Vec<_> = fs::read_dir(&kokoro)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        fs::remove_dir_all(&models_dir).unwrap();
        assert_eq!(left, ["model.onnx", "voices-v1.0.bin"]);
    }
}
