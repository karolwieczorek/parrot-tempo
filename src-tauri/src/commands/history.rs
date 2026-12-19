use crate::managers::history::{HistoryEntry, HistoryManager};
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

#[tauri::command]
#[specta::specta]
pub async fn get_history_entries(
    _app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
) -> Result<Vec<HistoryEntry>, String> {
    history_manager
        .get_history_entries()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn toggle_history_entry_saved(
    _app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    id: i64,
) -> Result<(), String> {
    history_manager
        .toggle_saved_status(id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn get_audio_file_path(
    _app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    file_name: String,
) -> Result<String, String> {
    let path = history_manager.get_audio_file_path(&file_name);
    path.to_str()
        .ok_or_else(|| "Invalid file path".to_string())
        .map(|s| s.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn delete_history_entry(
    _app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    id: i64,
) -> Result<(), String> {
    history_manager
        .delete_entry(id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn update_history_limit(
    app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    limit: usize,
) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.history_limit = limit;
    crate::settings::write_settings(&app, settings);

    history_manager
        .cleanup_old_entries()
        .map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn update_history_retention_period(
    app: AppHandle,
    history_manager: State<'_, Arc<HistoryManager>>,
    period: String,
) -> Result<(), String> {
    use crate::settings::HistoryRetentionPeriod;

    let retention_period = match period.as_str() {
        "never" => HistoryRetentionPeriod::Never,
        "preserve_limit" => HistoryRetentionPeriod::PreserveLimit,
        "days3" => HistoryRetentionPeriod::Days3,
        "weeks2" => HistoryRetentionPeriod::Weeks2,
        "months3" => HistoryRetentionPeriod::Months3,
        _ => return Err(format!("Invalid retention period: {}", period)),
    };

    let mut settings = crate::settings::get_settings(&app);
    settings.history_retention_period = retention_period;
    crate::settings::write_settings(&app, settings);

    history_manager
        .cleanup_old_entries()
        .map_err(|e| e.to_string())?;

    Ok(())
}

/// Turns history on or off. Turning it off deletes every saved entry and its
/// audio file; while it is off nothing read is saved to disk.
#[tauri::command]
#[specta::specta]
pub async fn set_history_enabled(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.history_enabled = enabled;
    // Off is stored before deleting, so a reading that ends meanwhile isn't saved.
    crate::settings::write_settings(&app, settings);

    // Without a history database there is nothing to delete.
    let history_manager = app.try_state::<Arc<HistoryManager>>();
    if let Some(history_manager) = history_manager.filter(|_| !enabled) {
        if let Err(e) = history_manager.delete_all() {
            // History stays on when its entries couldn't be deleted, so the
            // switch never says "off" while entries are still on disk.
            let mut settings = crate::settings::get_settings(&app);
            settings.history_enabled = true;
            crate::settings::write_settings(&app, settings);
            return Err(e.to_string());
        }
    }

    Ok(())
}
