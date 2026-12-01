//! Tray-driven update checks. Needs `"updateRepo": "owner/name"` in config.json (the GitHub repo the
//! release workflow publishes to). Checks shortly after start and every 12 hours; the tray item
//! shows "Update to vX.Y.Z" when a newer release exists, and clicking it downloads and starts the installer.

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::menu::MenuItem;
use tauri::{AppHandle, Manager, Wry};

use crate::batchrun::tooltip;
use crate::settings::Settings;
use crate::updater::{self, Release, Updater};

pub const CHECK_TEXT: &str = "Check for updates";
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(45);
const CHECK_EVERY: Duration = Duration::from_secs(12 * 60 * 60);
const MESSAGE_FOR: Duration = Duration::from_secs(8);

static LATEST: Mutex<Option<Release>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);

fn note(msg: &str) {
    if let Some(dir) = crate::paths::app_dir() {
        crate::lrc::append_log(&dir.join("update.log"), msg);
    }
}

/// Show a message in the tray tooltip for a few seconds.
fn say(app: &AppHandle, text: &str) {
    tooltip(app, text);
    std::thread::sleep(MESSAGE_FOR);
    tooltip(app, "Lemma");
}

/// Check for a newer release. `manual` = the user asked, so say what happened.
fn check(app: &AppHandle, item: &MenuItem<Wry>, manual: bool) {
    let Some(repo) = app.state::<Settings>().get().update_repo else {
        if manual {
            say(app, "Lemma: set \"updateRepo\": \"owner/name\" in config.json to check for updates");
        }
        return;
    };
    let current = env!("CARGO_PKG_VERSION");
    match Updater::new(updater::API, updater::WEB).latest(&repo) {
        Ok(Some(r)) if updater::is_newer(&r.version, current) => {
            note(&format!("update available: {} (running {current})", r.version));
            let _ = item.set_text(format!("Update to v{} (click to install)", r.version));
            tooltip(app, &format!("Lemma: update v{} available", r.version));
            if let Ok(mut slot) = LATEST.lock() {
                *slot = Some(r);
            }
        }
        Ok(_) => {
            note(&format!("up to date (running {current})"));
            if let Ok(mut slot) = LATEST.lock() {
                *slot = None;
            }
            let _ = item.set_text(CHECK_TEXT);
            if manual {
                say(app, &format!("Lemma is up to date (v{current})"));
            }
        }
        Err(e) => {
            note(&format!("check failed: {e}"));
            if manual {
                say(app, "Lemma: couldn't check for updates (see update.log)");
            }
        }
    }
}

/// Start the background checks. `item` is the tray item that shows the result.
pub fn start(app: &AppHandle, item: MenuItem<Wry>) {
    let app = app.clone();
    let _ = std::thread::Builder::new().name("update".into()).spawn(move || {
        std::thread::sleep(FIRST_CHECK_AFTER);
        loop {
            if !BUSY.swap(true, Ordering::SeqCst) {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&app, &item, false)));
                if outcome.is_err() {
                    note("check panicked; see crash.log");
                }
                BUSY.store(false, Ordering::SeqCst);
            }
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

/// The tray item was clicked: install the available update, or check now if none is known.
pub fn click(app: &AppHandle, item: MenuItem<Wry>) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("update".into()).spawn({
        let app = app.clone();
        move || {
            let known = LATEST.lock().ok().and_then(|s| s.clone());
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &known {
                Some(release) => install(&app, &item, release),
                None => check(&app, &item, true),
            }));
            if outcome.is_err() {
                note("update action panicked; see crash.log");
            }
            BUSY.store(false, Ordering::SeqCst);
        }
    });
    if spawned.is_err() {
        BUSY.store(false, Ordering::SeqCst);
    }
    let _ = app;
}

fn install(app: &AppHandle, item: &MenuItem<Wry>, release: &Release) {
    let restore = format!("Update to v{} (click to install)", release.version);
    let (Some(url), Some(repo)) = (&release.installer_url, app.state::<Settings>().get().update_repo) else {
        // No installer attached to the release: show the release page instead.
        crate::startup::open_url(&release.page_url);
        return;
    };
    let _ = item.set_text("Downloading update...");
    let dest = std::env::temp_dir().join(format!("Lemma-{}-setup.exe", release.version));
    match Updater::new(updater::API, updater::WEB).download(&repo, url, &dest) {
        Ok(()) => {
            note(&format!("downloaded {}", dest.display()));
            // The installer replaces the running app, so start it and get out of its way.
            match Command::new(&dest).spawn() {
                Ok(_) => app.exit(0),
                Err(e) => {
                    note(&format!("couldn't start the installer: {e}"));
                    let _ = item.set_text(restore);
                    say(app, &format!("Lemma: downloaded the update to {}, start it yourself", dest.display()));
                }
            }
        }
        Err(e) => {
            note(&format!("download failed: {e}"));
            let _ = item.set_text(restore);
            say(app, "Lemma: update download failed (see update.log)");
        }
    }
}
