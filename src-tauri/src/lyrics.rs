//! Lyrics worker: looks lyrics up off the media thread (the network can be slow)
//! and pushes the result to the UI.

use std::sync::atomic::Ordering;
use std::sync::{mpsc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::model::RETRY_EPOCH;
use crate::lrc::{self, Line, Query, Resolver};

/// What the UI receives. `key` is the track it belongs to (`MediaState.track_key`).
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payload {
    pub key: String,
    pub lines: Vec<Line>,
}

pub struct LyricsHandle {
    latest: Mutex<Option<Payload>>,
}

/// Register state and start the worker. Returns the sender for lookup requests.
/// Whether lyrics are wanted is decided by the sender (see `media.rs`), so the setting can change live.
pub fn start(app: &AppHandle) -> mpsc::Sender<Query> {
    app.manage(LyricsHandle {
        latest: Mutex::new(None),
    });

    let (tx, rx) = mpsc::channel::<Query>();
    let app = app.clone();
    std::thread::Builder::new()
        .name("lyrics".into())
        .spawn(move || {
            let dir = crate::paths::app_dir();
            let mut resolver = Resolver::new(lrc::API, dir.as_ref().map(|d| d.join("lyrics")))
                .with_log(dir.as_ref().map(|d| d.join("lyrics.log")));
            resolver.note(format!(
                "--- Lemma {} lyrics worker started ---",
                env!("CARGO_PKG_VERSION"),
            ));
            let mut seen_epoch = RETRY_EPOCH.load(Ordering::Relaxed);
            while let Ok(mut query) = rx.recv() {
                // Skipping through tracks queues several requests; only the newest matters.
                while let Ok(newer) = rx.try_recv() {
                    query = newer;
                }
                // A bug in one lookup must not end lyrics for the rest of the session.
                let epoch = RETRY_EPOCH.load(Ordering::Relaxed);
                if epoch != seen_epoch {
                    seen_epoch = epoch;
                    resolver.forget_misses();
                }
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
                };
                let handle = app.state::<LyricsHandle>();
                if let Ok(mut slot) = handle.latest.lock() {
                    *slot = Some(payload.clone());
                }
                let _ = app.emit("lyrics://update", payload);
            }
        })
        .expect("failed to spawn lyrics thread");
    tx
}

/// The most recent lyrics, for a UI that mounted after the event fired.
#[tauri::command]
pub fn get_lyrics(handle: State<'_, LyricsHandle>) -> Option<Payload> {
    handle.latest.lock().ok().and_then(|slot| slot.clone())
}
