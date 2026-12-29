use crate::managers::tts::TTSManager;
use crate::overlay::show_processing_overlay;
use log::{debug, warn};
use std::sync::Arc;
#[cfg(any(target_os = "macos", windows))]
use tauri::image::Image;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;

const SHORTCUT_SETTLE_DELAY_MS: u64 = 40;
/// After the tray menu closes, the app it covered needs longer to take the
/// keyboard back.
const MENU_SETTLE_DELAY_MS: u64 = 150;

/// Pauses or resumes speech and tells the overlay.
pub fn toggle_pause(app: &AppHandle) {
    if let Some(speech) = app.try_state::<Arc<TTSManager>>() {
        if let Ok(is_paused) = speech.toggle_pause() {
            if let Some(overlay_window) = app.get_webview_window("speaking_overlay") {
                let _ = overlay_window.emit("tts-pause-state", is_paused);
            }
        }
    }
}

/// How long to wait for the app to put the copied selection on the clipboard.
#[cfg(any(target_os = "macos", windows))]
const COPY_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(300);

/// The clipboard change count, which the OS increments on every clipboard write.
#[cfg(target_os = "macos")]
fn clipboard_change_count() -> i64 {
    objc2_app_kit::NSPasteboard::generalPasteboard().changeCount() as i64
}

#[cfg(windows)]
fn clipboard_change_count() -> i64 {
    // SAFETY: takes no arguments and only reads a counter.
    i64::from(unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() })
}

/// Calls `f` every 10 ms until it returns `Some`, or returns `None` after `timeout`.
#[cfg(any(target_os = "macos", windows))]
fn poll_until<T>(timeout: std::time::Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if let Some(value) = f() {
            return Some(value);
        }
        if std::time::Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn send_copy(app: &AppHandle) -> Option<()> {
    use crate::input::{send_copy_ctrl_c, EnigoState};
    let enigo_state = app.try_state::<EnigoState>()?;
    let mut enigo = enigo_state.0.lock().ok()?;
    send_copy_ctrl_c(&mut enigo).ok()
}

/// What was on the clipboard before the selection was copied.
#[cfg(any(target_os = "macos", windows))]
enum SavedClipboard {
    Text(String),
    Image(Image<'static>),
    /// Nothing, or something that can't be put back, such as files.
    Other,
}

#[cfg(any(target_os = "macos", windows))]
impl SavedClipboard {
    /// Reads the image only when there is no text: that decodes all of it,
    /// which would slow every read down.
    fn new(text: Option<String>, read_image: impl FnOnce() -> Option<Image<'static>>) -> Self {
        match text.filter(|text| !text.is_empty()) {
            Some(text) => Self::Text(text),
            None => read_image().map_or(Self::Other, Self::Image),
        }
    }

    fn restore(self, app: &AppHandle) {
        let clipboard = app.clipboard();
        let restored = match self {
            Self::Text(text) => clipboard.write_text(text),
            Self::Image(image) => clipboard.write_image(&image),
            // Don't leave the selection behind.
            Self::Other => clipboard.clear(),
        };
        if let Err(e) = restored {
            warn!("Couldn't put the clipboard back: {e}");
        }
    }
}

/// Copies the selection and reads it from the clipboard. Apps clear the
/// clipboard before writing, so this waits for text, not just a changed count.
/// If the copy changed the clipboard, the previous text or image is put back.
#[cfg(any(target_os = "macos", windows))]
fn copy_selection(app: &AppHandle) -> Option<String> {
    let clipboard = app.clipboard();
    let previous = SavedClipboard::new(clipboard.read_text().ok(), || {
        clipboard.read_image().ok().map(Image::to_owned)
    });
    let before = clipboard_change_count();

    send_copy(app)?;
    let copied = poll_until(COPY_TIMEOUT, || {
        if clipboard_change_count() == before {
            return None;
        }
        let text = clipboard.read_text().ok()?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_string())
    });

    if clipboard_change_count() != before {
        previous.restore(app);
    }
    copied
}

/// Without a clipboard change count, a sentinel written before the copy shows
/// whether the copy replaced it.
#[cfg(not(any(target_os = "macos", windows)))]
fn copy_selection(app: &AppHandle) -> Option<String> {
    let clipboard = app.clipboard();
    let previous_clipboard = clipboard.read_text().ok();
    let restore_clipboard = |value: Option<String>| {
        let restore_value = value.unwrap_or_default();
        let _ = clipboard.write_text(restore_value);
    };

    let sentinel = format!(
        "__PARROT_SELECTION_PROBE_{}__",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| d.as_millis())
            .unwrap_or_default()
    );
    let _ = clipboard.write_text(&sentinel);

    if send_copy(app).is_none() {
        restore_clipboard(previous_clipboard);
        return None;
    }

    std::thread::sleep(std::time::Duration::from_millis(120));
    let copied_text = clipboard.read_text().ok();

    restore_clipboard(previous_clipboard);

    copied_text_from_probe(copied_text, &sentinel)
}

/// Returns the copied text, or `None` if the copy left the probe sentinel (or nothing) behind.
#[cfg(not(any(target_os = "macos", windows)))]
fn copied_text_from_probe(copied_text: Option<String>, sentinel: &str) -> Option<String> {
    let copied = copied_text?.trim().to_string();
    if copied.is_empty() || copied == sentinel {
        None
    } else {
        Some(copied)
    }
}

/// On Wayland, enigo's synthetic Ctrl+C only reaches XWayland windows, so native
/// Wayland apps never copy. Fall back to the PRIMARY selection, which Wayland apps
/// update whenever the user highlights text.
fn prefer_copied_then_primary(
    copied: Option<String>,
    read_primary: impl FnOnce() -> Option<String>,
) -> Option<String> {
    copied.or_else(|| {
        read_primary()
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty())
    })
}

/// PRIMARY keeps its last value after text is deselected, so it is only used where
/// Ctrl+C cannot work. On X11 a failed Ctrl+C really means nothing is selected.
#[cfg(target_os = "linux")]
fn is_wayland_session(wayland_display: Option<&str>, session_type: Option<&str>) -> bool {
    wayland_display.is_some_and(|display| !display.is_empty())
        || session_type.is_some_and(|kind| kind.eq_ignore_ascii_case("wayland"))
}

#[cfg(target_os = "linux")]
fn read_primary_selection() -> Option<String> {
    use arboard::{Clipboard, GetExtLinux, LinuxClipboardKind};

    let wayland_display = std::env::var("WAYLAND_DISPLAY").ok();
    let session_type = std::env::var("XDG_SESSION_TYPE").ok();
    if !is_wayland_session(wayland_display.as_deref(), session_type.as_deref()) {
        return None;
    }

    let mut clipboard = Clipboard::new().ok()?;
    clipboard
        .get()
        .clipboard(LinuxClipboardKind::Primary)
        .text()
        .ok()
}

#[cfg(not(target_os = "linux"))]
fn read_primary_selection() -> Option<String> {
    None
}

fn get_selected_text_with_fallback(app: &AppHandle) -> Option<String> {
    let copied = copy_selection(app);
    if copied.is_none() {
        debug!("Copy produced no text");
    }
    prefer_copied_then_primary(copied, read_primary_selection)
}

/// Speaks the selected text, or stops speech if it's already running.
pub fn speak_selection(app: &AppHandle) {
    let speech = Arc::clone(&app.state::<Arc<TTSManager>>());
    let Some(request_id) = speech.begin_request_or_toggle_stop() else {
        return;
    };
    speak_copied_selection(app, speech, request_id, SHORTCUT_SETTLE_DELAY_MS);
}

/// Speaks the selected text of the app in front, replacing any speech in
/// progress (the tray menu's "Read selection").
pub fn read_selection(app: &AppHandle) {
    let speech = Arc::clone(&app.state::<Arc<TTSManager>>());
    speech.stop();
    let Some(request_id) = speech.begin_request_or_toggle_stop() else {
        return;
    };
    speak_copied_selection(app, speech, request_id, MENU_SETTLE_DELAY_MS);
}

/// Copies the selection after `settle_ms` and speaks it for `request_id`.
fn speak_copied_selection(
    app: &AppHandle,
    speech: Arc<TTSManager>,
    request_id: u64,
    settle_ms: u64,
) {
    speech.initiate_model_load();
    let app_handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(settle_ms));
        // The window with the selection is still in front.
        let source = crate::source_app::foreground_app_name();

        match get_selected_text_with_fallback(&app_handle) {
            Some(text) => {
                if !speech.is_request_active(request_id) {
                    return;
                }
                // Show overlay only after grabbing text — showing it before
                // the copy causes WM_ACTIVATE to steal focus from the source
                // app on Windows, so the injected Ctrl+C lands in the overlay
                // instead of the text the user had selected.
                show_processing_overlay(&app_handle, source);
                debug!("Speaking {} chars via TTS", text.len());
                speech.speak(text, request_id);
            }
            None => {
                if !speech.stop_if_request_active(request_id) {
                    return;
                }
                debug!("No selected text found for TTS hotkey");
                crate::overlay::show_nothing_selected(&app_handle);
                let _ = app_handle.emit("tts-no-selection", ());
            }
        }
    });
}

/// Reads `text` taken from `source` without copying a selection (the tray's
/// selection snapshot, the clipboard, the last text), replacing any speech
/// in progress. Shows the same overlay as the speak shortcut.
pub fn speak_text(app: &AppHandle, text: &str, source: Option<String>) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let speech = Arc::clone(&app.state::<Arc<TTSManager>>());
    speech.stop();
    let Some(request_id) = speech.begin_request_or_toggle_stop() else {
        return;
    };
    speech.initiate_model_load();
    show_processing_overlay(app, source);
    debug!("Speaking {} chars from the tray", text.len());
    speech.speak(text.to_string(), request_id);
}

/// Stops the reading, if there is one.
pub fn stop_reading(app: &AppHandle) {
    if let Some(speech) = app.try_state::<Arc<TTSManager>>() {
        speech.stop();
    }
}

/// Reads the text on the clipboard.
pub fn read_clipboard(app: &AppHandle) {
    let text = app.clipboard().read_text().unwrap_or_default();
    if text.trim().is_empty() {
        let _ = app.emit("tts-error", "The clipboard has no text to read.");
        return;
    }
    speak_text(app, &text, Some("Clipboard".to_string()));
}

/// Reads the text that was read last once more.
pub fn read_last_text(app: &AppHandle) {
    match app.state::<Arc<TTSManager>>().last_text() {
        Some(text) => speak_text(app, &text, None),
        None => warn!("There is no last text to read again."),
    }
}

#[cfg(test)]
mod tests {
    use super::prefer_copied_then_primary;

    #[test]
    #[cfg(any(target_os = "macos", windows))]
    fn poll_until_returns_the_first_value() {
        use super::poll_until;
        use std::time::Duration;

        let mut calls = 0;
        let value = poll_until(Duration::from_millis(100), || {
            calls += 1;
            (calls == 3).then_some("text")
        });
        assert_eq!(value, Some("text"));
        assert_eq!(calls, 3);
    }

    #[test]
    #[cfg(any(target_os = "macos", windows))]
    fn poll_until_gives_up_after_the_timeout() {
        use super::poll_until;
        use std::time::Duration;

        assert_eq!(poll_until(Duration::from_millis(30), || None::<()>), None);
    }

    #[test]
    #[cfg(any(target_os = "macos", windows))]
    fn saves_the_clipboards_text_or_else_its_image() {
        use super::{Image, SavedClipboard};

        let image = || Some(Image::new_owned(vec![1, 2, 3, 4], 1, 1));

        let text = SavedClipboard::new(Some("copied".into()), || {
            panic!("the image must not be read when there is text")
        });
        assert!(matches!(text, SavedClipboard::Text(text) if text == "copied"));

        for no_text in [None, Some(String::new())] {
            let saved = SavedClipboard::new(no_text, image);
            assert!(matches!(saved, SavedClipboard::Image(image) if image.rgba() == [1, 2, 3, 4]));
        }

        assert!(matches!(
            SavedClipboard::new(None, || None),
            SavedClipboard::Other
        ));
    }

    #[test]
    #[cfg(not(any(target_os = "macos", windows)))]
    fn probe_rejects_unchanged_sentinel_and_blank_text() {
        use super::copied_text_from_probe;

        assert_eq!(
            copied_text_from_probe(Some("__probe__".into()), "__probe__"),
            None
        );
        assert_eq!(
            copied_text_from_probe(Some("  \n ".into()), "__probe__"),
            None
        );
        assert_eq!(copied_text_from_probe(None, "__probe__"), None);
        assert_eq!(
            copied_text_from_probe(Some("  hello world \n".into()), "__probe__"),
            Some("hello world".into())
        );
    }

    #[test]
    fn copied_text_wins_without_reading_primary() {
        let selection = prefer_copied_then_primary(Some("copied".into()), || {
            panic!("PRIMARY must not be read when Ctrl+C worked")
        });
        assert_eq!(selection, Some("copied".into()));
    }

    #[test]
    fn falls_back_to_primary_selection_when_copy_fails() {
        let selection = prefer_copied_then_primary(None, || Some("  highlighted text \n".into()));
        assert_eq!(selection, Some("highlighted text".into()));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn primary_fallback_is_wayland_only() {
        use super::is_wayland_session;
        assert!(is_wayland_session(Some("wayland-1"), None));
        assert!(is_wayland_session(None, Some("wayland")));
        assert!(!is_wayland_session(None, Some("x11")));
        assert!(!is_wayland_session(Some(""), None));
        assert!(!is_wayland_session(None, None));
    }

    #[test]
    fn empty_primary_selection_is_no_selection() {
        assert_eq!(
            prefer_copied_then_primary(None, || Some("   ".into())),
            None
        );
        assert_eq!(prefer_copied_then_primary(None, || None), None);
    }
}
