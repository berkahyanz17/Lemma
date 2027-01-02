//! Glue for the full-screen background (Update 44): choose the file, change the look, let the
//! webview read exactly that one file. The names and numbers are in `mod.rs`.

use std::path::Path;

use serde_json::Value;
use tauri::{AppHandle, Manager};

use super::{clamp_blur, clamp_percent, kind_of, Fit};
use crate::shell::log::{write, Log};
use crate::shell::settings::Settings;

/// Let the webview read the chosen file (and nothing else) through the asset protocol.
pub fn allow(app: &AppHandle) {
    let Some(file) = app.state::<Settings>().get().bg_file else {
        return;
    };
    allow_file(app, &file);
}

fn allow_file(app: &AppHandle, file: &Path) {
    if let Err(e) = app.asset_protocol_scope().allow_file(file) {
        write(
            Log::Fullscreen,
            &format!("background: can't open {} to the page: {e}", file.display()),
        );
    }
}

/// Ask for a video or picture. Returns its path, or None when cancelled or it is not a video or picture.
#[tauri::command]
pub async fn bg_pick(app: AppHandle) -> Option<String> {
    let _away = crate::shell::overlay::out_of_the_way(&app);
    let picked = tauri::async_runtime::spawn_blocking(crate::shell::startup::pick_media)
        .await
        .ok()??;
    if kind_of(&picked).is_none() {
        write(
            Log::Fullscreen,
            &format!("background: {} is not a video or picture", picked.display()),
        );
        return None;
    }
    allow_file(&app, &picked);
    crate::shell::overlay::apply(&app, |c| c.bg_file = Some(picked.clone()));
    Some(picked.to_string_lossy().into_owned())
}

/// Take the background away (the file stays where it is).
#[tauri::command]
pub fn bg_clear(app: AppHandle) {
    crate::shell::overlay::apply(&app, |c| c.bg_file = None);
}

/// Change one look setting: "opacity", "dim", "blur" (numbers) or "fit" (a name).
#[tauri::command]
pub fn bg_set(app: AppHandle, key: String, value: Value) {
    let n = value.as_i64().or_else(|| value.as_f64().map(|f| f.round() as i64));
    match (key.as_str(), n) {
        ("opacity", Some(n)) => {
            crate::shell::overlay::apply(&app, |c| c.bg_opacity = clamp_percent(n));
        }
        ("dim", Some(n)) => {
            crate::shell::overlay::apply(&app, |c| c.bg_dim = clamp_percent(n));
        }
        ("blur", Some(n)) => {
            crate::shell::overlay::apply(&app, |c| c.bg_blur = clamp_blur(n));
        }
        ("fit", None) => {
            if let Some(f) = value.as_str().and_then(Fit::parse) {
                crate::shell::overlay::apply(&app, |c| c.bg_fit = f);
            }
        }
        _ => {}
    }
}
