//! Identify song: the Tauri glue. The UI asks to start (tap = once, long press = auto) and gets the
//! phase back as `identify://state` events (and loudness as `identify://level` while listening).
//! One request at a time; starting or stopping bumps `GEN`, which cancels whatever was running.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::download::ytdlp::Song;
use crate::fingerprint::acoustid::{self, Fail, Found as Named};
use crate::fingerprint::fingerprint;
use crate::identify::pace::{self, Outcome};
use crate::lyrics::lrc::append_log;
use crate::media::MediaHandle;
use crate::shell::settings::Settings;

/// How long one listening lasts (AcoustID likes at least 10 s; longer is more likely to match).
const LISTEN_SECS: f32 = 15.0;
/// How long a result stays on the island.
const MATCH_SHOWN: Duration = Duration::from_secs(12);
const PROMPT_SHOWN: Duration = Duration::from_secs(8);
const MISS_SHOWN: Duration = Duration::from_secs(2);
const ERROR_SHOWN: Duration = Duration::from_secs(4);

static GEN: AtomicU64 = AtomicU64::new(0);

/// What the island shows. `phase`: idle, listening, matching, match, nomatch, error, nokey.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub phase: &'static str,
    /// Auto mode is on (the island shows its AUTO mark the whole time).
    pub auto: bool,
    pub message: String,
    pub found: Option<Found>,
    /// A "Download?" question is open for `found`.
    pub prompt: bool,
    /// Seconds the current listening lasts (for the progress arc).
    pub listen_secs: f32,
}

#[derive(Clone, Debug, Serialize)]
pub struct Found {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Always empty: AcoustID gives no cover (kept so the UI type is unchanged).
    pub art: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            phase: "idle",
            auto: false,
            message: String::new(),
            found: None,
            prompt: false,
            listen_secs: LISTEN_SECS,
        }
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// The last match, for "Download?".
static LAST: Mutex<Option<Named>> = Mutex::new(None);

fn current() -> State {
    STATE
        .lock()
        .map(|s| s.clone().unwrap_or_default())
        .unwrap_or_default()
}

fn set(app: &AppHandle, change: impl FnOnce(&mut State)) {
    let state = {
        let Ok(mut guard) = STATE.lock() else { return };
        let mut s = guard.clone().unwrap_or_default();
        change(&mut s);
        *guard = Some(s.clone());
        s
    };
    let _ = app.emit("identify://state", state);
}

fn cancelled(gen: u64) -> bool {
    GEN.load(Ordering::SeqCst) != gen
}

fn log(msg: &str) {
    if let Some(dir) = crate::shell::paths::app_dir() {
        append_log(&dir.join("identify.log"), msg);
    }
}

/// Sleep up to `d`, waking early when cancelled. Returns false when it was cancelled.
fn wait(gen: u64, d: Duration) -> bool {
    let end = Instant::now() + d;
    while Instant::now() < end {
        if cancelled(gen) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    !cancelled(gen)
}

/// After `after`, go back to idle unless something newer started.
fn idle_later(app: &AppHandle, gen: u64, after: Duration) {
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("identify-idle".into())
        .spawn(move || {
            if wait(gen, after) {
                set(&app, |s| {
                    *s = State {
                        auto: s.auto,
                        ..State::default()
                    }
                });
            }
        });
}

#[cfg(windows)]
fn record(app: &AppHandle, gen: u64) -> Result<(Vec<f32>, usize, u32), String> {
    crate::viz::wasapi::record(LISTEN_SECS, &|| cancelled(gen), |l| {
        let _ = app.emit("identify://level", l);
    })
    .map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn record(_app: &AppHandle, _gen: u64) -> Result<(Vec<f32>, usize, u32), String> {
    Err("listening to the system audio needs Windows".into())
}

/// One listening and one question to AcoustID. Sets the phases; the caller decides what comes after.
///
/// An experiment: AcoustID's index holds fingerprints of whole recordings, so a short clip from the
/// middle of a song may not match. Every try writes the player, the position, the length and the
/// best score to `identify.log`, so the first real results show what works.
fn once(app: &AppHandle, gen: u64) -> Outcome {
    let Some(key) = app.state::<Settings>().get().acoustid_key else {
        set(app, |s| {
            s.phase = "nokey";
            s.message = "Set up key".into();
        });
        return Outcome::Blocked;
    };
    set(app, |s| {
        s.phase = "listening";
        s.message.clear();
        s.found = None;
        s.prompt = false;
    });
    let media = app.state::<MediaHandle>();
    let (track, player, length_s, pos_s) = media.snapshot();
    let (samples, channels, rate) = match record(app, gen) {
        Ok(r) => r,
        Err(e) => {
            log(&format!("capture failed: {e}"));
            set(app, |s| {
                s.phase = "error";
                s.message = "Can't hear the PC audio".into();
            });
            return Outcome::Failed;
        }
    };
    if cancelled(gen) {
        return Outcome::Silent;
    }
    if crate::identify::wav::is_silent(&samples) {
        log("nothing audible; nothing fingerprinted");
        set(app, |s| {
            s.phase = "error";
            s.message = "Nothing playing".into();
        });
        return Outcome::Silent;
    }
    let tag = format!(
        "{} at {pos_s}s of {length_s}s",
        if player.is_empty() {
            "unknown player"
        } else {
            &player
        }
    );
    if media.snapshot().0 != track {
        log(&format!("{tag}: the song changed while listening"));
        set(app, |s| {
            s.phase = "error";
            s.message = "The song changed".into();
        });
        return Outcome::Failed;
    }
    if length_s == 0 {
        // AcoustID asks for the length of the whole recording, which only the player can tell us.
        log(&format!("{tag}: the player gives no track length"));
        set(app, |s| {
            s.phase = "error";
            s.message = "Track length unknown".into();
        });
        return Outcome::Failed;
    }
    set(app, |s| s.phase = "matching");
    let pcm = crate::identify::wav::to_i16(&samples);
    let print = match fingerprint(&pcm, rate, channels as u32) {
        Ok(p) => p,
        Err(e) => {
            log(&format!("{tag}: {e}"));
            set(app, |s| {
                s.phase = "error";
                s.message = "Clip too short".into();
            });
            return Outcome::Failed;
        }
    };
    match acoustid::lookup_detail(acoustid::ENDPOINT, &key, length_s, &print) {
        Ok((Some(m), score)) => {
            log(&format!(
                "{tag}: match {} - {} (score {score:.2})",
                m.artist, m.title
            ));
            let cfg = app.state::<Settings>().get();
            let can_save = crate::library::downloaded_dir(cfg.library_root.as_deref()).is_some();
            let found = Found {
                title: m.title.clone(),
                artist: m.artist.clone(),
                album: m.album.clone(),
                art: None,
            };
            crate::library::batchrun::tooltip(app, &format!("Lemma: {} - {}", m.artist, m.title));
            if let Ok(mut last) = LAST.lock() {
                *last = Some(m);
            }
            set(app, |s| {
                s.phase = "match";
                s.found = Some(found);
                s.prompt = can_save;
            });
            Outcome::Matched
        }
        Ok((None, score)) => {
            log(&format!("{tag}: no sure match (best score {score:.2})"));
            set(app, |s| {
                s.phase = "nomatch";
                s.message = "No match".into();
            });
            Outcome::NoMatch
        }
        Err(Fail::Blocked(why)) => {
            log(&format!("{tag}: blocked: {why}"));
            set(app, |s| {
                s.phase = "error";
                s.message = "AcoustID refused the key".into();
            });
            Outcome::Blocked
        }
        Err(Fail::Other(why)) => {
            log(&format!("{tag}: failed: {why}"));
            set(app, |s| {
                s.phase = "error";
                s.message = "Can't reach AcoustID".into();
            });
            Outcome::Failed
        }
    }
}

fn shown_for(outcome: Outcome, prompt: bool) -> Duration {
    match outcome {
        Outcome::Matched if prompt => PROMPT_SHOWN,
        Outcome::Matched => MATCH_SHOWN,
        Outcome::NoMatch => MISS_SHOWN,
        _ => ERROR_SHOWN,
    }
}

fn run(app: AppHandle, gen: u64, auto: bool) {
    let mut tries = 0;
    loop {
        tries += 1;
        let outcome = once(&app, gen);
        if cancelled(gen) {
            return;
        }
        let shown = shown_for(outcome, current().prompt);
        if !auto {
            idle_later(&app, gen, shown);
            return;
        }
        match pace::next_wait(outcome, tries) {
            None => {
                // Auto stops by itself: when it needs the user, or after its try limit.
                if outcome != Outcome::Blocked {
                    log("auto mode reached its limit and stopped");
                    set(&app, |s| s.message = "Auto stopped".into());
                }
                set(&app, |s| s.auto = false);
                idle_later(&app, gen, shown);
                return;
            }
            Some(wait_for) => {
                if !wait(gen, shown) {
                    return;
                }
                set(&app, |s| {
                    *s = State {
                        auto: true,
                        ..State::default()
                    }
                });
                if !wait(gen, wait_for.saturating_sub(shown)) {
                    return;
                }
            }
        }
    }
}

/// Start listening (also used by the tray item). Ignored while a listening is already running.
pub fn start(app: &AppHandle, auto: bool) {
    if matches!(current().phase, "listening" | "matching") {
        return;
    }
    crate::shell::overlay::wake(app);
    let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    set(app, |s| {
        *s = State {
            auto,
            ..State::default()
        }
    });
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("identify".into())
        .spawn(move || {
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run(app.clone(), gen, auto)
            }))
            .is_err()
            {
                log("identify panicked; see crash.log");
                set(&app, |s| *s = State::default());
            }
        });
}

#[tauri::command]
pub fn identify_start(app: AppHandle, auto: bool) {
    start(&app, auto);
}

/// Cancel a listening, leave auto mode, close any result.
#[tauri::command]
pub fn identify_stop(app: AppHandle) {
    GEN.fetch_add(1, Ordering::SeqCst);
    set(&app, |s| *s = State::default());
}

#[tauri::command]
pub fn identify_state() -> State {
    current()
}

/// The user saved an AcoustID key: leave the "Set up key" prompt.
pub fn key_saved(app: &AppHandle) {
    if current().phase == "nokey" {
        set(app, |s| *s = State::default());
    }
}

/// "Download?" answered yes: save the matched song with yt-dlp (like the Save songs toggle, but asked for).
#[tauri::command]
pub fn identify_download(app: AppHandle) {
    let Some(m) = LAST.lock().ok().and_then(|l| l.clone()) else {
        return;
    };
    set(&app, |s| {
        s.prompt = false;
        s.message = "Saving...".into();
    });
    let gen = GEN.load(Ordering::SeqCst);
    idle_later(&app, gen, Duration::from_secs(3));
    let song = Song {
        title: m.title,
        artist: m.artist,
        duration_s: 0,
        album: m.album,
        cover: None,
    };
    let _ = std::thread::Builder::new()
        .name("identify-save".into())
        .spawn(move || {
            let note = |msg: String| {
                if let Some(dir) = crate::shell::paths::app_dir() {
                    append_log(&dir.join("downloads.log"), &msg);
                }
            };
            crate::download::downloadrun::save_song(&app, &song, &note);
        });
}

/// "Download?" answered no (or the island was closed).
#[tauri::command]
pub fn identify_dismiss(app: AppHandle) {
    set(&app, |s| s.prompt = false);
    let gen = GEN.load(Ordering::SeqCst);
    idle_later(&app, gen, Duration::from_millis(300));
}
