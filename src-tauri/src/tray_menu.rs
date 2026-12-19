//! The tray icon's menu.
//!
//! `MenuState` is everything the menu depends on; `row_views` and the other
//! pure functions here decide what it shows for a state. `TrayMenu` keeps
//! the native menu in step: it is built once and its items are updated in
//! place, so a change never tears down a menu that is open.

use std::sync::{Arc, Mutex};

use log::{error, warn};
use tauri::menu::{CheckMenuItem, IconMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIcon;
use tauri::{AppHandle, Manager, Wry};

use crate::actions;
use crate::managers::tts::{self, ReadingPhase, TTSManager};
use crate::menu_icons::{self, MenuIcon};
use crate::settings::{
    self, AppSettings, PLAY_PAUSE_BINDING, READ_CLIPBOARD_BINDING, READ_LAST_BINDING,
    SPEAK_BINDING, STOP_BINDING,
};
use crate::tray::{get_current_theme, AppTheme};

/// The speeds the menu offers, the same ones the overlay's speed chip steps
/// through.
pub const SPEEDS: [f32; 5] = [0.75, 1.0, 1.25, 1.5, 2.0];
/// The most voices the Voice submenu lists; settings has them all.
pub const MAX_VOICES: usize = 8;

const SPEED_ID_PREFIX: &str = "speed:";
const VOICE_ID_PREFIX: &str = "voice:";
const MORE_VOICES_ID: &str = "more_voices";

/// A row of the menu that isn't a separator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Header,
    ReadSelection,
    ReadClipboard,
    ReadLast,
    Pause,
    Stop,
    Speed,
    Voice,
    Unload,
    Settings,
    Quit,
}

/// The menu from top to bottom. `None` is a separator.
const LAYOUT: [Option<Row>; 14] = [
    Some(Row::Header),
    None,
    Some(Row::ReadSelection),
    Some(Row::ReadClipboard),
    Some(Row::ReadLast),
    Some(Row::Pause),
    Some(Row::Stop),
    None,
    Some(Row::Speed),
    Some(Row::Voice),
    None,
    Some(Row::Unload),
    Some(Row::Settings),
    Some(Row::Quit),
];

impl Row {
    /// The id menu events carry for this row.
    fn id(self) -> &'static str {
        match self {
            Row::Header => "version",
            Row::ReadSelection => "read_selection",
            Row::ReadClipboard => "read_clipboard",
            Row::ReadLast => "read_last",
            Row::Pause => "pause",
            Row::Stop => "stop",
            Row::Speed => "speed",
            Row::Voice => "voice",
            Row::Unload => "unload_model",
            Row::Settings => "settings",
            Row::Quit => "quit",
        }
    }

    fn from_id(id: &str) -> Option<Row> {
        LAYOUT.into_iter().flatten().find(|row| row.id() == id)
    }

    /// Where the row sits in the menu, counting separators.
    #[cfg(windows)]
    fn position(self) -> u32 {
        LAYOUT
            .iter()
            .position(|row| *row == Some(self))
            .expect("every row is in the layout") as u32
    }
}

/// Everything the menu depends on.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuState {
    /// The first row's text: the app's name and version.
    pub header: String,
    pub phase: ReadingPhase,
    pub model_loaded: bool,
    pub has_last_text: bool,
    pub speed: f32,
    /// The voice that reads now.
    pub voice: String,
    /// The voices the Voice submenu lists.
    pub voices: Vec<String>,
    /// The shortcuts that are switched on in settings, ready to show
    /// ("Ctrl+Space"). `None` for one that is off or has no keys.
    pub read_shortcut: Option<String>,
    pub clipboard_shortcut: Option<String>,
    pub last_shortcut: Option<String>,
    pub pause_shortcut: Option<String>,
    pub stop_shortcut: Option<String>,
    /// Whether menus are dark, so icons must be light.
    pub dark_menu: bool,
    /// Icon height in pixels, for the display's scale.
    pub icon_height: u32,
}

/// What one row shows.
#[derive(Clone, Debug, PartialEq)]
pub struct RowView {
    pub row: Row,
    pub label: String,
    /// Shown at the row's right edge: a shortcut or the current value.
    pub hint: Option<String>,
    pub enabled: bool,
    pub icon: MenuIcon,
}

/// What every row shows for `state`, from top to bottom.
pub fn row_views(state: &MenuState) -> Vec<RowView> {
    let reading = state.phase != ReadingPhase::Idle;
    // Nothing plays while speech is being prepared, so there's nothing to pause.
    let playing = matches!(state.phase, ReadingPhase::Speaking | ReadingPhase::Paused);
    let paused = state.phase == ReadingPhase::Paused;
    let view = |row, label: &str, hint: Option<String>, enabled, icon| RowView {
        row,
        label: label.to_string(),
        hint,
        enabled,
        icon,
    };
    vec![
        view(Row::Header, &state.header, None, false, MenuIcon::Parrot),
        view(
            Row::ReadSelection,
            "Read selection",
            state.read_shortcut.clone(),
            true,
            MenuIcon::Play,
        ),
        view(
            Row::ReadClipboard,
            "Read clipboard",
            state.clipboard_shortcut.clone(),
            true,
            MenuIcon::Clipboard,
        ),
        view(
            Row::ReadLast,
            "Read last text again",
            state.last_shortcut.clone(),
            state.has_last_text,
            MenuIcon::Repeat,
        ),
        view(
            Row::Pause,
            if paused { "Resume" } else { "Pause" },
            state.pause_shortcut.clone(),
            playing,
            if paused {
                MenuIcon::Play
            } else {
                MenuIcon::Pause
            },
        ),
        view(
            Row::Stop,
            "Stop",
            state.stop_shortcut.clone(),
            reading,
            MenuIcon::Stop,
        ),
        view(
            Row::Speed,
            "Speed",
            Some(speed_label(state.speed)),
            true,
            MenuIcon::Gauge,
        ),
        view(
            Row::Voice,
            "Voice",
            Some(voice_label(&state.voice)),
            true,
            MenuIcon::User,
        ),
        // Speech needs the model, so it can't be unloaded partway through.
        view(
            Row::Unload,
            "Unload voice model",
            None,
            state.model_loaded && !reading,
            MenuIcon::Chip,
        ),
        view(Row::Settings, "Settings...", None, true, MenuIcon::Gear),
        view(Row::Quit, "Quit", None, true, MenuIcon::Power),
    ]
}

/// "Parrot Tempo v0.1.0", with "(Dev)" for debug builds.
pub fn header_label(version: &str, dev: bool) -> String {
    if dev {
        format!("Parrot Tempo v{version} (Dev)")
    } else {
        format!("Parrot Tempo v{version}")
    }
}

/// A row's text with its hint. Windows menus put what follows a tab at the
/// row's right edge; elsewhere the hint goes in brackets.
fn with_hint(label: &str, hint: Option<&str>, right_aligned: bool) -> String {
    match hint {
        Some(hint) if right_aligned => format!("{label}\t{hint}"),
        Some(hint) => format!("{label} ({hint})"),
        None => label.to_string(),
    }
}

/// "1.25x", "2x".
pub fn speed_label(speed: f32) -> String {
    let number = format!("{speed:.2}");
    let number = number.trim_end_matches('0').trim_end_matches('.');
    format!("{number}x")
}

/// A speed's row in the Speed submenu.
fn speed_item_label(speed: f32) -> String {
    if is_speed(speed, 1.0) {
        "1x (normal)".to_string()
    } else {
        speed_label(speed)
    }
}

fn is_speed(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.005
}

fn speed_id(speed: f32) -> String {
    format!("{SPEED_ID_PREFIX}{speed}")
}

fn speed_from_id(id: &str) -> Option<f32> {
    let speed: f32 = id.strip_prefix(SPEED_ID_PREFIX)?.parse().ok()?;
    SPEEDS.into_iter().find(|option| is_speed(*option, speed))
}

/// Saved keys such as "ctrl+space" as menus show them: "Ctrl+Space".
/// `None` when there are no keys.
pub fn shortcut_label(binding: &str) -> Option<String> {
    let keys: Vec<String> = binding
        .split('+')
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(key_label)
        .collect();
    (!keys.is_empty()).then(|| keys.join("+"))
}

fn key_label(key: &str) -> String {
    let key = key.to_lowercase();
    let command = if cfg!(target_os = "macos") {
        "Cmd"
    } else if cfg!(windows) {
        "Win"
    } else {
        "Super"
    };
    match key.as_str() {
        "ctrl" | "control" => "Ctrl".to_string(),
        "alt" | "option" if cfg!(target_os = "macos") => "Option".to_string(),
        "alt" | "option" => "Alt".to_string(),
        "shift" => "Shift".to_string(),
        "super" | "meta" | "win" | "cmd" | "command" => command.to_string(),
        "cmdorctrl" | "cmdorcontrol" | "commandorctrl" | "commandorcontrol" => {
            if cfg!(target_os = "macos") {
                "Cmd".to_string()
            } else {
                "Ctrl".to_string()
            }
        }
        _ => capitalized(&key),
    }
}

/// "space" -> "Space", "p" -> "P", "f5" -> "F5".
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The keys to show next to an action's row: only those of a shortcut that
/// is switched on, since the others do nothing.
fn binding_label(settings: &AppSettings, id: &str) -> Option<String> {
    let binding = settings.bindings.get(id).filter(|b| b.is_active())?;
    shortcut_label(&binding.current_binding)
}

/// Kokoro's voices by the first letter of their ids, which is the language.
/// The first eight of a language are the ones the menu offers; the English
/// ones are ordered by how well they read.
const STANDARD_VOICES: [(char, &[&str]); 9] = [
    (
        'a',
        &[
            "af_heart",
            "af_bella",
            "af_nicole",
            "af_sarah",
            "af_aoede",
            "am_michael",
            "am_fenrir",
            "am_puck",
        ],
    ),
    (
        'b',
        &[
            "bf_emma",
            "bf_isabella",
            "bm_george",
            "bm_fable",
            "bm_lewis",
            "bf_alice",
            "bf_lily",
            "bm_daniel",
        ],
    ),
    ('e', &["ef_dora", "em_alex", "em_santa"]),
    ('f', &["ff_siwis"]),
    ('h', &["hf_alpha", "hf_beta", "hm_omega", "hm_psi"]),
    ('i', &["if_sara", "im_nicola"]),
    (
        'j',
        &[
            "jf_alpha",
            "jf_gongitsune",
            "jf_nezumi",
            "jf_tebukuro",
            "jm_kumo",
        ],
    ),
    ('p', &["pf_dora", "pm_alex", "pm_santa"]),
    (
        'z',
        &[
            "zf_xiaobei",
            "zf_xiaoni",
            "zf_xiaoxiao",
            "zf_xiaoyi",
            "zm_yunjian",
            "zm_yunxi",
            "zm_yunxia",
            "zm_yunyang",
        ],
    ),
];

fn standard_voices() -> Vec<String> {
    let mut voices: Vec<String> = STANDARD_VOICES
        .iter()
        .flat_map(|(_, voices)| voices.iter().map(|voice| voice.to_string()))
        .collect();
    voices.sort_unstable();
    voices
}

/// The voice that reads with these settings. `known` is what the model said
/// it has; until it has loaded once, Kokoro's standard voices are assumed.
fn current_voice(settings: &AppSettings, known: &[String]) -> String {
    if known.is_empty() {
        tts::resolve_voice(settings, &standard_voices())
    } else {
        tts::resolve_voice(settings, known)
    }
}

/// The voices to offer next to `current`: up to `MAX_VOICES` of its
/// language, the recommended ones first, and always `current` itself.
/// `known` is what the model has; when it's empty the standard voices are
/// offered.
pub fn voice_shortlist(current: &str, known: &[String]) -> Vec<String> {
    let language = current.chars().next();
    let recommended = STANDARD_VOICES
        .iter()
        .find(|(letter, _)| Some(*letter) == language)
        .map_or(&[][..], |(_, voices)| *voices);
    let mut list: Vec<String> = recommended
        .iter()
        .filter(|voice| known.is_empty() || known.iter().any(|k| k == *voice))
        .map(|voice| voice.to_string())
        .collect();
    for voice in known {
        // Ids are `<language><gender>_<name>`: one without that shape has no
        // language to share.
        if voice.contains('_') && voice.chars().next() == language && !list.contains(voice) {
            list.push(voice.clone());
        }
    }
    list.truncate(MAX_VOICES);
    if !list.iter().any(|voice| voice == current) {
        list.truncate(MAX_VOICES - 1);
        list.push(current.to_string());
    }
    list
}

/// "af_heart" -> "Heart".
pub fn voice_label(voice: &str) -> String {
    let name = voice.split_once('_').map_or(voice, |(_, name)| name);
    capitalized(name)
}

fn voice_id(voice: &str) -> String {
    format!("{VOICE_ID_PREFIX}{voice}")
}

/// A row's native item.
enum RowItem {
    Item(IconMenuItem<Wry>),
    Submenu(Submenu<Wry>),
}

impl RowItem {
    fn set_text(&self, text: &str) {
        let _ = match self {
            RowItem::Item(item) => item.set_text(text),
            RowItem::Submenu(menu) => menu.set_text(text),
        };
    }

    fn set_enabled(&self, enabled: bool) {
        let _ = match self {
            RowItem::Item(item) => item.set_enabled(enabled),
            RowItem::Submenu(menu) => menu.set_enabled(enabled),
        };
    }

    #[cfg(not(windows))]
    fn set_icon(&self, icon: Option<tauri::image::Image<'_>>) {
        let _ = match self {
            RowItem::Item(item) => item.set_icon(icon),
            RowItem::Submenu(menu) => menu.set_icon(icon),
        };
    }
}

/// The native menu and what it shows now. Lives in Tauri's state.
pub struct TrayMenu {
    menu: Menu<Wry>,
    rows: Vec<(Row, RowItem)>,
    speeds: Vec<(f32, CheckMenuItem<Wry>)>,
    voice_menu: Submenu<Wry>,
    voices: Mutex<Vec<(String, CheckMenuItem<Wry>)>>,
    more_voices: MenuItem<Wry>,
    /// The state the menu shows; `None` until the first sync.
    applied: Mutex<Option<MenuState>>,
    /// The bitmaps the rows show now, kept alive for the menu.
    #[cfg(windows)]
    bitmaps: Mutex<Vec<menu_icons::native::MenuBitmap>>,
}

impl TrayMenu {
    fn build(app: &AppHandle) -> tauri::Result<Self> {
        let speed_menu = Submenu::with_id(app, Row::Speed.id(), "Speed", true)?;
        let mut speeds = Vec::new();
        for speed in SPEEDS {
            let item = CheckMenuItem::with_id(
                app,
                speed_id(speed),
                speed_item_label(speed),
                true,
                false,
                None::<&str>,
            )?;
            speed_menu.append(&item)?;
            speeds.push((speed, item));
        }
        // Filled by the first sync, once the voices are known.
        let voice_menu = Submenu::with_id(app, Row::Voice.id(), "Voice", true)?;
        let more_voices =
            MenuItem::with_id(app, MORE_VOICES_ID, "More voices...", true, None::<&str>)?;

        let menu = Menu::new(app)?;
        let mut rows = Vec::new();
        for row in LAYOUT {
            let Some(row) = row else {
                menu.append(&PredefinedMenuItem::separator(app)?)?;
                continue;
            };
            let item = match row {
                Row::Speed => RowItem::Submenu(speed_menu.clone()),
                Row::Voice => RowItem::Submenu(voice_menu.clone()),
                _ => RowItem::Item(IconMenuItem::with_id(
                    app,
                    row.id(),
                    "",
                    true,
                    None,
                    None::<&str>,
                )?),
            };
            match &item {
                RowItem::Item(item) => menu.append(item)?,
                RowItem::Submenu(submenu) => menu.append(submenu)?,
            }
            rows.push((row, item));
        }

        #[cfg(windows)]
        {
            use tauri::menu::ContextMenu;
            menu_icons::native::share_check_column(menu.hpopupmenu()?);
        }

        Ok(Self {
            menu,
            rows,
            speeds,
            voice_menu,
            voices: Mutex::new(Vec::new()),
            more_voices,
            applied: Mutex::new(None),
            #[cfg(windows)]
            bitmaps: Mutex::new(Vec::new()),
        })
    }

    /// Brings the menu in step with the app. Runs on the main thread.
    /// `force` applies the state even when it didn't change: clicking a
    /// check item toggles its mark, whatever the state says.
    fn sync(&self, app: &AppHandle, force: bool) {
        let state = current_state(app);
        {
            let mut applied = self.applied.lock().unwrap_or_else(|e| e.into_inner());
            if !force && applied.as_ref() == Some(&state) {
                return;
            }
            *applied = Some(state.clone());
        }

        let views = row_views(&state);
        for view in &views {
            let Some((_, item)) = self.rows.iter().find(|(row, _)| *row == view.row) else {
                continue;
            };
            item.set_text(&with_hint(&view.label, view.hint.as_deref(), cfg!(windows)));
            item.set_enabled(view.enabled);
        }
        for (speed, item) in &self.speeds {
            let _ = item.set_checked(is_speed(*speed, state.speed));
        }
        self.sync_voices(app, &state);
        self.sync_icons(&views, &state);
    }

    fn sync_voices(&self, app: &AppHandle, state: &MenuState) {
        let mut items = self.voices.lock().unwrap_or_else(|e| e.into_inner());
        if !items.iter().map(|(voice, _)| voice).eq(state.voices.iter()) {
            if let Err(e) = self.list_voices(app, &mut items, &state.voices) {
                warn!("Failed to list the voices in the tray menu: {e}");
            }
        }
        for (voice, item) in items.iter() {
            let _ = item.set_checked(*voice == state.voice);
        }
    }

    /// Replaces the Voice submenu's rows with `voices` and "More voices...".
    fn list_voices(
        &self,
        app: &AppHandle,
        items: &mut Vec<(String, CheckMenuItem<Wry>)>,
        voices: &[String],
    ) -> tauri::Result<()> {
        while self.voice_menu.remove_at(0)?.is_some() {}
        items.clear();
        for voice in voices {
            let item = CheckMenuItem::with_id(
                app,
                voice_id(voice),
                voice_label(voice),
                true,
                false,
                None::<&str>,
            )?;
            self.voice_menu.append(&item)?;
            items.push((voice.clone(), item));
        }
        self.voice_menu
            .append(&PredefinedMenuItem::separator(app)?)?;
        self.voice_menu.append(&self.more_voices)
    }

    #[cfg(windows)]
    fn sync_icons(&self, views: &[RowView], state: &MenuState) {
        use menu_icons::native;
        use tauri::menu::ContextMenu;
        let Ok(menu) = self.menu.hpopupmenu() else {
            return;
        };
        let mut bitmaps = Vec::new();
        for view in views {
            let bitmap = icon_pixels(view, state).and_then(|pixels| native::create_bitmap(&pixels));
            let Some(bitmap) = bitmap else {
                warn!("No tray menu icon for {:?}", view.row);
                continue;
            };
            native::set_item_bitmap(menu, view.row.position(), &bitmap);
            bitmaps.push(bitmap);
        }
        // The rows show the new bitmaps now, so the old ones can go.
        *self.bitmaps.lock().unwrap_or_else(|e| e.into_inner()) = bitmaps;
    }

    #[cfg(not(windows))]
    fn sync_icons(&self, views: &[RowView], state: &MenuState) {
        // Linux menus don't say whether they're dark or light, and a line
        // icon in the wrong color can't be seen: no icons there.
        if cfg!(target_os = "linux") {
            return;
        }
        for view in views {
            let Some((_, item)) = self.rows.iter().find(|(row, _)| *row == view.row) else {
                continue;
            };
            let pixels = icon_pixels(view, state);
            item.set_icon(
                pixels.as_ref().map(|pixels| {
                    tauri::image::Image::new(&pixels.rgba, pixels.width, pixels.height)
                }),
            );
        }
    }
}

/// A row's icon for the menu's theme and the display's scale.
fn icon_pixels(view: &RowView, state: &MenuState) -> Option<menu_icons::Pixels> {
    menu_icons::render(view.icon, state.icon_height, state.dark_menu)
}

fn current_state(app: &AppHandle) -> MenuState {
    let settings = settings::get_settings(app);
    let speech = app.try_state::<Arc<TTSManager>>();
    let speech = speech.as_deref();
    let known = speech.map(|s| s.known_voices()).unwrap_or_default();
    let voice = current_voice(&settings, &known);
    let scale = app
        .primary_monitor()
        .ok()
        .flatten()
        .map_or(1.0, |monitor| monitor.scale_factor());
    MenuState {
        header: header_label(
            &app.package_info().version.to_string(),
            cfg!(debug_assertions),
        ),
        phase: speech.map_or(ReadingPhase::Idle, |s| s.reading_phase()),
        model_loaded: speech.is_some_and(|s| s.has_loaded_model()),
        has_last_text: speech.is_some_and(|s| s.last_text().is_some()),
        speed: settings.tts_speed,
        voices: voice_shortlist(&voice, &known),
        voice,
        read_shortcut: binding_label(&settings, SPEAK_BINDING),
        clipboard_shortcut: binding_label(&settings, READ_CLIPBOARD_BINDING),
        last_shortcut: binding_label(&settings, READ_LAST_BINDING),
        pause_shortcut: binding_label(&settings, PLAY_PAUSE_BINDING),
        stop_shortcut: binding_label(&settings, STOP_BINDING),
        dark_menu: get_current_theme(app) != AppTheme::Light,
        icon_height: menu_icons::height_for_scale(scale),
    }
}

/// Builds the menu and gives it to the tray icon, which must already be in
/// Tauri's state.
pub fn init(app: &AppHandle) {
    let menu = match TrayMenu::build(app) {
        Ok(menu) => menu,
        Err(e) => {
            error!("Failed to build the tray menu: {e}");
            return;
        }
    };
    if let Err(e) = app.state::<TrayIcon>().set_menu(Some(menu.menu.clone())) {
        error!("Failed to set the tray menu: {e}");
    }
    app.manage(menu);
    refresh(app);
}

/// Brings the menu in step with the app. Call it after anything the menu
/// shows may have changed: speech starting, pausing or ending, the model
/// loading or unloading, a settings change, the theme. Safe from any thread;
/// the work happens on the main thread, later unless this is it.
pub fn refresh(app: &AppHandle) {
    sync_on_main_thread(app, false);
}

fn sync_on_main_thread(app: &AppHandle, force: bool) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(menu) = handle.try_state::<TrayMenu>() {
            menu.sync(&handle, force);
        }
    });
}

/// Runs the action of the menu item with this id.
pub fn handle_event(app: &AppHandle, id: &str) {
    if let Some(speed) = speed_from_id(id) {
        // The same path as the overlay's speed chip: speech that is playing
        // is generated again at the new speed from the current sentence on.
        if let Err(e) = crate::shortcut::change_tts_speed_setting(app.clone(), speed) {
            warn!("Failed to change the speed from the tray: {e}");
        }
        sync_on_main_thread(app, true);
        return;
    }
    if let Some(voice) = id.strip_prefix(VOICE_ID_PREFIX) {
        if let Err(e) =
            crate::shortcut::change_kokoro_voice_setting(app.clone(), Some(voice.to_string()))
        {
            warn!("Failed to change the voice from the tray: {e}");
        }
        sync_on_main_thread(app, true);
        return;
    }
    if id == MORE_VOICES_ID {
        crate::show_main_window(app);
        return;
    }
    match Row::from_id(id) {
        Some(Row::ReadSelection) => read_selection(app),
        Some(Row::ReadClipboard) => actions::read_clipboard(app),
        Some(Row::ReadLast) => actions::read_last_text(app),
        Some(Row::Pause) => actions::toggle_pause(app),
        Some(Row::Stop) => actions::stop_reading(app),
        Some(Row::Unload) => {
            let speech = app.state::<Arc<TTSManager>>();
            if speech.is_model_loaded() {
                speech.unload_model();
            } else {
                warn!("No TTS model is currently loaded.");
            }
        }
        Some(Row::Settings) => crate::show_main_window(app),
        Some(Row::Quit) => app.exit(0),
        Some(Row::Header | Row::Speed | Row::Voice) | None => {}
    }
}

/// Reads what is selected in the app the user was in. The menu took the
/// keyboard focus, so on Windows the selection watcher, which remembers that
/// app and its selection, does the reading.
fn read_selection(app: &AppHandle) {
    #[cfg(windows)]
    if let Some(watcher) = app.try_state::<crate::selection_watcher::SelectionWatcher>() {
        watcher.read_selection();
        return;
    }
    actions::read_selection(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(phase: ReadingPhase) -> MenuState {
        MenuState {
            header: header_label("0.1.0", true),
            phase,
            model_loaded: true,
            has_last_text: true,
            speed: 1.25,
            voice: "af_heart".to_string(),
            voices: voice_shortlist("af_heart", &[]),
            read_shortcut: Some("Ctrl+Space".to_string()),
            clipboard_shortcut: None,
            last_shortcut: None,
            pause_shortcut: None,
            stop_shortcut: None,
            dark_menu: true,
            icon_height: 16,
        }
    }

    fn row(views: &[RowView], row: Row) -> &RowView {
        views.iter().find(|view| view.row == row).expect("row")
    }

    fn strings(voices: &[&str]) -> Vec<String> {
        voices.iter().map(|voice| voice.to_string()).collect()
    }

    #[test]
    fn the_menu_lists_its_rows_in_order() {
        let views = row_views(&state(ReadingPhase::Idle));
        let labels: Vec<&str> = views.iter().map(|view| view.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Parrot Tempo v0.1.0 (Dev)",
                "Read selection",
                "Read clipboard",
                "Read last text again",
                "Pause",
                "Stop",
                "Speed",
                "Voice",
                "Unload voice model",
                "Settings...",
                "Quit",
            ]
        );
        // The views come in the layout's order, one for each row.
        let rows: Vec<Row> = views.iter().map(|view| view.row).collect();
        assert_eq!(rows, LAYOUT.into_iter().flatten().collect::<Vec<_>>());
        // The header only names the app.
        assert!(!row(&views, Row::Header).enabled);
        assert_eq!(row(&views, Row::Header).icon, MenuIcon::Parrot);
    }

    #[test]
    fn rows_keep_their_ids() {
        for row in LAYOUT.into_iter().flatten() {
            assert_eq!(Row::from_id(row.id()), Some(row));
        }
        assert_eq!(Row::from_id("check_updates"), None);
        assert_eq!(Row::from_id("copy_last_text"), None);
    }

    #[cfg(windows)]
    #[test]
    fn row_positions_count_the_separators() {
        assert_eq!(Row::Header.position(), 0);
        assert_eq!(Row::ReadSelection.position(), 2);
        assert_eq!(Row::Speed.position(), 8);
        assert_eq!(Row::Quit.position(), 13);
    }

    #[test]
    fn pause_and_stop_follow_the_reading() {
        let idle = row_views(&state(ReadingPhase::Idle));
        assert!(!row(&idle, Row::Pause).enabled);
        assert!(!row(&idle, Row::Stop).enabled);

        // Nothing plays yet: it can be stopped but not paused.
        let preparing = row_views(&state(ReadingPhase::Preparing));
        assert!(!row(&preparing, Row::Pause).enabled);
        assert!(row(&preparing, Row::Stop).enabled);

        let speaking = row_views(&state(ReadingPhase::Speaking));
        assert_eq!(row(&speaking, Row::Pause).label, "Pause");
        assert_eq!(row(&speaking, Row::Pause).icon, MenuIcon::Pause);
        assert!(row(&speaking, Row::Pause).enabled);
        assert!(row(&speaking, Row::Stop).enabled);

        let paused = row_views(&state(ReadingPhase::Paused));
        assert_eq!(row(&paused, Row::Pause).label, "Resume");
        assert_eq!(row(&paused, Row::Pause).icon, MenuIcon::Play);
        assert!(row(&paused, Row::Pause).enabled);
        assert!(row(&paused, Row::Stop).enabled);
    }

    #[test]
    fn the_reading_rows_are_always_available() {
        for phase in [
            ReadingPhase::Idle,
            ReadingPhase::Preparing,
            ReadingPhase::Speaking,
            ReadingPhase::Paused,
        ] {
            let views = row_views(&state(phase));
            for available in [
                Row::ReadSelection,
                Row::ReadClipboard,
                Row::ReadLast,
                Row::Speed,
                Row::Voice,
                Row::Settings,
                Row::Quit,
            ] {
                assert!(row(&views, available).enabled, "{available:?} {phase:?}");
            }
        }
        let mut nothing_read = state(ReadingPhase::Idle);
        nothing_read.has_last_text = false;
        assert!(!row(&row_views(&nothing_read), Row::ReadLast).enabled);
    }

    #[test]
    fn unload_needs_a_loaded_model_that_is_not_reading() {
        assert!(row(&row_views(&state(ReadingPhase::Idle)), Row::Unload).enabled);
        let mut unloaded = state(ReadingPhase::Idle);
        unloaded.model_loaded = false;
        assert!(!row(&row_views(&unloaded), Row::Unload).enabled);
        for phase in [
            ReadingPhase::Preparing,
            ReadingPhase::Speaking,
            ReadingPhase::Paused,
        ] {
            assert!(
                !row(&row_views(&state(phase)), Row::Unload).enabled,
                "{phase:?}"
            );
        }
    }

    #[test]
    fn rows_show_the_shortcuts_from_settings() {
        let mut state = state(ReadingPhase::Speaking);
        let views = row_views(&state);
        assert_eq!(
            row(&views, Row::ReadSelection).hint.as_deref(),
            Some("Ctrl+Space")
        );
        // The other actions have no shortcut until one is set and switched on.
        for row_without_shortcut in [
            Row::ReadClipboard,
            Row::ReadLast,
            Row::Pause,
            Row::Stop,
            Row::Unload,
            Row::Settings,
            Row::Quit,
        ] {
            assert_eq!(row(&views, row_without_shortcut).hint, None);
        }

        state.read_shortcut = Some("Ctrl+Shift+R".to_string());
        state.clipboard_shortcut = Some("Alt+C".to_string());
        state.last_shortcut = Some("Alt+L".to_string());
        state.pause_shortcut = Some("Alt+P".to_string());
        state.stop_shortcut = Some("Alt+S".to_string());
        let views = row_views(&state);
        for (shown, keys) in [
            (Row::ReadSelection, "Ctrl+Shift+R"),
            (Row::ReadClipboard, "Alt+C"),
            (Row::ReadLast, "Alt+L"),
            (Row::Pause, "Alt+P"),
            (Row::Stop, "Alt+S"),
        ] {
            assert_eq!(row(&views, shown).hint.as_deref(), Some(keys));
        }
    }

    #[test]
    fn default_bindings_give_the_default_labels() {
        let settings = settings::get_default_settings();
        // The speak shortcut differs by platform, so only check it's shown.
        assert!(binding_label(&settings, SPEAK_BINDING).is_some());
        // Play/pause has keys but is off by default; the rest have no keys.
        for id in [
            PLAY_PAUSE_BINDING,
            STOP_BINDING,
            READ_CLIPBOARD_BINDING,
            READ_LAST_BINDING,
            "no_such_action",
        ] {
            assert_eq!(binding_label(&settings, id), None, "{id}");
        }
    }

    #[test]
    fn only_shortcuts_that_are_on_are_shown() {
        let mut settings = settings::get_default_settings();
        for (id, keys) in [
            (PLAY_PAUSE_BINDING, "ctrl+shift+p"),
            (STOP_BINDING, "alt+s"),
        ] {
            let binding = settings.bindings.get_mut(id).unwrap();
            binding.current_binding = keys.to_string();
            binding.enabled = true;
        }
        assert_eq!(
            binding_label(&settings, PLAY_PAUSE_BINDING).as_deref(),
            Some("Ctrl+Shift+P")
        );
        assert_eq!(
            binding_label(&settings, STOP_BINDING).as_deref(),
            Some("Alt+S")
        );

        // Switched off, a shortcut keeps its keys but the menu hides them.
        for id in [SPEAK_BINDING, PLAY_PAUSE_BINDING, STOP_BINDING] {
            settings.bindings.get_mut(id).unwrap().enabled = false;
            assert_eq!(binding_label(&settings, id), None, "{id}");
            assert!(settings.bindings[id].has_keys());
        }
    }

    #[test]
    fn shortcuts_read_like_menu_shortcuts() {
        assert_eq!(shortcut_label("ctrl+space").as_deref(), Some("Ctrl+Space"));
        assert_eq!(
            shortcut_label("ctrl+shift+f5").as_deref(),
            Some("Ctrl+Shift+F5")
        );
        assert_eq!(shortcut_label("Control+;").as_deref(), Some("Ctrl+;"));
        assert_eq!(shortcut_label("shift+up").as_deref(), Some("Shift+Up"));
        assert_eq!(shortcut_label(""), None);
        assert_eq!(shortcut_label("  "), None);
    }

    #[cfg(windows)]
    #[test]
    fn modifier_names_are_the_windows_ones() {
        assert_eq!(shortcut_label("alt+p").as_deref(), Some("Alt+P"));
        assert_eq!(shortcut_label("option+p").as_deref(), Some("Alt+P"));
        assert_eq!(shortcut_label("super+f5").as_deref(), Some("Win+F5"));
        assert_eq!(
            shortcut_label("CommandOrControl+k").as_deref(),
            Some("Ctrl+K")
        );
    }

    #[test]
    fn hints_go_to_the_right_edge_on_windows_only() {
        assert_eq!(
            with_hint("Read selection", Some("Ctrl+Space"), true),
            "Read selection\tCtrl+Space"
        );
        assert_eq!(with_hint("Speed", Some("1.25x"), false), "Speed (1.25x)");
        assert_eq!(with_hint("Stop", None, true), "Stop");
        assert_eq!(with_hint("Stop", None, false), "Stop");
    }

    #[test]
    fn speeds_are_labelled_without_trailing_zeros() {
        let labels: Vec<String> = SPEEDS.into_iter().map(speed_item_label).collect();
        assert_eq!(labels, ["0.75x", "1x (normal)", "1.25x", "1.5x", "2x"]);
        assert_eq!(speed_label(1.0), "1x");
        assert_eq!(speed_label(0.5), "0.5x");
        assert_eq!(speed_label(1.1), "1.1x");
    }

    #[test]
    fn the_speed_row_shows_the_current_speed() {
        let mut state = state(ReadingPhase::Idle);
        assert_eq!(
            row(&row_views(&state), Row::Speed).hint.as_deref(),
            Some("1.25x")
        );
        // Settings also offers 0.5x, which the submenu doesn't list.
        state.speed = 0.5;
        assert_eq!(
            row(&row_views(&state), Row::Speed).hint.as_deref(),
            Some("0.5x")
        );
        assert!(!SPEEDS.into_iter().any(|speed| is_speed(speed, state.speed)));
    }

    #[test]
    fn speed_ids_round_trip() {
        for speed in SPEEDS {
            assert_eq!(speed_from_id(&speed_id(speed)), Some(speed));
        }
        assert_eq!(speed_id(1.0), "speed:1");
        assert_eq!(speed_from_id("speed:3"), None);
        assert_eq!(speed_from_id("speed:fast"), None);
        assert_eq!(speed_from_id("voice:af_heart"), None);
    }

    #[test]
    fn voices_are_named_without_their_prefix() {
        assert_eq!(voice_label("af_heart"), "Heart");
        assert_eq!(voice_label("bm_george"), "George");
        assert_eq!(voice_label("custom"), "Custom");
        assert_eq!(
            row(&row_views(&state(ReadingPhase::Idle)), Row::Voice)
                .hint
                .as_deref(),
            Some("Heart")
        );
    }

    #[test]
    fn the_voice_list_is_short_and_in_the_current_language() {
        // Before the model has loaded: the recommended American voices.
        let american = voice_shortlist("af_heart", &[]);
        assert_eq!(american.len(), MAX_VOICES);
        assert_eq!(american[0], "af_heart");
        assert!(american.iter().all(|voice| voice.starts_with('a')));

        let british = voice_shortlist("bm_lewis", &[]);
        assert_eq!(british.len(), 8);
        assert!(british.iter().all(|voice| voice.starts_with('b')));

        // A language with few voices lists the ones it has.
        assert_eq!(
            voice_shortlist("ef_dora", &[]),
            ["ef_dora", "em_alex", "em_santa"]
        );
    }

    #[test]
    fn the_voice_list_only_offers_voices_the_model_has() {
        let known = strings(&["af_bella", "af_heart", "af_zoe", "am_puck", "bf_emma"]);
        assert_eq!(
            voice_shortlist("af_heart", &known),
            // Recommended ones first, then the model's other American voices.
            ["af_heart", "af_bella", "am_puck", "af_zoe"]
        );
        assert_eq!(voice_shortlist("bf_emma", &known), ["bf_emma"]);
    }

    #[test]
    fn the_current_voice_is_always_listed() {
        let mut known = standard_voices();
        known.extend(strings(&["af_sky", "af_nova"]));
        known.sort_unstable();
        // af_sky isn't one of the first eight American voices.
        let list = voice_shortlist("af_sky", &known);
        assert_eq!(list.len(), MAX_VOICES);
        assert_eq!(list.last().map(String::as_str), Some("af_sky"));
        assert_eq!(list[0], "af_heart");

        // A voice the menu knows nothing about is still offered.
        assert_eq!(voice_shortlist("custom", &known), ["custom"]);
    }

    #[test]
    fn the_standard_voices_resolve_like_a_loaded_model() {
        let mut settings = settings::get_default_settings();
        settings.selected_language = "en-GB".to_string();
        assert_eq!(current_voice(&settings, &[]), "bm_lewis");
        settings.selected_kokoro_voice = Some("af_bella".to_string());
        assert_eq!(current_voice(&settings, &[]), "af_bella");
        // Once the model has loaded, its own voices decide.
        let known = strings(&["af_heart", "af_sarah"]);
        assert_eq!(current_voice(&settings, &known), "af_heart");
    }

    #[test]
    fn standard_voices_are_unique_and_grouped_by_language() {
        let voices = standard_voices();
        let mut unique = voices.clone();
        unique.dedup();
        assert_eq!(voices, unique);
        for (letter, group) in STANDARD_VOICES {
            assert!(group.len() <= MAX_VOICES);
            assert!(group.iter().all(|voice| voice.starts_with(letter)));
        }
    }
}
