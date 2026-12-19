//! Watches other apps' text selection through UI Automation so the tray icon
//! can turn into a play button and read the selection in one click (Windows).
//!
//! One thread owns UI Automation and the tray icon's state: it polls the
//! focused app every 400 ms and handles tray events in the order they come,
//! so a hover snapshot is always taken before the click that uses it. Only
//! the taskbar and Parrot's own windows take focus on a tray click, and
//! while they're in front the last selection is kept.
//!
//! Privacy: selected text stays in memory only. It is never logged or saved;
//! the tray shows at most its word count and the app's name.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use log::{debug, warn};
use tauri::image::Image;
use tauri::tray::TrayIcon;
use tauri::{AppHandle, Manager};

use windows::core::Interface;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationTextPattern,
    IUIAutomationTreeWalker, UIA_DocumentControlTypeId, UIA_TextPatternId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, IsWindow, SetForegroundWindow,
};

use crate::actions;
use crate::managers::tts::{ReadingPhase, TTSManager};
use crate::tray::{self, LeftClick, SelectionSummary, TrayIconKind, TrayView};

const POLL_INTERVAL: Duration = Duration::from_millis(400);
/// The most text one poll reads. A bigger selection still shows the play
/// button; hovering the tray icon reads it whole.
const POLL_MAX_CHARS: i32 = 100_000;
const SNAPSHOT_MAX_CHARS: i32 = 2_000_000;
/// How long a cross-process UI Automation call may take before it gives up,
/// so a hung app can't stall the watcher.
const UIA_TIMEOUT_MS: u32 = 1_000;
/// How far up from the focused element to look for the page or document
/// that holds the selection.
const MAX_ANCESTORS: usize = 25;
/// A double click sends two clicks; the second one must not undo the first.
const CLICK_DEBOUNCE: Duration = Duration::from_millis(500);

/// Windows that take focus when the tray is clicked. While one of them is in
/// front, the last selection is kept.
const SHELL_WINDOW_CLASSES: &[&str] = &[
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "XamlExplorerHostIslandWindow",
];

enum Command {
    /// The pointer entered the tray icon: take a fresh snapshot now, before
    /// a click moves focus to the taskbar.
    Enter,
    /// A left click on the tray icon (button released).
    LeftClick,
    /// "Read selection" in the tray menu.
    ReadSelection,
    /// Redraw the icon, after a theme change.
    Redraw,
}

/// Handle to the watcher thread, kept in Tauri's state.
pub struct SelectionWatcher {
    tx: Sender<Command>,
    enabled: Arc<AtomicBool>,
}

impl SelectionWatcher {
    /// Starts the watcher thread. The tray icon must already be managed.
    pub fn start(app: &AppHandle, enabled: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let enabled = Arc::new(AtomicBool::new(enabled));
        let app = app.clone();
        let thread_enabled = Arc::clone(&enabled);
        std::thread::Builder::new()
            .name("selection-watcher".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let mut watcher = Watcher::new(app, thread_enabled);
                    watcher.update_tray();
                    loop {
                        match rx.recv_timeout(POLL_INTERVAL) {
                            Ok(Command::Enter) => {
                                debug!("Pointer entered the tray icon");
                                watcher.poll(SNAPSHOT_MAX_CHARS);
                                watcher.hover = watcher.live.clone();
                            }
                            Ok(Command::LeftClick) => watcher.click(),
                            Ok(Command::ReadSelection) => watcher.read_selection(),
                            Ok(Command::Redraw) => watcher.applied = None,
                            Err(RecvTimeoutError::Timeout) => watcher.poll(POLL_MAX_CHARS),
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                        watcher.update_tray();
                    }
                }));
                if let Err(e) = result {
                    log::error!("Selection watcher panicked: {e:?}");
                }
            })
            .expect("failed to start the selection watcher");
        Self { tx, enabled }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn pointer_entered(&self) {
        let _ = self.tx.send(Command::Enter);
    }

    pub fn left_clicked(&self) {
        let _ = self.tx.send(Command::LeftClick);
    }

    /// Reads the selection of the app the user was in before the tray menu.
    pub fn read_selection(&self) {
        let _ = self.tx.send(Command::ReadSelection);
    }

    pub fn redraw(&self) {
        let _ = self.tx.send(Command::Redraw);
    }
}

/// Another app's selection. Only `words` and `app` ever leave this module.
#[derive(Clone)]
struct Selection {
    text: String,
    words: usize,
    app: Option<String>,
    fingerprint: u64,
}

impl Selection {
    fn summary(&self) -> SelectionSummary<'_> {
        SelectionSummary {
            words: self.words,
            app: self.app.as_deref(),
            fingerprint: self.fingerprint,
        }
    }
}

struct Watcher {
    app: AppHandle,
    enabled: Arc<AtomicBool>,
    uia: Option<Uia>,
    /// The selection the last poll saw.
    live: Option<Selection>,
    /// The selection when the pointer entered the tray icon.
    hover: Option<Selection>,
    /// The last window in front that wasn't Parrot's or the taskbar's.
    last_window: Option<isize>,
    /// The window whose app last reported that nothing is selected in it.
    empty_in: Option<isize>,
    /// The selection when the current reading started.
    reading_fingerprint: Option<u64>,
    last_phase: ReadingPhase,
    /// What the tray shows now; `None` forces a redraw.
    applied: Option<TrayView>,
    last_click: Option<Instant>,
    /// The last process looked up and its app name.
    app_name_cache: Option<(u32, Option<String>)>,
}

impl Watcher {
    fn new(app: AppHandle, enabled: Arc<AtomicBool>) -> Self {
        let uia = match Uia::new() {
            Ok(uia) => Some(uia),
            Err(e) => {
                warn!("UI Automation is unavailable, the tray can't follow the selection: {e}");
                None
            }
        };
        Self {
            app,
            enabled,
            uia,
            live: None,
            hover: None,
            last_window: None,
            empty_in: None,
            reading_fingerprint: None,
            last_phase: ReadingPhase::Idle,
            applied: None,
            last_click: None,
            app_name_cache: None,
        }
    }

    fn phase(&self) -> ReadingPhase {
        self.app
            .try_state::<Arc<TTSManager>>()
            .map(|speech| speech.reading_phase())
            .unwrap_or(ReadingPhase::Idle)
    }

    /// Reads the focused app's selection into `live`.
    fn poll(&mut self, max_chars: i32) {
        let foreground = foreground_window_to_watch();
        if let Some((window, _)) = foreground {
            self.last_window = Some(window);
        }
        if !self.enabled.load(Ordering::Relaxed) {
            self.live = None;
            self.hover = None;
            self.empty_in = None;
            return;
        }
        let Some(uia) = &self.uia else {
            return;
        };
        let Some((window, pid)) = foreground else {
            // Parrot or the taskbar is in front: keep what was selected.
            return;
        };
        let text = match uia.selection(max_chars) {
            UiaSelection::Text(text) => text,
            other => {
                let empty = matches!(other, UiaSelection::Empty);
                self.empty_in = empty.then_some(window);
                if empty {
                    // The app says nothing is selected now, so an older
                    // snapshot is out of date.
                    self.hover = None;
                }
                if self.live.take().is_some() {
                    debug!("Selection cleared");
                }
                return;
            }
        };
        self.empty_in = None;
        let fingerprint = fingerprint(&text);
        if self
            .hover
            .as_ref()
            .is_some_and(|hover| hover.fingerprint != fingerprint)
        {
            self.hover = None;
        }
        if self.live.as_ref().map(|s| s.fingerprint) == Some(fingerprint) {
            return;
        }
        let app = self.app_name(pid);
        debug!(
            "Selection of {} words in {}",
            text.split_whitespace().count(),
            app.as_deref().unwrap_or("an unnamed app")
        );
        self.live = Some(Selection {
            words: text.split_whitespace().count(),
            text,
            app,
            fingerprint,
        });
    }

    fn app_name(&mut self, pid: u32) -> Option<String> {
        if let Some((cached_pid, name)) = &self.app_name_cache {
            if *cached_pid == pid {
                return name.clone();
            }
        }
        let name = crate::source_app::app_name_for_pid(pid);
        self.app_name_cache = Some((pid, name.clone()));
        name
    }

    fn view(&self, selection: Option<&Selection>) -> TrayView {
        tray::tray_view(
            self.phase(),
            selection.map(Selection::summary),
            self.reading_fingerprint,
        )
    }

    fn click(&mut self) {
        let now = Instant::now();
        if self
            .last_click
            .is_some_and(|last| now.duration_since(last) < CLICK_DEBOUNCE)
        {
            debug!("Tray click ignored: too soon after the last one");
            return;
        }
        self.last_click = Some(now);
        // A snapshot serves one click at most, so it can never stand in for
        // a newer selection later.
        let hover = self.hover.take();

        // Entering the tray icon refreshed `live` too, so it's the newest;
        // the snapshot covers a click that took focus before the click event
        // got here.
        let from_hover = self.live.is_none() && hover.is_some();
        let selection = self.live.clone().or(hover);
        let view = self.view(selection.as_ref());
        debug!(
            "Tray click: {:?} while {:?} ({} words, from {})",
            view.left_click,
            self.phase(),
            selection.as_ref().map_or(0, |s| s.words),
            if from_hover { "hover" } else { "last poll" },
        );
        match (view.left_click, selection) {
            (LeftClick::Read, Some(selection)) => {
                debug!("Tray click reads {} selected words", selection.words);
                actions::speak_text(&self.app, &selection.text, selection.app.clone());
                self.reading_fingerprint = Some(selection.fingerprint);
                self.last_phase = ReadingPhase::Preparing;
            }
            (LeftClick::TogglePause, _) => actions::toggle_pause(&self.app),
            (LeftClick::Stop, _) => {
                if let Some(speech) = self.app.try_state::<Arc<TTSManager>>() {
                    speech.stop();
                }
            }
            (LeftClick::Read, None) | (LeftClick::TryRead, _) => self.read_unseen_selection(),
        }
    }

    /// "Read selection" in the tray menu. The menu took the keyboard focus,
    /// so the selection seen before it opened is read, else the one the app
    /// can still give.
    fn read_selection(&mut self) {
        let selection = self.live.clone().or(self.hover.take());
        debug!(
            "Tray menu reads the selection: {}",
            match &selection {
                Some(selection) => format!("{} words seen", selection.words),
                None => "none seen".to_string(),
            }
        );
        match selection {
            Some(selection) => {
                actions::speak_text(&self.app, &selection.text, selection.app.clone());
                self.reading_fingerprint = Some(selection.fingerprint);
                self.last_phase = ReadingPhase::Preparing;
            }
            None => self.read_unseen_selection(),
        }
    }

    /// Reads a selection the watcher didn't see. When the app reports its
    /// text and nothing is selected, there is nothing to read: copying would
    /// only send Ctrl+C to it, which stops the running program in a
    /// terminal. Otherwise (the app doesn't report its text, or watching is
    /// off) the app that was in front gets the focus back and is asked to
    /// copy, as the shortcut does.
    fn read_unseen_selection(&mut self) {
        if self.empty_in.is_some() && self.empty_in == self.last_window {
            debug!("Nothing is selected in the app in front");
            crate::overlay::show_nothing_selected(&self.app);
            return;
        }
        debug!("No selection seen, copying");
        if let Some(window) = self.last_window {
            let window = HWND(window as *mut std::ffi::c_void);
            // SAFETY: plain Win32 calls on a handle that is checked first.
            unsafe {
                if IsWindow(Some(window)).as_bool() {
                    let _ = SetForegroundWindow(window);
                }
            }
        }
        actions::read_selection(&self.app);
    }

    /// Follows speech and shows the right icon, tooltip and click behavior.
    fn update_tray(&mut self) {
        let phase = self.phase();
        if phase == ReadingPhase::Idle {
            self.reading_fingerprint = None;
        } else if self.last_phase == ReadingPhase::Idle {
            // Reading started elsewhere (the shortcut): what's selected now
            // is most likely what is being read.
            self.reading_fingerprint = self.live.as_ref().map(|s| s.fingerprint);
        }
        self.last_phase = phase;

        let view = self.view(self.live.as_ref());
        if self.applied.as_ref() == Some(&view) {
            return;
        }
        let Some(tray) = self.app.try_state::<TrayIcon>() else {
            return;
        };
        let old = self.applied.take();
        if old.as_ref().map(|v| v.icon) != Some(view.icon) {
            if let Some(icon) = self.load_icon(view.icon) {
                let _ = tray.set_icon(Some(icon));
            }
        }
        if old.as_ref().map(|v| &v.tooltip) != Some(&view.tooltip) {
            let _ = tray.set_tooltip(Some(&view.tooltip));
        }
        self.applied = Some(view);
    }

    fn load_icon(&self, kind: TrayIconKind) -> Option<Image<'static>> {
        // 16 px fits a 100% display; anything bigger downscales the 32 px one.
        let large = self
            .app
            .primary_monitor()
            .ok()
            .flatten()
            .is_some_and(|monitor| monitor.scale_factor() > 1.0);
        let path = tray::icon_path_for(kind, large);
        let resolved = self
            .app
            .path()
            .resolve(path, tauri::path::BaseDirectory::Resource)
            .ok()?;
        match Image::from_path(&resolved) {
            Ok(image) => Some(image),
            Err(e) => {
                warn!("Failed to load tray icon {path}: {e}");
                None
            }
        }
    }
}

fn fingerprint(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// The foreground window and its process, unless it's Parrot or the taskbar.
fn foreground_window_to_watch() -> Option<(isize, u32)> {
    // SAFETY: plain Win32 calls; the class name buffer outlives the call.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(window, &mut class);
        let class = String::from_utf16_lossy(&class[..len.max(0) as usize]);
        if SHELL_WINDOW_CLASSES.contains(&class.as_str()) {
            return None;
        }
        Some((window.0 as isize, pid))
    }
}

/// What UI Automation says about the focused app's selection.
enum UiaSelection {
    Text(String),
    /// The app reports its text, and nothing is selected.
    Empty,
    /// The app doesn't report its text, so there may be a selection.
    Unknown,
}

/// The text patterns that may hold the focused element's selection: its own
/// and its ancestors' up to the page or document it is in. Walking up costs
/// one call per level, so the list is kept while focus stays put.
struct PatternCache {
    focused: IUIAutomationElement,
    patterns: Vec<IUIAutomationTextPattern>,
}

struct Uia {
    automation: IUIAutomation,
    walker: Option<IUIAutomationTreeWalker>,
    cache: std::cell::RefCell<Option<PatternCache>>,
}

impl Uia {
    fn new() -> windows::core::Result<Self> {
        // SAFETY: COM is initialized for this thread before any COM call, and
        // every interface is used only through windows-rs wrappers.
        unsafe {
            // Already initialized is fine too.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(automation2) = automation.cast::<IUIAutomation2>() {
                let _ = automation2.SetConnectionTimeout(UIA_TIMEOUT_MS);
                let _ = automation2.SetTransactionTimeout(UIA_TIMEOUT_MS);
            }
            let walker = automation.ControlViewWalker().ok();
            Ok(Self {
                automation,
                walker,
                cache: std::cell::RefCell::new(None),
            })
        }
    }

    /// The focused element's selection. In a web page focus often sits on a
    /// link or a widget that has no text of its own while the selection is
    /// in the page around it, so the ancestors up to the document are asked
    /// too.
    fn selection(&self, max_chars: i32) -> UiaSelection {
        // SAFETY: calls on valid COM interfaces from the thread that made them.
        let focused = match unsafe { self.automation.GetFocusedElement() } {
            Ok(focused) => focused,
            Err(_) => return UiaSelection::Unknown,
        };
        // SAFETY: as above.
        if unsafe { focused.CurrentProcessId() }
            .map_or(true, |pid| pid as u32 == std::process::id())
        {
            return UiaSelection::Unknown;
        }
        let mut cache = self.cache.borrow_mut();
        // SAFETY: as above.
        let same_focus = cache.as_ref().is_some_and(|cache| unsafe {
            self.automation
                .CompareElements(&cache.focused, &focused)
                .is_ok_and(|same| same.as_bool())
        });
        if !same_focus {
            *cache = Some(PatternCache {
                patterns: self.text_patterns(&focused),
                focused,
            });
        }
        let patterns = &cache.as_ref().expect("cache was just filled").patterns;
        if patterns.is_empty() {
            return UiaSelection::Unknown;
        }
        let mut answered = false;
        for pattern in patterns {
            match selected_text(pattern, max_chars) {
                Some(UiaSelection::Text(text)) => return UiaSelection::Text(text),
                Some(_) => answered = true,
                None => {}
            }
        }
        if answered {
            UiaSelection::Empty
        } else {
            // The element went away: look again next time.
            *cache = None;
            UiaSelection::Unknown
        }
    }

    /// The text patterns of `element` and its ancestors, up to and including
    /// the first document (a web page, a text editor's document).
    fn text_patterns(&self, element: &IUIAutomationElement) -> Vec<IUIAutomationTextPattern> {
        let mut patterns = Vec::new();
        let mut element = element.clone();
        for _ in 0..MAX_ANCESTORS {
            // SAFETY: calls on valid COM interfaces from the thread that made them.
            unsafe {
                if let Ok(pattern) =
                    element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                {
                    patterns.push(pattern);
                }
                if element.CurrentControlType() == Ok(UIA_DocumentControlTypeId) {
                    break;
                }
                let Some(parent) = self
                    .walker
                    .as_ref()
                    .and_then(|walker| walker.GetParentElement(&element).ok())
                else {
                    break;
                };
                element = parent;
            }
        }
        patterns
    }
}

/// The pattern's selected text, trimmed: `Text`, or `Empty` when nothing is
/// selected. `None` when the app didn't answer.
fn selected_text(pattern: &IUIAutomationTextPattern, max_chars: i32) -> Option<UiaSelection> {
    // SAFETY: calls on valid COM interfaces from the thread that made them.
    unsafe {
        let ranges = pattern.GetSelection().ok()?;
        let mut text = String::new();
        for i in 0..ranges.Length().ok()? {
            let Ok(range) = ranges.GetElement(i) else {
                continue;
            };
            let Ok(part) = range.GetText(max_chars) else {
                continue;
            };
            let part = part.to_string();
            if part.trim().is_empty() {
                continue;
            }
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&part);
        }
        let text = text.trim();
        Some(if text.is_empty() {
            UiaSelection::Empty
        } else {
            UiaSelection::Text(text.to_string())
        })
    }
}
