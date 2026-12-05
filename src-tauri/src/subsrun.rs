//! Subtitle worker: for a browser video (YouTube...), find its subtitles with yt-dlp, cache them
//! in `%APPDATA%\lemma\subtitles` (never in the library folder) and show them like lyrics.
//! Off by default; the tray toggles it.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::downloadrun::ensure_tool;
use crate::lrc::append_log;
use crate::lyrics::{publish_if_free, Payload};
use crate::model::RETRY_EPOCH;
use crate::settings::Settings;
use crate::subs;
use crate::ytdlp::{self, SubOutcome, Video};

/// What the media thread asks for: a video, and the track key the UI knows it by.
pub struct Request {
    pub key: String,
    pub video: Video,
}

const TIMEOUT: Duration = Duration::from_secs(120);
const MAX_SUB_BYTES: u64 = 4 * 1024 * 1024;

pub fn start(app: &AppHandle) -> mpsc::Sender<Request> {
    let (tx, rx) = mpsc::channel::<Request>();
    let app = app.clone();
    std::thread::Builder::new()
        .name("subtitles".into())
        .spawn(move || {
            let dir = crate::paths::app_dir();
            let log: Option<PathBuf> = dir.as_ref().map(|d| d.join("subtitles.log"));
            let cache = dir.as_ref().map(|d| d.join("subtitles"));
            let note = |msg: String| {
                if let Some(p) = &log {
                    append_log(p, &msg);
                }
            };
            note(format!("--- Lemma {} subtitle worker started ---", env!("CARGO_PKG_VERSION")));
            let stop = AtomicBool::new(false);
            // Videos with no subtitles are not searched for again this session (until "Retry").
            let mut misses: HashSet<String> = HashSet::new();
            let mut seen_epoch = RETRY_EPOCH.load(Ordering::Relaxed);
            while let Ok(mut req) = rx.recv() {
                // Skipping around queues several requests; only the newest matters.
                while let Ok(newer) = rx.try_recv() {
                    req = newer;
                }
                if !app.state::<Settings>().get().subtitles {
                    continue;
                }
                let epoch = RETRY_EPOCH.load(Ordering::Relaxed);
                if epoch != seen_epoch {
                    seen_epoch = epoch;
                    misses.clear();
                }
                let Some(cache) = &cache else { continue };
                let stem = ytdlp::video_stem(&req.video);
                if misses.contains(&stem) {
                    continue;
                }
                let have = subs::files_for(cache, &stem);
                let files = if have.is_empty() {
                    let Some((exe, runtime)) = ensure_tool(&app, &note) else { continue };
                    note(format!("looking up subtitles for {stem}"));
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        ytdlp::fetch_subs(&exe, &req.video, cache, runtime, TIMEOUT, &stop)
                    }));
                    match result {
                        Ok(SubOutcome::Found(f)) => f,
                        Ok(SubOutcome::NotFound) => {
                            note(format!("no subtitles found for {stem}"));
                            misses.insert(stem);
                            continue;
                        }
                        Ok(SubOutcome::Failed(e)) => {
                            note(format!("failed {stem}: {e}"));
                            continue;
                        }
                        Ok(SubOutcome::Stopped) => continue,
                        Err(_) => {
                            note(format!("subtitle lookup panicked for {stem}; see crash.log"));
                            continue;
                        }
                    }
                } else {
                    have
                };
                let Some(best) = subs::pick(&files, &stem) else { continue };
                let text = fs::metadata(&best)
                    .ok()
                    .filter(|m| m.len() <= MAX_SUB_BYTES)
                    .and_then(|_| fs::read(&best).ok())
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default();
                let lines = subs::parse(&text);
                if lines.is_empty() {
                    note(format!("{} had no usable cues", best.display()));
                    misses.insert(stem);
                    continue;
                }
                note(format!("showing {} ({} lines)", best.display(), lines.len()));
                publish_if_free(&app, Payload { key: req.key, lines, plain: false });
            }
        })
        .expect("failed to spawn subtitle thread");
    tx
}
