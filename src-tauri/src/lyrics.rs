//! Lyrics worker: looks lyrics up off the media thread (the network can be slow)
//! and pushes the result to the UI.

use std::sync::{mpsc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::lrc::{self, Line, Query, Resolver, Settings};

/// What the UI receives. `key` is the track it belongs to (`MediaState.track_key`).
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payload {
    pub key: String,
    pub lines: Vec<Line>,
    /// Positive delays the lyrics, negative shows them earlier.
    pub offset_ms: i64,
}

pub struct LyricsHandle {
    latest: Mutex<Option<Payload>>,
}

/// Register state and start the worker. Returns the sender for lookup requests,
/// or None when lyrics are turned off in config.json.
pub fn start(app: &AppHandle) -> Option<mpsc::Sender<Query>> {
    app.manage(LyricsHandle {
        latest: Mutex::new(None),
    });

    let settings = Settings::load();
    if !settings.enabled {
        return None;
    }

    let (tx, rx) = mpsc::channel::<Query>();
    let app = app.clone();
    std::thread::Builder::new()
        .name("lyrics".into())
        .spawn(move || {
            let dir = crate::paths::app_dir();
            let mut resolver = Resolver::new(lrc::API, dir.as_ref().map(|d| d.join("lyrics")))
                .with_log(dir.as_ref().map(|d| d.join("lyrics.log")));
            resolver.note(format!(
                "--- Island {} lyrics worker started (offset {} ms) ---",
                env!("CARGO_PKG_VERSION"),
                settings.offset_ms
            ));
            while let Ok(mut query) = rx.recv() {
                // Skipping through tracks queues several requests; only the newest matters.
                while let Ok(newer) = rx.try_recv() {
                    query = newer;
                }
                // A bug in one lookup must not end lyrics for the rest of the session.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| resolver.resolve(&query)));
                let Some(lines) = result.unwrap_or_else(|_| {
                    resolver.note(format!("lookup panicked for {:?}; see crash.log", query.title));
                    None
                }) else {
                    continue;
                };
                let payload = Payload {
                    key: query.key,
                    lines,
                    offset_ms: settings.offset_ms,
                };
                let handle = app.state::<LyricsHandle>();
                if let Ok(mut slot) = handle.latest.lock() {
                    *slot = Some(payload.clone());
                }
                let _ = app.emit("lyrics://update", payload);
            }
        })
        .expect("failed to spawn lyrics thread");
    Some(tx)
}

/// The most recent lyrics, for a UI that mounted after the event fired.
#[tauri::command]
pub fn get_lyrics(handle: State<'_, LyricsHandle>) -> Option<Payload> {
    handle.latest.lock().ok().and_then(|slot| slot.clone())
}
