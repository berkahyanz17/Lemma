//! Keeps the local identifier's library up to date (Update 37): in the background, one song at a
//! time, it learns the files in VLC's playlist and in `<library>\Downloaded` that it has not
//! learned yet (or whose size changed). Slow on purpose, so it never gets in the way.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::identify::indexer::index_file;
use crate::identify::lmkstore::Known;
use crate::media::vlc::{Config as VlcConfig, Vlc};
use crate::shell::log::{write, Log};
use crate::shell::settings::Settings;

/// Wait after start so the player and the tray come first.
const START_DELAY: Duration = Duration::from_secs(60);
/// Pause between two songs.
const GAP: Duration = Duration::from_millis(300);
const EVERY: Duration = Duration::from_secs(600);
const AUDIO: &[&str] = &["mp3", "flac", "m4a", "wav", "ogg", "opus", "aac"];

/// (file, name to show) for everything worth learning right now.
fn wanted(app: &AppHandle) -> Vec<(PathBuf, String)> {
    let mut out: Vec<(PathBuf, String)> = Vec::new();
    if let Some(items) = Vlc::new(VlcConfig::load()).playlist() {
        out.extend(
            items
                .into_iter()
                .filter(|i| i.path.is_file())
                .map(|i| (i.path, i.name)),
        );
    }
    let root = app.state::<Settings>().get().library_root;
    if let Some(dir) = crate::library::downloaded_dir(root.as_deref()) {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.filter_map(Result::ok) {
                let p = e.path();
                let ok = p
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| AUDIO.iter().any(|a| a.eq_ignore_ascii_case(x)));
                if ok && !out.iter().any(|(q, _)| *q == p) {
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    out.push((p, name));
                }
            }
        }
    }
    out
}

fn pass(app: &AppHandle, failed: &mut HashSet<PathBuf>) {
    let Some(store) = crate::shell::paths::app_dir().map(|d| d.join("landmarks")) else {
        return;
    };
    let mut learned = 0;
    let mut known = Known::load(&store);
    for (file, name) in wanted(app) {
        if failed.contains(&file) {
            continue;
        }
        match index_file(&store, &mut known, &file, &name) {
            Ok(true) => {
                learned += 1;
                std::thread::sleep(GAP);
            }
            Ok(false) => {}
            Err(e) => {
                write(Log::Identify, &format!("could not learn {}: {e}", file.display()));
                failed.insert(file);
            }
        }
    }
    if learned > 0 {
        write(Log::Identify, &format!("learned {learned} new songs for the library identifier"));
    }
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("landmarks".into())
        .spawn(move || {
            std::thread::sleep(START_DELAY);
            let mut failed = HashSet::new();
            loop {
                let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    pass(&app, &mut failed)
                }));
                if done.is_err() {
                    write(Log::Identify, "learning songs panicked; see crash.log");
                    return;
                }
                std::thread::sleep(EVERY);
            }
        });
}
