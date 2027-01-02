//! Commands for the library folder form (first launch, and the tray's "Library folder...").

use std::sync::atomic::Ordering;

use serde::Serialize;
use tauri::State;

use crate::library;
use crate::media::model::RETRY_EPOCH;
use crate::shell::settings::Settings;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryInfo {
    /// The chosen folder, if any.
    pub root: Option<String>,
    /// The question has been answered (or skipped) before.
    pub asked: bool,
    /// The chosen folder is there right now (an unplugged drive makes this false).
    pub reachable: bool,
}

#[tauri::command]
pub fn library_get(settings: State<'_, Settings>) -> LibraryInfo {
    let cfg = settings.get();
    LibraryInfo {
        reachable: library::dirs_for(cfg.library_root.as_deref()).is_some(),
        root: cfg.library_root.map(|r| r.to_string_lossy().into_owned()),
        asked: cfg.library_asked,
    }
}

/// Use `root` as the library folder (creating `Lemmabase` in it), or with `None` just record that
/// the question was answered ("skip"). Returns the reason when it was refused.
#[tauri::command]
pub fn library_set(settings: State<'_, Settings>, root: Option<String>) -> Option<String> {
    let Some(text) = root else {
        settings.update(|c| c.library_asked = true);
        return None;
    };
    let path = match library::validate_root(&text) {
        Ok(p) => p,
        Err(e) => return Some(e),
    };
    if let Err(e) = library::ensure(&path) {
        return Some(format!("Can't create Lemmabase there: {e}"));
    }
    settings.update(|c| {
        c.library_root = Some(path);
        c.library_asked = true;
    });
    // Ask about the track on screen again: it may already be in the new library.
    RETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
    None
}

/// Windows' folder picker. Returns the chosen folder, or None if it was cancelled.
#[tauri::command]
pub async fn pick_folder(app: tauri::AppHandle) -> Option<String> {
    let _away = crate::shell::overlay::out_of_the_way(&app);
    let picked = tauri::async_runtime::spawn_blocking(crate::shell::startup::pick_folder)
        .await
        .ok()?;
    picked.map(|p| p.to_string_lossy().into_owned())
}
