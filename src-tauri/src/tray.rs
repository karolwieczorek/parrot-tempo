use crate::managers::history::HistoryManager;
use crate::managers::tts::{ReadingPhase, TTSManager};
use crate::settings;
use log::{error, info, warn};
use std::sync::Arc;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIcon;
use tauri::{AppHandle, Manager, Theme};
use tauri_plugin_clipboard_manager::ClipboardExt;

#[derive(Clone, Debug, PartialEq)]
pub enum AppTheme {
    Dark,
    Light,
    Colored, // Pink/colored theme for Linux
}

/// Gets the current app theme, with Linux defaulting to Colored theme
pub fn get_current_theme(app: &AppHandle) -> AppTheme {
    if cfg!(target_os = "linux") {
        // On Linux, always use the colored theme
        AppTheme::Colored
    } else {
        // On other platforms, map system theme to our app theme
        if let Some(main_window) = app.get_webview_window("main") {
            match main_window.theme().unwrap_or(Theme::Dark) {
                Theme::Light => AppTheme::Light,
                Theme::Dark => AppTheme::Dark,
                _ => AppTheme::Dark, // Default fallback
            }
        } else {
            AppTheme::Dark
        }
    }
}

/// Gets the appropriate icon path for the given theme and state
pub fn get_icon_path(theme: AppTheme) -> &'static str {
    match theme {
        AppTheme::Dark => "resources/tray_idle.png",
        AppTheme::Light => "resources/tray_idle_dark.png",
        AppTheme::Colored => "resources/parrot.png",
    }
}

/// What the tray icon shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayIconKind {
    /// The parrot: nothing to read, a click opens the menu.
    Parrot,
    /// A play button: another app has a selection, a click reads it.
    Play,
    /// A pause button: Parrot is reading (or preparing to).
    Pause,
    /// A resume button (a bar, then a triangle): reading is paused.
    Resume,
}

/// What a left click on the tray icon does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftClick {
    Menu,
    Read,
    TogglePause,
    Stop,
}

/// The tray icon's look and left-click behavior for one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayView {
    pub icon: TrayIconKind,
    pub tooltip: String,
    pub left_click: LeftClick,
}

/// What the tray knows about another app's selection. The text itself is
/// never part of it.
#[derive(Clone, Copy, Debug)]
pub struct SelectionSummary<'a> {
    pub words: usize,
    pub app: Option<&'a str>,
    pub fingerprint: u64,
}

pub const IDLE_TOOLTIP: &str = "Parrot Tempo";
/// Windows cuts tray tooltips at 127 characters.
const MAX_APP_NAME_CHARS: usize = 48;

/// Decides the tray icon from what speech is doing and the selection.
/// `reading_fingerprint` is the selection that was current when the reading
/// started: while reading, only a different selection offers to read again.
pub fn tray_view(
    phase: ReadingPhase,
    selection: Option<SelectionSummary>,
    reading_fingerprint: Option<u64>,
) -> TrayView {
    let new_selection = selection
        .filter(|s| phase == ReadingPhase::Idle || reading_fingerprint != Some(s.fingerprint));
    if let Some(selection) = new_selection {
        return TrayView {
            icon: TrayIconKind::Play,
            tooltip: format!("Read selection\n{}", selection_line(&selection)),
            left_click: LeftClick::Read,
        };
    }
    let (tooltip, left_click, icon) = match phase {
        ReadingPhase::Idle => {
            return TrayView {
                icon: TrayIconKind::Parrot,
                tooltip: IDLE_TOOLTIP.to_string(),
                left_click: LeftClick::Menu,
            }
        }
        // Nothing plays yet, so there's nothing to pause: a click cancels.
        ReadingPhase::Preparing => ("Stop reading", LeftClick::Stop, TrayIconKind::Pause),
        ReadingPhase::Speaking => ("Pause reading", LeftClick::TogglePause, TrayIconKind::Pause),
        ReadingPhase::Paused => (
            "Resume reading",
            LeftClick::TogglePause,
            TrayIconKind::Resume,
        ),
    };
    TrayView {
        icon,
        tooltip: tooltip.to_string(),
        left_click,
    }
}

/// "38 words from Microsoft Edge".
fn selection_line(selection: &SelectionSummary) -> String {
    let words = if selection.words == 1 {
        "1 word".to_string()
    } else {
        format!("{} words", selection.words)
    };
    match selection.app.map(str::trim).filter(|app| !app.is_empty()) {
        Some(app) => {
            let mut name: String = app.chars().take(MAX_APP_NAME_CHARS).collect();
            if app.chars().count() > MAX_APP_NAME_CHARS {
                name.push_str("...");
            }
            format!("{words} from {name}")
        }
        None => format!("{words} selected"),
    }
}

/// The icon file for `kind` where the selection watcher draws the tray
/// (Windows). Every icon comes in 16 and 32 px, `large` picks 32. The idle
/// icon is the overlay's pixel parrot in color, the same for both themes.
pub fn icon_path_for(kind: TrayIconKind, large: bool) -> &'static str {
    match (kind, large) {
        (TrayIconKind::Parrot, false) => "resources/tray_idle_16.png",
        (TrayIconKind::Parrot, true) => "resources/tray_idle_32.png",
        (TrayIconKind::Play, false) => "resources/tray_play_16.png",
        (TrayIconKind::Play, true) => "resources/tray_play_32.png",
        (TrayIconKind::Pause, false) => "resources/tray_pause_16.png",
        (TrayIconKind::Pause, true) => "resources/tray_pause_32.png",
        (TrayIconKind::Resume, false) => "resources/tray_resume_16.png",
        (TrayIconKind::Resume, true) => "resources/tray_resume_32.png",
    }
}

/// Turns selection watching on or off from the settings: it runs only while
/// both the setting and the tray icon are on.
pub fn sync_selection_watching(app: &AppHandle) {
    #[cfg(windows)]
    if let Some(watcher) = app.try_state::<crate::selection_watcher::SelectionWatcher>() {
        let settings = settings::get_settings(app);
        watcher.set_enabled(settings.watch_selection && settings.show_tray_icon);
    }
    #[cfg(not(windows))]
    let _ = app;
}

pub fn change_tray_icon(app: &AppHandle) {
    // On Windows the selection watcher owns the icon (the same for both
    // themes), so only the menu needs refreshing.
    #[cfg(windows)]
    if let Some(watcher) = app.try_state::<crate::selection_watcher::SelectionWatcher>() {
        watcher.redraw();
        update_tray_menu(app);
        return;
    }

    let tray = app.state::<TrayIcon>();
    let theme = get_current_theme(app);

    let icon_path = get_icon_path(theme);

    let _ = tray.set_icon(Some(
        Image::from_path(
            app.path()
                .resolve(icon_path, tauri::path::BaseDirectory::Resource)
                .expect("failed to resolve"),
        )
        .expect("failed to set icon"),
    ));

    update_tray_menu(app);
}

pub fn update_tray_menu(app: &AppHandle) {
    let settings = settings::get_settings(app);

    // Platform-specific accelerators
    #[cfg(target_os = "macos")]
    let (settings_accelerator, quit_accelerator) = (Some("Cmd+,"), Some("Cmd+Q"));
    #[cfg(not(target_os = "macos"))]
    let (settings_accelerator, quit_accelerator) = (Some("Ctrl+,"), Some("Ctrl+Q"));

    // Create common menu items
    let version = &app.package_info().version;
    let version_label = if cfg!(debug_assertions) {
        format!("Parrot v{version} (Dev)")
    } else {
        format!("Parrot v{version}")
    };
    let version_i = MenuItem::with_id(app, "version", &version_label, false, None::<&str>)
        .expect("failed to create version item");
    let settings_i = MenuItem::with_id(app, "settings", "Settings...", true, settings_accelerator)
        .expect("failed to create settings item");
    let check_updates_i = MenuItem::with_id(
        app,
        "check_updates",
        "Check for Updates...",
        settings.update_checks_enabled,
        None::<&str>,
    )
    .expect("failed to create check updates item");
    let copy_last_text_i =
        MenuItem::with_id(app, "copy_last_text", "Copy Last Text", true, None::<&str>)
            .expect("failed to create copy last text item");
    let model_loaded = app.state::<Arc<TTSManager>>().is_model_loaded();
    let unload_model_i = MenuItem::with_id(
        app,
        "unload_model",
        "Unload Model",
        model_loaded,
        None::<&str>,
    )
    .expect("failed to create unload model item");
    let quit_i = MenuItem::with_id(app, "quit", "Quit", true, quit_accelerator)
        .expect("failed to create quit item");
    let separator = || PredefinedMenuItem::separator(app).expect("failed to create separator");

    let menu = Menu::with_items(
        app,
        &[
            &version_i,
            &separator(),
            &copy_last_text_i,
            &unload_model_i,
            &separator(),
            &settings_i,
            &check_updates_i,
            &separator(),
            &quit_i,
        ],
    )
    .expect("failed to create menu");

    let tray = app.state::<TrayIcon>();
    let _ = tray.set_menu(Some(menu));
    let _ = tray.set_icon_as_template(true);
}

pub fn set_tray_visibility(app: &AppHandle, visible: bool) {
    let tray = app.state::<TrayIcon>();
    if let Err(e) = tray.set_visible(visible) {
        error!("Failed to set tray visibility: {}", e);
    } else {
        info!("Tray visibility set to: {}", visible);
    }
    sync_selection_watching(app);
}

pub fn copy_last_text(app: &AppHandle) {
    let Some(history_manager) = app.try_state::<Arc<HistoryManager>>() else {
        warn!("Speech history is unavailable, so there's no last text to copy.");
        return;
    };
    let entry = match history_manager.get_latest_entry() {
        Ok(Some(entry)) => entry,
        Ok(None) => {
            warn!("No history entries available for tray copy.");
            return;
        }
        Err(err) => {
            error!("Failed to fetch last history entry: {}", err);
            return;
        }
    };

    if let Err(err) = app.clipboard().write_text(&entry.text) {
        error!("Failed to copy last text to clipboard: {}", err);
        return;
    }

    info!("Copied last text to clipboard via tray.");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(fingerprint: u64) -> SelectionSummary<'static> {
        SelectionSummary {
            words: 38,
            app: Some("Microsoft Edge"),
            fingerprint,
        }
    }

    #[test]
    fn idle_without_selection_is_the_parrot_and_opens_the_menu() {
        let view = tray_view(ReadingPhase::Idle, None, None);
        assert_eq!(view.icon, TrayIconKind::Parrot);
        assert_eq!(view.tooltip, "Parrot Tempo");
        assert_eq!(view.left_click, LeftClick::Menu);
    }

    #[test]
    fn a_selection_offers_to_read_it() {
        let view = tray_view(ReadingPhase::Idle, Some(edge(1)), None);
        assert_eq!(view.icon, TrayIconKind::Play);
        assert_eq!(view.tooltip, "Read selection\n38 words from Microsoft Edge");
        assert_eq!(view.left_click, LeftClick::Read);
    }

    #[test]
    fn reading_the_same_selection_shows_pause() {
        let view = tray_view(ReadingPhase::Speaking, Some(edge(1)), Some(1));
        assert_eq!(view.icon, TrayIconKind::Pause);
        assert_eq!(view.tooltip, "Pause reading");
        assert_eq!(view.left_click, LeftClick::TogglePause);

        let paused = tray_view(ReadingPhase::Paused, Some(edge(1)), Some(1));
        assert_eq!(paused.icon, TrayIconKind::Resume);
        assert_eq!(paused.tooltip, "Resume reading");
        assert_eq!(paused.left_click, LeftClick::TogglePause);
    }

    #[test]
    fn preparing_shows_pause_and_a_click_cancels() {
        let view = tray_view(ReadingPhase::Preparing, Some(edge(1)), Some(1));
        assert_eq!(view.icon, TrayIconKind::Pause);
        assert_eq!(view.left_click, LeftClick::Stop);
    }

    #[test]
    fn a_new_selection_while_reading_offers_to_read_it() {
        for phase in [
            ReadingPhase::Preparing,
            ReadingPhase::Speaking,
            ReadingPhase::Paused,
        ] {
            let view = tray_view(phase, Some(edge(2)), Some(1));
            assert_eq!(view.icon, TrayIconKind::Play, "{phase:?}");
            assert_eq!(view.left_click, LeftClick::Read, "{phase:?}");
        }
        // Reading started with nothing the watcher could see (Ctrl+Space in
        // an app without UI Automation), then text was selected elsewhere.
        let view = tray_view(ReadingPhase::Speaking, Some(edge(2)), None);
        assert_eq!(view.left_click, LeftClick::Read);
    }

    #[test]
    fn the_second_tooltip_line_handles_one_word_and_unknown_apps() {
        let one = SelectionSummary {
            words: 1,
            app: None,
            fingerprint: 1,
        };
        assert_eq!(
            tray_view(ReadingPhase::Idle, Some(one), None).tooltip,
            "Read selection\n1 word selected"
        );
        let long_name = "A".repeat(200);
        let long = SelectionSummary {
            words: 5,
            app: Some(&long_name),
            fingerprint: 1,
        };
        let tooltip = tray_view(ReadingPhase::Idle, Some(long), None).tooltip;
        assert!(tooltip.chars().count() < 128, "{}", tooltip.len());
        assert!(tooltip.ends_with("..."));
    }

    #[test]
    fn icon_files_exist_for_every_state() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for kind in [
            TrayIconKind::Parrot,
            TrayIconKind::Play,
            TrayIconKind::Pause,
            TrayIconKind::Resume,
        ] {
            for (large, size) in [(false, 16), (true, 32)] {
                let path = root.join(icon_path_for(kind, large));
                let bytes = std::fs::read(&path).expect("icon file");
                // PNG width and height, big-endian, after the IHDR tag.
                let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
                let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
                assert_eq!((width, height), (size, size), "{}", path.display());
            }
        }
    }
}
