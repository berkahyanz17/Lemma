//! Cover worker: looks cover art up off the media thread and pushes it to the UI.
//! Mirrors `lyrics/mod.rs`.

use std::sync::atomic::Ordering;
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::cover::{Endpoints, Resolver};
use crate::library;
use crate::library::schedule::{Msg, Queue, Wait};
use crate::media::model::RETRY_EPOCH;
use crate::shell::settings::Settings;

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
/// Whether covers are wanted is decided by the sender (see `media/mod.rs`), so the setting can change live.
pub fn start(app: &AppHandle) -> mpsc::Sender<Msg> {
    app.manage(CoverHandle {
        latest: Mutex::new(None),
    });

    let (tx, rx) = mpsc::channel::<Msg>();
    let app = app.clone();
    std::thread::Builder::new()
        .name("cover".into())
        .spawn(move || {
            let dir = crate::shell::paths::app_dir();
            let mut resolver =
                Resolver::new(Endpoints::default(), dir.as_ref().map(|d| d.join("covers")))
                    .with_log(dir.as_ref().map(|d| d.join("covers.log")));
            resolver.note(format!(
                "--- Lemma {} cover worker started ---",
                env!("CARGO_PKG_VERSION")
            ));
            let mut seen_epoch = RETRY_EPOCH.load(Ordering::Relaxed);
            let mut queue = Queue::new();
            loop {
                let timeout = match queue.wait(Instant::now()) {
                    Wait::Idle => Duration::from_secs(3600),
                    Wait::Now => Duration::ZERO,
                    Wait::For(d) => d,
                };
                match rx.recv_timeout(timeout) {
                    Ok(msg) => queue.push(msg),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
                while let Ok(msg) = rx.try_recv() {
                    queue.push(msg);
                }
                let Some(task) = queue.next(Instant::now()) else {
                    continue;
                };

                let cfg = app.state::<Settings>().get();
                if !cfg.covers {
                    queue.clear();
                    continue;
                }
                resolver
                    .set_store(library::dirs_for(cfg.library_root.as_deref()).map(|d| d.covers));
                resolver.set_picks(library::picks::path(
                    cfg.library_root.as_deref(),
                    dir.as_deref(),
                ));
                let epoch = RETRY_EPOCH.load(Ordering::Relaxed);
                if epoch != seen_epoch {
                    seen_epoch = epoch;
                    resolver.forget_misses();
                }

                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    resolver.resolve(&task.query)
                }));
                match result {
                    Ok(Some(found)) => {
                        if task.show {
                            let payload = Payload {
                                key: task.query.key.clone(),
                                art: found.data_url(),
                            };
                            let handle = app.state::<CoverHandle>();
                            if let Ok(mut slot) = handle.latest.lock() {
                                *slot = Some(payload.clone());
                            }
                            let _ = app.emit("cover://update", payload);
                        }
                    }
                    Ok(None) => {
                        if task.show && resolver.failed {
                            queue.retry_later(task.query.clone(), task.attempt, Instant::now());
                        } else if task.show {
                            // Nothing for this track (any more): take down a cover shown for it before
                            // (the UI treats an empty `art` as none).
                            let handle = app.state::<CoverHandle>();
                            let stale = handle.latest.lock().ok().is_some_and(|slot| {
                                slot.as_ref()
                                    .is_some_and(|p| p.key == task.query.key && !p.art.is_empty())
                            });
                            if stale {
                                let payload = Payload {
                                    key: task.query.key.clone(),
                                    art: String::new(),
                                };
                                if let Ok(mut slot) = handle.latest.lock() {
                                    *slot = Some(payload.clone());
                                }
                                let _ = app.emit("cover://update", payload);
                            }
                        }
                    }
                    Err(_) => resolver.note(format!(
                        "lookup panicked for {:?}; see crash.log",
                        task.query.title
                    )),
                }
                if !task.show && resolver.used_network {
                    queue.pause_warm(Instant::now());
                }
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
