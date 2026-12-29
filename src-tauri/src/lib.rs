mod action_coordinator;
mod actions;
mod audio;
mod commands;
mod input;
mod languages;
mod managers;
mod menu_icons;
mod model_families;
mod old_identity;
mod overlay;
#[cfg(windows)]
mod selection_watcher;
mod settings;
mod shortcut;
#[cfg(unix)]
mod signal_handle;
mod source_app;
mod text_normalization;
mod tray;
mod tray_menu;
mod utils;

use tauri_specta::{collect_commands, Builder};

pub use action_coordinator::ActionCoordinator;
use env_filter::Builder as EnvFilterBuilder;
use managers::history::HistoryManager;
use managers::model::ModelManager;
use managers::tts::TTSManager;
#[cfg(unix)]
use signal_hook::consts::{SIGUSR1, SIGUSR2};
#[cfg(unix)]
use signal_hook::iterator::Signals;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use tauri::image::Image;

use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Listener, Manager};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_log::{Builder as LogBuilder, RotationStrategy, Target, TargetKind};

use crate::settings::get_settings;

/// Resolve paths to the bundled espeak-ng binary and data directory.
///
/// Returns `(Option<PathBuf>, Option<PathBuf>)` — the binary path and data
/// directory. The Kokoro engine's phonemizer uses them to find espeak-ng
/// without relying on environment variables or PATH.
///
/// Best-effort: if the bundled files are missing (e.g. during `cargo test`
/// or a dev build without resources) we return `None` and the phonemizer
/// falls back to system-installed `espeak-ng`.
fn resolve_bundled_espeak_ng(
    app_handle: &AppHandle,
) -> (Option<std::path::PathBuf>, Option<std::path::PathBuf>) {
    let resolver = app_handle.path();

    // --- espeak-ng binary ---------------------------------------------------
    #[cfg(not(target_os = "windows"))]
    let bin_name = "resources/espeak-ng/espeak-ng";
    #[cfg(target_os = "windows")]
    let bin_name = "resources/espeak-ng/espeak-ng.exe";

    let bin_path = resolver
        .resolve(bin_name, tauri::path::BaseDirectory::Resource)
        .ok()
        .filter(|p| p.exists())
        .inspect(|p| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(meta) = std::fs::metadata(p) {
                    let mut perms = meta.permissions();
                    perms.set_mode(perms.mode() | 0o111);
                    let _ = std::fs::set_permissions(p, perms);
                }
            }
            log::info!("Bundled espeak-ng binary: {}", p.display());
        });

    // --- espeak-ng-data directory --------------------------------------------
    let data_path = resolver
        .resolve(
            "resources/espeak-ng-data",
            tauri::path::BaseDirectory::Resource,
        )
        .ok()
        .filter(|p| p.is_dir())
        .inspect(|p| {
            log::info!("Bundled espeak-ng data: {}", p.display());
        });

    (bin_path, data_path)
}

// Global atomic to store the file log level filter
// We use u8 to store the log::LevelFilter as a number
pub static FILE_LOG_LEVEL: AtomicU8 = AtomicU8::new(log::LevelFilter::Debug as u8);

fn level_filter_from_u8(value: u8) -> log::LevelFilter {
    match value {
        0 => log::LevelFilter::Off,
        1 => log::LevelFilter::Error,
        2 => log::LevelFilter::Warn,
        3 => log::LevelFilter::Info,
        4 => log::LevelFilter::Debug,
        5 => log::LevelFilter::Trace,
        _ => log::LevelFilter::Trace,
    }
}

fn build_console_filter() -> env_filter::Filter {
    let mut builder = EnvFilterBuilder::new();

    match std::env::var("RUST_LOG") {
        Ok(spec) if !spec.trim().is_empty() => {
            if let Err(err) = builder.try_parse(&spec) {
                log::warn!(
                    "Ignoring invalid RUST_LOG value '{}': {}. Falling back to info-level console logging",
                    spec,
                    err
                );
                builder.filter_level(log::LevelFilter::Info);
            }
        }
        _ => {
            builder.filter_level(log::LevelFilter::Info);
        }
    }

    builder.build()
}

/// Shows the main window on the settings page `section`, such as "languages".
pub(crate) fn show_settings_section(app: &AppHandle, section: &str) {
    show_main_window(app);
    if let Some(main_window) = app.get_webview_window("main") {
        if let Err(e) = main_window.emit("open-settings-section", section) {
            log::warn!("Failed to open the {section} settings: {e}");
        }
    }
}

pub(crate) fn show_main_window(app: &AppHandle) {
    if let Some(main_window) = app.get_webview_window("main") {
        // First, ensure the window is visible
        if let Err(e) = main_window.show() {
            log::error!("Failed to show window: {}", e);
        }
        // Then, bring it to the front and give it focus
        if let Err(e) = main_window.set_focus() {
            log::error!("Failed to focus window: {}", e);
        }
        // Optional: On macOS, ensure the app becomes active if it was an accessory
        #[cfg(target_os = "macos")]
        {
            if let Err(e) = app.set_activation_policy(tauri::ActivationPolicy::Regular) {
                log::error!("Failed to set activation policy to Regular: {}", e);
            }
        }
    } else {
        log::error!("Main window not found.");
    }
}

fn initialize_core_logic(
    app_handle: &AppHandle,
    espeak_paths: (Option<std::path::PathBuf>, Option<std::path::PathBuf>),
) {
    // Note: Enigo (keyboard/mouse simulation) is NOT initialized here.
    // The frontend is responsible for calling the `initialize_enigo` command
    // after onboarding completes. This avoids triggering permission dialogs
    // on macOS before the user is ready.

    // Initialize the managers
    let model_manager =
        Arc::new(ModelManager::new(app_handle).expect("Failed to initialize model manager"));
    // History is optional: if its database can't be opened (corrupt, locked,
    // or from a newer Parrot), run without it instead of failing to start.
    match HistoryManager::new(app_handle) {
        Ok(history_manager) => {
            app_handle.manage(Arc::new(history_manager));
        }
        Err(e) => log::error!("Speech history is unavailable: {e:#}"),
    }
    let speech_manager = Arc::new(
        TTSManager::new(app_handle, model_manager.clone(), espeak_paths)
            .expect("Failed to initialize speech manager"),
    );

    // "Read last text again" starts out with the newest text in the history.
    if let Some(history_manager) = app_handle.try_state::<Arc<HistoryManager>>() {
        match history_manager.get_latest_entry() {
            Ok(Some(entry)) => speech_manager.remember_text(&entry.text),
            Ok(None) => {}
            Err(e) => log::warn!("Couldn't read the last text from the history: {e:#}"),
        }
    }

    // Add managers to Tauri's managed state
    app_handle.manage(model_manager.clone());
    app_handle.manage(speech_manager);

    // Installed models keep working on their older files while newer ones download.
    let replacements = model_manager.clone();
    tauri::async_runtime::spawn(async move { replacements.download_replacements().await });

    // Note: Shortcuts are NOT initialized here.
    // The frontend is responsible for calling the `initialize_shortcuts` command
    // after permissions are confirmed (on macOS) or after onboarding completes.
    // This matches the pattern used for Enigo initialization.

    #[cfg(unix)]
    let signals = Signals::new([SIGUSR1, SIGUSR2]).unwrap();
    // Set up signal handlers for toggling speech playback
    #[cfg(unix)]
    signal_handle::setup_signal_handler(app_handle.clone(), signals);

    // Apply macOS Accessory policy if starting hidden
    #[cfg(target_os = "macos")]
    {
        let settings = settings::get_settings(app_handle);
        if settings.start_hidden {
            let _ = app_handle.set_activation_policy(tauri::ActivationPolicy::Accessory);
        }
    }
    // Get the current theme to set the appropriate initial icon
    let initial_theme = tray::get_current_theme(app_handle);

    // Choose the appropriate initial icon based on theme
    let initial_icon_path = tray::get_icon_path(initial_theme);

    let tray_builder = TrayIconBuilder::new();
    // On Windows a left click reads the selection (or pauses and resumes)
    // and a right click opens the menu. Elsewhere a left click opens the
    // menu too.
    #[cfg(windows)]
    let tray_builder =
        tray_builder
            .tooltip(tray::IDLE_TOOLTIP)
            .on_tray_icon_event(|tray, event| {
                use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
                let Some(watcher) = tray
                    .app_handle()
                    .try_state::<selection_watcher::SelectionWatcher>()
                else {
                    return;
                };
                match event {
                    TrayIconEvent::Enter { .. } => watcher.pointer_entered(),
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } => watcher.left_clicked(),
                    _ => {}
                }
            });
    let tray = tray_builder
        .icon(
            Image::from_path(
                app_handle
                    .path()
                    .resolve(initial_icon_path, tauri::path::BaseDirectory::Resource)
                    .unwrap(),
            )
            .unwrap(),
        )
        .show_menu_on_left_click(cfg!(not(windows)))
        .icon_as_template(true)
        .on_menu_event(|app, event| tray_menu::handle_event(app, event.id.as_ref()))
        .build(app_handle)
        .unwrap();
    app_handle.manage(tray);

    // Build the tray menu for the current state
    tray_menu::init(app_handle);

    #[cfg(windows)]
    app_handle.manage(selection_watcher::SelectionWatcher::start(app_handle));

    // Refresh the tray menu when the model loads or unloads: "Unload voice
    // model" follows it, and a loaded model says which voices it has.
    let app_handle_for_listener = app_handle.clone();
    app_handle.listen("model-state-changed", move |_| {
        tray_menu::refresh(&app_handle_for_listener);
    });

    // An engine that was installed or deleted changes which languages can
    // be read and added.
    for event in ["model-download-complete", "model-deleted"] {
        let app_handle_for_listener = app_handle.clone();
        app_handle.listen(event, move |_| {
            commands::languages::engines_changed(&app_handle_for_listener);
        });
    }

    // Get the autostart manager and configure based on user setting
    let autostart_manager = app_handle.autolaunch();
    let settings = settings::get_settings(app_handle);

    if settings.autostart_enabled {
        // Enable autostart if user has opted in
        let _ = autostart_manager.enable();
    } else {
        // Disable autostart if user has opted out
        let _ = autostart_manager.disable();
    }

    // Create the speaking overlay window (hidden by default)
    overlay::create_speaking_overlay(app_handle);
}

/// Turns off the browser's own keys in every window, such as F5 (reload) and
/// Ctrl+P (print). WebView2 acts on them before the page can. Keys that edit
/// text, such as Ctrl+C, keep working. Development builds keep them all.
#[cfg(windows)]
fn turn_off_browser_keys(app_handle: &AppHandle) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
    use windows::core::Interface;

    if cfg!(debug_assertions) {
        return;
    }
    for (label, window) in app_handle.webview_windows() {
        let result = window.with_webview(move |webview| {
            // SAFETY: Tauri runs this on the main thread, which owns the
            // webview, and the controller stays alive during the call.
            let result = unsafe {
                webview
                    .controller()
                    .CoreWebView2()
                    .and_then(|core| core.Settings())
                    .and_then(|settings| settings.cast::<ICoreWebView2Settings3>())
                    .and_then(|settings| settings.SetAreBrowserAcceleratorKeysEnabled(false))
            };
            if let Err(e) = result {
                log::warn!("Couldn't turn off the browser's keys in {label}: {e}");
            }
        });
        if let Err(e) = result {
            log::warn!("Couldn't reach a window to turn off the browser's keys: {e}");
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    // Before Tauri starts, so that nothing has written to the data folder yet.
    let moved_data = old_identity::move_data(&context.config().identifier);

    // Parse console logging directives from RUST_LOG, falling back to info-level logging
    // when the variable is unset
    let console_filter = build_console_filter();

    let specta_builder = Builder::<tauri::Wry>::new().commands(collect_commands![
        shortcut::change_binding,
        shortcut::reset_binding,
        shortcut::set_binding_enabled,
        shortcut::get_unavailable_shortcuts,
        shortcut::change_start_hidden_setting,
        shortcut::change_autostart_setting,
        shortcut::change_overlay_position_setting,
        shortcut::change_model_unload_timeout_setting,
        shortcut::suspend_shortcuts,
        shortcut::resume_shortcuts,
        shortcut::change_tts_speed_setting,
        commands::cancel_operation,
        commands::get_app_dir_path,
        commands::get_app_settings,
        commands::get_default_settings,
        commands::get_log_dir_path,
        commands::set_log_level,
        commands::open_history_folder,
        commands::open_log_dir,
        commands::open_app_data_dir,
        commands::initialize_enigo,
        commands::initialize_shortcuts,
        commands::models::get_available_models,
        commands::models::download_model,
        commands::models::get_model_license,
        commands::models::delete_model,
        commands::models::cancel_download,
        commands::models::get_loaded_models,
        commands::models::has_any_models_available,
        commands::preload_tts_model,
        commands::toggle_tts_pause,
        commands::seek_tts_playback,
        commands::skip_tts_sentence,
        commands::set_overlay_expanded,
        commands::focus_overlay,
        commands::audio::get_available_output_devices,
        commands::audio::set_selected_output_device,
        commands::history::get_history_entries,
        commands::history::toggle_history_entry_saved,
        commands::history::get_audio_file_path,
        commands::history::delete_history_entry,
        commands::history::update_history_limit,
        commands::history::update_history_retention_period,
        commands::history::set_history_enabled,
        commands::languages::get_languages,
        commands::languages::set_auto_detect_language,
        commands::languages::add_language,
        commands::languages::remove_language,
        commands::languages::reorder_languages,
        commands::languages::set_language_voice,
        commands::languages::set_language_engine,
    ]);

    #[cfg(debug_assertions)] // <- Only export on non-release builds
    specta_builder
        .export(
            specta_typescript::Typescript::default()
                .bigint(specta_typescript::BigIntExportBehavior::Number),
            "../src/bindings.ts",
        )
        .expect("Failed to export typescript bindings");

    let builder = tauri::Builder::default()
        .device_event_filter(tauri::DeviceEventFilter::Always)
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            LogBuilder::new()
                .level(log::LevelFilter::Trace) // Set to most verbose level globally
                .max_file_size(500_000)
                .rotation_strategy(RotationStrategy::KeepOne)
                .clear_targets()
                .targets([
                    // Console output respects RUST_LOG environment variable
                    Target::new(TargetKind::Stdout).filter({
                        let console_filter = console_filter.clone();
                        move |metadata| console_filter.enabled(metadata)
                    }),
                    // File logs respect the user's settings (stored in FILE_LOG_LEVEL atomic)
                    Target::new(TargetKind::LogDir {
                        file_name: Some("parrot".into()),
                    })
                    .filter(|metadata| {
                        let file_level = FILE_LOG_LEVEL.load(Ordering::Relaxed);
                        metadata.level() <= level_filter_from_u8(file_level)
                    }),
                ])
                .build(),
        );

    #[cfg(target_os = "macos")]
    let builder = builder.plugin(tauri_nspanel::init());

    builder
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_macos_permissions::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![]),
        ))
        .setup(move |app| {
            if let Some(report) = &moved_data {
                report.log();
                old_identity::remove_startup_entry();
            }

            let settings = get_settings(app.handle());

            let tauri_log_level: tauri_plugin_log::LogLevel = settings.log_level.into();
            let file_log_level: log::Level = tauri_log_level.into();
            // Store the file log level in the atomic for the filter to use
            FILE_LOG_LEVEL.store(file_log_level.to_level_filter() as u8, Ordering::Relaxed);
            let app_handle = app.handle().clone();
            app.manage(ActionCoordinator::new(app_handle.clone()));

            let espeak_paths = resolve_bundled_espeak_ng(&app_handle);
            initialize_core_logic(&app_handle, espeak_paths);
            #[cfg(windows)]
            turn_off_browser_keys(&app_handle);

            // Show main window only if not starting hidden
            if !settings.start_hidden {
                if let Some(main_window) = app_handle.get_webview_window("main") {
                    main_window.show().unwrap();
                    main_window.set_focus().unwrap();
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                // The tray icon is always there, so closing hides to it.
                api.prevent_close();
                let _res = window.hide();
                #[cfg(target_os = "macos")]
                {
                    let res = window
                        .app_handle()
                        .set_activation_policy(tauri::ActivationPolicy::Accessory);
                    if let Err(e) = res {
                        log::error!("Failed to set activation policy: {}", e);
                    }
                }
            }
            tauri::WindowEvent::ThemeChanged(theme) => {
                log::info!("Theme changed to: {:?}", theme);
                // Update tray icon to match new theme, maintaining idle state
                tray::change_tray_icon(window.app_handle());
            }
            tauri::WindowEvent::ScaleFactorChanged { .. } => {
                // The tray menu's icons are sized for the display's scale.
                tray_menu::refresh(window.app_handle());
            }
            _ => {}
        })
        .invoke_handler(specta_builder.invoke_handler())
        .run(context)
        .expect("error while running tauri application");
}
