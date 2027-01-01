//! Identify song: the Tauri glue. The UI asks to start (tap = once, long press = auto) and gets the
//! phase back as `identify://state` events (and loudness as `identify://level` while listening).
//! One request at a time; starting or stopping bumps `GEN`, which cancels whatever was running.

use crate::shell::log::{write, Log};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::download::ytdlp::Song;
use crate::fingerprint::acoustid::{self, Fail, Found as Named};
use crate::fingerprint::fingerprint;
use crate::identify::pace::{self, Outcome};
use crate::identify::{gemini, landmark, lmkstore};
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
    /// Always empty: none of the sources gives a cover (kept so the UI type is unchanged).
    pub art: Option<String>,
    /// Where the answer came from: "library" (your own songs), "acoustid" or "guess" (Gemini).
    pub source: &'static str,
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

fn record(app: &AppHandle, gen: u64) -> Result<(Vec<f32>, usize, u32), String> {
    crate::platform::record(LISTEN_SECS, &|| cancelled(gen), |l| {
        let _ = app.emit("identify://level", l);
    })
}

/// One listening and one question to AcoustID. Sets the phases; the caller decides what comes after.
///
/// An experiment: AcoustID's index holds fingerprints of whole recordings, so a short clip from the
/// middle of a song may not match. Every try writes the player, the position, the length and the
/// best score to `identify.log`, so the first real results show what works.
fn once(app: &AppHandle, gen: u64) -> Outcome {
    let cfg = app.state::<Settings>().get();
    let store = crate::shell::paths::app_dir().map(|d| d.join("landmarks"));
    let learned = store.as_deref().map_or(0, lmkstore::count);
    if learned == 0 && cfg.acoustid_key.is_none() && cfg.gemini_key.is_none() {
        set(app, |s| {
            s.phase = "nokey";
            s.message = "Set up Identify".into();
        });
        return Outcome::Blocked;
    }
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
            write(Log::Identify, &format!("capture failed: {e}"));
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
        write(Log::Identify, "nothing audible; nothing fingerprinted");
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
        write(Log::Identify, &format!("{tag}: the song changed while listening"));
        set(app, |s| {
            s.phase = "error";
            s.message = "The song changed".into();
        });
        return Outcome::Failed;
    }
    set(app, |s| s.phase = "matching");

    // 1. Your own library: works from any point of a song, nothing leaves the PC.
    if let (Some(dir), true) = (&store, learned > 0) {
        let mono = landmark::to_mono_8k(&samples, channels, rate);
        let clip = landmark::hashes(&mono);
        let (hit, closest) = lmkstore::find_detail(dir, &clip);
        if let Some((song, best)) = hit {
            write(Log::Identify, &format!(
                "{tag}: library match {} - {} ({} votes of {} landmarks, {learned} songs learned)",
                song.artist, song.title, best.votes, clip.len()
            ));
            let m = Named {
                title: song.title,
                artist: song.artist,
                album: String::new(),
                score: 1.0,
            };
            return matched(app, m, "library", false);
        }
        write(Log::Identify, &format!("{tag}: not in the library ({learned} songs learned, {} landmarks)", clip.len()));
        write(Log::Identify, &format!("{tag}: {}", why_missed(dir, media.track(), closest)));
    }

    // 2. AcoustID: only whole-recording fingerprints, so it rarely knows a clip from mid-song.
    let mut problem: Option<(String, Outcome)> = None;
    if let Some(key) = cfg.acoustid_key.as_deref() {
        if length_s == 0 {
            write(Log::Identify, &format!("{tag}: AcoustID skipped, the player gives no track length"));
        } else {
            let pcm = crate::identify::wav::to_i16(&samples);
            match fingerprint(&pcm, rate, channels as u32) {
                Err(e) => write(Log::Identify, &format!("{tag}: {e}")),
                Ok(print) => match acoustid::lookup_detail(acoustid::ENDPOINT, key, length_s, &print) {
                    Ok((Some(m), score)) => {
                        write(Log::Identify, &format!("{tag}: AcoustID match {} - {} (score {score:.2})", m.artist, m.title));
                        let can_save = crate::library::downloaded_dir(cfg.library_root.as_deref()).is_some();
                        return matched(app, m, "acoustid", can_save);
                    }
                    Ok((None, score)) => write(Log::Identify, &format!("{tag}: AcoustID no sure match (best score {score:.2})")),
                    Err(Fail::Blocked(why)) => {
                        write(Log::Identify, &format!("{tag}: AcoustID blocked: {why}"));
                        problem = Some(("AcoustID refused the key".into(), Outcome::Blocked));
                    }
                    Err(Fail::Other(why)) => {
                        write(Log::Identify, &format!("{tag}: AcoustID failed: {why}"));
                        problem = Some(("Can't reach AcoustID".into(), Outcome::Failed));
                    }
                },
            }
        }
    }

    // 3. Gemini, only with the user's own key: a guess, and the clip goes to Google.
    if let Some(key) = cfg.gemini_key.as_deref() {
        let mono = landmark::to_mono(&samples, channels, rate, 16_000);
        let wav = crate::identify::wav::mono_wav(&crate::identify::wav::to_i16(&mono), 16_000);
        match gemini::ask(gemini::ENDPOINT, key, &wav) {
            Ok(Some(g)) => {
                write(Log::Identify, &format!("{tag}: Gemini guess {} - {}", g.artist, g.title));
                let m = Named {
                    title: g.title,
                    artist: g.artist,
                    album: String::new(),
                    score: 0.0,
                };
                return matched(app, m, "guess", false);
            }
            Ok(None) => write(Log::Identify, &format!("{tag}: Gemini does not know it")),
            Err(gemini::Fail::Blocked(why)) => {
                write(Log::Identify, &format!("{tag}: Gemini blocked: {why}"));
                problem = Some(("Gemini refused the key".into(), Outcome::Blocked));
            }
            Err(gemini::Fail::Other(why)) => {
                write(Log::Identify, &format!("{tag}: Gemini failed: {why}"));
                problem = Some((why, Outcome::Failed));
            }
        }
    }

    if let Some((message, outcome)) = problem {
        set(app, |s| {
            s.phase = "error";
            s.message = message;
        });
        return outcome;
    }
    set(app, |s| {
        s.phase = "nomatch";
        s.message = "No match".into();
    });
    Outcome::NoMatch
}

/// One line for the log saying why the library found nothing: is the playing file learned at all,
/// and how close the nearest song came (an accepted match needs 8 votes and 1.5x the runner-up).
fn why_missed(
    dir: &std::path::Path,
    track: Option<(String, String, Option<std::path::PathBuf>)>,
    closest: Option<lmkstore::Closest>,
) -> String {
    let file = match track {
        Some((_, _, Some(p))) => {
            let path = p.to_string_lossy().to_string();
            if lmkstore::Known::load(dir).has(&path) {
                format!("the playing file is learned ({path})")
            } else {
                format!("the playing file is NOT learned ({path})")
            }
        }
        Some(_) => "the player gives no file (a stream or a web player)".to_string(),
        None => "nothing on screen".to_string(),
    };
    let near = match closest {
        Some(c) => format!(
            "closest song {} - {} with {} votes (runner-up {}, needs {})",
            c.artist,
            c.title,
            c.votes,
            c.runner_up,
            landmark::MIN_VOTES
        ),
        None => "no song shares any landmark with the clip".to_string(),
    };
    format!("{file}; {near}")
}

/// Show a match. `source` is "library", "acoustid" or "guess"; only AcoustID matches can be saved.
fn matched(app: &AppHandle, m: Named, source: &'static str, can_save: bool) -> Outcome {
    let found = Found {
        title: m.title.clone(),
        artist: m.artist.clone(),
        album: m.album.clone(),
        art: None,
        source,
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
                    write(Log::Identify, "auto mode reached its limit and stopped");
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
                write(Log::Identify, "identify panicked; see crash.log");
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
                crate::shell::log::write(crate::shell::log::Log::Downloads, &msg);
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

/// Whether a Gemini key is saved (the key itself never goes to the UI).
#[tauri::command]
pub fn gemini_key_set(settings: tauri::State<'_, Settings>) -> bool {
    settings.get().gemini_key.is_some()
}

/// Save the Gemini key typed in "Identify setup". Empty clears it. Returns the reason when refused.
#[tauri::command]
pub fn gemini_key_save(app: AppHandle, key: String) -> Option<String> {
    let k = key.trim().to_string();
    if k.chars().any(char::is_whitespace) || k.len() > 100 {
        return Some("That doesn't look like a key.".into());
    }
    app.state::<Settings>()
        .update(|c| c.gemini_key = (!k.is_empty()).then_some(k));
    key_saved(&app);
    None
}
