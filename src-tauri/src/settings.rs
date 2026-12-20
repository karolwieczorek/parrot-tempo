use log::{debug, warn};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use specta::Type;
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use tauri::AppHandle;
use tauri_plugin_store::StoreExt;

use crate::languages::{self, SavedLanguage, SystemLanguage};

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

// Custom deserializer to handle both old numeric format (1-5) and new string format ("trace", "debug", etc.)
impl<'de> Deserialize<'de> for LogLevel {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct LogLevelVisitor;

        impl<'de> Visitor<'de> for LogLevelVisitor {
            type Value = LogLevel;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a string or integer representing log level")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<LogLevel, E> {
                match value.to_lowercase().as_str() {
                    "trace" => Ok(LogLevel::Trace),
                    "debug" => Ok(LogLevel::Debug),
                    "info" => Ok(LogLevel::Info),
                    "warn" => Ok(LogLevel::Warn),
                    "error" => Ok(LogLevel::Error),
                    _ => Err(E::unknown_variant(
                        value,
                        &["trace", "debug", "info", "warn", "error"],
                    )),
                }
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<LogLevel, E> {
                match value {
                    1 => Ok(LogLevel::Trace),
                    2 => Ok(LogLevel::Debug),
                    3 => Ok(LogLevel::Info),
                    4 => Ok(LogLevel::Warn),
                    5 => Ok(LogLevel::Error),
                    _ => Err(E::invalid_value(de::Unexpected::Unsigned(value), &"1-5")),
                }
            }
        }

        deserializer.deserialize_any(LogLevelVisitor)
    }
}

impl From<LogLevel> for tauri_plugin_log::LogLevel {
    fn from(level: LogLevel) -> Self {
        match level {
            LogLevel::Trace => tauri_plugin_log::LogLevel::Trace,
            LogLevel::Debug => tauri_plugin_log::LogLevel::Debug,
            LogLevel::Info => tauri_plugin_log::LogLevel::Info,
            LogLevel::Warn => tauri_plugin_log::LogLevel::Warn,
            LogLevel::Error => tauri_plugin_log::LogLevel::Error,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ShortcutBinding {
    pub id: String,
    pub name: String,
    pub description: String,
    /// The keys Reset gives back. Empty when the action has no default keys.
    pub default_binding: String,
    /// The keys, such as "ctrl+space". Empty when none are set.
    pub current_binding: String,
    /// Off: the shortcut keeps its keys but does nothing.
    #[serde(default = "default_binding_enabled")]
    pub enabled: bool,
}

impl ShortcutBinding {
    pub fn has_keys(&self) -> bool {
        !self.current_binding.trim().is_empty()
    }

    /// Whether the shortcut should do something: it is on and has keys.
    pub fn is_active(&self) -> bool {
        self.enabled && self.has_keys()
    }
}

/// Files from before shortcuts had a switch don't say, and every shortcut in
/// them that had keys was on.
fn default_binding_enabled() -> bool {
    true
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "lowercase")]
pub enum OverlayPosition {
    None,
    // Parrot 26.11.1 and earlier could also place the overlay at the top.
    #[serde(alias = "top")]
    Bottom,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum ModelUnloadTimeout {
    #[default]
    Never,
    Immediately,
    // serde's snake_case turns `Min2` into "min2" while specta exports "min_2",
    // so spell the wire names out to keep Rust and the TS bindings in agreement.
    #[serde(rename = "min_2", alias = "min2")]
    Min2,
    #[serde(rename = "min_5", alias = "min5")]
    Min5,
    #[serde(rename = "min_10", alias = "min10")]
    Min10,
    #[serde(rename = "min_15", alias = "min15")]
    Min15,
    #[serde(rename = "hour_1", alias = "hour1")]
    Hour1,
    #[serde(rename = "sec_5", alias = "sec5")]
    Sec5, // Debug mode only
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum HistoryRetentionPeriod {
    Never,
    PreserveLimit,
    // Explicit names: serde writes "days3", which specta would emit as "days_3".
    #[serde(rename = "days3")]
    Days3,
    #[serde(rename = "weeks2")]
    Weeks2,
    #[serde(rename = "months3")]
    Months3,
}

impl ModelUnloadTimeout {
    /// Parse a UI or stored timeout value.
    ///
    /// Accepts both serde snake_case (`min_5`) and the compact UI leftovers
    /// (`min5`) so a settings write round-trips after restart.
    pub fn from_setting_value(value: &str) -> Result<Self, String> {
        serde_json::from_value(serde_json::Value::String(value.to_string()))
            .map_err(|_| format!("Invalid model unload timeout: {value}"))
    }

    pub fn to_minutes(self) -> Option<u64> {
        match self {
            ModelUnloadTimeout::Never => None,
            ModelUnloadTimeout::Immediately => Some(0), // Special case for immediate unloading
            ModelUnloadTimeout::Min2 => Some(2),
            ModelUnloadTimeout::Min5 => Some(5),
            ModelUnloadTimeout::Min10 => Some(10),
            ModelUnloadTimeout::Min15 => Some(15),
            ModelUnloadTimeout::Hour1 => Some(60),
            ModelUnloadTimeout::Sec5 => Some(0), // Special case for debug - handled separately
        }
    }

    pub fn to_seconds(self) -> Option<u64> {
        match self {
            ModelUnloadTimeout::Never => None,
            ModelUnloadTimeout::Immediately => Some(0), // Special case for immediate unloading
            ModelUnloadTimeout::Sec5 => Some(5),
            _ => self.to_minutes().map(|m| m * 60),
        }
    }
}

/* still handy for composing the initial JSON in the store ------------- */
#[derive(Serialize, Deserialize, Debug, Clone, Type)]
pub struct AppSettings {
    pub bindings: HashMap<String, ShortcutBinding>,
    #[serde(default = "default_start_hidden")]
    pub start_hidden: bool,
    #[serde(default = "default_autostart_enabled")]
    pub autostart_enabled: bool,
    #[serde(default)]
    pub selected_output_device: Option<String>,
    /// On: each text is read in the saved language it is written in, or in
    /// the first one when that can't be told. Off: one language reads
    /// everything.
    #[serde(default = "default_auto_detect_language")]
    pub auto_detect_language: bool,
    /// The saved languages, in the order the tray menu lists them. Never
    /// empty once loaded.
    #[serde(default)]
    pub languages: Vec<SavedLanguage>,
    /// The saved language the tray menu chose to read everything while
    /// auto-detect is off. `None`: the first one.
    #[serde(default)]
    pub chosen_language: Option<String>,
    #[serde(default = "default_overlay_position")]
    pub overlay_position: OverlayPosition,
    #[serde(default = "default_log_level")]
    pub log_level: LogLevel,
    #[serde(default)]
    pub model_unload_timeout: ModelUnloadTimeout,
    #[serde(default = "default_history_limit")]
    pub history_limit: usize,
    #[serde(default = "default_history_retention_period")]
    pub history_retention_period: HistoryRetentionPeriod,
    /// Off: nothing read is saved to disk, and turning it off deletes what
    /// was saved.
    #[serde(default = "default_history_enabled")]
    pub history_enabled: bool,
    #[serde(default = "default_tts_speed")]
    pub tts_speed: f32,
}

fn default_start_hidden() -> bool {
    false
}

fn default_autostart_enabled() -> bool {
    false
}

fn default_auto_detect_language() -> bool {
    true
}

fn default_overlay_position() -> OverlayPosition {
    #[cfg(target_os = "linux")]
    return OverlayPosition::None;
    #[cfg(not(target_os = "linux"))]
    return OverlayPosition::Bottom;
}

fn default_log_level() -> LogLevel {
    LogLevel::Debug
}

fn default_history_limit() -> usize {
    3
}

fn default_history_retention_period() -> HistoryRetentionPeriod {
    HistoryRetentionPeriod::PreserveLimit
}

fn default_history_enabled() -> bool {
    true
}

fn default_tts_speed() -> f32 {
    1.0
}

pub const SETTINGS_STORE_PATH: &str = "settings_store.json";

/// Shortcut binding IDs. They're keys in the saved settings file, so renaming
/// one would drop the shortcut a user has set.
pub const SPEAK_BINDING: &str = "speak";
pub const PLAY_PAUSE_BINDING: &str = "play_pause";
pub const STOP_BINDING: &str = "stop";
pub const READ_CLIPBOARD_BINDING: &str = "read_clipboard";
pub const READ_LAST_BINDING: &str = "read_last";

/// Every action that can have a shortcut, in the order settings lists them.
pub const BINDING_IDS: [&str; 5] = [
    SPEAK_BINDING,
    PLAY_PAUSE_BINDING,
    STOP_BINDING,
    READ_CLIPBOARD_BINDING,
    READ_LAST_BINDING,
];

/// How Parrot Tempo 0.1.2 and earlier stored a switched-off shortcut: this
/// text in place of its keys.
const LEGACY_DISABLED: &str = "disabled";

pub fn get_default_settings() -> AppSettings {
    #[cfg(target_os = "windows")]
    let default_shortcut = "ctrl+space";
    #[cfg(target_os = "macos")]
    let default_shortcut = "option+space";
    #[cfg(target_os = "linux")]
    let default_shortcut = "ctrl+space";
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let default_shortcut = "alt+space";

    #[cfg(target_os = "macos")]
    let default_play_pause_binding = "option+p";
    #[cfg(not(target_os = "macos"))]
    let default_play_pause_binding = "alt+p";

    // (id, name, description, default keys, on)
    let actions = [
        (
            SPEAK_BINDING,
            "Read selection",
            "Read the selected text aloud. Press again while reading to stop.",
            default_shortcut,
            true,
        ),
        (
            PLAY_PAUSE_BINDING,
            "Play / pause",
            "Pause or resume the reading.",
            default_play_pause_binding,
            false,
        ),
        (STOP_BINDING, "Stop", "Stop the reading.", "", false),
        (
            READ_CLIPBOARD_BINDING,
            "Read clipboard",
            "Read the text on the clipboard aloud.",
            "",
            false,
        ),
        (
            READ_LAST_BINDING,
            "Read last text again",
            "Read the text that was read last once more.",
            "",
            false,
        ),
    ];
    let bindings = actions
        .into_iter()
        .map(|(id, name, description, keys, enabled)| {
            let binding = ShortcutBinding {
                id: id.to_string(),
                name: name.to_string(),
                description: description.to_string(),
                default_binding: keys.to_string(),
                current_binding: keys.to_string(),
                enabled,
            };
            (id.to_string(), binding)
        })
        .collect();

    AppSettings {
        bindings,
        start_hidden: default_start_hidden(),
        autostart_enabled: default_autostart_enabled(),
        selected_output_device: None,
        auto_detect_language: default_auto_detect_language(),
        languages: vec![SavedLanguage::system()],
        chosen_language: None,
        overlay_position: default_overlay_position(),
        log_level: default_log_level(),
        model_unload_timeout: ModelUnloadTimeout::Never,
        history_limit: default_history_limit(),
        history_retention_period: default_history_retention_period(),
        history_enabled: default_history_enabled(),
        tts_speed: default_tts_speed(),
    }
}

/// Parses stored settings. If the whole object doesn't parse, keeps every
/// field that does and uses the default for each field that doesn't.
/// Returns the settings and whether they differ from what is stored: a field
/// was reset, or a binding or the languages from an older version were
/// brought up to date.
fn parse_settings(stored: &Value) -> (AppSettings, bool) {
    let (mut settings, repaired) = parse_stored_fields(stored);
    let bindings = migrate_disabled_bindings(&mut settings.bindings);
    let languages = update_languages(&mut settings, stored, &SystemLanguage::current());
    (settings, repaired || bindings || languages)
}

/// Gives settings from before the saved languages (Parrot Tempo 0.1.3 and
/// earlier) their list, made from the language and the voice they chose,
/// and tidies a list that is there. A list from before languages said which
/// engine reads them gets Kokoro, the engine that read them all. Returns
/// whether anything changed.
fn update_languages(settings: &mut AppSettings, stored: &Value, system: &SystemLanguage) -> bool {
    let listed = stored
        .get("languages")
        .and_then(Value::as_array)
        .is_some_and(|list| !list.is_empty());
    if !listed {
        let old = |key: &str| stored.get(key).and_then(Value::as_str);
        settings.languages = languages::migrate(
            old("selected_language"),
            old("selected_kokoro_voice"),
            system,
        );
        settings.chosen_language = None;
        return true;
    }
    let tidied = languages::tidy(&mut settings.languages);
    // Entries stored without an engine are from before there were two. One
    // stored with `null` is newer: its engine is chosen as it reads.
    let stored_without_engine = |entry: &SavedLanguage| {
        stored["languages"].as_array().is_some_and(|list| {
            list.iter().any(|stored| {
                stored.get("code").and_then(Value::as_str) == Some(entry.code.as_str())
                    && stored.get("engine").is_none()
            })
        })
    };
    let mut adopted = false;
    for entry in settings.languages.iter_mut() {
        if stored_without_engine(entry) {
            adopted |= languages::adopt_kokoro(std::slice::from_mut(entry));
        }
    }
    // A language the tray menu chose may have been removed since.
    let chosen_is_gone = settings
        .chosen_language
        .as_ref()
        .is_some_and(|code| !settings.languages.iter().any(|entry| entry.code == *code));
    if chosen_is_gone {
        settings.chosen_language = None;
    }
    tidied || adopted || chosen_is_gone
}

/// Gives a binding stored as "disabled" its default keys back, switched off.
/// Returns whether any binding changed.
fn migrate_disabled_bindings(bindings: &mut HashMap<String, ShortcutBinding>) -> bool {
    let is_legacy = |keys: &str| keys.trim().eq_ignore_ascii_case(LEGACY_DISABLED);
    let mut changed = false;
    for binding in bindings.values_mut() {
        if !is_legacy(&binding.current_binding) {
            continue;
        }
        binding.current_binding = if is_legacy(&binding.default_binding) {
            String::new()
        } else {
            binding.default_binding.clone()
        };
        binding.enabled = false;
        changed = true;
    }
    changed
}

fn parse_stored_fields(stored: &Value) -> (AppSettings, bool) {
    if let Ok(settings) = AppSettings::deserialize(stored) {
        return (settings, false);
    }
    let Some(stored) = stored.as_object() else {
        warn!("Stored settings are not a JSON object, using defaults");
        return (get_default_settings(), true);
    };

    let mut settings = get_default_settings();
    let mut merged = to_object(&settings);
    for (key, value) in stored {
        let value = if key == "bindings" {
            Value::Object(valid_bindings(value))
        } else {
            value.clone()
        };
        let mut candidate = merged.clone();
        candidate.insert(key.clone(), value);
        match AppSettings::deserialize(&Value::Object(candidate.clone())) {
            Ok(parsed) => {
                settings = parsed;
                merged = candidate;
            }
            Err(e) => warn!("Resetting setting `{key}` to its default: {e}"),
        }
    }
    (settings, true)
}

/// Returns the bindings that parse, so one bad entry doesn't reset the rest.
fn valid_bindings(value: &Value) -> Map<String, Value> {
    let Some(bindings) = value.as_object() else {
        return Map::new();
    };
    let mut valid = Map::new();
    for (id, binding) in bindings {
        if ShortcutBinding::deserialize(binding).is_ok() {
            valid.insert(id.clone(), binding.clone());
        } else {
            warn!("Ignoring invalid binding `{id}`");
        }
    }
    valid
}

/// Adds default bindings that are missing from `settings`. Returns whether
/// any were added.
fn add_missing_bindings(settings: &mut AppSettings) -> bool {
    let mut added = false;
    for (id, binding) in get_default_settings().bindings {
        if let Entry::Vacant(entry) = settings.bindings.entry(id) {
            debug!("Adding missing binding: {}", entry.key());
            entry.insert(binding);
            added = true;
        }
    }
    added
}

/// Merges `settings` into the stored object. Fields and bindings this version
/// doesn't know are kept, so older versions can still read the file. Bindings
/// that don't parse are dropped, because older versions reset all settings
/// when one doesn't.
fn merge_into_stored(stored: Option<Value>, settings: &AppSettings) -> Value {
    let mut merged = match stored {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    let mut bindings = merged
        .remove("bindings")
        .map(|value| valid_bindings(&value))
        .unwrap_or_default();
    let mut fields = to_object(settings);
    if let Some(Value::Object(current)) = fields.remove("bindings") {
        bindings.extend(current);
    }
    fields.insert("bindings".to_string(), Value::Object(bindings));
    merged.extend(fields);
    // Parrot 26.11.1 and earlier reset all settings when this field is missing.
    merged.entry("audio_feedback").or_insert(Value::Bool(false));
    Value::Object(merged)
}

fn to_object(settings: &AppSettings) -> Map<String, Value> {
    match serde_json::to_value(settings).expect("settings serialize to JSON") {
        Value::Object(map) => map,
        _ => unreachable!("AppSettings serializes to a JSON object"),
    }
}

pub fn load_or_create_app_settings(app: &AppHandle) -> AppSettings {
    let store = app
        .store(SETTINGS_STORE_PATH)
        .expect("Failed to initialize store");

    let Some(stored) = store.get("settings") else {
        let defaults = get_default_settings();
        store.set("settings", merge_into_stored(None, &defaults));
        return defaults;
    };

    let (settings, changed) = read_stored(&stored);
    debug!("Found existing settings: {:?}", settings);
    if changed {
        store.set("settings", merge_into_stored(Some(stored), &settings));
    }
    settings
}

/// The settings a stored object stands for, with every action this version
/// has: a file from an older version lacks the ones added since. Returns
/// the settings and whether they differ from what is stored.
fn read_stored(stored: &Value) -> (AppSettings, bool) {
    let (mut settings, changed) = parse_settings(stored);
    let added = add_missing_bindings(&mut settings);
    (settings, changed || added)
}

pub fn get_settings(app: &AppHandle) -> AppSettings {
    let store = app
        .store(SETTINGS_STORE_PATH)
        .expect("Failed to initialize store");

    match store.get("settings") {
        // `load_or_create_app_settings` saves what an older file lacks.
        // The window asks for the settings before that has run, and must
        // get every action all the same.
        Some(stored) => read_stored(&stored).0,
        None => get_default_settings(),
    }
}

pub fn write_settings(app: &AppHandle, settings: AppSettings) {
    let store = app
        .store(SETTINGS_STORE_PATH)
        .expect("Failed to initialize store");

    let merged = merge_into_stored(store.get("settings"), &settings);
    store.set("settings", merged);
    // The tray menu shows the speed, the languages, the voice and the
    // shortcuts.
    crate::tray_menu::refresh(app);
}

pub fn get_bindings(app: &AppHandle) -> HashMap<String, ShortcutBinding> {
    let settings = get_settings(app);

    settings.bindings
}

pub fn get_history_limit(app: &AppHandle) -> usize {
    let settings = get_settings(app);
    settings.history_limit
}

pub fn get_history_retention_period(app: &AppHandle) -> HistoryRetentionPeriod {
    let settings = get_settings(app);
    settings.history_retention_period
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_TIMEOUTS: [ModelUnloadTimeout; 8] = [
        ModelUnloadTimeout::Never,
        ModelUnloadTimeout::Immediately,
        ModelUnloadTimeout::Min2,
        ModelUnloadTimeout::Min5,
        ModelUnloadTimeout::Min10,
        ModelUnloadTimeout::Min15,
        ModelUnloadTimeout::Hour1,
        ModelUnloadTimeout::Sec5,
    ];

    #[test]
    fn model_unload_timeout_round_trips_through_json() {
        for timeout in ALL_TIMEOUTS {
            let wire = serde_json::to_value(timeout).unwrap();
            let parsed: ModelUnloadTimeout = serde_json::from_value(wire).unwrap();
            assert_eq!(parsed, timeout);
        }
    }

    #[test]
    fn model_unload_timeout_durations() {
        assert_eq!(ModelUnloadTimeout::Never.to_seconds(), None);
        assert_eq!(ModelUnloadTimeout::Immediately.to_seconds(), Some(0));
        assert_eq!(ModelUnloadTimeout::Sec5.to_seconds(), Some(5));
        assert_eq!(ModelUnloadTimeout::Min2.to_seconds(), Some(120));
        assert_eq!(ModelUnloadTimeout::Min15.to_seconds(), Some(900));
        assert_eq!(ModelUnloadTimeout::Hour1.to_seconds(), Some(3600));
    }

    #[test]
    fn default_settings_round_trip_through_json() {
        let defaults = get_default_settings();
        let json = serde_json::to_value(&defaults).unwrap();
        let parsed: AppSettings = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(&parsed).unwrap(), json);
        assert_eq!(parsed.model_unload_timeout, ModelUnloadTimeout::Never);
        assert!(parsed.bindings.contains_key("speak"));
    }

    #[test]
    fn every_model_unload_timeout_survives_settings_round_trip() {
        for timeout in ALL_TIMEOUTS {
            let mut settings = get_default_settings();
            settings.model_unload_timeout = timeout;
            let json = serde_json::to_value(&settings).unwrap();
            let parsed: AppSettings = serde_json::from_value(json).unwrap();
            assert_eq!(parsed.model_unload_timeout, timeout);
        }
    }

    #[test]
    fn settings_missing_newer_fields_fall_back_to_defaults() {
        let defaults = get_default_settings();
        let minimal = serde_json::json!({
            "bindings": serde_json::to_value(&defaults.bindings).unwrap(),
        });
        let parsed: AppSettings = serde_json::from_value(minimal).unwrap();
        assert_eq!(parsed.model_unload_timeout, ModelUnloadTimeout::Never);
        assert_eq!(parsed.tts_speed, defaults.tts_speed);
        assert_eq!(parsed.history_limit, defaults.history_limit);
    }

    #[test]
    fn settings_with_removed_fields_still_load() {
        let mut stored = serde_json::to_value(get_default_settings()).unwrap();
        stored["tts_shorten_first_chunk"] = serde_json::json!(false);
        let (_, repaired) = parse_settings(&stored);
        assert!(!repaired);
    }

    /// There is no active model any more: each saved language says which
    /// engine reads it. A file that names one, whatever it names, loads as it
    /// is, and the value stays in the file for older versions.
    #[test]
    fn the_active_model_of_an_old_file_is_ignored() {
        for selected in ["kokoro", "supertonic-3", "a-model-that-is-gone", ""] {
            let mut stored = stored_defaults();
            stored["selected_model"] = serde_json::json!(selected);
            let (settings, changed) = parse_settings(&stored);
            assert!(!changed, "{selected}");
            assert_eq!(settings.languages, get_default_settings().languages);
            let saved = merge_into_stored(Some(stored), &settings);
            assert_eq!(saved["selected_model"], selected);
        }
        assert!(to_object(&get_default_settings())
            .get("selected_model")
            .is_none());
    }

    /// The tray icon, selection watching and update checks are no longer
    /// settings. A file from a version that had them, with the tray icon
    /// hidden, loads as it is and the old values have no effect.
    #[test]
    fn retired_settings_in_an_old_file_are_ignored() {
        let mut stored = stored_defaults();
        stored["show_tray_icon"] = serde_json::json!(false);
        stored["watch_selection"] = serde_json::json!(false);
        stored["update_checks_enabled"] = serde_json::json!(true);
        stored["tts_speed"] = serde_json::json!(1.5);
        let (settings, repaired) = parse_settings(&stored);
        assert!(!repaired);
        assert_eq!(settings.tts_speed, 1.5);
        let current = to_object(&settings);
        for retired in ["show_tray_icon", "watch_selection", "update_checks_enabled"] {
            assert!(!current.contains_key(retired), "{retired}");
        }
    }

    #[test]
    fn history_is_on_unless_turned_off() {
        let mut stored = stored_defaults();
        stored.as_object_mut().unwrap().remove("history_enabled");
        assert!(parse_settings(&stored).0.history_enabled);
        stored["history_enabled"] = serde_json::json!(false);
        assert!(!parse_settings(&stored).0.history_enabled);
    }

    #[test]
    fn model_unload_timeout_wire_names_match_typescript_bindings() {
        let cases = [
            (ModelUnloadTimeout::Never, "never"),
            (ModelUnloadTimeout::Immediately, "immediately"),
            (ModelUnloadTimeout::Min2, "min_2"),
            (ModelUnloadTimeout::Min5, "min_5"),
            (ModelUnloadTimeout::Min10, "min_10"),
            (ModelUnloadTimeout::Min15, "min_15"),
            (ModelUnloadTimeout::Hour1, "hour_1"),
            (ModelUnloadTimeout::Sec5, "sec_5"),
        ];
        let bindings = include_str!("../../src/bindings.ts");
        for (timeout, wire) in cases {
            assert_eq!(serde_json::to_value(timeout).unwrap(), wire);
            let parsed: ModelUnloadTimeout =
                serde_json::from_value(serde_json::json!(wire)).unwrap();
            assert_eq!(parsed, timeout);
            assert!(
                bindings.contains(&format!("\"{wire}\"")),
                "{wire} missing from bindings.ts"
            );
        }
    }

    #[test]
    fn model_unload_timeout_accepts_legacy_names() {
        for (legacy, expected) in [
            ("min2", ModelUnloadTimeout::Min2),
            ("min5", ModelUnloadTimeout::Min5),
            ("min10", ModelUnloadTimeout::Min10),
            ("min15", ModelUnloadTimeout::Min15),
            ("hour1", ModelUnloadTimeout::Hour1),
            ("sec5", ModelUnloadTimeout::Sec5),
        ] {
            let parsed: ModelUnloadTimeout =
                serde_json::from_value(serde_json::json!(legacy)).unwrap();
            assert_eq!(parsed, expected);
        }
    }

    #[test]
    fn model_unload_timeout_survives_settings_round_trip() {
        let mut settings = get_default_settings();
        settings.model_unload_timeout = ModelUnloadTimeout::Min5;
        let json = serde_json::to_value(&settings).unwrap();
        assert_eq!(json["model_unload_timeout"], "min_5");
        let parsed: AppSettings = serde_json::from_value(json).unwrap();
        assert_eq!(parsed.model_unload_timeout, ModelUnloadTimeout::Min5);
    }

    #[test]
    fn parses_unload_timeout_setting_from_either_form() {
        assert_eq!(
            ModelUnloadTimeout::from_setting_value("min_5").unwrap(),
            ModelUnloadTimeout::Min5
        );
        assert_eq!(
            ModelUnloadTimeout::from_setting_value("min5").unwrap(),
            ModelUnloadTimeout::Min5
        );
        assert!(ModelUnloadTimeout::from_setting_value("min3").is_err());
    }

    #[test]
    fn history_retention_wire_names_match_typescript_bindings() {
        let bindings = include_str!("../../src/bindings.ts");
        assert!(bindings.contains(
            r#"export type HistoryRetentionPeriod = "never" | "preserve_limit" | "days3" | "weeks2" | "months3""#
        ));
        for (period, wire) in [
            (HistoryRetentionPeriod::Never, "never"),
            (HistoryRetentionPeriod::PreserveLimit, "preserve_limit"),
            (HistoryRetentionPeriod::Days3, "days3"),
            (HistoryRetentionPeriod::Weeks2, "weeks2"),
            (HistoryRetentionPeriod::Months3, "months3"),
        ] {
            assert_eq!(serde_json::to_value(period).unwrap(), wire);
        }
    }

    fn stored_defaults() -> Value {
        serde_json::to_value(get_default_settings()).unwrap()
    }

    #[test]
    fn one_invalid_field_keeps_the_others() {
        let mut stored = stored_defaults();
        stored["tts_speed"] = serde_json::json!(1.5);
        stored["overlay_position"] = serde_json::json!("sideways");
        let (settings, repaired) = parse_settings(&stored);
        assert!(repaired);
        assert_eq!(settings.tts_speed, 1.5);
        assert_eq!(settings.overlay_position, default_overlay_position());
    }

    #[test]
    fn missing_bindings_keeps_the_others() {
        let mut stored = stored_defaults();
        stored.as_object_mut().unwrap().remove("bindings");
        stored["tts_speed"] = serde_json::json!(1.5);
        let (settings, repaired) = parse_settings(&stored);
        assert!(repaired);
        assert_eq!(settings.tts_speed, 1.5);
        assert!(settings.bindings.contains_key("speak"));
    }

    #[test]
    fn unknown_field_and_binding_survive_load_and_save() {
        let mut stored = stored_defaults();
        stored["removed_setting"] = serde_json::json!(42);
        stored["bindings"]["removed_action"] = serde_json::json!({
            "id": "removed_action",
            "name": "Removed",
            "description": "",
            "default_binding": "alt+r",
            "current_binding": "alt+r"
        });
        let (mut settings, _) = parse_settings(&stored);
        settings.tts_speed = 1.5;
        let saved = merge_into_stored(Some(stored), &settings);
        assert_eq!(saved["removed_setting"], 42);
        assert_eq!(saved["bindings"]["removed_action"]["id"], "removed_action");
        assert_eq!(saved["tts_speed"], 1.5);
        assert!(saved["bindings"].get("speak").is_some());
    }

    #[test]
    fn repair_keeps_valid_values_and_drops_invalid_ones() {
        let mut stored = stored_defaults();
        stored["overlay_position"] = serde_json::json!("sideways");
        stored["bindings"]["speak"]["current_binding"] = serde_json::json!("ctrl+shift+s");
        stored["bindings"]["broken"] = serde_json::json!({ "id": "broken" });
        let (settings, repaired) = parse_settings(&stored);
        assert!(repaired);
        assert_eq!(settings.bindings["speak"].current_binding, "ctrl+shift+s");
        let saved = merge_into_stored(Some(stored), &settings);
        assert!(saved["bindings"].get("broken").is_none());
        assert!(!parse_settings(&saved).1);
    }

    #[test]
    fn saved_file_has_fields_older_versions_require() {
        let saved = merge_into_stored(None, &get_default_settings());
        assert!(saved.get("bindings").is_some());
        assert!(saved.get("audio_feedback").is_some());
    }

    #[test]
    fn valid_file_is_not_rewritten() {
        let (mut settings, repaired) = parse_settings(&stored_defaults());
        assert!(!repaired);
        assert!(!add_missing_bindings(&mut settings));
    }

    #[test]
    fn missing_default_binding_is_added() {
        let mut settings = get_default_settings();
        settings.bindings.remove("play_pause");
        assert!(add_missing_bindings(&mut settings));
        assert!(settings.bindings.contains_key("play_pause"));
    }

    /// The bindings as Parrot Tempo 0.1.2 saved them: no `enabled`, and
    /// play/pause off through the text "disabled".
    fn stored_bindings_of_0_1_2(play_pause: &str) -> Value {
        serde_json::json!({
            "speak": {
                "id": "speak",
                "name": "Read Aloud Shortcut",
                "description": "Read the selected text aloud. Press again to stop.",
                "default_binding": "ctrl+space",
                "current_binding": "ctrl+shift+s"
            },
            "play_pause": {
                "id": "play_pause",
                "name": "Play/Pause Shortcut",
                "description": "Pause or resume speech playback.",
                "default_binding": "alt+p",
                "current_binding": play_pause
            }
        })
    }

    #[test]
    fn a_new_install_has_read_selection_on_and_the_rest_off() {
        let bindings = get_default_settings().bindings;
        assert_eq!(bindings.len(), BINDING_IDS.len());
        for id in BINDING_IDS {
            assert_eq!(bindings[id].id, id);
            assert_eq!(bindings[id].current_binding, bindings[id].default_binding);
        }
        assert!(bindings[SPEAK_BINDING].is_active());
        // Play/pause has its keys ready but is switched off.
        assert!(bindings[PLAY_PAUSE_BINDING].has_keys());
        assert!(!bindings[PLAY_PAUSE_BINDING].enabled);
        for id in [STOP_BINDING, READ_CLIPBOARD_BINDING, READ_LAST_BINDING] {
            assert!(!bindings[id].has_keys(), "{id}");
            assert!(!bindings[id].enabled, "{id}");
        }
    }

    #[test]
    fn disabled_play_pause_becomes_its_default_keys_switched_off() {
        let mut stored = stored_defaults();
        stored["bindings"] = stored_bindings_of_0_1_2("disabled");
        let (mut settings, changed) = parse_settings(&stored);
        // The file is written again, so the change is saved.
        assert!(changed);
        let play_pause = &settings.bindings[PLAY_PAUSE_BINDING];
        assert_eq!(play_pause.current_binding, "alt+p");
        assert!(!play_pause.enabled);
        assert!(!play_pause.is_active());
        // Bindings that don't say are on, with the keys they had.
        let speak = &settings.bindings[SPEAK_BINDING];
        assert_eq!(speak.current_binding, "ctrl+shift+s");
        assert!(speak.enabled);

        // The actions this version adds arrive without keys, switched off.
        assert!(add_missing_bindings(&mut settings));
        for id in [STOP_BINDING, READ_CLIPBOARD_BINDING, READ_LAST_BINDING] {
            assert!(!settings.bindings[id].has_keys(), "{id}");
            assert!(!settings.bindings[id].enabled, "{id}");
        }

        // Once saved, the file needs no more changes.
        let saved = merge_into_stored(Some(stored), &settings);
        assert_eq!(saved["bindings"]["play_pause"]["current_binding"], "alt+p");
        assert_eq!(saved["bindings"]["play_pause"]["enabled"], false);
        assert_eq!(saved["bindings"]["speak"]["enabled"], true);
        let (mut again, changed) = parse_settings(&saved);
        assert!(!changed);
        assert!(!add_missing_bindings(&mut again));
    }

    #[test]
    fn a_file_of_0_1_2_reads_with_every_action_before_it_is_saved_again() {
        let mut stored = stored_defaults();
        stored["bindings"] = stored_bindings_of_0_1_2("disabled");
        let (settings, changed) = read_stored(&stored);
        assert!(changed);
        let mut ids: Vec<&str> = settings.bindings.keys().map(String::as_str).collect();
        ids.sort_unstable();
        let mut expected = BINDING_IDS;
        expected.sort_unstable();
        assert_eq!(ids, expected);
        assert!(!settings.bindings[PLAY_PAUSE_BINDING].enabled);

        // A file this version saved reads as it is.
        let saved = merge_into_stored(Some(stored), &settings);
        let (again, changed) = read_stored(&saved);
        assert!(!changed);
        assert_eq!(again.bindings, settings.bindings);
    }

    #[test]
    fn play_pause_that_had_keys_stays_on_with_them() {
        let mut stored = stored_defaults();
        stored["bindings"] = stored_bindings_of_0_1_2("ctrl+shift+p");
        let (settings, changed) = parse_settings(&stored);
        assert!(!changed);
        let play_pause = &settings.bindings[PLAY_PAUSE_BINDING];
        assert_eq!(play_pause.current_binding, "ctrl+shift+p");
        assert!(play_pause.enabled);
    }

    #[test]
    fn disabled_is_migrated_whatever_its_case_and_default() {
        let mut stored = stored_defaults();
        stored["bindings"] = stored_bindings_of_0_1_2(" Disabled ");
        stored["bindings"]["play_pause"]["default_binding"] = serde_json::json!("disabled");
        let (settings, changed) = parse_settings(&stored);
        assert!(changed);
        let play_pause = &settings.bindings[PLAY_PAUSE_BINDING];
        assert_eq!(play_pause.current_binding, "");
        assert!(!play_pause.enabled);
    }

    #[test]
    fn a_switched_off_shortcut_survives_a_round_trip_with_its_keys() {
        let mut settings = get_default_settings();
        let speak = settings.bindings.get_mut(SPEAK_BINDING).unwrap();
        speak.current_binding = "ctrl+shift+s".to_string();
        speak.enabled = false;
        let saved = merge_into_stored(None, &settings);
        let (loaded, changed) = parse_settings(&saved);
        assert!(!changed);
        assert_eq!(
            loaded.bindings[SPEAK_BINDING],
            settings.bindings[SPEAK_BINDING]
        );
    }

    /// The settings file as Parrot Tempo 0.1.3 saved it: one language and
    /// one voice, no list.
    fn stored_of_0_1_3(language: &str, voice: Option<&str>) -> Value {
        let mut stored = stored_defaults();
        let fields = stored.as_object_mut().unwrap();
        for added_since in ["languages", "auto_detect_language", "chosen_language"] {
            fields.remove(added_since);
        }
        stored["selected_language"] = serde_json::json!(language);
        stored["selected_kokoro_voice"] = serde_json::json!(voice);
        stored
    }

    fn language_codes(settings: &AppSettings) -> Vec<&str> {
        settings.languages.iter().map(|l| l.code.as_str()).collect()
    }

    fn system(locale: &str) -> SystemLanguage {
        SystemLanguage::from_locale(Some(locale))
    }

    /// Reads `stored` on a computer set to `locale`.
    fn read_on(stored: &Value, locale: &str) -> (AppSettings, bool) {
        let (mut settings, _) = parse_stored_fields(stored);
        let changed = update_languages(&mut settings, stored, &system(locale));
        (settings, changed)
    }

    #[test]
    fn a_new_install_has_use_system_language_and_auto_detect() {
        let settings = get_default_settings();
        assert!(settings.auto_detect_language);
        assert_eq!(language_codes(&settings), [languages::SYSTEM]);
        assert_eq!(settings.languages[0].voice, None);
        assert_eq!(settings.chosen_language, None);
        // Nothing to bring up to date in what it saves.
        let saved = merge_into_stored(None, &settings);
        assert!(!read_stored(&saved).1);
    }

    #[test]
    fn settings_of_0_1_3_get_their_saved_languages() {
        let stored = stored_of_0_1_3("auto", None);
        let (settings, changed) = read_on(&stored, "en-US");
        // The file is written again, so the list is saved.
        assert!(changed);
        assert!(settings.auto_detect_language);
        assert_eq!(language_codes(&settings), [languages::SYSTEM]);
        assert_eq!(settings.languages[0].voice, None);

        // Once saved, the file needs no more changes, and an older version
        // still finds the fields it knows.
        let saved = merge_into_stored(Some(stored), &settings);
        assert_eq!(saved["languages"][0]["code"], "system");
        assert_eq!(saved["selected_language"], "auto");
        let (again, changed) = read_on(&saved, "en-US");
        assert!(!changed);
        assert_eq!(again.languages, settings.languages);
    }

    #[test]
    fn the_voice_of_0_1_3_becomes_the_voice_of_use_system_language() {
        let stored = stored_of_0_1_3("auto", Some("af_bella"));
        let (settings, changed) = read_on(&stored, "en-US");
        assert!(changed);
        assert_eq!(language_codes(&settings), [languages::SYSTEM]);
        assert_eq!(settings.languages[0].voice.as_deref(), Some("af_bella"));
    }

    #[test]
    fn a_language_chosen_in_0_1_3_becomes_its_own_entry() {
        let stored = stored_of_0_1_3("es", Some("em_alex"));
        let (settings, changed) = read_on(&stored, "en-US");
        assert!(changed);
        assert_eq!(language_codes(&settings), ["es", languages::SYSTEM]);
        assert_eq!(settings.languages[0].voice.as_deref(), Some("em_alex"));
        assert_eq!(settings.languages[1].voice, None);

        // The list is made once: later changes to it are kept.
        let mut settings = settings;
        settings.languages.swap(0, 1);
        settings.auto_detect_language = false;
        settings.chosen_language = Some("es".to_string());
        let saved = merge_into_stored(Some(stored), &settings);
        let (again, changed) = read_on(&saved, "en-US");
        assert!(!changed);
        assert_eq!(language_codes(&again), [languages::SYSTEM, "es"]);
        assert!(!again.auto_detect_language);
        assert_eq!(again.chosen_language.as_deref(), Some("es"));
    }

    #[test]
    fn old_settings_with_a_broken_field_still_get_their_languages() {
        let mut stored = stored_of_0_1_3("ja", None);
        stored["overlay_position"] = serde_json::json!("sideways");
        let (settings, changed) = read_on(&stored, "en-US");
        assert!(changed);
        assert_eq!(language_codes(&settings), ["ja", languages::SYSTEM]);
    }

    #[test]
    fn a_stored_list_is_kept_in_order() {
        let mut stored = stored_defaults();
        stored["languages"] = serde_json::json!([
            { "code": "ja", "voice": "jf_nezumi" },
            { "code": "klingon" },
            { "code": "system", "voice": null },
            { "code": "ja" },
        ]);
        stored["chosen_language"] = serde_json::json!("klingon");
        let (settings, changed) = read_on(&stored, "en-US");
        assert!(changed);
        assert_eq!(language_codes(&settings), ["ja", languages::SYSTEM]);
        assert_eq!(settings.languages[0].voice.as_deref(), Some("jf_nezumi"));
        // The chosen language isn't saved, so the first one reads.
        assert_eq!(settings.chosen_language, None);

        // A list that isn't one is made again.
        stored["languages"] = serde_json::json!("ja");
        let (settings, changed) = read_on(&stored, "en-US");
        assert!(changed);
        assert_eq!(language_codes(&settings), [languages::SYSTEM]);
    }

    #[test]
    fn a_list_from_before_the_second_engine_is_read_by_kokoro() {
        use crate::managers::model::EngineType;
        let mut stored = stored_defaults();
        stored["languages"] = serde_json::json!([
            { "code": "system", "voice": "af_bella" },
            { "code": "es" },
            { "code": "ja", "voice": "jf_nezumi" },
        ]);
        stored["auto_detect_language"] = serde_json::json!(false);
        stored["chosen_language"] = serde_json::json!("ja");
        let (settings, changed) = read_on(&stored, "en-US");
        // The file is written again, so the engines are saved.
        assert!(changed);
        assert_eq!(language_codes(&settings), [languages::SYSTEM, "es", "ja"]);
        for entry in &settings.languages {
            assert_eq!(entry.engine, Some(EngineType::Kokoro), "{}", entry.code);
        }
        // Nothing the user chose is lost.
        assert_eq!(settings.languages[0].voice.as_deref(), Some("af_bella"));
        assert_eq!(settings.languages[1].voice, None);
        assert_eq!(settings.languages[2].voice.as_deref(), Some("jf_nezumi"));
        assert!(!settings.auto_detect_language);
        assert_eq!(settings.chosen_language.as_deref(), Some("ja"));

        let saved = merge_into_stored(Some(stored), &settings);
        assert_eq!(saved["languages"][1]["engine"], "Kokoro");
        let (again, changed) = read_on(&saved, "en-US");
        assert!(!changed);
        assert_eq!(again.languages, settings.languages);
    }

    #[test]
    fn engines_chosen_since_are_kept() {
        use crate::managers::model::EngineType;
        let mut stored = stored_defaults();
        // "Use System Language" keeps no engine, and that isn't an old list.
        stored["languages"] = serde_json::json!([
            { "code": "system", "engine": null, "voice": null },
            { "code": "pl", "engine": "Supertonic", "voice": "M2" },
            { "code": "es", "engine": "Kokoro", "voice": null },
        ]);
        let (settings, changed) = read_on(&stored, "en-US");
        assert!(!changed);
        let engines: Vec<_> = settings.languages.iter().map(|l| &l.engine).collect();
        assert_eq!(
            engines,
            [
                &None,
                &Some(EngineType::Supertonic),
                &Some(EngineType::Kokoro)
            ]
        );
        assert_eq!(settings.languages[1].voice.as_deref(), Some("M2"));

        // An engine a newer version saved doesn't cost the list.
        stored["languages"][1]["engine"] = serde_json::json!("Zonos");
        let (settings, _) = read_on(&stored, "en-US");
        assert_eq!(language_codes(&settings), [languages::SYSTEM, "pl", "es"]);
        assert_eq!(settings.languages[1].engine, None);
        assert_eq!(settings.languages[1].voice.as_deref(), Some("M2"));
    }

    #[test]
    fn stored_top_overlay_position_moves_to_bottom() {
        let mut stored = stored_defaults();
        stored["overlay_position"] = serde_json::json!("top");
        let (settings, repaired) = parse_settings(&stored);
        assert!(!repaired);
        assert_eq!(settings.overlay_position, OverlayPosition::Bottom);
    }
}
