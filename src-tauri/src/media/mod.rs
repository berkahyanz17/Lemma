//! Media thread: polls the platform reader, emits state to the UI only when
//! something meaningful changed, and executes playback commands from the UI.

pub mod model;
pub mod vlc;

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, State};

use crate::download::kind;
use crate::download::ytdlp::Song;
use crate::download::Trigger;
use crate::library::batch;
use crate::library::schedule::Msg;
use crate::lyrics::lrc::Query;
use crate::media::model::{
    choose_source, Cmd, MediaState, Other, Source, FOCUS_KEY, MAX_OTHERS, RETRY_EPOCH, VLC_RELOAD,
};
use crate::media::vlc::{Config as VlcConfig, Vlc};
use crate::shell::settings::Settings;

use crate::platform::Reader;

const POLL: Duration = Duration::from_millis(400);
/// Re-emit when the real position differs from the extrapolated one by more than this (seeks).
const SEEK_THRESHOLD_MS: u64 = 1500;

pub struct MediaHandle {
    tx: Mutex<mpsc::Sender<Cmd>>,
    state: Mutex<MediaState>,
    /// `vlc::Link` as a number, for the UI's hint about VLC's password.
    link: AtomicU8,
}

impl MediaHandle {
    /// The source and volume (percent) of the last published state, for hotkey feedback.
    pub fn app_and_volume(&self) -> (String, u8) {
        self.state
            .lock()
            .map(|s| (s.app.clone(), s.volume))
            .unwrap_or_default()
    }

    /// The playback speed of the last published state (1.0 when unknown).
    pub fn rate(&self) -> f32 {
        self.state
            .lock()
            .map(|s| if s.rate > 0.0 { s.rate } else { 1.0 })
            .unwrap_or(1.0)
    }

    /// The speed, whether the player takes a speed change, and its name (for the island's message).
    pub fn speed_info(&self) -> (f32, bool, String) {
        self.state
            .lock()
            .map(|s| (if s.rate > 0.0 { s.rate } else { 1.0 }, s.can_rate, s.app.clone()))
            .unwrap_or((1.0, false, String::new()))
    }

    /// Is something playing right now?
    pub fn playing(&self) -> bool {
        self.state
            .lock()
            .map(|s| s.active && s.playing)
            .unwrap_or(false)
    }

    /// The track on screen as a song to save (`None` when nothing is playing).
    pub fn current_song(&self) -> Option<Song> {
        let s = self.state.lock().ok()?;
        s.active.then(|| Song {
            title: s.title.clone(),
            artist: s.artist.clone(),
            duration_s: s.duration_ms / 1000,
            album: s.album.clone(),
            cover: s
                .art
                .as_deref()
                .and_then(crate::download::tags::cover_from_data_url),
        })
    }

    /// Title, artist and local file of the track on screen, or `None` when nothing is playing.
    pub fn track(&self) -> Option<(String, String, Option<std::path::PathBuf>)> {
        let s = self.state.lock().ok()?;
        s.active
            .then(|| (s.title.clone(), s.artist.clone(), s.file.clone()))
    }

    /// The track on screen as (track key, player, length s, position s), taken at one instant.
    pub fn snapshot(&self) -> (String, String, u64, u64) {
        self.state
            .lock()
            .map(|s| {
                (
                    s.track_key.clone(),
                    s.app.clone(),
                    s.duration_ms / 1000,
                    s.position_ms / 1000,
                )
            })
            .unwrap_or_default()
    }

    /// Length in seconds of the track on screen (0 when unknown).
    pub fn duration_s(&self) -> u64 {
        self.state.lock().map(|s| s.duration_ms / 1000).unwrap_or(0)
    }

    pub fn send(&self, cmd: Cmd) {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(cmd);
        }
    }
}

/// Register the managed handle and start the media thread.
pub fn start(app: &AppHandle) {
    let (tx, rx) = mpsc::channel();
    app.manage(MediaHandle {
        tx: Mutex::new(tx),
        state: Mutex::new(MediaState::default()),
        link: AtomicU8::new(vlc::Link::Down.to_u8()),
    });

    let lyrics_tx = crate::lyrics::start(app);
    let cover_tx = crate::cover::coverwork::start(app);
    let download_tx = crate::download::downloadrun::start(app);

    let app = app.clone();
    std::thread::Builder::new()
        .name("media".into())
        .spawn(move || run(app, rx, lyrics_tx, cover_tx, download_tx))
        .expect("failed to spawn media thread");
}

/// The Windows media session plus VLC (which doesn't publish to it).
struct Sources {
    system: Reader,
    vlc: Vlc,
    current: Source,
    /// Player chosen with the switch button; see `choose_source`.
    pinned: Option<Source>,
    /// Whether both players were available on the last read (only then is there something to switch to).
    both: bool,
}

impl Sources {
    fn new() -> Self {
        Self {
            system: Reader::new(),
            vlc: Vlc::new(VlcConfig::load()),
            current: Source::System,
            pinned: None,
            both: false,
        }
    }

    fn read(&mut self) -> MediaState {
        let system = self.system.read();
        let vlc = self.vlc.read();
        self.both = system.active && vlc.is_some();
        let (pick, pinned) = choose_source(
            system.active,
            system.playing,
            vlc.as_ref().map(|v| v.playing),
            self.pinned,
        );
        self.current = pick;
        self.pinned = pinned;
        // Other players that are playing too get a small island: the other Windows sessions, and
        // whichever of VLC / the system session is not on show.
        let mut others = system.others.clone();
        match (pick, &vlc) {
            (Source::Vlc, _) if system.active && system.playing => {
                others.insert(0, Other::from_state(&system, "system"))
            }
            (Source::System, Some(v)) if v.playing => others.push(Other::from_state(v, "vlc")),
            _ => {}
        }
        others.truncate(MAX_OTHERS);
        let mut state = match (pick, vlc) {
            (Source::Vlc, Some(v)) => v,
            _ => system,
        };
        state.sources = if self.both { 2 } else { 1 };
        state.others = others;
        state
    }

    fn apply(&mut self, cmd: Cmd) {
        if let Cmd::ShowSystem = cmd {
            self.pinned = Some(Source::System);
            return;
        }
        if let Cmd::SwitchSource = cmd {
            if self.both {
                self.pinned = Some(self.current.other());
            }
            return;
        }
        match self.current {
            Source::System => self.system.apply(cmd),
            Source::Vlc => self.vlc.apply(cmd),
        }
    }
}

/// Ask the lyrics worker about a track, once per track (and again if the local file
/// path turns up a moment after the title does).
fn request_lyrics(tx: &mpsc::Sender<Msg>, s: &MediaState, last_id: &mut String) {
    if !s.active || s.title.is_empty() {
        return;
    }
    let file = s.file.as_ref().map(|p| p.to_string_lossy().into_owned());
    let id = format!("{}\u{2}{}", s.track_key, file.as_deref().unwrap_or(""));
    if *last_id == id {
        return;
    }
    *last_id = id;
    let _ = tx.send(Msg::Show(Query {
        key: s.track_key.clone(),
        title: s.title.clone(),
        artist: s.artist.clone(),
        album: s.album.clone(),
        duration_s: s.duration_ms / 1000,
        file: s.file.clone(),
    }));
}

/// The player had no cover for a track on this many polls in a row (about 1.2 s) before we go
/// to the web, so an embedded cover that arrives a moment late (VLC) isn't duplicated.
const COVER_PATIENCE_POLLS: u32 = 3;

/// Ask the cover worker about a track whose player gives no art, once per track. A browser's own
/// thumbnail is often just the browser's logo, so web players are always searched (the UI prefers the result).
fn request_cover(
    tx: &mpsc::Sender<Msg>,
    s: &MediaState,
    last_id: &mut String,
    patience: &mut (String, u32),
) {
    let web = crate::download::kind::is_web(&s.app);
    if !s.active || s.title.is_empty() || (s.art.is_some() && !web) {
        *patience = (String::new(), 0);
        return;
    }
    if patience.0 != s.track_key {
        *patience = (s.track_key.clone(), 0);
    }
    patience.1 += 1;
    if patience.1 < COVER_PATIENCE_POLLS {
        return;
    }
    let file = s.file.as_ref().map(|p| p.to_string_lossy().into_owned());
    let id = format!("{}\u{2}{}", s.track_key, file.as_deref().unwrap_or(""));
    if *last_id == id {
        return;
    }
    *last_id = id;
    let (title, artist) = if web {
        crate::cover::clean::clean(&s.title, &s.artist)
    } else {
        (s.title.clone(), s.artist.clone())
    };
    let _ = tx.send(Msg::Show(Query {
        key: s.track_key.clone(),
        title,
        artist,
        album: s.album.clone(),
        duration_s: s.duration_ms / 1000,
        file: s.file.clone(),
    }));
}

/// How many of the next playlist tracks get their lyrics and covers looked up ahead of time.
const PREFETCH_AHEAD: usize = 3;

/// With VLC playing a local file, look up the next few playlist tracks now (once per track), so
/// their lyrics and covers are already stored when they start.
fn warm_next(
    vlc: &Vlc,
    s: &MediaState,
    current: Source,
    wanted: &crate::shell::settings::Config,
    senders: (&mpsc::Sender<Msg>, &mpsc::Sender<Msg>),
    last_key: &mut String,
) {
    if current != Source::Vlc
        || !s.active
        || s.track_key.is_empty()
        || !(wanted.lyrics || wanted.covers)
    {
        return;
    }
    // The file path turns up a moment after the title; try again on a later poll.
    let Some(file) = &s.file else { return };
    if *last_key == s.track_key {
        return;
    }
    *last_key = s.track_key.clone();
    let Some(items) = vlc.playlist() else { return };
    for q in batch::upcoming(&items, file, PREFETCH_AHEAD) {
        if wanted.lyrics {
            let _ = senders.0.send(Msg::Warm(q.clone()));
        }
        if wanted.covers {
            let _ = senders.1.send(Msg::Warm(q));
        }
    }
}

/// How many following tracks "Up next" lists.
const UP_NEXT_COUNT: usize = 3;

/// The "Up next" names for the current VLC track, read from the playlist once per track.
#[derive(Default)]
struct UpNext {
    key: String,
    names: Vec<String>,
}

/// With VLC playing a local file, fill `state.up_next` (the file path turns up a moment after the
/// title, so a later poll may fill it in). Other sources have none.
fn fill_up_next(vlc: &Vlc, state: &mut MediaState, cache: &mut UpNext) {
    if state.app != "VLC" || !state.active {
        return;
    }
    let Some(file) = &state.file else { return };
    if cache.key != state.track_key {
        cache.key = state.track_key.clone();
        cache.names = vlc
            .playlist()
            .map(|items| vlc::next_names(&items, file, UP_NEXT_COUNT))
            .unwrap_or_default();
    }
    state.up_next = cache.names.clone();
}

fn run(
    app: AppHandle,
    rx: mpsc::Receiver<Cmd>,
    lyrics_tx: mpsc::Sender<Msg>,
    cover_tx: mpsc::Sender<Msg>,
    download_tx: mpsc::Sender<Song>,
) {
    // The system reader owns WinRT objects, so this is created and used on this thread only.
    let mut reader = Sources::new();
    let mut last = MediaState::default();
    let mut last_emit = Instant::now();
    let mut last_lyrics_id = String::new();
    let mut last_cover_id = String::new();
    let mut cover_patience = (String::new(), 0u32);
    let mut last_warm_key = String::new();
    let mut up_next = UpNext::default();
    let mut trigger = Trigger::default();
    let mut named = crate::fingerprint::fingerprintrun::Applied::default();
    let mut last_poll = Instant::now();
    let mut timing_for = String::new();
    let mut seen_epoch = RETRY_EPOCH.load(Ordering::Relaxed);
    let mut seen_vlc = VLC_RELOAD.load(Ordering::Relaxed);

    loop {
        match rx.recv_timeout(POLL) {
            Ok(cmd) => reader.apply(cmd),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        // New VLC port or password saved from the UI: use it now, don't wait for the back-off.
        let vlc_epoch = VLC_RELOAD.load(Ordering::Relaxed);
        if vlc_epoch != seen_vlc {
            seen_vlc = vlc_epoch;
            reader.vlc.reconfigure(VlcConfig::load());
        }

        let mut next = reader.read();
        // A name AcoustID gave a local file beats its own tags, for display and for every lookup.
        named.apply(&app, &mut next);
        crate::fingerprint::fingerprintrun::maybe_auto(&app, &next, named.named());
        next.track_key = next.compute_track_key();
        // Each song has its own lyric timing: bring it back when the song changes.
        if next.active && !next.track_key.is_empty() && timing_for != next.track_key {
            timing_for = next.track_key.clone();
            crate::library::offsetrun::restore(&app, &next);
        }
        if app.state::<Settings>().get().up_next {
            fill_up_next(&reader.vlc, &mut next, &mut up_next);
        }

        // Tell the UI when VLC's web interface starts or stops answering, or wants another password.
        let link = reader.vlc.link();
        {
            let handle = app.state::<MediaHandle>();
            if handle.link.swap(link.to_u8(), Ordering::Relaxed) != link.to_u8() {
                let _ = app.emit("vlc://link", link.as_str());
            }
        }
        // Read live, so turning lyrics or covers on from the tray takes effect for the current
        // track too (a skipped request isn't marked as made).
        // The tray's retry item: forget what has been asked, so the current track is asked about again.
        let epoch = RETRY_EPOCH.load(Ordering::Relaxed);
        if epoch != seen_epoch {
            seen_epoch = epoch;
            last_lyrics_id.clear();
            last_cover_id.clear();
            last_warm_key.clear();
            cover_patience = (String::new(), 0);
        }
        let wanted = app.state::<Settings>().get();
        if wanted.lyrics {
            request_lyrics(&lyrics_tx, &next, &mut last_lyrics_id);
        }
        if wanted.covers {
            request_cover(&cover_tx, &next, &mut last_cover_id, &mut cover_patience);
        }
        // Streamed songs (Spotify, YouTube Music) are saved once they've played for a while.
        let dt = last_poll.elapsed();
        last_poll = Instant::now();
        if wanted.downloads {
            let secs = next.duration_ms / 1000;
            let eligible = next.active
                && kind::downloadable(&next.app, &next.title, &next.artist, &next.album, secs);
            if trigger.tick(&next.track_key, eligible, next.playing, dt) {
                let _ = download_tx.send(Song {
                    title: next.title.clone(),
                    artist: next.artist.clone(),
                    duration_s: secs,
                    album: next.album.clone(),
                    cover: next
                        .art
                        .as_deref()
                        .and_then(crate::download::tags::cover_from_data_url),
                });
            }
        } else {
            trigger.reset();
        }
        warm_next(
            &reader.vlc,
            &next,
            reader.current,
            &wanted,
            (&lyrics_tx, &cover_tx),
            &mut last_warm_key,
        );
        // Every poll is stored (a window that opens later, like the full-screen lyrics, reads the
        // current position); only a real change is announced.
        let handle = app.state::<MediaHandle>();
        if let Ok(mut slot) = handle.state.lock() {
            *slot = next.clone();
        }
        if !changed(&last, &next, last_emit) {
            continue;
        }
        last = next.clone();
        last_emit = Instant::now();
        let _ = app.emit("media://state", next);
    }
}

/// Everything except the position counts as a change; the position only counts
/// when it jumped (seek) relative to where steady playback would have put it.
fn changed(prev: &MediaState, next: &MediaState, prev_emitted_at: Instant) -> bool {
    if !prev.same_except_position(next) {
        return true;
    }
    let expected = prev.position_ms
        + if prev.playing {
            prev_emitted_at.elapsed().as_millis() as u64
        } else {
            0
        };
    next.position_ms.abs_diff(expected) > SEEK_THRESHOLD_MS
}

#[tauri::command]
pub fn get_state(handle: State<'_, MediaHandle>) -> MediaState {
    handle.state.lock().map(|s| s.clone()).unwrap_or_default()
}

#[tauri::command]
pub fn media_toggle(handle: State<'_, MediaHandle>) {
    handle.send(Cmd::Toggle);
}

#[tauri::command]
pub fn media_next(handle: State<'_, MediaHandle>) {
    handle.send(Cmd::Next);
}

#[tauri::command]
pub fn media_prev(handle: State<'_, MediaHandle>) {
    handle.send(Cmd::Prev);
}

/// VLC only: toggle shuffle.
#[tauri::command]
pub fn media_shuffle(handle: State<'_, MediaHandle>) {
    handle.send(Cmd::Shuffle);
}

/// VLC only: off, repeat the playlist, repeat one track, off...
#[tauri::command]
pub fn media_repeat(handle: State<'_, MediaHandle>) {
    handle.send(Cmd::Repeat);
}

/// VLC only: change VLC's own volume by this many wheel steps (positive = louder).
#[tauri::command]
pub fn media_volume(handle: State<'_, MediaHandle>, steps: i32) {
    handle.send(Cmd::Volume(steps.clamp(-5, 5)));
}

#[tauri::command]
pub fn media_seek(handle: State<'_, MediaHandle>, position_ms: u64) {
    handle.send(Cmd::Seek(position_ms));
}

/// How VLC's web interface answered last: "ok", "password" (wants another password) or "down".
#[tauri::command]
pub fn vlc_link(handle: State<'_, MediaHandle>) -> &'static str {
    match handle.link.load(Ordering::Relaxed) {
        x if x == vlc::Link::Ok.to_u8() => "ok",
        x if x == vlc::Link::BadPassword.to_u8() => "password",
        _ => "down",
    }
}

/// The saved VLC port, to prefill the setup form. The password is never sent to the UI.
#[tauri::command]
pub fn vlc_port() -> u16 {
    VlcConfig::load().port
}

/// Save the port and password typed in the setup form. Returns the reason when it was refused.
#[tauri::command]
pub fn vlc_save(port: u32, password: String) -> Option<String> {
    match vlc::save_connection(port, &password) {
        Ok(()) => {
            VLC_RELOAD.fetch_add(1, Ordering::Relaxed);
            None
        }
        Err(e) => Some(e),
    }
}

/// Bring one of the other players to the main island. `kind` is "vlc" or "system"; for a Windows
/// session `key` is its `session_keys` key (a browser tab is told from another tab of the same browser).
#[tauri::command]
pub fn media_focus(handle: State<'_, MediaHandle>, kind: String, key: String) {
    if kind == "vlc" {
        handle.send(Cmd::SwitchSource);
    } else {
        if let Ok(mut f) = FOCUS_KEY.lock() {
            *f = Some(key);
        }
        handle.send(Cmd::ShowSystem);
    }
}

#[tauri::command]
pub fn media_switch_source(handle: State<'_, MediaHandle>) {
    handle.send(Cmd::SwitchSource);
}
