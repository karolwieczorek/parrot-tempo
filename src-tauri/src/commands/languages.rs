//! The saved languages: the Languages page's commands, and the changes the
//! tray menu's Language and Voice submenus make.

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager};

use crate::languages::{self, Installed, LanguagesView, ListError, SystemLanguage};
use crate::managers::model::EngineType;
use crate::managers::tts::TTSManager;
use crate::settings::{self, AppSettings};

/// The engines that are installed, each with the voices to choose from:
/// the ones its model said it has, or its standard voices until it has
/// loaded.
pub(crate) fn installed_engines(app: &AppHandle) -> Installed {
    app.try_state::<Arc<TTSManager>>()
        .map(|speech| speech.installed_engines())
        .unwrap_or_default()
}

fn view_of(app: &AppHandle, settings: &AppSettings, system: &SystemLanguage) -> LanguagesView {
    languages::view(
        &settings.languages,
        settings.auto_detect_language,
        settings.chosen_language.as_deref(),
        system,
        &installed_engines(app),
    )
}

/// Runs `change` on the settings and saves them when it succeeds. The
/// Languages page hears of every change, so one made in the tray menu shows
/// there too.
fn update(
    app: &AppHandle,
    change: impl FnOnce(&mut AppSettings, &SystemLanguage) -> Result<(), ListError>,
) -> Result<LanguagesView, String> {
    let system = SystemLanguage::current();
    let mut settings = settings::get_settings(app);
    change(&mut settings, &system).map_err(|e| e.to_string())?;
    // The first saved language reads when the chosen one is gone.
    let saved = &settings.languages;
    if let Some(chosen) = &settings.chosen_language {
        if !saved.iter().any(|entry| entry.code == *chosen) {
            settings.chosen_language = None;
        }
    }
    let view = view_of(app, &settings, &system);
    settings::write_settings(app, settings);
    let _ = app.emit("languages-changed", &view);
    Ok(view)
}

/// Turns auto-detect on or off. Off, the first saved language reads
/// everything until the tray menu chooses another.
pub(crate) fn set_auto_detect(app: &AppHandle, enabled: bool) -> Result<LanguagesView, String> {
    update(app, |settings, _| {
        settings.auto_detect_language = enabled;
        settings.chosen_language = None;
        Ok(())
    })
}

/// Makes the saved language `code` read everything: auto-detect goes off.
pub(crate) fn read_everything_in(app: &AppHandle, code: &str) -> Result<LanguagesView, String> {
    update(app, |settings, _| {
        if !settings.languages.iter().any(|entry| entry.code == code) {
            return Err(ListError::NotSaved);
        }
        settings.auto_detect_language = false;
        settings.chosen_language = Some(code.to_string());
        Ok(())
    })
}

/// Makes `voice` the voice of the saved language `code`.
pub(crate) fn set_voice(app: &AppHandle, code: &str, voice: &str) -> Result<LanguagesView, String> {
    let installed = installed_engines(app);
    update(app, |settings, system| {
        languages::set_voice(&mut settings.languages, code, voice, system, &installed)
    })
}

/// Tells the Languages page and the tray menu that an engine was installed
/// or deleted: the languages that can be read and added changed.
pub(crate) fn engines_changed(app: &AppHandle) {
    let view = view_of(
        app,
        &settings::get_settings(app),
        &SystemLanguage::current(),
    );
    let _ = app.emit("languages-changed", &view);
    crate::tray_menu::refresh(app);
}

/// What the Languages page shows.
#[tauri::command]
#[specta::specta]
pub fn get_languages(app: AppHandle) -> LanguagesView {
    view_of(
        &app,
        &settings::get_settings(&app),
        &SystemLanguage::current(),
    )
}

#[tauri::command]
#[specta::specta]
pub fn set_auto_detect_language(app: AppHandle, enabled: bool) -> Result<LanguagesView, String> {
    set_auto_detect(&app, enabled)
}

/// Saves a language, at the end of the list.
#[tauri::command]
#[specta::specta]
pub fn add_language(app: AppHandle, code: String) -> Result<LanguagesView, String> {
    let installed = installed_engines(&app);
    update(&app, |settings, _| {
        languages::add(&mut settings.languages, &code, &installed)
    })
}

/// Removes a saved language. Refused for the last one.
#[tauri::command]
#[specta::specta]
pub fn remove_language(app: AppHandle, code: String) -> Result<LanguagesView, String> {
    update(&app, |settings, _| {
        languages::remove(&mut settings.languages, &code)
    })
}

/// Puts the saved languages in the order of `codes`.
#[tauri::command]
#[specta::specta]
pub fn reorder_languages(app: AppHandle, codes: Vec<String>) -> Result<LanguagesView, String> {
    update(&app, |settings, _| {
        languages::reorder(&mut settings.languages, &codes)
    })
}

/// Chooses the voice that reads a saved language.
#[tauri::command]
#[specta::specta]
pub fn set_language_voice(
    app: AppHandle,
    code: String,
    voice: String,
) -> Result<LanguagesView, String> {
    set_voice(&app, &code, &voice)
}

/// Chooses the engine that reads a saved language, among the installed
/// ones that read it. Its voice starts over at the engine's default.
#[tauri::command]
#[specta::specta]
pub fn set_language_engine(
    app: AppHandle,
    code: String,
    engine: EngineType,
) -> Result<LanguagesView, String> {
    let installed = installed_engines(&app);
    update(&app, |settings, system| {
        languages::set_engine(&mut settings.languages, &code, &engine, system, &installed)
    })
}
