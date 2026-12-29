use crate::managers::model::{ModelInfo, ModelManager};
use crate::managers::tts::TTSManager;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
#[specta::specta]
pub async fn get_available_models(
    model_manager: State<'_, Arc<ModelManager>>,
) -> Result<Vec<ModelInfo>, String> {
    Ok(model_manager.get_available_models())
}

#[tauri::command]
#[specta::specta]
pub async fn download_model(
    model_manager: State<'_, Arc<ModelManager>>,
    model_id: String,
    license_accepted: bool,
) -> Result<(), String> {
    model_manager
        .download_model(&model_id, license_accepted)
        .await
        .map_err(|e| e.to_string())
}

/// The text of the license the model's weights come under, or `None` for a
/// model that needs no license acceptance.
#[tauri::command]
#[specta::specta]
pub async fn get_model_license(
    model_manager: State<'_, Arc<ModelManager>>,
    model_id: String,
) -> Result<Option<String>, String> {
    Ok(model_manager.license_text(&model_id).map(str::to_string))
}

#[tauri::command]
#[specta::specta]
pub async fn delete_model(
    model_manager: State<'_, Arc<ModelManager>>,
    tts_manager: State<'_, Arc<TTSManager>>,
    model_id: String,
) -> Result<(), String> {
    // Unload TTS model from memory if it's the one being deleted
    if tts_manager.is_model_id_loaded(&model_id) {
        tts_manager.unload_model();
    }

    model_manager
        .delete_model(&model_id)
        .map_err(|e| e.to_string())
}

/// The ids of the models that are loaded: one per engine a text has
/// needed since the last unload.
#[tauri::command]
#[specta::specta]
pub async fn get_loaded_models(
    tts_manager: State<'_, Arc<TTSManager>>,
) -> Result<Vec<String>, String> {
    Ok(tts_manager.loaded_models())
}

#[tauri::command]
#[specta::specta]
pub async fn has_any_models_available(
    model_manager: State<'_, Arc<ModelManager>>,
) -> Result<bool, String> {
    let models = model_manager.get_available_models();
    Ok(models.iter().any(|m| m.is_downloaded))
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_download(
    model_manager: State<'_, Arc<ModelManager>>,
    model_id: String,
) -> Result<(), String> {
    model_manager
        .cancel_download(&model_id)
        .map_err(|e| e.to_string())
}
