//! The UI asks which hotkeys are really active, to show them in its button hints.

use std::collections::BTreeMap;

/// Action key (`playPause`, `pin`, ...) -> text like "Ctrl+Alt+K". Missing = no active hotkey.
#[tauri::command]
pub fn get_hotkeys() -> BTreeMap<String, String> {
    crate::hotkeys::active()
}
