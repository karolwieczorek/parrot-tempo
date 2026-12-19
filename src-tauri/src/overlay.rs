//! The speaking overlay: a small always-on-top window that shows the text
//! being read. It is positioned when it appears. Hovering the pill expands
//! it into a player panel: the window then grows upward, keeping its bottom
//! edge in place, and shrinks back when the panel collapses. All animation
//! happens in CSS (SpeakingOverlay.css).

use crate::input;
use crate::settings::{self, OverlayPosition};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
};

#[cfg(not(target_os = "macos"))]
use log::debug;

#[cfg(not(target_os = "macos"))]
use tauri::WebviewWindowBuilder;

#[cfg(target_os = "macos")]
use tauri_nspanel::{tauri_panel, CollectionBehavior, PanelBuilder, PanelLevel, StyleMask};

#[cfg(target_os = "linux")]
use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
#[cfg(target_os = "linux")]
use std::env;

#[cfg(target_os = "macos")]
tauri_panel! {
    panel!(SpeakingOverlayPanel {
        config: {
            can_become_key_window: false,
            is_floating_panel: true
        }
    })
}

const OVERLAY_LABEL: &str = "speaking_overlay";
const OVERLAY_URL: &str = "src/overlay/index.html";

/// Window size in logical pixels: the 520 x 56 pill in SpeakingOverlay.css
/// plus the 16px transparent margin around it (index.html), which leaves room
/// for the pill's shadow.
const OVERLAY_WIDTH: f64 = 552.0;
const OVERLAY_HEIGHT: f64 = 88.0;
/// Window height while the 520 x 200 player panel is expanded.
const OVERLAY_EXPANDED_HEIGHT: f64 = 232.0;

/// Whether the window has its expanded height.
static OVERLAY_EXPANDED: AtomicBool = AtomicBool::new(false);

// Distance from the bottom edge to the window: the screen edge on macOS (the
// panel sits above the dock), the work area (above the taskbar or dock)
// elsewhere. The window's 16px margin is the visible gap.
const OVERLAY_BOTTOM_OFFSET: f64 = 0.0;

/// How long the fade-out in SpeakingOverlay.css takes.
const FADE_OUT: Duration = Duration::from_millis(150);

/// Incremented by every show and hide. A queued show or a delayed hide runs
/// only if no later show or hide was requested in the meantime.
static OVERLAY_GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize, Clone)]
struct ShowPayload {
    state: &'static str,
    text: Option<String>,
    /// The speed speech is generated at, for the speed chip.
    speed: f32,
    /// The app the text was read from, shown in the expanded panel.
    source: Option<String>,
}

#[cfg(target_os = "linux")]
fn update_gtk_layer_shell_anchors(overlay_window: &WebviewWindow) {
    let window_clone = overlay_window.clone();
    let _ = overlay_window.run_on_main_thread(move || {
        // Try to get the GTK window from the Tauri webview
        if let Ok(gtk_window) = window_clone.gtk_window() {
            if !gtk_window.is_layer_window() {
                return;
            }
            gtk_window.set_anchor(Edge::Bottom, true);
            gtk_window.set_anchor(Edge::Top, false);
            gtk_window.set_layer_shell_margin(Edge::Bottom, OVERLAY_BOTTOM_OFFSET as i32);
            gtk_window.set_layer_shell_margin(Edge::Top, 0);
        }
    });
}

/// Initializes GTK layer shell for Linux overlay window
/// Returns true if layer shell was successfully initialized, false otherwise
#[cfg(target_os = "linux")]
fn init_gtk_layer_shell(overlay_window: &WebviewWindow) -> bool {
    // On KDE Wayland, layer-shell init has shown protocol instability.
    // Fall back to regular always-on-top overlay behavior (as in v0.7.1).
    let is_wayland = env::var("WAYLAND_DISPLAY").is_ok()
        || env::var("XDG_SESSION_TYPE")
            .map(|v| v.eq_ignore_ascii_case("wayland"))
            .unwrap_or(false);
    let is_kde = env::var("XDG_CURRENT_DESKTOP")
        .map(|v| v.to_uppercase().contains("KDE"))
        .unwrap_or(false)
        || env::var("KDE_SESSION_VERSION").is_ok();
    if is_wayland && is_kde {
        debug!("Skipping GTK layer shell init on KDE Wayland");
        return false;
    }

    if !gtk_layer_shell::is_supported() {
        return false;
    }

    // Try to get the GTK window from the Tauri webview
    if let Ok(gtk_window) = overlay_window.gtk_window() {
        // Initialize layer shell
        gtk_window.init_layer_shell();
        gtk_window.set_layer(Layer::Overlay);
        gtk_window.set_keyboard_mode(KeyboardMode::None);
        gtk_window.set_exclusive_zone(0);

        update_gtk_layer_shell_anchors(overlay_window);

        return true;
    }
    false
}

/// Forces a window to be topmost using Win32 API (Windows only)
/// This is more reliable than Tauri's set_always_on_top which can be overridden
#[cfg(target_os = "windows")]
fn force_overlay_topmost(overlay_window: &WebviewWindow) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    };

    // Clone because run_on_main_thread takes 'static
    let overlay_clone = overlay_window.clone();

    // Make sure the Win32 call happens on the UI thread
    let _ = overlay_clone.clone().run_on_main_thread(move || {
        if let Ok(hwnd) = overlay_clone.hwnd() {
            unsafe {
                // Force Z-order: make this window topmost without changing size/pos or stealing focus
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    });
}

fn get_monitor_with_cursor(app_handle: &AppHandle) -> Option<tauri::Monitor> {
    if let Some(mouse_location) = input::get_cursor_position(app_handle) {
        if let Ok(monitors) = app_handle.available_monitors() {
            for monitor in monitors {
                let is_within =
                    is_mouse_within_monitor(mouse_location, monitor.position(), monitor.size());
                if is_within {
                    return Some(monitor);
                }
            }
        }
    }

    app_handle.primary_monitor().ok().flatten()
}

fn is_mouse_within_monitor(
    mouse_pos: (i32, i32),
    monitor_pos: &PhysicalPosition<i32>,
    monitor_size: &PhysicalSize<u32>,
) -> bool {
    let (mouse_x, mouse_y) = mouse_pos;
    let PhysicalPosition {
        x: monitor_x,
        y: monitor_y,
    } = *monitor_pos;
    let PhysicalSize {
        width: monitor_width,
        height: monitor_height,
    } = *monitor_size;

    mouse_x >= monitor_x
        && mouse_x < (monitor_x + monitor_width as i32)
        && mouse_y >= monitor_y
        && mouse_y < (monitor_y + monitor_height as i32)
}

/// Top-left corner, in logical pixels, that centers the overlay at the bottom of
/// the monitor under the cursor.
fn calculate_overlay_position(app_handle: &AppHandle) -> Option<(f64, f64)> {
    let monitor = get_monitor_with_cursor(app_handle)?;
    let scale = monitor.scale_factor();

    // Use work area for horizontal centering (respects side docks).
    let work_area = monitor.work_area();
    let work_area_width = work_area.size.width as f64 / scale;
    let work_area_x = work_area.position.x as f64 / scale;
    let x = work_area_x + (work_area_width - OVERLAY_WIDTH) / 2.0;

    // macOS: the NSPanel renders above the dock at PanelLevel::Status, so
    // float just above the screen bottom. Elsewhere, float above the
    // taskbar/dock via the work area.
    #[cfg(target_os = "macos")]
    let (bottom_y, bottom_height) = (monitor.position().y, monitor.size().height);
    #[cfg(not(target_os = "macos"))]
    let (bottom_y, bottom_height) = (work_area.position.y, work_area.size.height);
    let y = bottom_y as f64 / scale + bottom_height as f64 / scale
        - OVERLAY_HEIGHT
        - OVERLAY_BOTTOM_OFFSET;

    Some((x, y))
}

fn position_overlay(app_handle: &AppHandle, overlay_window: &WebviewWindow) {
    if let Some((x, y)) = calculate_overlay_position(app_handle) {
        let _ =
            overlay_window.set_position(tauri::Position::Logical(tauri::LogicalPosition { x, y }));
    }
}

/// Creates the speaking overlay window and keeps it hidden by default
#[cfg(not(target_os = "macos"))]
pub fn create_speaking_overlay(app_handle: &AppHandle) {
    let position = calculate_overlay_position(app_handle);

    // On Linux (Wayland), monitor detection often fails, but we don't need exact coordinates
    // for Layer Shell as we use anchors. On other platforms, we require a position.
    #[cfg(not(target_os = "linux"))]
    if position.is_none() {
        debug!("Failed to determine overlay position, not creating overlay window");
        return;
    }

    let mut builder = WebviewWindowBuilder::new(
        app_handle,
        OVERLAY_LABEL,
        WebviewUrl::App(OVERLAY_URL.into()),
    )
    .title("Speaking")
    .resizable(false)
    .focusable(false)
    .inner_size(OVERLAY_WIDTH, OVERLAY_HEIGHT)
    .shadow(false)
    .maximizable(false)
    .minimizable(false)
    .closable(false)
    .accept_first_mouse(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .transparent(true)
    .focused(false)
    .visible(false);

    if let Some((x, y)) = position {
        builder = builder.position(x, y);
    }

    match builder.build() {
        #[cfg(target_os = "linux")]
        Ok(window) => {
            if init_gtk_layer_shell(&window) {
                debug!("GTK layer shell initialized for overlay window");
            } else {
                debug!("GTK layer shell not available, falling back to regular window");
                // GTK keeps non-resizable windows at least as big as the
                // webview's natural size (200 px tall), so the overlay could
                // not shrink to fit. Layer-shell surfaces stop drawing when
                // resizable, so only regular windows get this.
                let size = tauri::Size::Logical(tauri::LogicalSize {
                    width: OVERLAY_WIDTH,
                    height: OVERLAY_HEIGHT,
                });
                let _ = window.set_resizable(true);
                let _ = window.set_min_size(Some(size));
                let _ = window.set_max_size(Some(size));
                let _ = window.set_size(size);
            }
            debug!("Speaking overlay window created successfully (hidden)");
        }
        #[cfg(not(target_os = "linux"))]
        Ok(_) => {
            debug!("Speaking overlay window created successfully (hidden)");
        }
        Err(e) => {
            debug!("Failed to create speaking overlay window: {}", e);
        }
    }
}

/// Creates the speaking overlay panel and keeps it hidden by default (macOS)
#[cfg(target_os = "macos")]
pub fn create_speaking_overlay(app_handle: &AppHandle) {
    let Some((x, y)) = calculate_overlay_position(app_handle) else {
        log::error!("Failed to determine overlay position, not creating overlay panel");
        return;
    };
    // PanelBuilder creates a Tauri window then converts it to NSPanel.
    // The window remains registered, so get_webview_window() still works.
    match PanelBuilder::<_, SpeakingOverlayPanel>::new(app_handle, OVERLAY_LABEL)
        .url(WebviewUrl::App(OVERLAY_URL.into()))
        .title("Speaking")
        .position(tauri::Position::Logical(tauri::LogicalPosition { x, y }))
        .level(PanelLevel::Status)
        .size(tauri::Size::Logical(tauri::LogicalSize {
            width: OVERLAY_WIDTH,
            height: OVERLAY_HEIGHT,
        }))
        .has_shadow(false)
        .transparent(true)
        .no_activate(true)
        // Clicking the overlay's buttons must not activate Parrot, which
        // would bring the main window forward.
        .style_mask(StyleMask::empty().borderless().nonactivating_panel())
        .corner_radius(0.0)
        .with_window(|w| w.decorations(false).transparent(true).focusable(false))
        .collection_behavior(
            CollectionBehavior::new()
                .can_join_all_spaces()
                .full_screen_auxiliary(),
        )
        .build()
    {
        Ok(panel) => panel.hide(),
        Err(e) => log::error!("Failed to create speaking overlay panel: {}", e),
    }
}

/// Shows "Preparing speech..." while the first sentence is synthesized.
/// `source` is the app the text comes from.
pub fn show_processing_overlay(app_handle: &AppHandle, source: Option<String>) {
    show_overlay(app_handle, "processing", None, source);
}

/// Shows the text being spoken.
pub fn show_speaking_overlay(app_handle: &AppHandle, text: Option<String>) {
    show_overlay(app_handle, "speaking", text, None);
}

/// How long "Nothing selected" stays up.
const NOTHING_SELECTED_FOR: std::time::Duration = std::time::Duration::from_millis(1600);

/// Says briefly that there was no selection to read, then hides, unless the
/// overlay was shown for something else in the meantime.
pub fn show_nothing_selected(app_handle: &AppHandle) {
    let generation = show_overlay(app_handle, "nothing-selected", None, None);
    let app = app_handle.clone();
    std::thread::spawn(move || {
        std::thread::sleep(NOTHING_SELECTED_FOR);
        if OVERLAY_GENERATION.load(Ordering::SeqCst) == generation {
            hide_speaking_overlay(&app);
        }
    });
}

/// Shows the overlay and returns the generation this showing has.
fn show_overlay(
    app_handle: &AppHandle,
    state: &'static str,
    text: Option<String>,
    source: Option<String>,
) -> u64 {
    let generation = OVERLAY_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app_handle.clone();
    // Callers run on worker threads, but monitor and window queries go
    // through GDK/Xlib, which crashes on X11 when used off the main thread.
    let _ = app_handle.run_on_main_thread(move || {
        if OVERLAY_GENERATION.load(Ordering::SeqCst) != generation {
            return;
        }
        if settings::get_settings(&app).overlay_position == OverlayPosition::None {
            return;
        }
        let Some(window) = app.get_webview_window(OVERLAY_LABEL) else {
            return;
        };
        // Position only when appearing, so the overlay stays on its monitor
        // while speaking even if the cursor moves to another one.
        if !window.is_visible().unwrap_or(false) {
            if OVERLAY_EXPANDED.swap(false, Ordering::SeqCst) {
                let _ = window.set_size(tauri::Size::Logical(tauri::LogicalSize {
                    width: OVERLAY_WIDTH,
                    height: OVERLAY_HEIGHT,
                }));
            }
            position_overlay(&app, &window);
        }
        let _ = window.show();
        #[cfg(target_os = "windows")]
        force_overlay_topmost(&window);
        let speed = settings::get_settings(&app).tts_speed;
        let _ = window.emit(
            "show-overlay",
            ShowPayload {
                state,
                text,
                speed,
                source,
            },
        );
    });
    generation
}

/// Fades the overlay out, then hides its window unless it was shown again
/// in the meantime.
pub fn hide_speaking_overlay(app_handle: &AppHandle) {
    let generation = OVERLAY_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || {
        if OVERLAY_GENERATION.load(Ordering::SeqCst) != generation {
            return;
        }
        let Some(window) = app.get_webview_window(OVERLAY_LABEL) else {
            return;
        };
        let _ = window.emit("hide-overlay", ());
        std::thread::spawn(move || {
            std::thread::sleep(FADE_OUT);
            let target = window.clone();
            let _ = window.run_on_main_thread(move || {
                if OVERLAY_GENERATION.load(Ordering::SeqCst) == generation {
                    release_overlay_focus(&target);
                    let _ = target.hide();
                }
            });
        });
    });
}

/// Shows a caption while speaking.
pub fn show_overlay_caption(app_handle: &AppHandle, caption: &str) {
    let _ = app_handle.emit_to(OVERLAY_LABEL, "overlay-text", caption);
}

/// Sends the overlay playback progress (see `PlaybackProgress` in managers/tts.rs).
pub fn emit_overlay_progress<T: Serialize + Clone>(app_handle: &AppHandle, progress: &T) {
    let _ = app_handle.emit_to(OVERLAY_LABEL, "overlay-progress", progress.clone());
}

/// Grows the overlay window upward for the expanded player panel, or shrinks
/// it back to the pill, keeping its bottom edge where it is.
pub fn set_overlay_expanded(app_handle: &AppHandle, expanded: bool) {
    let app = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || {
        let Some(window) = app.get_webview_window(OVERLAY_LABEL) else {
            return;
        };
        if OVERLAY_EXPANDED.swap(expanded, Ordering::SeqCst) == expanded {
            return;
        }
        if !expanded {
            release_overlay_focus(&window);
        }
        let (Ok(position), Ok(size), Ok(scale)) = (
            window.outer_position(),
            window.outer_size(),
            window.scale_factor(),
        ) else {
            return;
        };
        let logical_height = if expanded {
            OVERLAY_EXPANDED_HEIGHT
        } else {
            OVERLAY_HEIGHT
        };
        let height = (logical_height * scale).round() as i32;
        let width = size.width as i32;
        let y = position.y + size.height as i32 - height;
        resize_overlay(&window, position.x, y, width, height);
    });
}

/// Moves and resizes the window in one step, so its bottom edge doesn't jump.
#[cfg(target_os = "windows")]
fn resize_overlay(window: &WebviewWindow, x: i32, y: i32, width: i32, height: i32) {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn resize_overlay(window: &WebviewWindow, x: i32, y: i32, width: i32, height: i32) {
    let _ = window.set_size(tauri::Size::Physical(PhysicalSize {
        width: width as u32,
        height: height as u32,
    }));
    let _ = window.set_position(tauri::Position::Physical(PhysicalPosition { x, y }));
}

/// The window that had keyboard focus before the overlay took it.
#[cfg(target_os = "windows")]
static FOCUS_BEFORE_OVERLAY: std::sync::atomic::AtomicIsize =
    std::sync::atomic::AtomicIsize::new(0);

/// Gives the overlay keyboard focus, for its keyboard shortcuts. The overlay
/// never takes focus on its own, only when the expanded panel is clicked.
pub fn focus_overlay(app_handle: &AppHandle) {
    let app = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || {
        let Some(window) = app.get_webview_window(OVERLAY_LABEL) else {
            return;
        };
        if window.is_focused().unwrap_or(false) {
            return;
        }
        #[cfg(target_os = "windows")]
        {
            use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
            let foreground = unsafe { GetForegroundWindow() };
            let ours = window.hwnd().map(|h| h == foreground).unwrap_or(false);
            if !ours && !foreground.is_invalid() {
                FOCUS_BEFORE_OVERLAY.store(foreground.0 as isize, Ordering::SeqCst);
            }
        }
        let _ = window.set_focusable(true);
        let _ = window.set_focus();
    });
}

/// Makes the overlay unfocusable again and, if it has focus, gives focus
/// back to the window that had it before. Runs on the main thread.
fn release_overlay_focus(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};
        let previous = FOCUS_BEFORE_OVERLAY.swap(0, Ordering::SeqCst);
        let foreground = unsafe { GetForegroundWindow() };
        let focused = window.hwnd().map(|h| h == foreground).unwrap_or(false);
        if focused && previous != 0 {
            unsafe {
                let _ = SetForegroundWindow(HWND(previous as *mut std::ffi::c_void));
            }
        }
    }
    let _ = window.set_focusable(false);
}
