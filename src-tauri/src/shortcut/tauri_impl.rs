//! Registers shortcuts with Tauri's global-shortcut plugin, and releases
//! them, until what is registered matches what `wanted_shortcuts` asks for.

use log::{debug, warn};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::managers::tts::{ReadingPhase, TTSManager};
use crate::settings::{self, ShortcutBinding, BINDING_IDS};

use super::handler::handle_shortcut_event;
use super::wanted_shortcuts;

/// Checks that Tauri's global-shortcut plugin can register `raw`: modifiers
/// plus exactly one main key, which rules out modifier-only and fn shortcuts.
pub fn validate_shortcut(raw: &str) -> Result<(), String> {
    if raw.trim().is_empty() {
        return Err("Shortcut cannot be empty".into());
    }
    raw.parse::<Shortcut>()
        .map(|_| ())
        .map_err(|e| format!("Couldn't read shortcut '{raw}': {e}"))
}

/// The shortcuts this app holds, and what decides them besides the settings.
pub struct Registry {
    /// Nothing is registered before `init`: on macOS that needs a permission
    /// the user gives during onboarding.
    initialized: bool,
    /// The settings window is recording keys.
    recording: bool,
    /// What is registered now, by action id.
    registered: HashMap<String, Shortcut>,
    /// The shortcuts the system refused when they were last registered, by
    /// action id: the system or another app holds their keys.
    refused: HashMap<String, Shortcut>,
}

/// Tells the settings window which actions' shortcuts don't work because
/// their keys are taken. Carries their ids.
const UNAVAILABLE_EVENT: &str = "shortcuts-unavailable";

static REGISTRY: LazyLock<Mutex<Registry>> = LazyLock::new(|| {
    Mutex::new(Registry {
        initialized: false,
        recording: false,
        registered: HashMap::new(),
        refused: HashMap::new(),
    })
});

/// Locks the registry. The plugin registers on the main thread, and whoever
/// holds this lock waits for it there. So the main thread must never wait
/// for the lock: take it on background threads and in `async` commands only.
pub fn lock() -> MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(|e| e.into_inner())
}

impl Registry {
    /// Whether the system gives this app `shortcut`: it is registered and
    /// released again to find out. Another app holding the keys says no.
    pub fn is_available(&self, app: &AppHandle, shortcut: &Shortcut) -> bool {
        if self.registered.values().any(|held| held == shortcut) {
            return true;
        }
        let shortcuts = app.global_shortcut();
        match shortcuts.register(*shortcut) {
            Ok(()) => {
                if let Err(e) = shortcuts.unregister(*shortcut) {
                    warn!("Couldn't release {shortcut} after trying it: {e}");
                }
                true
            }
            Err(e) => {
                debug!("{shortcut} can't be registered: {e}");
                false
            }
        }
    }

    /// Registers and releases shortcuts until they match the settings and
    /// what speech is doing.
    pub fn sync(&mut self, app: &AppHandle) {
        if !self.initialized {
            return;
        }
        let bindings = settings::get_bindings(app);
        let wanted = wanted_shortcuts(&bindings, reading_phase(app), self.recording);
        let (release, take) = changes(&self.registered, &wanted);
        let unavailable_before = self.unavailable();
        self.refused
            .retain(|id, shortcut| has_keys_on(&bindings, id, shortcut));
        for id in release {
            let Some(shortcut) = self.registered.remove(&id) else {
                continue;
            };
            if let Err(e) = app.global_shortcut().unregister(shortcut) {
                warn!("Couldn't release the '{id}' shortcut {shortcut}: {e}");
            }
        }
        for (id, shortcut) in take {
            match register(app, &id, shortcut) {
                Ok(()) => {
                    self.refused.remove(&id);
                    self.registered.insert(id, shortcut);
                }
                // Left out of `registered`, so the next sync tries again.
                Err(e) => {
                    warn!("Couldn't register the '{id}' shortcut {shortcut}: {e}");
                    self.refused.insert(id, shortcut);
                }
            }
        }
        let unavailable = self.unavailable();
        if unavailable != unavailable_before {
            let _ = app.emit(UNAVAILABLE_EVENT, unavailable);
        }
    }

    /// The actions whose shortcut is on but doesn't work, because the system
    /// refused its keys the last time they were registered. Play/pause and
    /// Stop only find out during a reading, and stay listed after it.
    pub fn unavailable(&self) -> Vec<String> {
        BINDING_IDS
            .into_iter()
            .filter(|id| self.refused.contains_key(*id))
            .map(str::to_string)
            .collect()
    }
}

/// Whether the action `id` still has the keys `shortcut`, switched on. A
/// refusal says nothing about other keys, or about a shortcut that is off.
fn has_keys_on(bindings: &HashMap<String, ShortcutBinding>, id: &str, shortcut: &Shortcut) -> bool {
    bindings.get(id).is_some_and(|binding| {
        binding.is_active()
            && binding
                .current_binding
                .parse::<Shortcut>()
                .is_ok_and(|keys| keys == *shortcut)
    })
}

/// What to release and what to register to get from `registered` to
/// `wanted`. Keys that move from one action to another are released first.
fn changes(
    registered: &HashMap<String, Shortcut>,
    wanted: &[(String, Shortcut)],
) -> (Vec<String>, Vec<(String, Shortcut)>) {
    let stays = |id: &str, shortcut: &Shortcut| {
        wanted
            .iter()
            .any(|(wanted_id, wanted_shortcut)| wanted_id == id && wanted_shortcut == shortcut)
    };
    let release = registered
        .iter()
        .filter(|(id, shortcut)| !stays(id, shortcut))
        .map(|(id, _)| id.clone())
        .collect();
    let take = wanted
        .iter()
        .filter(|(id, shortcut)| registered.get(id) != Some(shortcut))
        .cloned()
        .collect();
    (release, take)
}

fn register(app: &AppHandle, id: &str, shortcut: Shortcut) -> Result<(), String> {
    let id = id.to_string();
    app.global_shortcut()
        .on_shortcut(shortcut, move |app, _, event| {
            handle_shortcut_event(app, &id, event.state == ShortcutState::Pressed);
        })
        .map_err(|e| e.to_string())
}

fn reading_phase(app: &AppHandle) -> ReadingPhase {
    // Linux has never registered a shortcut for the time of a reading, so
    // play/pause and Stop don't get their keys there.
    if cfg!(target_os = "linux") {
        return ReadingPhase::Idle;
    }
    app.try_state::<Arc<TTSManager>>()
        .map_or(ReadingPhase::Idle, |speech| speech.reading_phase())
}

/// Registers the saved shortcuts. Calling it again, after the window
/// reloaded, also ends a recording the old page left open.
pub fn init(app: &AppHandle) {
    let mut registry = lock();
    registry.initialized = true;
    registry.recording = false;
    registry.sync(app);
}

/// Releases every shortcut while keys are recorded, and registers them again
/// afterwards.
pub fn set_recording(app: &AppHandle, recording: bool) {
    let mut registry = lock();
    registry.recording = recording;
    registry.sync(app);
}

/// Tries again to register what was refused, and returns the actions whose
/// shortcut still doesn't work.
pub fn unavailable(app: &AppHandle) -> Vec<String> {
    let mut registry = lock();
    registry.sync(app);
    registry.unavailable()
}

/// Brings the registered shortcuts in step on a background thread. For
/// callers that may be on the main thread, such as the tray menu and the
/// shortcuts themselves.
pub fn sync_later(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || lock().sync(&app));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(shortcut: &str) -> Shortcut {
        shortcut.parse().unwrap()
    }

    fn held(entries: &[(&str, &str)]) -> HashMap<String, Shortcut> {
        entries
            .iter()
            .map(|(id, shortcut)| (id.to_string(), keys(shortcut)))
            .collect()
    }

    fn wanted(entries: &[(&str, &str)]) -> Vec<(String, Shortcut)> {
        entries
            .iter()
            .map(|(id, shortcut)| (id.to_string(), keys(shortcut)))
            .collect()
    }

    #[test]
    fn nothing_changes_when_everything_wanted_is_registered() {
        let entries = [("speak", "ctrl+space"), ("stop", "alt+s")];
        let (release, take) = changes(&held(&entries), &wanted(&entries));
        assert!(release.is_empty());
        assert!(take.is_empty());
    }

    #[test]
    fn reading_registers_and_its_end_releases() {
        let idle = [("speak", "ctrl+space")];
        let reading = [
            ("speak", "ctrl+space"),
            ("play_pause", "alt+p"),
            ("stop", "alt+s"),
        ];
        let (release, take) = changes(&held(&idle), &wanted(&reading));
        assert!(release.is_empty());
        assert_eq!(take, wanted(&reading[1..]));

        let (mut release, take) = changes(&held(&reading), &wanted(&idle));
        release.sort();
        assert_eq!(release, ["play_pause", "stop"]);
        assert!(take.is_empty());
    }

    #[test]
    fn new_keys_replace_the_old_ones() {
        let (release, take) = changes(
            &held(&[("speak", "ctrl+space")]),
            &wanted(&[("speak", "ctrl+shift+s")]),
        );
        assert_eq!(release, ["speak"]);
        assert_eq!(take, wanted(&[("speak", "ctrl+shift+s")]));
    }

    #[test]
    fn a_refusal_counts_while_the_shortcut_is_on_with_the_same_keys() {
        let mut bindings = settings::get_default_settings().bindings;
        let space = keys("ctrl+space");
        let speak = bindings.get_mut("speak").unwrap();
        speak.current_binding = "ctrl+space".to_string();
        assert!(has_keys_on(&bindings, "speak", &space));
        // Written another way, they are the same keys.
        assert!(has_keys_on(&bindings, "speak", &keys("Control+Space")));

        // Other keys haven't been refused.
        bindings.get_mut("speak").unwrap().current_binding = "ctrl+shift+s".to_string();
        assert!(!has_keys_on(&bindings, "speak", &space));

        // A shortcut that is off, or has no keys, isn't expected to work.
        let speak = bindings.get_mut("speak").unwrap();
        speak.current_binding = "ctrl+space".to_string();
        speak.enabled = false;
        assert!(!has_keys_on(&bindings, "speak", &space));
        assert!(!has_keys_on(&bindings, "stop", &space));
        assert!(!has_keys_on(&bindings, "no_such_action", &space));
    }

    #[test]
    fn unavailable_actions_come_in_the_order_settings_lists_them() {
        let registry = Registry {
            initialized: true,
            recording: false,
            registered: held(&[("read_clipboard", "alt+c")]),
            refused: held(&[("stop", "alt+s"), ("speak", "ctrl+space")]),
        };
        assert_eq!(registry.unavailable(), ["speak", "stop"]);
    }

    #[test]
    fn a_failed_registration_is_tried_again() {
        // Nothing is held for "speak" after its registration failed.
        let (release, take) = changes(&held(&[]), &wanted(&[("speak", "ctrl+space")]));
        assert!(release.is_empty());
        assert_eq!(take.len(), 1);
    }
}
