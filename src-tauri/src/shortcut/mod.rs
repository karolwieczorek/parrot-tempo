//! Keyboard shortcuts, registered with Tauri's global-shortcut plugin.
//!
//! Settings say which keys each action has and whether its shortcut is on.
//! `wanted_shortcuts` decides from that, and from what speech is doing, which
//! shortcuts hold their keys right now; `tauri_impl` registers and releases
//! them to match.

mod handler;
mod tauri_impl;

use log::warn;
use serde::Serialize;
use specta::Type;
use std::collections::HashMap;
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::Shortcut;

use crate::managers::tts::ReadingPhase;
use crate::settings::{
    self, ModelUnloadTimeout, OverlayPosition, ShortcutBinding, BINDING_IDS, PLAY_PAUSE_BINDING,
    STOP_BINDING,
};

use tauri_impl::validate_shortcut;

/// Registers the saved shortcuts with Tauri's global-shortcut plugin. Not
/// for the main thread (see `tauri_impl::sync`).
pub fn init_shortcuts(app: &AppHandle) {
    let mut settings = settings::load_or_create_app_settings(app);
    if reset_incompatible_bindings(&mut settings.bindings) {
        settings::write_settings(app, settings);
    }
    tauri_impl::init(app);
}

/// Call when speech starts, starts to play or ends: play/pause and Stop hold
/// their keys only while something is being read. Safe from any thread.
pub fn reading_changed(app: &AppHandle) {
    tauri_impl::sync_later(app);
}

/// Resets saved bindings Tauri can't register, such as modifier-only or fn
/// shortcuts recorded with the old handy-keys backend, to their defaults.
/// Returns whether any binding changed.
fn reset_incompatible_bindings(bindings: &mut HashMap<String, ShortcutBinding>) -> bool {
    let defaults = settings::get_default_settings().bindings;
    let mut changed = false;
    for (id, binding) in bindings.iter_mut() {
        let Some(default) = defaults.get(id) else {
            continue;
        };
        if !binding.has_keys() || binding.current_binding == default.default_binding {
            continue;
        }
        if let Err(e) = validate_shortcut(&binding.current_binding) {
            warn!(
                "Resetting shortcut '{}' ({}) to its default: {}",
                id, binding.current_binding, e
            );
            binding.current_binding = default.default_binding.clone();
            binding.enabled &= binding.has_keys();
            changed = true;
        }
    }
    changed
}

/// When an action's shortcut holds its keys, if it is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holds {
    Always,
    /// From the moment a reading is asked for until it ends.
    WhileReading,
    /// While speech plays or is paused.
    WhilePlaying,
}

/// Play/pause and Stop mean nothing without a reading, so they leave their
/// keys to other apps until there is one.
fn holds(id: &str) -> Holds {
    match id {
        PLAY_PAUSE_BINDING => Holds::WhilePlaying,
        STOP_BINDING => Holds::WhileReading,
        _ => Holds::Always,
    }
}

/// The shortcuts that should be registered now, by action id. `recording` is
/// set while the settings window records keys: nothing is registered then,
/// so the window sees every key. When two actions have the same keys, which
/// settings never save, the first one gets them.
fn wanted_shortcuts(
    bindings: &HashMap<String, ShortcutBinding>,
    phase: ReadingPhase,
    recording: bool,
) -> Vec<(String, Shortcut)> {
    let mut wanted: Vec<(String, Shortcut)> = Vec::new();
    if recording {
        return wanted;
    }
    for id in BINDING_IDS {
        let Some(binding) = bindings.get(id).filter(|binding| binding.is_active()) else {
            continue;
        };
        let now = match holds(id) {
            Holds::Always => true,
            Holds::WhileReading => phase != ReadingPhase::Idle,
            Holds::WhilePlaying => matches!(phase, ReadingPhase::Speaking | ReadingPhase::Paused),
        };
        let Ok(shortcut) = binding.current_binding.parse::<Shortcut>() else {
            continue;
        };
        if now && !wanted.iter().any(|(_, taken)| *taken == shortcut) {
            wanted.push((id.to_string(), shortcut));
        }
    }
    wanted
}

/// The action other than `id` that has the keys `shortcut`, switched on or
/// not: a switched-off shortcut keeps its keys for when it's switched on.
fn action_using(
    bindings: &HashMap<String, ShortcutBinding>,
    id: &str,
    shortcut: &Shortcut,
) -> Option<String> {
    BINDING_IDS
        .into_iter()
        .filter(|other| *other != id)
        .find(|other| {
            bindings.get(*other).is_some_and(|binding| {
                binding
                    .current_binding
                    .parse::<Shortcut>()
                    .is_ok_and(|keys| keys == *shortcut)
            })
        })
        .map(str::to_string)
}

// ============================================================================
// Binding Management Commands
// ============================================================================

/// Why a shortcut wasn't changed. Nothing is saved when one is returned.
#[derive(Serialize, Type, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShortcutError {
    /// Another action of this app already has these keys.
    UsedByAction {
        action: String,
    },
    /// The system or another app holds these keys.
    Unavailable,
    /// These keys can't be a global shortcut. It takes exactly one key, with
    /// or without modifiers.
    Invalid,
    /// The action has no keys, so there is nothing to switch on.
    NotSet,
    UnknownAction,
}

fn known_binding<'a>(
    bindings: &'a mut HashMap<String, ShortcutBinding>,
    id: &str,
) -> Result<&'a mut ShortcutBinding, ShortcutError> {
    if !BINDING_IDS.contains(&id) {
        return Err(ShortcutError::UnknownAction);
    }
    bindings.get_mut(id).ok_or(ShortcutError::UnknownAction)
}

/// Checks that `keys` can become the shortcut of `id`: they parse and no
/// other action has them. `available` then asks the system for them.
fn check_keys(
    bindings: &HashMap<String, ShortcutBinding>,
    id: &str,
    keys: &str,
    available: impl FnOnce(&Shortcut) -> bool,
) -> Result<(), ShortcutError> {
    let shortcut = keys
        .parse::<Shortcut>()
        .map_err(|_| ShortcutError::Invalid)?;
    if let Some(action) = action_using(bindings, id, &shortcut) {
        return Err(ShortcutError::UsedByAction { action });
    }
    if !available(&shortcut) {
        return Err(ShortcutError::Unavailable);
    }
    Ok(())
}

/// Gives the action `id` the keys `keys`. An action that had no keys is
/// switched on with its first ones; otherwise the switch stays as it is.
fn change_keys(
    bindings: &mut HashMap<String, ShortcutBinding>,
    id: &str,
    keys: &str,
    available: impl FnOnce(&Shortcut) -> bool,
) -> Result<ShortcutBinding, ShortcutError> {
    let keys = keys.trim();
    known_binding(bindings, id)?;
    check_keys(bindings, id, keys, available)?;
    let binding = known_binding(bindings, id)?;
    if !binding.has_keys() {
        binding.enabled = true;
    }
    binding.current_binding = keys.to_string();
    Ok(binding.clone())
}

/// Switches the shortcut of `id` on or off. Its keys stay.
fn change_enabled(
    bindings: &mut HashMap<String, ShortcutBinding>,
    id: &str,
    enabled: bool,
    available: impl FnOnce(&Shortcut) -> bool,
) -> Result<ShortcutBinding, ShortcutError> {
    let keys = known_binding(bindings, id)?.current_binding.clone();
    if enabled {
        if keys.trim().is_empty() {
            return Err(ShortcutError::NotSet);
        }
        check_keys(bindings, id, &keys, available)?;
    }
    let binding = known_binding(bindings, id)?;
    binding.enabled = enabled;
    Ok(binding.clone())
}

/// Gives the action `id` its default keys back. An action without default
/// keys loses its keys, and with them its use: it is switched off.
fn reset_keys(
    bindings: &mut HashMap<String, ShortcutBinding>,
    id: &str,
    available: impl FnOnce(&Shortcut) -> bool,
) -> Result<ShortcutBinding, ShortcutError> {
    let default = known_binding(bindings, id)?.default_binding.clone();
    if !default.trim().is_empty() {
        return change_keys(bindings, id, &default, available);
    }
    let binding = known_binding(bindings, id)?;
    binding.current_binding = String::new();
    binding.enabled = false;
    Ok(binding.clone())
}

/// Runs `change` on the saved bindings, saves them when it succeeds and
/// brings the registered shortcuts in step.
fn update_bindings(
    app: &AppHandle,
    change: impl FnOnce(
        &mut HashMap<String, ShortcutBinding>,
        &dyn Fn(&Shortcut) -> bool,
    ) -> Result<ShortcutBinding, ShortcutError>,
) -> Result<ShortcutBinding, ShortcutError> {
    let mut registry = tauri_impl::lock();
    let mut settings = settings::get_settings(app);
    let binding = change(&mut settings.bindings, &|shortcut| {
        registry.is_available(app, shortcut)
    })?;
    settings::write_settings(app, settings);
    registry.sync(app);
    Ok(binding)
}

// These commands are `async` to keep them off the main thread, which the
// global-shortcut plugin needs free while it registers.

/// Gives an action new keys. Refused when another action has them or the
/// system won't give them; the old keys stay then.
#[tauri::command(async)]
#[specta::specta]
pub fn change_binding(
    app: AppHandle,
    id: String,
    binding: String,
) -> Result<ShortcutBinding, ShortcutError> {
    update_bindings(&app, |bindings, available| {
        change_keys(bindings, &id, &binding, available)
    })
}

/// Gives an action its default keys back.
#[tauri::command(async)]
#[specta::specta]
pub fn reset_binding(app: AppHandle, id: String) -> Result<ShortcutBinding, ShortcutError> {
    update_bindings(&app, |bindings, available| {
        reset_keys(bindings, &id, available)
    })
}

/// Switches an action's shortcut on or off. It keeps its keys.
#[tauri::command(async)]
#[specta::specta]
pub fn set_binding_enabled(
    app: AppHandle,
    id: String,
    enabled: bool,
) -> Result<ShortcutBinding, ShortcutError> {
    update_bindings(&app, |bindings, available| {
        change_enabled(bindings, &id, enabled, available)
    })
}

/// The actions whose shortcut is on but doesn't work, because the system or
/// another app holds its keys. Registering them is tried again first. The
/// "shortcuts-unavailable" event carries the same list when it changes.
#[tauri::command(async)]
#[specta::specta]
pub fn get_unavailable_shortcuts(app: AppHandle) -> Vec<String> {
    tauri_impl::unavailable(&app)
}

/// Releases every shortcut while the user records keys in settings, so the
/// window sees the keys and no action fires.
#[tauri::command(async)]
#[specta::specta]
pub fn suspend_shortcuts(app: AppHandle) {
    tauri_impl::set_recording(&app, true);
}

/// Registers the shortcuts again once recording is over.
#[tauri::command(async)]
#[specta::specta]
pub fn resume_shortcuts(app: AppHandle) {
    tauri_impl::set_recording(&app, false);
}

// ============================================================================
// General Settings Commands
// ============================================================================

#[tauri::command]
#[specta::specta]
pub fn change_selected_language_setting(app: AppHandle, language: String) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    settings.selected_language = language;
    settings::write_settings(&app, settings);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_kokoro_voice_setting(app: AppHandle, voice: Option<String>) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    settings.selected_kokoro_voice = voice
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    settings::write_settings(&app, settings);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_overlay_position_setting(app: AppHandle, position: String) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    let parsed = match position.as_str() {
        "none" => OverlayPosition::None,
        "bottom" => OverlayPosition::Bottom,
        other => {
            warn!("Invalid overlay position '{}', defaulting to bottom", other);
            OverlayPosition::Bottom
        }
    };
    settings.overlay_position = parsed;
    settings::write_settings(&app, settings);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_model_unload_timeout_setting(app: AppHandle, timeout: String) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    settings.model_unload_timeout = ModelUnloadTimeout::from_setting_value(&timeout)?;
    settings::write_settings(&app, settings);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_start_hidden_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    settings.start_hidden = enabled;
    settings::write_settings(&app, settings);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_autostart_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    settings.autostart_enabled = enabled;
    settings::write_settings(&app, settings);

    // Apply the autostart setting immediately
    let autostart_manager = app.autolaunch();
    if enabled {
        let _ = autostart_manager.enable();
    } else {
        let _ = autostart_manager.disable();
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn change_tts_speed_setting(app: AppHandle, speed: f32) -> Result<(), String> {
    let mut settings = settings::get_settings(&app);
    settings.tts_speed = speed.clamp(0.5, 2.0);
    let speed = settings.tts_speed;
    settings::write_settings(&app, settings);
    // Speech that is playing is generated again at the new speed.
    if let Some(tts) = app.try_state::<std::sync::Arc<crate::managers::tts::TTSManager>>() {
        tts.set_speed(speed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{READ_CLIPBOARD_BINDING, READ_LAST_BINDING, SPEAK_BINDING};

    const ALL_PHASES: [ReadingPhase; 4] = [
        ReadingPhase::Idle,
        ReadingPhase::Preparing,
        ReadingPhase::Speaking,
        ReadingPhase::Paused,
    ];

    fn defaults() -> HashMap<String, ShortcutBinding> {
        settings::get_default_settings().bindings
    }

    fn bindings_with_speak(shortcut: &str) -> HashMap<String, ShortcutBinding> {
        let mut bindings = defaults();
        bindings.get_mut("speak").unwrap().current_binding = shortcut.to_string();
        bindings
    }

    /// Every action switched on, each with its own keys.
    fn all_on() -> HashMap<String, ShortcutBinding> {
        let mut bindings = defaults();
        for (id, keys) in [
            (SPEAK_BINDING, "ctrl+space"),
            (PLAY_PAUSE_BINDING, "alt+p"),
            (STOP_BINDING, "alt+s"),
            (READ_CLIPBOARD_BINDING, "alt+c"),
            (READ_LAST_BINDING, "alt+l"),
        ] {
            let binding = bindings.get_mut(id).unwrap();
            binding.current_binding = keys.to_string();
            binding.enabled = true;
        }
        bindings
    }

    fn wanted_ids(bindings: &HashMap<String, ShortcutBinding>, phase: ReadingPhase) -> Vec<String> {
        wanted_shortcuts(bindings, phase, false)
            .into_iter()
            .map(|(id, _)| id)
            .collect()
    }

    fn free(_: &Shortcut) -> bool {
        true
    }

    fn taken(_: &Shortcut) -> bool {
        false
    }

    #[test]
    fn a_new_install_registers_only_read_selection() {
        for phase in ALL_PHASES {
            assert_eq!(wanted_ids(&defaults(), phase), [SPEAK_BINDING], "{phase:?}");
        }
    }

    #[test]
    fn play_pause_and_stop_hold_their_keys_only_while_reading() {
        let bindings = all_on();
        let always = [SPEAK_BINDING, READ_CLIPBOARD_BINDING, READ_LAST_BINDING];
        assert_eq!(wanted_ids(&bindings, ReadingPhase::Idle), always);
        // Nothing plays yet, so there's nothing to pause, but it can be stopped.
        assert_eq!(
            wanted_ids(&bindings, ReadingPhase::Preparing),
            [
                SPEAK_BINDING,
                STOP_BINDING,
                READ_CLIPBOARD_BINDING,
                READ_LAST_BINDING
            ]
        );
        for phase in [ReadingPhase::Speaking, ReadingPhase::Paused] {
            assert_eq!(wanted_ids(&bindings, phase), BINDING_IDS, "{phase:?}");
        }
    }

    #[test]
    fn a_switched_off_shortcut_is_never_registered() {
        for id in BINDING_IDS {
            let mut bindings = all_on();
            bindings.get_mut(id).unwrap().enabled = false;
            for phase in ALL_PHASES {
                assert!(!wanted_ids(&bindings, phase).contains(&id.to_string()));
            }
            // Its keys are still there for when it's switched on again.
            assert!(bindings[id].has_keys());
        }
    }

    #[test]
    fn a_shortcut_without_keys_is_never_registered() {
        let mut bindings = all_on();
        bindings.get_mut(STOP_BINDING).unwrap().current_binding = String::new();
        assert!(!wanted_ids(&bindings, ReadingPhase::Speaking).contains(&STOP_BINDING.to_string()));
    }

    #[test]
    fn nothing_is_registered_while_keys_are_recorded() {
        for phase in ALL_PHASES {
            assert!(wanted_shortcuts(&all_on(), phase, true).is_empty());
        }
    }

    #[test]
    fn shared_keys_go_to_the_first_action_only() {
        let mut bindings = all_on();
        bindings.get_mut(STOP_BINDING).unwrap().current_binding = "ctrl+space".to_string();
        let wanted = wanted_shortcuts(&bindings, ReadingPhase::Speaking, false);
        let space = "ctrl+space".parse::<Shortcut>().unwrap();
        let holders: Vec<&str> = wanted
            .iter()
            .filter(|(_, shortcut)| *shortcut == space)
            .map(|(id, _)| id.as_str())
            .collect();
        assert_eq!(holders, [SPEAK_BINDING]);
    }

    #[test]
    fn switching_off_keeps_the_keys_and_switching_on_brings_them_back() {
        let mut bindings = all_on();
        let off = change_enabled(&mut bindings, SPEAK_BINDING, false, taken).unwrap();
        assert!(!off.enabled);
        assert_eq!(off.current_binding, "ctrl+space");
        assert!(wanted_ids(&bindings, ReadingPhase::Idle)
            .iter()
            .all(|id| id != SPEAK_BINDING));

        let on = change_enabled(&mut bindings, SPEAK_BINDING, true, free).unwrap();
        assert!(on.enabled);
        assert_eq!(on.current_binding, "ctrl+space");
        assert!(wanted_ids(&bindings, ReadingPhase::Idle).contains(&SPEAK_BINDING.to_string()));
    }

    #[test]
    fn a_shortcut_without_keys_cannot_be_switched_on() {
        let mut bindings = defaults();
        assert_eq!(
            change_enabled(&mut bindings, STOP_BINDING, true, free),
            Err(ShortcutError::NotSet)
        );
        assert!(!bindings[STOP_BINDING].enabled);
    }

    #[test]
    fn switching_on_is_refused_when_the_keys_are_taken() {
        let mut bindings = defaults();
        // Another app holds Alt+P.
        assert_eq!(
            change_enabled(&mut bindings, PLAY_PAUSE_BINDING, true, taken),
            Err(ShortcutError::Unavailable)
        );
        assert!(!bindings[PLAY_PAUSE_BINDING].enabled);

        // Read selection was given play/pause's keys while that was off.
        let default_play_pause = bindings[PLAY_PAUSE_BINDING].default_binding.clone();
        let mut bindings = bindings_with_speak("ctrl+shift+s");
        bindings.get_mut(STOP_BINDING).unwrap().current_binding = default_play_pause;
        assert_eq!(
            change_enabled(&mut bindings, STOP_BINDING, true, free),
            Err(ShortcutError::UsedByAction {
                action: PLAY_PAUSE_BINDING.to_string()
            })
        );
    }

    #[test]
    fn the_first_keys_switch_a_shortcut_on() {
        let mut bindings = defaults();
        let stop = change_keys(&mut bindings, STOP_BINDING, "ctrl+shift+x", free).unwrap();
        assert!(stop.enabled);
        assert_eq!(stop.current_binding, "ctrl+shift+x");
        assert_eq!(bindings[STOP_BINDING], stop);
    }

    #[test]
    fn new_keys_leave_the_switch_as_it_is() {
        let mut bindings = defaults();
        let off = change_keys(&mut bindings, PLAY_PAUSE_BINDING, "ctrl+shift+p", free).unwrap();
        assert!(!off.enabled);
        assert_eq!(off.current_binding, "ctrl+shift+p");
        let on = change_keys(&mut bindings, SPEAK_BINDING, "ctrl+shift+s", free).unwrap();
        assert!(on.enabled);
    }

    #[test]
    fn keys_of_another_action_are_refused_and_the_old_keys_stay() {
        let mut bindings = all_on();
        let before = bindings.clone();
        assert_eq!(
            change_keys(&mut bindings, STOP_BINDING, "ctrl+space", free),
            Err(ShortcutError::UsedByAction {
                action: SPEAK_BINDING.to_string()
            })
        );
        // The same keys written another way are the same shortcut.
        assert_eq!(
            change_keys(&mut bindings, STOP_BINDING, "Control+Space", free),
            Err(ShortcutError::UsedByAction {
                action: SPEAK_BINDING.to_string()
            })
        );
        assert_eq!(bindings, before);

        // A switched-off shortcut still owns its keys.
        bindings.get_mut(SPEAK_BINDING).unwrap().enabled = false;
        assert_eq!(
            change_keys(&mut bindings, STOP_BINDING, "ctrl+space", free),
            Err(ShortcutError::UsedByAction {
                action: SPEAK_BINDING.to_string()
            })
        );
        // An action can be given the keys it already has.
        assert!(change_keys(&mut bindings, STOP_BINDING, "alt+s", free).is_ok());
    }

    #[test]
    fn keys_the_system_refuses_are_refused_and_the_old_keys_stay() {
        let mut bindings = all_on();
        let before = bindings.clone();
        assert_eq!(
            change_keys(&mut bindings, STOP_BINDING, "ctrl+shift+x", taken),
            Err(ShortcutError::Unavailable)
        );
        assert_eq!(bindings, before);
    }

    #[test]
    fn keys_that_cannot_be_a_shortcut_are_refused() {
        let mut bindings = all_on();
        let before = bindings.clone();
        for keys in ["ctrl+shift", "ctrl", "", "  ", "fn+space", "ctrl+a+b"] {
            assert_eq!(
                change_keys(&mut bindings, STOP_BINDING, keys, free),
                Err(ShortcutError::Invalid),
                "{keys:?}"
            );
        }
        assert_eq!(bindings, before);
    }

    #[test]
    fn unknown_actions_are_refused() {
        let mut bindings = defaults();
        let unknown = Err(ShortcutError::UnknownAction);
        assert_eq!(change_keys(&mut bindings, "cancel", "alt+x", free), unknown);
        assert_eq!(change_enabled(&mut bindings, "cancel", true, free), unknown);
        assert_eq!(reset_keys(&mut bindings, "cancel", free), unknown);
    }

    #[test]
    fn reset_gives_the_default_keys_back() {
        let mut bindings = bindings_with_speak("ctrl+shift+s");
        let default = bindings[SPEAK_BINDING].default_binding.clone();
        let speak = reset_keys(&mut bindings, SPEAK_BINDING, free).unwrap();
        assert_eq!(speak.current_binding, default);
        assert!(speak.enabled);

        // Reset changes the keys, not the switch.
        let mut bindings = defaults();
        change_keys(&mut bindings, PLAY_PAUSE_BINDING, "ctrl+shift+p", free).unwrap();
        let play_pause = reset_keys(&mut bindings, PLAY_PAUSE_BINDING, free).unwrap();
        assert_eq!(play_pause.current_binding, play_pause.default_binding);
        assert!(!play_pause.enabled);
    }

    #[test]
    fn reset_of_an_action_without_default_keys_unsets_it() {
        for id in [STOP_BINDING, READ_CLIPBOARD_BINDING, READ_LAST_BINDING] {
            let mut bindings = all_on();
            // Nothing is asked of the system when the keys are only dropped.
            let binding = reset_keys(&mut bindings, id, taken).unwrap();
            assert_eq!(binding.current_binding, "");
            assert!(!binding.enabled);
            assert!(!binding.is_active());
        }
    }

    #[test]
    fn reset_is_refused_when_another_action_took_the_default_keys() {
        let mut bindings = bindings_with_speak("ctrl+shift+s");
        let default = bindings[SPEAK_BINDING].default_binding.clone();
        change_keys(&mut bindings, STOP_BINDING, &default, free).unwrap();
        assert_eq!(
            reset_keys(&mut bindings, SPEAK_BINDING, free),
            Err(ShortcutError::UsedByAction {
                action: STOP_BINDING.to_string()
            })
        );
        assert_eq!(bindings[SPEAK_BINDING].current_binding, "ctrl+shift+s");
    }

    #[test]
    fn errors_reach_the_window_with_their_kind() {
        let error = ShortcutError::UsedByAction {
            action: SPEAK_BINDING.to_string(),
        };
        assert_eq!(
            serde_json::to_value(error).unwrap(),
            serde_json::json!({ "kind": "used_by_action", "action": "speak" })
        );
        assert_eq!(
            serde_json::to_value(ShortcutError::Unavailable).unwrap(),
            serde_json::json!({ "kind": "unavailable" })
        );
    }

    #[test]
    fn compatible_bindings_are_kept() {
        for shortcut in [
            "ctrl+shift+k",
            "command+shift+1",
            "super+f5",
            "ctrl+alt+;",
            "shift+up",
            "ctrl+esc",
            "alt+p",
            "option+space",
        ] {
            let mut bindings = bindings_with_speak(shortcut);
            assert!(!reset_incompatible_bindings(&mut bindings), "{shortcut}");
            assert_eq!(bindings["speak"].current_binding, shortcut);
        }
        // Actions without keys are left without.
        let mut bindings = defaults();
        assert!(!reset_incompatible_bindings(&mut bindings));
        assert_eq!(bindings[STOP_BINDING].current_binding, "");
    }

    #[test]
    fn incompatible_bindings_reset_to_default() {
        let default = defaults()["speak"].current_binding.clone();
        // Modifier-only and fn shortcuts the old handy-keys backend accepted.
        for shortcut in ["ctrl+shift", "fn+space", "fn"] {
            let mut bindings = bindings_with_speak(shortcut);
            bindings.get_mut(STOP_BINDING).unwrap().current_binding = shortcut.to_string();
            bindings.get_mut(STOP_BINDING).unwrap().enabled = true;
            assert!(reset_incompatible_bindings(&mut bindings), "{shortcut}");
            assert_eq!(bindings["speak"].current_binding, default);
            assert!(bindings["speak"].enabled);
            // Stop has no default keys to go back to.
            assert_eq!(bindings[STOP_BINDING].current_binding, "");
            assert!(!bindings[STOP_BINDING].enabled);
        }
    }
}
