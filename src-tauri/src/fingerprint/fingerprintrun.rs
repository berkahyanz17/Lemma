//! Tauri glue for naming a local file by its sound: the tray row and the automatic pass for
//! untagged files start `name_file`; the media thread applies saved names with `Applied`.

use crate::shell::log::{write, Log};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager};

use crate::fingerprint::{acoustid, decode, fingerprint, names, SECONDS};
use crate::library::picks::Pick;
use crate::media::model::{MediaState, RETRY_EPOCH};
use crate::media::MediaHandle;
use crate::shell::overlay::flash;
use crate::shell::settings::Settings;

/// One file at a time (decoding is cheap but the lookup is a network call).
static BUSY: AtomicBool = AtomicBool::new(false);
/// Files already tried this run, so an unknown song isn't asked about again and again.
static TRIED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
/// Bumped when a name is saved, so `Applied` reads it again.
static NAMES_EPOCH: AtomicU64 = AtomicU64::new(0);

fn names_path(app: &AppHandle) -> Option<PathBuf> {
    let root = app.state::<Settings>().get().library_root;
    names::path(root.as_deref(), crate::shell::paths::app_dir().as_deref())
}

/// The saved name of the file on screen, read again only when the file or the store changes.
#[derive(Default)]
pub struct Applied {
    file: Option<PathBuf>,
    epoch: u64,
    pick: Option<Pick>,
}

impl Applied {
    pub fn named(&self) -> bool {
        self.pick.is_some()
    }

    /// Put the saved title, artist and album over the file's own tags (they are what lookups use).
    pub fn apply(&mut self, app: &AppHandle, s: &mut MediaState) {
        let epoch = NAMES_EPOCH.load(Ordering::Relaxed);
        if s.file != self.file || epoch != self.epoch {
            self.file = s.file.clone();
            self.epoch = epoch;
            self.pick = match (&s.file, names_path(app)) {
                (Some(f), Some(p)) => names::get(&p, f),
                _ => None,
            };
        }
        if let Some(p) = &self.pick {
            s.title = p.title.clone();
            s.artist = p.artist.clone();
            if !p.album.trim().is_empty() {
                s.album = p.album.clone();
            }
        }
    }
}

/// The automatic pass: a playing VLC file with thin tags and no saved name is named once per run,
/// when an AcoustID key is saved. Cheap checks only; the work runs on its own thread.
pub fn maybe_auto(app: &AppHandle, s: &MediaState, was_named: bool) {
    let Some(file) = s.file.as_deref() else {
        return;
    };
    if !s.active
        || !s.playing
        || was_named
        || !names::untagged(&s.title, &s.artist)
        || BUSY.load(Ordering::Relaxed)
    {
        return;
    }
    if app.state::<Settings>().get().acoustid_key.is_none() {
        return;
    }
    {
        let mut tried = TRIED.lock().unwrap_or_else(|e| e.into_inner());
        if !tried
            .get_or_insert_with(HashSet::new)
            .insert(file.to_path_buf())
        {
            return;
        }
    }
    name_file(app, file.to_path_buf(), s.duration_ms / 1000, false);
}

/// Fingerprint `file`, ask AcoustID, save and apply the answer. `manual` = the user asked, so every
/// outcome is shown on the island; the automatic pass only speaks when it found something.
pub fn name_file(app: &AppHandle, file: PathBuf, length_hint_s: u64, manual: bool) {
    if BUSY.swap(true, Ordering::Relaxed) {
        if manual {
            flash(app, "Name this file", "Still working on the last one.");
        }
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("lemma-fingerprint".into())
        .spawn(move || {
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                work(&app, &file, length_hint_s, manual)
            }));
            if done.is_err() {
                write(Log::Fingerprint, "naming panicked; see crash.log");
            }
            BUSY.store(false, Ordering::Relaxed);
        });
    if spawned.is_err() {
        BUSY.store(false, Ordering::Relaxed);
    }
}

fn work(app: &AppHandle, file: &Path, length_hint_s: u64, manual: bool) {
    let say = |title: &str, detail: &str| {
        if manual {
            flash(app, title, detail);
        }
    };
    let Some(key) = app.state::<Settings>().get().acoustid_key else {
        flash(app, "AcoustID key needed", "Paste it in Identify setup.");
        let _ = app.emit("lemma://setup", "identify");
        return;
    };
    say("Naming this file", "Listening to the file...");
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let decoded = match decode::decode(file, SECONDS) {
        Ok(d) => d,
        Err(e) => {
            write(Log::Fingerprint, &format!("{name}: {e}"));
            say("Couldn't read this file", &e);
            return;
        }
    };
    let length = if decoded.duration_s > 0 {
        decoded.duration_s
    } else {
        length_hint_s
    };
    if length == 0 {
        write(Log::Fingerprint, &format!("{name}: length unknown"));
        say("Couldn't name this file", "Its length is unknown.");
        return;
    }
    let print = match fingerprint(&decoded.samples, decoded.sample_rate, decoded.channels) {
        Ok(p) => p,
        Err(e) => {
            write(Log::Fingerprint, &format!("{name}: {e}"));
            say("Couldn't name this file", &e);
            return;
        }
    };
    match acoustid::lookup(acoustid::ENDPOINT, &key, length, &print) {
        Ok(Some(f)) => {
            write(Log::Fingerprint, &format!(
                "{name}: {} - {} ({}) score {:.2}",
                f.artist, f.title, f.album, f.score
            ));
            let pick = Pick {
                title: f.title.clone(),
                artist: f.artist.clone(),
                album: f.album.clone(),
                duration_s: length,
            };
            let saved = names_path(app)
                .ok_or("no place to save it".to_string())
                .and_then(|p| names::set(&p, file, Some(&pick)));
            if let Err(e) = saved {
                write(Log::Fingerprint, &format!("{name}: not saved: {e}"));
                say("Found it, but not saved", &e);
                return;
            }
            NAMES_EPOCH.fetch_add(1, Ordering::Relaxed);
            // Lyrics and cover look the track up again under its real name.
            RETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
            flash(
                app,
                "Named from the sound",
                &format!("{} - {}", f.artist, f.title),
            );
        }
        Ok(None) => {
            write(Log::Fingerprint, &format!("{name}: no sure match"));
            say("No match", "AcoustID doesn't know this recording.");
        }
        Err(acoustid::Fail::Blocked(why)) => {
            write(Log::Fingerprint, &format!("{name}: {why}"));
            flash(
                app,
                "AcoustID refused the key",
                "Check it in Identify setup.",
            );
            let _ = app.emit("lemma://setup", "identify");
        }
        Err(acoustid::Fail::Other(why)) => {
            write(Log::Fingerprint, &format!("{name}: {why}"));
            // Network trouble is worth another go later, so an automatic pass forgets it.
            if let Ok(mut t) = TRIED.lock() {
                if let Some(set) = t.as_mut() {
                    set.remove(file);
                }
            }
            say(
                "Couldn't reach AcoustID",
                "Check the connection and try again.",
            );
        }
    }
}

/// Tray > Lyrics and covers > Name this file: the file on screen (VLC only).
pub fn name_current(app: &AppHandle) {
    let media = app.state::<MediaHandle>();
    match media.track() {
        Some((_, _, Some(file))) => {
            let secs = media.duration_s();
            name_file(app, file, secs, true);
        }
        Some(_) => flash(app, "Name this file", "Only VLC files can be named."),
        None => flash(app, "Name this file", "Nothing is playing."),
    }
}

/// Whether a key is saved (the key itself never goes to the UI).
#[tauri::command]
pub fn acoustid_key_set(settings: tauri::State<'_, Settings>) -> bool {
    settings.get().acoustid_key.is_some()
}

/// Save the key typed in "Identify setup". Empty clears it. Returns the reason when refused.
#[tauri::command]
pub fn acoustid_key_save(app: AppHandle, key: String) -> Option<String> {
    let k = key.trim().to_string();
    if k.chars().any(char::is_whitespace) || k.len() > 100 {
        return Some("That doesn't look like a key.".into());
    }
    app.state::<Settings>()
        .update(|c| c.acoustid_key = (!k.is_empty()).then_some(k));
    if let Ok(mut t) = TRIED.lock() {
        *t = None;
    }
    // A key arrived: the island's "Set up key" prompt has done its job.
    crate::identify::identifyrun::key_saved(&app);
    None
}
