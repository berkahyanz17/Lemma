//! Tray-driven update checks against the GitHub repo that the release workflow publishes to
//! (`updater::DEFAULT_REPO`, or `"updateRepo": "owner/name"` in config.json). Checks shortly after
//! start and every 12 hours; the tray item shows "Update to vX.Y.Z" when a newer release exists, and
//! clicking it downloads and starts the installer. Clicking "Check for updates" says the result on
//! the island, and every check is written to `update.log`.

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::menu::MenuItem;
use tauri::{AppHandle, Manager, Wry};

use crate::library::batchrun::tooltip;
use crate::shell::settings::Settings;
use crate::update::updater::{self, Release, Updater};

pub const CHECK_TEXT: &str = "Check for updates";
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(45);
const CHECK_EVERY: Duration = Duration::from_secs(12 * 60 * 60);

static LATEST: Mutex<Option<Release>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);
/// The tray item, kept so the island's button can run the same check.
static ITEM: Mutex<Option<MenuItem<Wry>>> = Mutex::new(None);

fn note(msg: &str) {
    crate::shell::log::write(crate::shell::log::Log::Update, msg);
}

/// Tell the user something on the island.
fn say(app: &AppHandle, title: &str, detail: &str) {
    crate::shell::overlay::flash(app, title, detail);
}

/// Check for a newer release. `manual` = the user asked, so say what happened on the island.
/// Every outcome goes to update.log.
fn check(app: &AppHandle, item: &MenuItem<Wry>, manual: bool) {
    let repo = updater::repo_or_default(app.state::<Settings>().get().update_repo.as_deref());
    let current = env!("CARGO_PKG_VERSION");
    note(&format!(
        "{} check of {repo} (running {current})",
        if manual { "manual" } else { "background" }
    ));
    let result = Updater::new(updater::API, updater::WEB).latest(&repo);
    let verdict = updater::verdict(result, current);
    note(&verdict.log_line(&repo, current));
    match &verdict {
        updater::Verdict::Available(r) => {
            let _ = item.set_text(format!("Update to v{} (click to install)", r.version));
            tooltip(app, &format!("Lemma: update v{} available", r.version));
            if let Ok(mut slot) = LATEST.lock() {
                *slot = Some(r.clone());
            }
        }
        _ => {
            if let Ok(mut slot) = LATEST.lock() {
                *slot = None;
            }
            let _ = item.set_text(CHECK_TEXT);
        }
    }
    // A background check only speaks up when there is something new (or the user asked).
    if manual || matches!(verdict, updater::Verdict::Available(_)) {
        let (title, detail) = verdict.message(current);
        say(app, &title, &detail);
    }
}

/// Start the background checks. `item` is the tray item that shows the result.
pub fn start(app: &AppHandle, item: MenuItem<Wry>) {
    if let Ok(mut slot) = ITEM.lock() {
        *slot = Some(item.clone());
    }
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("update".into())
        .spawn(move || {
            std::thread::sleep(FIRST_CHECK_AFTER);
            loop {
                if !BUSY.swap(true, Ordering::SeqCst) {
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        check(&app, &item, false)
                    }));
                    if outcome.is_err() {
                        note("check panicked; see crash.log");
                    }
                    BUSY.store(false, Ordering::SeqCst);
                }
                std::thread::sleep(CHECK_EVERY);
            }
        });
}

/// The Tools island's button: the same as clicking the tray item.
pub fn click_from_ui(app: &AppHandle) {
    let item = ITEM.lock().ok().and_then(|s| s.clone());
    if let Some(item) = item {
        click(app, item);
    }
}

/// The tray item was clicked: install the available update, or check now if none is known.
pub fn click(app: &AppHandle, item: MenuItem<Wry>) {
    if BUSY.swap(true, Ordering::SeqCst) {
        say(app, "Still working on the update", "Wait a moment");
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
    let repo = updater::repo_or_default(app.state::<Settings>().get().update_repo.as_deref());
    // Only Windows can run the .exe installer; elsewhere the release page is shown (the .deb is there).
    let installer = if cfg!(windows) { release.installer_url.as_ref() } else { None };
    let Some(url) = installer else {
        // No installer for this system: show the release page instead.
        note("release has no installer; opening its page");
        crate::shell::startup::open_url(&release.page_url);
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
                    say(
                        app,
                        "Couldn't start the installer",
                        &format!("Run {}", dest.display()),
                    );
                }
            }
        }
        Err(e) => {
            note(&format!("download failed: {e}"));
            let _ = item.set_text(restore);
            say(app, "Update download failed", "See update.log");
        }
    }
}
