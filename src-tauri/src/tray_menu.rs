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
use crate::commands::languages as language_settings;
use crate::languages::{self, Installed, Language, SavedLanguage, SystemLanguage};
use crate::managers::model::EngineType;
use crate::managers::tts::{ReadingPhase, TTSManager};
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
const LANGUAGE_ID_PREFIX: &str = "language:";
const AUTO_LANGUAGE_ID: &str = "auto_language";
const EDIT_LANGUAGES_ID: &str = "edit_languages";
const VOICE_ID_PREFIX: &str = "voice:";
const MORE_VOICES_ID: &str = "more_voices";
/// The settings page the Language and Voice submenus open.
const LANGUAGES_PAGE: &str = "languages";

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
    Language,
    Voice,
    Unload,
    Settings,
    Quit,
}

/// The menu from top to bottom. `None` is a separator.
const LAYOUT: [Option<Row>; 15] = [
    Some(Row::Header),
    None,
    Some(Row::ReadSelection),
    Some(Row::ReadClipboard),
    Some(Row::ReadLast),
    Some(Row::Pause),
    Some(Row::Stop),
    None,
    Some(Row::Speed),
    Some(Row::Language),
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
            Row::Language => "language",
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
    pub language: LanguageState,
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

/// What the Language and Voice rows and their submenus show.
#[derive(Clone, Debug, PartialEq)]
pub struct LanguageState {
    /// Whether each text's language is detected.
    pub auto_detect: bool,
    /// What auto-detect read the last text in: "English". `None` until it
    /// has read one.
    pub detected: Option<String>,
    /// The saved languages in order: code and name.
    pub saved: Vec<(String, String)>,
    /// The code of the saved language in use: the one that reads everything
    /// while auto-detect is off, else the one the last text was read in.
    pub in_use: String,
    /// The name of the language in use. For "Use System Language" that is
    /// the language it stands for.
    pub name: String,
    /// The voice that reads the language in use.
    pub voice: String,
    /// The voices of that language the Voice submenu lists.
    pub voices: Vec<String>,
}

/// What the Language and Voice rows show for these settings. `last_auto` is
/// the saved language auto-detect read the last text in, and `installed`
/// the installed engines with the voices to choose from.
pub fn language_state(
    settings: &AppSettings,
    last_auto: Option<&str>,
    system: &SystemLanguage,
    installed: &Installed,
) -> LanguageState {
    let saved = &settings.languages;
    let auto_detect = settings.auto_detect_language;
    let is_saved = |code: &&str| saved.iter().any(|entry| entry.code == *code);
    let last_auto = last_auto.filter(is_saved);
    let in_use = if auto_detect {
        last_auto
    } else {
        settings.chosen_language.as_deref()
    };
    let entry = saved
        .get(languages::position(saved, in_use))
        .cloned()
        .unwrap_or_else(SavedLanguage::system);
    let reading = entry.reading(system, installed);
    let language = reading.language;
    let voice = reading.voice;
    // A language whose engine isn't installed has no voices to choose from.
    let available = installed.voices(&reading.engine);
    let detected_name = |code: &str| {
        let entry = saved.iter().find(|entry| entry.code == code)?;
        Some(entry.language(system, installed).detected_name.to_string())
    };
    LanguageState {
        auto_detect,
        detected: last_auto.filter(|_| auto_detect).and_then(detected_name),
        saved: saved
            .iter()
            .map(|entry| {
                let label = saved_language_label(entry, system, installed);
                (entry.code.clone(), label)
            })
            .collect(),
        voices: voice_shortlist(language, &reading.engine, &voice, available),
        voice,
        name: language.name.to_string(),
        in_use: entry.code,
    }
}

/// A saved language's row in the Language submenu.
fn saved_language_label(
    entry: &SavedLanguage,
    system: &SystemLanguage,
    installed: &Installed,
) -> String {
    if entry.is_system() {
        languages::SYSTEM_NAME.to_string()
    } else {
        entry.language(system, installed).name.to_string()
    }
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
            Row::Language,
            "Language",
            Some(if state.language.auto_detect {
                "Auto".to_string()
            } else {
                state.language.name.clone()
            }),
            true,
            MenuIcon::Languages,
        ),
        view(
            Row::Voice,
            "Voice",
            Some(voice_label(&state.language.voice)),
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

/// The voices to offer next to `current`, which reads `language` with
/// `engine`: up to `MAX_VOICES` of the engine's voices for the language
/// among `available`, the ones that read best first, and always `current`
/// itself.
pub fn voice_shortlist(
    language: &Language,
    engine: &EngineType,
    current: &str,
    available: &[String],
) -> Vec<String> {
    let mut list = language.voices(engine, available);
    list.truncate(MAX_VOICES);
    if !list.iter().any(|voice| voice == current) {
        list.truncate(MAX_VOICES - 1);
        list.push(current.to_string());
    }
    list
}

/// "af_heart" -> "Heart", and Supertonic's "F1" -> "Female 1".
pub fn voice_label(voice: &str) -> String {
    if let Some(label) = languages::numbered_voice_label(voice) {
        return label;
    }
    let name = voice.split_once('_').map_or(voice, |(_, name)| name);
    capitalized(name)
}

/// The id of a voice's row: it names the saved language the voice is for.
fn voice_id(language: &str, voice: &str) -> String {
    format!("{VOICE_ID_PREFIX}{language}:{voice}")
}

/// The saved language's code and the voice in a voice row's id.
fn voice_from_id(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix(VOICE_ID_PREFIX)?.split_once(':')
}

fn language_id(code: &str) -> String {
    format!("{LANGUAGE_ID_PREFIX}{code}")
}

/// The Auto row's text: what auto-detect read the last text in, once it has.
fn auto_label(detected: Option<&str>, right_aligned: bool) -> String {
    let hint = detected.map(|language| format!("detects {language}"));
    with_hint("Auto", hint.as_deref(), right_aligned)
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

/// The Voice submenu's rows.
#[derive(Default)]
struct ListedVoices {
    /// The code of the saved language the voices are listed for.
    language: String,
    items: Vec<(String, CheckMenuItem<Wry>)>,
}

/// The native menu and what it shows now. Lives in Tauri's state.
pub struct TrayMenu {
    menu: Menu<Wry>,
    rows: Vec<(Row, RowItem)>,
    speeds: Vec<(f32, CheckMenuItem<Wry>)>,
    language_menu: Submenu<Wry>,
    auto_language: CheckMenuItem<Wry>,
    /// The saved languages' rows, by code.
    languages: Mutex<Vec<(String, CheckMenuItem<Wry>)>>,
    edit_languages: MenuItem<Wry>,
    voice_menu: Submenu<Wry>,
    voices: Mutex<ListedVoices>,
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
        // Both filled by the first sync, from the settings and the voices.
        let language_menu = Submenu::with_id(app, Row::Language.id(), "Language", true)?;
        let auto_language =
            CheckMenuItem::with_id(app, AUTO_LANGUAGE_ID, "Auto", true, false, None::<&str>)?;
        let edit_languages = MenuItem::with_id(
            app,
            EDIT_LANGUAGES_ID,
            "Edit languages...",
            true,
            None::<&str>,
        )?;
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
                Row::Language => RowItem::Submenu(language_menu.clone()),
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
            language_menu,
            auto_language,
            languages: Mutex::new(Vec::new()),
            edit_languages,
            voice_menu,
            voices: Mutex::new(ListedVoices::default()),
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
        self.sync_languages(app, &state.language);
        self.sync_voices(app, &state.language);
        self.sync_icons(&views, &state);
    }

    fn sync_languages(&self, app: &AppHandle, state: &LanguageState) {
        let mut items = self.languages.lock().unwrap_or_else(|e| e.into_inner());
        let listed = items.iter().map(|(code, _)| code);
        if items.is_empty() || !listed.eq(state.saved.iter().map(|(code, _)| code)) {
            if let Err(e) = self.list_languages(app, &mut items, &state.saved) {
                warn!("Failed to list the languages in the tray menu: {e}");
            }
        }
        let _ = self
            .auto_language
            .set_text(auto_label(state.detected.as_deref(), cfg!(windows)));
        let _ = self.auto_language.set_checked(state.auto_detect);
        for (code, item) in items.iter() {
            let _ = item.set_checked(!state.auto_detect && *code == state.in_use);
        }
    }

    /// Replaces the Language submenu's rows with Auto, `saved` and
    /// "Edit languages...".
    fn list_languages(
        &self,
        app: &AppHandle,
        items: &mut Vec<(String, CheckMenuItem<Wry>)>,
        saved: &[(String, String)],
    ) -> tauri::Result<()> {
        while self.language_menu.remove_at(0)?.is_some() {}
        items.clear();
        self.language_menu.append(&self.auto_language)?;
        self.language_menu
            .append(&PredefinedMenuItem::separator(app)?)?;
        for (code, name) in saved {
            let item =
                CheckMenuItem::with_id(app, language_id(code), name, true, false, None::<&str>)?;
            self.language_menu.append(&item)?;
            items.push((code.clone(), item));
        }
        self.language_menu
            .append(&PredefinedMenuItem::separator(app)?)?;
        self.language_menu.append(&self.edit_languages)
    }

    fn sync_voices(&self, app: &AppHandle, state: &LanguageState) {
        let mut listed = self.voices.lock().unwrap_or_else(|e| e.into_inner());
        let same = listed.language == state.in_use
            && listed
                .items
                .iter()
                .map(|(voice, _)| voice)
                .eq(state.voices.iter());
        if !same {
            if let Err(e) = self.list_voices(app, &mut listed.items, state) {
                warn!("Failed to list the voices in the tray menu: {e}");
            }
            listed.language = state.in_use.clone();
        }
        for (voice, item) in listed.items.iter() {
            let _ = item.set_checked(*voice == state.voice);
        }
    }

    /// Replaces the Voice submenu's rows with the voices of the language in
    /// use and "More voices...".
    fn list_voices(
        &self,
        app: &AppHandle,
        items: &mut Vec<(String, CheckMenuItem<Wry>)>,
        state: &LanguageState,
    ) -> tauri::Result<()> {
        while self.voice_menu.remove_at(0)?.is_some() {}
        items.clear();
        for voice in &state.voices {
            let item = CheckMenuItem::with_id(
                app,
                voice_id(&state.in_use, voice),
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
    let last_auto = speech.and_then(|s| s.last_auto_language());
    let language = language_state(
        &settings,
        last_auto.as_deref(),
        &SystemLanguage::current(),
        &language_settings::installed_engines(app),
    );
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
        language,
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
    if id == AUTO_LANGUAGE_ID {
        if let Err(e) = language_settings::set_auto_detect(app, true) {
            warn!("Failed to turn on auto-detect from the tray: {e}");
        }
        sync_on_main_thread(app, true);
        return;
    }
    if let Some(code) = id.strip_prefix(LANGUAGE_ID_PREFIX) {
        // One language reads everything from now on: auto-detect goes off.
        if let Err(e) = language_settings::read_everything_in(app, code) {
            warn!("Failed to change the language from the tray: {e}");
        }
        sync_on_main_thread(app, true);
        return;
    }
    if let Some((code, voice)) = voice_from_id(id) {
        if let Err(e) = language_settings::set_voice(app, code, voice) {
            warn!("Failed to change the voice from the tray: {e}");
        }
        sync_on_main_thread(app, true);
        return;
    }
    if id == MORE_VOICES_ID || id == EDIT_LANGUAGES_ID {
        crate::show_settings_section(app, LANGUAGES_PAGE);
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
        Some(Row::Header | Row::Speed | Row::Language | Row::Voice) | None => {}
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
            language: language_of(&settings::get_default_settings(), None),
            read_shortcut: Some("Ctrl+Space".to_string()),
            clipboard_shortcut: None,
            last_shortcut: None,
            pause_shortcut: None,
            stop_shortcut: None,
            dark_menu: true,
            icon_height: 16,
        }
    }

    fn us() -> SystemLanguage {
        SystemLanguage::from_locale(Some("en-US"))
    }

    const KOKORO: EngineType = EngineType::Kokoro;
    const SUPERTONIC: EngineType = EngineType::Supertonic;

    /// Only Kokoro is installed, with its standard voices.
    fn kokoro() -> Installed {
        Installed::standard(&[KOKORO])
    }

    /// What the Language and Voice rows show on a US English computer whose
    /// only model has Kokoro's standard voices.
    fn language_of(settings: &AppSettings, last_auto: Option<&str>) -> LanguageState {
        language_state(settings, last_auto, &us(), &kokoro())
    }

    /// Settings with these saved languages.
    fn settings_with(codes: &[&str]) -> AppSettings {
        let mut settings = settings::get_default_settings();
        settings.languages = codes.iter().map(|code| SavedLanguage::new(code)).collect();
        settings
    }

    fn language(code: &str) -> &'static Language {
        Language::from_code(code).expect("language")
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
                "Language",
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
        assert_eq!(Row::Language.position(), 9);
        assert_eq!(Row::Voice.position(), 10);
        assert_eq!(Row::Quit.position(), 14);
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
                Row::Language,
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
        assert_eq!(voice_label("F1"), "Female 1");
        assert_eq!(voice_label("M4"), "Male 4");
        assert_eq!(
            row(&row_views(&state(ReadingPhase::Idle)), Row::Voice)
                .hint
                .as_deref(),
            Some("Heart")
        );
    }

    #[test]
    fn the_voice_list_is_short_and_in_the_language_in_use() {
        let standard = languages::standard_voices(&KOKORO);
        let american = voice_shortlist(language("en-US"), &KOKORO, "af_heart", &standard);
        assert_eq!(american.len(), MAX_VOICES);
        assert_eq!(american[0], "af_heart");
        assert!(american.iter().all(|voice| voice.starts_with('a')));

        let british = voice_shortlist(language("en-GB"), &KOKORO, "bm_lewis", &standard);
        assert_eq!(british.len(), 8);
        assert!(british.iter().all(|voice| voice.starts_with('b')));

        // A language with few voices lists the ones it has.
        assert_eq!(
            voice_shortlist(language("es"), &KOKORO, "ef_dora", &standard),
            ["ef_dora", "em_alex", "em_santa"]
        );
    }

    #[test]
    fn the_voice_list_only_offers_voices_the_model_has() {
        let known = strings(&["af_bella", "af_heart", "af_zoe", "am_puck", "bf_emma"]);
        assert_eq!(
            voice_shortlist(language("en-US"), &KOKORO, "af_heart", &known),
            // The ones that read best first, then the model's other voices.
            ["af_heart", "af_bella", "am_puck", "af_zoe"]
        );
        assert_eq!(
            voice_shortlist(language("en-GB"), &KOKORO, "bf_emma", &known),
            ["bf_emma"]
        );
    }

    #[test]
    fn the_voice_in_use_is_always_listed() {
        let mut known = languages::standard_voices(&KOKORO);
        known.extend(strings(&["af_sky", "af_nova"]));
        known.sort_unstable();
        // af_sky isn't one of the first eight American voices.
        let list = voice_shortlist(language("en-US"), &KOKORO, "af_sky", &known);
        assert_eq!(list.len(), MAX_VOICES);
        assert_eq!(list.last().map(String::as_str), Some("af_sky"));
        assert_eq!(list[0], "af_heart");
    }

    #[test]
    fn voice_ids_name_the_saved_language_the_voice_is_for() {
        assert_eq!(voice_id("system", "af_heart"), "voice:system:af_heart");
        assert_eq!(
            voice_from_id("voice:system:af_heart"),
            Some(("system", "af_heart"))
        );
        assert_eq!(
            voice_from_id(&voice_id("pt-BR", "pf_dora")),
            Some(("pt-BR", "pf_dora"))
        );
        assert_eq!(voice_from_id("voice:af_heart"), None);
        assert_eq!(voice_from_id("language:es"), None);
        assert_eq!(language_id("en-GB"), "language:en-GB");
        // No saved language's row can be taken for another item.
        for id in [AUTO_LANGUAGE_ID, EDIT_LANGUAGES_ID, MORE_VOICES_ID] {
            assert!(!id.starts_with(LANGUAGE_ID_PREFIX), "{id}");
            assert_eq!(voice_from_id(id), None, "{id}");
            assert_eq!(Row::from_id(id), None, "{id}");
        }
    }

    #[test]
    fn a_new_install_shows_auto_and_the_system_language() {
        let language = language_of(&settings::get_default_settings(), None);
        assert!(language.auto_detect);
        // Nothing has been read yet.
        assert_eq!(language.detected, None);
        assert_eq!(
            language.saved,
            [("system".to_string(), "Use System Language".to_string())]
        );
        assert_eq!(language.in_use, "system");
        assert_eq!(language.voice, "af_heart");

        let views = row_views(&state(ReadingPhase::Idle));
        assert_eq!(row(&views, Row::Language).hint.as_deref(), Some("Auto"));
        assert_eq!(row(&views, Row::Language).icon, MenuIcon::Languages);
        assert_eq!(row(&views, Row::Voice).hint.as_deref(), Some("Heart"));
    }

    #[test]
    fn the_language_submenu_lists_the_saved_languages_in_order() {
        let settings = settings_with(&["es", "system", "en-GB", "ja"]);
        let names: Vec<String> = language_of(&settings, None)
            .saved
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        assert_eq!(
            names,
            ["Spanish", "Use System Language", "English (UK)", "Japanese"]
        );
    }

    #[test]
    fn auto_says_what_it_last_detected() {
        let settings = settings_with(&["system", "en-GB", "es", "ja"]);
        let spanish = language_of(&settings, Some("es"));
        assert_eq!(spanish.detected.as_deref(), Some("Spanish"));
        // US and UK English can't be told apart: both are "English".
        let english = language_of(&settings, Some("system"));
        assert_eq!(english.detected.as_deref(), Some("English"));
        let british = language_of(&settings, Some("en-GB"));
        assert_eq!(british.detected.as_deref(), Some("English"));
        // A language that was removed since says nothing.
        assert_eq!(language_of(&settings, Some("fr")).detected, None);

        assert_eq!(auto_label(None, true), "Auto");
        assert_eq!(auto_label(Some("English"), true), "Auto\tdetects English");
        assert_eq!(auto_label(Some("English"), false), "Auto (detects English)");
    }

    #[test]
    fn the_voice_submenu_follows_the_language_in_use() {
        let mut settings = settings_with(&["system", "es", "ja"]);
        settings.languages[1].voice = Some("em_alex".to_string());

        // Auto-detect on: the language of the last text, the first until then.
        assert_eq!(language_of(&settings, None).in_use, "system");
        let spanish = language_of(&settings, Some("es"));
        assert_eq!(spanish.in_use, "es");
        assert_eq!(spanish.voice, "em_alex");
        assert_eq!(spanish.voices, ["ef_dora", "em_alex", "em_santa"]);
        let japanese = language_of(&settings, Some("ja"));
        assert_eq!(japanese.voice, "jf_alpha");
        assert!(japanese.voices.iter().all(|voice| voice.starts_with('j')));

        let mut state = state(ReadingPhase::Idle);
        state.language = spanish;
        let views = row_views(&state);
        assert_eq!(row(&views, Row::Language).hint.as_deref(), Some("Auto"));
        assert_eq!(row(&views, Row::Voice).hint.as_deref(), Some("Alex"));
    }

    #[test]
    fn with_auto_detect_off_the_chosen_language_is_in_use() {
        let mut settings = settings_with(&["system", "es", "ja"]);
        settings.auto_detect_language = false;

        // The first saved language, until the menu chooses another.
        let first = language_of(&settings, Some("es"));
        assert!(!first.auto_detect);
        assert_eq!(first.in_use, "system");
        assert_eq!(first.name, "English (US)");
        // Auto says nothing while it is off.
        assert_eq!(first.detected, None);

        settings.chosen_language = Some("ja".to_string());
        let japanese = language_of(&settings, Some("es"));
        assert_eq!(japanese.in_use, "ja");
        assert_eq!(japanese.name, "Japanese");
        assert_eq!(japanese.voice, "jf_alpha");

        let mut state = state(ReadingPhase::Idle);
        state.language = japanese;
        let views = row_views(&state);
        assert_eq!(row(&views, Row::Language).hint.as_deref(), Some("Japanese"));
        assert_eq!(row(&views, Row::Voice).hint.as_deref(), Some("Alpha"));

        // The chosen language was removed: the first one reads.
        settings.chosen_language = Some("fr".to_string());
        assert_eq!(language_of(&settings, None).in_use, "system");
    }

    #[test]
    fn the_system_language_shows_the_language_it_stands_for() {
        let mut settings = settings::get_default_settings();
        settings.auto_detect_language = false;
        let british = SystemLanguage::from_locale(Some("en-GB"));
        let state = language_state(&settings, None, &british, &kokoro());
        assert_eq!(state.name, "English (UK)");
        assert_eq!(state.voice, "bm_lewis");
        // Polish has no Kokoro voice, so English reads.
        let polish = SystemLanguage::from_locale(Some("pl-PL"));
        let state = language_state(&settings, None, &polish, &kokoro());
        assert_eq!(state.name, "English (US)");
        assert_eq!(state.voice, "af_heart");
        // With Supertonic installed Polish reads, in one of its voices.
        let both = Installed::standard(&languages::ENGINES);
        let state = language_state(&settings, None, &polish, &both);
        assert_eq!(state.name, "Polish");
        assert_eq!(state.voice, "F1");
        assert_eq!(voice_label(&state.voice), "Female 1");
        assert_eq!(state.voices.len(), MAX_VOICES);
    }

    #[test]
    fn the_voice_submenu_lists_the_voices_of_the_engine_that_reads() {
        let both = Installed::standard(&languages::ENGINES);
        let mut settings = settings_with(&["es", "pl", "zh"]);
        settings.auto_detect_language = false;
        // Spanish is read by the engine saved for it.
        settings.languages[0].engine = Some(SUPERTONIC);
        settings.languages[0].voice = Some("M5".to_string());
        let state = language_state(&settings, None, &us(), &both);
        assert_eq!(state.voice, "M5");
        // The voice in use is listed though it isn't one of the first eight.
        assert_eq!(state.voices.len(), MAX_VOICES);
        assert_eq!(state.voices.last().map(String::as_str), Some("M5"));
        assert!(state.voices.iter().all(|voice| voice.len() == 2));

        settings.languages[0].engine = Some(KOKORO);
        let state = language_state(&settings, None, &us(), &both);
        assert_eq!(state.voices, ["ef_dora", "em_alex", "em_santa"]);

        // Polish while Supertonic isn't installed: its row stays, and there
        // are no voices to choose from.
        settings.chosen_language = Some("pl".to_string());
        settings.languages[1].engine = Some(SUPERTONIC);
        settings.languages[1].voice = Some("M2".to_string());
        let state = language_state(&settings, None, &us(), &kokoro());
        assert_eq!(state.in_use, "pl");
        assert_eq!(state.name, "Polish");
        assert_eq!(state.voice, "M2");
        assert_eq!(state.voices, ["M2"]);
        assert_eq!(state.saved.len(), 3);
    }
}
