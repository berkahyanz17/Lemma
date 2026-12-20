//! Lyrics worker: looks lyrics up off the media thread (the network can be slow)
//! and pushes the result to the UI.

pub mod fit;
pub mod lrc;

use std::sync::atomic::Ordering;
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::library;
use crate::library::schedule::{Msg, Queue, Wait};
use crate::lyrics::lrc::{Line, Resolver};
use crate::media::model::RETRY_EPOCH;
use crate::shell::settings::Settings;

/// What the UI receives. `key` is the track it belongs to (`MediaState.track_key`).
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payload {
    pub key: String,
    pub lines: Vec<Line>,
    /// The lines are plain lyrics without timing (shown as a scrollable block).
    pub plain: bool,
}

pub struct LyricsHandle {
    latest: Mutex<Option<Payload>>,
}

/// Register state and start the worker. Returns the sender for lookup requests.
/// Whether lyrics are wanted is decided by the sender (see `media/mod.rs`), so the setting can change live.
pub fn start(app: &AppHandle) -> mpsc::Sender<Msg> {
    app.manage(LyricsHandle {
        latest: Mutex::new(None),
    });

    let (tx, rx) = mpsc::channel::<Msg>();
    let app = app.clone();
    std::thread::Builder::new()
        .name("lyrics".into())
        .spawn(move || {
            let dir = crate::shell::paths::app_dir();
            let mut resolver = Resolver::new(lrc::API, dir.as_ref().map(|d| d.join("lyrics")))
                .with_log(dir.as_ref().map(|d| d.join("lyrics.log")));
            resolver.note(format!(
                "--- Lemma {} lyrics worker started ---",
                env!("CARGO_PKG_VERSION"),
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
                // Skipping through tracks queues several requests; the queue keeps only the newest.
                while let Ok(msg) = rx.try_recv() {
                    queue.push(msg);
                }
                let Some(task) = queue.next(Instant::now()) else {
                    continue;
                };

                let cfg = app.state::<Settings>().get();
                if !cfg.lyrics {
                    queue.clear();
                    continue;
                }
                resolver
                    .set_store(library::dirs_for(cfg.library_root.as_deref()).map(|d| d.lyrics));
                resolver.set_picks(library::picks::path(
                    cfg.library_root.as_deref(),
                    dir.as_deref(),
                ));
                let epoch = RETRY_EPOCH.load(Ordering::Relaxed);
                if epoch != seen_epoch {
                    seen_epoch = epoch;
                    resolver.forget_misses();
                }

                // A bug in one lookup must not end lyrics for the rest of the session.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    resolver.resolve(&task.query)
                }));
                match result {
                    Ok(Some(lines)) => {
                        if task.show {
                            let payload = Payload {
                                key: task.query.key.clone(),
                                lines,
                                plain: resolver.plain,
                            };
                            let handle = app.state::<LyricsHandle>();
                            if let Ok(mut slot) = handle.latest.lock() {
                                *slot = Some(payload.clone());
                            }
                            let _ = app.emit("lyrics://update", payload);
                        }
                    }
                    Ok(None) => {
                        if task.show && resolver.failed {
                            // The network or server failed for the track on screen: try again soon.
                            queue.retry_later(task.query.clone(), task.attempt, Instant::now());
                        } else if task.show {
                            // Nothing for this track (any more): take down lyrics shown for it before,
                            // such as those of the guess that "Fix this song" just replaced.
                            let handle = app.state::<LyricsHandle>();
                            let stale = handle.latest.lock().ok().is_some_and(|slot| {
                                slot.as_ref()
                                    .is_some_and(|p| p.key == task.query.key && !p.lines.is_empty())
                            });
                            if stale {
                                let payload = Payload {
                                    key: task.query.key.clone(),
                                    lines: Vec::new(),
                                    plain: false,
                                };
                                if let Ok(mut slot) = handle.latest.lock() {
                                    *slot = Some(payload.clone());
                                }
                                let _ = app.emit("lyrics://update", payload);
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
        .expect("failed to spawn lyrics thread");
    tx
}

/// The most recent lyrics, for a UI that mounted after the event fired.
#[tauri::command]
pub fn get_lyrics(handle: State<'_, LyricsHandle>) -> Option<Payload> {
    handle.latest.lock().ok().and_then(|slot| slot.clone())
}
