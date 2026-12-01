//! Cover worker: looks cover art up off the media thread and pushes it to the UI.
//! Mirrors `lyrics.rs`.

use std::sync::atomic::Ordering;
use std::sync::{mpsc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::cover::{self, Endpoints, Resolver};
use crate::model::RETRY_EPOCH;
use crate::lrc::Query;

/// What the UI receives. `key` is the track it belongs to (`MediaState.track_key`).
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payload {
    pub key: String,
    /// `data:` URL.
    pub art: String,
}

pub struct CoverHandle {
    latest: Mutex<Option<Payload>>,
}

/// Register state and start the worker. Returns the sender for lookup requests.
/// Whether covers are wanted is decided by the sender (see `media.rs`), so the setting can change live.
pub fn start(app: &AppHandle) -> mpsc::Sender<Query> {
    app.manage(CoverHandle {
        latest: Mutex::new(None),
    });

    let (tx, rx) = mpsc::channel::<Query>();
    let app = app.clone();
    std::thread::Builder::new()
        .name("cover".into())
        .spawn(move || {
            let dir = crate::paths::app_dir();
            let mut resolver = Resolver::new(Endpoints::default(), dir.as_ref().map(|d| d.join("covers")))
                .with_log(dir.as_ref().map(|d| d.join("covers.log")));
            resolver.note(format!("--- Lemma {} cover worker started ---", env!("CARGO_PKG_VERSION")));
            let mut seen_epoch = RETRY_EPOCH.load(Ordering::Relaxed);
            while let Ok(mut query) = rx.recv() {
                // Skipping through tracks queues several requests; only the newest matters.
                while let Ok(newer) = rx.try_recv() {
                    query = newer;
                }
                let epoch = RETRY_EPOCH.load(Ordering::Relaxed);
                if epoch != seen_epoch {
                    seen_epoch = epoch;
                    resolver.forget_misses();
                }
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| resolver.resolve(&query)));
                let Some(found) = result.unwrap_or_else(|_| {
                    resolver.note(format!("lookup panicked for {:?}; see crash.log", query.title));
                    None
                }) else {
                    continue;
                };
                let payload = Payload {
                    key: query.key,
                    art: found.data_url(),
                };
                let handle = app.state::<CoverHandle>();
                if let Ok(mut slot) = handle.latest.lock() {
                    *slot = Some(payload.clone());
                }
                let _ = app.emit("cover://update", payload);
            }
        })
        .expect("failed to spawn cover thread");
    tx
}

/// The most recent cover, for a UI that mounted after the event fired.
#[tauri::command]
pub fn get_cover(handle: State<'_, CoverHandle>) -> Option<Payload> {
    handle.latest.lock().ok().and_then(|slot| slot.clone())
}
