//! Download worker: saves the Spotify / YouTube Music song that is playing into
//! `<library root>\Downloaded` with yt-dlp. Off by default; the tray toggles it.
//! Progress and problems go to the tray tooltip and `downloads.log`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::batchrun::tooltip;
use crate::library;
use crate::lrc::append_log;
use crate::settings::Settings;
use crate::ytdlp::{self, Outcome, Runtime, Song};

static STOP: AtomicBool = AtomicBool::new(false);

/// Per song: searching and saving the audio should take well under this.
const SONG_TIMEOUT: Duration = Duration::from_secs(300);

/// Cancel the download in progress (the tray toggle was switched off).
pub fn cancel() {
    STOP.store(true, Ordering::SeqCst);
}

fn probe(name: &str) -> Option<String> {
    let x = ytdlp::exec(Path::new(name), &["--version".to_string()], Duration::from_secs(5), &AtomicBool::new(false)).ok()?;
    (x.code == Some(0)).then_some(x.tail)
}

/// Start the worker. The media thread sends a `Song` once a streamed track has played for a while.
pub fn start(app: &AppHandle) -> mpsc::Sender<Song> {
    let (tx, rx) = mpsc::channel::<Song>();
    let app = app.clone();
    std::thread::Builder::new()
        .name("download".into())
        .spawn(move || {
            let dir = crate::paths::app_dir();
            let log: Option<PathBuf> = dir.as_ref().map(|d| d.join("downloads.log"));
            let tools = dir.as_ref().map(|d| d.join("tools"));
            let note = |msg: String| {
                if let Some(p) = &log {
                    append_log(p, &msg);
                }
            };
            note(format!("--- Lemma {} download worker started ---", env!("CARGO_PKG_VERSION")));
            let (mut updated, mut hinted) = (false, false);
            while let Ok(song) = rx.recv() {
                let cfg = app.state::<Settings>().get();
                if !cfg.downloads {
                    continue;
                }
                let Some(out) = library::downloaded_dir(cfg.library_root.as_deref()) else {
                    tooltip(&app, "Lemma: pick a library folder to save downloads");
                    note("no reachable library folder; skipped".into());
                    continue;
                };
                STOP.store(false, Ordering::SeqCst);
                let label = ytdlp::stem(&song);
                if ytdlp::existing(&out, &label).is_some() {
                    note(format!("already downloaded: {label}"));
                    continue;
                }
                let Some(tools) = &tools else { continue };
                let exe = tools.join(ytdlp::EXE);
                if !exe.is_file() {
                    tooltip(&app, "Lemma: fetching yt-dlp (one time, about 18 MB)...");
                    match ytdlp::install(tools, ytdlp::RELEASE_BASE) {
                        Ok(p) => note(format!("installed {}", p.display())),
                        Err(e) => {
                            note(format!("couldn't install yt-dlp: {e}"));
                            tooltip(&app, "Lemma: couldn't fetch yt-dlp (see downloads.log)");
                            continue;
                        }
                    }
                }
                if !updated {
                    updated = true;
                    let r = ytdlp::self_update(&exe, &STOP);
                    note(format!("yt-dlp -U: {r}"));
                }
                let runtime: Option<Runtime> = ytdlp::detect_runtime(probe);
                if runtime.is_none() && !hinted {
                    hinted = true;
                    note("no JavaScript runtime found (Deno 2.3+ or Node 22+); YouTube may refuse or offer fewer formats. Install one: winget install DenoLand.Deno".into());
                }
                tooltip(&app, &format!("Lemma: saving {label}..."));
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    ytdlp::fetch(&exe, &song, &out, runtime, SONG_TIMEOUT, &STOP)
                }));
                let text = match result {
                    Ok(Outcome::Saved(p)) => {
                        note(format!("saved {}", p.display()));
                        format!("Lemma: saved {label}")
                    }
                    Ok(Outcome::NotFound) => {
                        note(format!("no YouTube result of the right length for {label}"));
                        format!("Lemma: no match found for {label}")
                    }
                    Ok(Outcome::Failed(e)) => {
                        note(format!("failed {label}: {e}"));
                        "Lemma: download failed (see downloads.log)".into()
                    }
                    Ok(Outcome::Stopped) => {
                        note(format!("stopped {label}"));
                        "Lemma".into()
                    }
                    Err(_) => {
                        note(format!("download panicked for {label}; see crash.log"));
                        "Lemma: download failed (see crash.log)".into()
                    }
                };
                tooltip(&app, &text);
                std::thread::sleep(Duration::from_secs(6));
                tooltip(&app, "Lemma");
            }
        })
        .expect("failed to spawn download thread");
    tx
}
