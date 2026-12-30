//! Glue for the per-song lyric timing (Update 40): save it when the user moves the lyrics, bring
//! it back when the song changes. The file logic is `offsets.rs`.

use std::path::PathBuf;

use tauri::{AppHandle, Manager};

use crate::library::{offsets, picks};
use crate::media::model::MediaState;
use crate::shell::log::{write, Log};
use crate::shell::settings::Settings;

fn file(app: &AppHandle) -> Option<PathBuf> {
    let root = app.state::<Settings>().get().library_root;
    offsets::path(root.as_deref(), crate::shell::paths::app_dir().as_deref())
}

/// Remember the timing for the song on screen (0 forgets it).
pub fn save(app: &AppHandle, ms: i64) {
    let Some((title, artist, f)) = app.state::<crate::media::MediaHandle>().track() else {
        return;
    };
    let (Some(path), key) = (file(app), picks::key_for(f.as_deref(), &title, &artist)) else {
        return;
    };
    if let Err(e) = offsets::set(&path, &key, ms) {
        write(Log::Lyrics, &format!("timing not saved: {e}"));
    }
}

/// A new song is on: put its saved timing (or 0) in place, for every window.
pub fn restore(app: &AppHandle, state: &MediaState) {
    if !state.active {
        return;
    }
    let key = picks::key_for(state.file.as_deref(), &state.title, &state.artist);
    let ms = file(app)
        .and_then(|p| offsets::get(&p, &key))
        .unwrap_or(0);
    if ms != app.state::<Settings>().get().lyrics_offset_ms {
        crate::shell::overlay::set_offset(app, ms);
    }
}
