//! Routes shortcut presses to their actions.

use log::warn;
use tauri::{AppHandle, Manager};

use crate::actions;
use crate::settings::{
    PLAY_PAUSE_BINDING, READ_CLIPBOARD_BINDING, READ_LAST_BINDING, SPEAK_BINDING, STOP_BINDING,
};
use crate::ActionCoordinator;

pub fn handle_shortcut_event(app: &AppHandle, binding_id: &str, is_pressed: bool) {
    match binding_id {
        // The coordinator needs the releases too, to ignore key repeat.
        SPEAK_BINDING => match app.try_state::<ActionCoordinator>() {
            Some(coordinator) => coordinator.send(is_pressed),
            None => warn!("ActionCoordinator is not initialized"),
        },
        _ if !is_pressed => {}
        PLAY_PAUSE_BINDING => actions::toggle_pause(app),
        STOP_BINDING => actions::stop_reading(app),
        READ_CLIPBOARD_BINDING => actions::read_clipboard(app),
        READ_LAST_BINDING => actions::read_last_text(app),
        _ => warn!("No action for shortcut '{binding_id}'"),
    }
}
