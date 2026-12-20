//! Tray-driven batch runs: lyrics or covers for the whole VLC playlist, in the background.
//! Click the menu item again to stop. Progress shows in the tray tooltip and the logs.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::menu::MenuItem;
use tauri::{AppHandle, Manager, Wry};

use crate::cover::{self, Endpoints};
use crate::library;
use crate::library::batch;
use crate::lyrics::lrc;
use crate::media::vlc::{Config as VlcConfig, Vlc};
use crate::shell::settings::Settings;

pub const TRAY_ID: &str = "lemma";

static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);

/// Pause between tracks for lyrics lookups (LRCLIB asks nothing specific, so stay polite).
const LYRICS_GAP: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Job {
    Lyrics,
    Covers,
}

impl Job {
    pub fn idle_text(self) -> &'static str {
        match self {
            Job::Lyrics => "Download lyrics for the whole VLC playlist",
            Job::Covers => "Download covers for the whole VLC playlist",
        }
    }

    fn noun(self) -> &'static str {
        match self {
            Job::Lyrics => "lyrics",
            Job::Covers => "covers",
        }
    }
}

pub fn tooltip(app: &AppHandle, text: &str) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_tooltip(Some(text));
    }
}

/// Start the job, or stop it if one is already running. `mine` is the menu item that was clicked
/// (its text shows progress); `other` is disabled while a job runs.
pub fn toggle(app: &AppHandle, job: Job, mine: MenuItem<Wry>, other: MenuItem<Wry>) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        STOP.store(true, Ordering::SeqCst);
        return;
    }
    STOP.store(false, Ordering::SeqCst);
    let _ = other.set_enabled(false);

    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("batch".into())
        .spawn(move || {
            let outcome =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&app, job, &mine)));
            if outcome.is_err() {
                tooltip(&app, "Lemma: batch fetch failed (see crash.log)");
            }
            let _ = mine.set_text(job.idle_text());
            let _ = other.set_enabled(true);
            RUNNING.store(false, Ordering::SeqCst);
        });
    if spawned.is_err() {
        RUNNING.store(false, Ordering::SeqCst);
    }
}

fn run(app: &AppHandle, job: Job, mine: &MenuItem<Wry>) {
    let items = Vlc::new(VlcConfig::load()).playlist().unwrap_or_default();
    if items.is_empty() {
        tooltip(app, "Lemma: VLC isn't reachable or its playlist is empty");
        std::thread::sleep(Duration::from_secs(8));
        tooltip(app, "Lemma");
        return;
    }
    let queries = batch::queries(&items);
    let dir = crate::shell::paths::app_dir();
    let noun = job.noun();
    let store = library::dirs_for(app.state::<Settings>().get().library_root.as_deref());

    let progress = |done: usize, total: usize, found: usize| {
        tooltip(
            app,
            &format!("Lemma: {noun} {done}/{total} ({found} found)"),
        );
        let _ = mine.set_text(format!("Stop fetching {noun} ({done}/{total})"));
    };

    let summary = match job {
        Job::Lyrics => {
            let mut r = lrc::Resolver::new(lrc::API, dir.as_ref().map(|d| d.join("lyrics")))
                .with_log(dir.as_ref().map(|d| d.join("lyrics.log")));
            r.set_store(store.map(|d| d.lyrics));
            r.note(format!(
                "--- batch: lyrics for {} playlist tracks ---",
                queries.len()
            ));
            batch::run(
                &queries,
                &STOP,
                LYRICS_GAP,
                |q| r.resolve(q).is_some(),
                progress,
            )
        }
        Job::Covers => {
            let mut r =
                cover::Resolver::new(Endpoints::default(), dir.as_ref().map(|d| d.join("covers")))
                    .with_log(dir.as_ref().map(|d| d.join("covers.log")));
            r.set_store(store.map(|d| d.covers));
            r.note(format!(
                "--- batch: covers for {} playlist tracks ---",
                queries.len()
            ));
            // The cover resolver already waits between web requests.
            batch::run(
                &queries,
                &STOP,
                Duration::ZERO,
                |q| r.resolve(q).is_some(),
                progress,
            )
        }
    };

    let verdict = if summary.stopped { "stopped" } else { "done" };
    tooltip(
        app,
        &format!(
            "Lemma: {noun} {verdict}, {} of {} found",
            summary.found, summary.total
        ),
    );
    std::thread::sleep(Duration::from_secs(10));
    tooltip(app, "Lemma");
}
