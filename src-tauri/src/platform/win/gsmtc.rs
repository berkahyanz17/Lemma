//! Windows System Media Transport Controls (GSMTC) reader.
//!
//! Talks to whatever app Windows currently treats as the active media session
//! (Spotify, browsers, VLC, ...). Must be used from a single thread.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as SessionManager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as MediaProps,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Media::MediaPlaybackAutoRepeatMode,
    Storage::Streams::DataReader,
    Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED},
};

use crate::media::model::{
    choose_session, extra_indices, session_keys, Brief, Cmd, MediaState, Other, Repeat, FOCUS_KEY,
};

/// Stop re-trying the cover art fetch after this many polls for one track.
const MAX_ART_TRIES: u32 = 25;

pub struct Reader {
    manager: Option<SessionManager>,
    track_key: String,
    art: Option<String>,
    art_tries: u32,
    /// Covers of the other sessions, by app/title/artist, with the number of tries so far.
    other_art: HashMap<String, (Option<String>, u32)>,
}

impl Reader {
    pub fn new() -> Self {
        // WinRT needs the calling thread initialised. Failure here usually means
        // the thread already is (different apartment mode), which is fine.
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        Self {
            manager: None,
            track_key: String::new(),
            art: None,
            art_tries: 0,
            other_art: HashMap::new(),
        }
    }

    /// The session to show (the one picked on an extra island, else Windows' current one) and the others.
    fn sessions(&mut self) -> (Option<(Session, String)>, Vec<(Session, String)>) {
        if self.manager.is_none() {
            self.manager = SessionManager::RequestAsync().and_then(|op| op.get()).ok();
        }
        let Some(manager) = self.manager.as_ref() else {
            return (None, Vec::new());
        };
        let mut list: Vec<Session> = match manager.GetSessions() {
            Ok(v) => (0..v.Size().unwrap_or(0))
                .filter_map(|i| v.GetAt(i).ok())
                .collect(),
            Err(_) => Vec::new(),
        };
        let current = manager.GetCurrentSession().ok();
        if list.is_empty() {
            let key = current
                .as_ref()
                .map(|c| session_keys(&[app_of(c)]).remove(0));
            return (current.zip(key), Vec::new());
        }
        let apps: Vec<String> = list.iter().map(app_of).collect();
        let current_app = current.as_ref().map(app_of);
        let keys = session_keys(&apps);
        let focus = FOCUS_KEY.lock().ok().and_then(|f| f.clone());
        if focus.as_ref().is_some_and(|f| !keys.contains(f)) {
            // The session that was picked is gone: Windows' choice applies again.
            if let Ok(mut f) = FOCUS_KEY.lock() {
                *f = None;
            }
        }
        let shown =
            choose_session(&keys, &apps, current_app.as_deref(), focus.as_deref()).unwrap_or(0);
        let chosen = list.remove(shown);
        let mut keys = keys;
        let shown_key = keys.remove(shown);
        (
            Some((chosen, shown_key)),
            list.into_iter().zip(keys).collect(),
        )
    }

    fn session(&mut self) -> Option<Session> {
        self.sessions().0.map(|(s, _)| s)
    }

    /// The other sessions that are playing, as extra islands.
    fn others(&mut self, sessions: &[(Session, String)], shown: &MediaState) -> Vec<Other> {
        let items: Vec<(Brief, MediaProps, String)> = sessions
            .iter()
            .filter_map(|(s, session_key)| {
                let props = s
                    .TryGetMediaPropertiesAsync()
                    .and_then(|op| op.get())
                    .ok()?;
                let playing = s
                    .GetPlaybackInfo()
                    .and_then(|i| i.PlaybackStatus())
                    .map(|st| st == Status::Playing)
                    .unwrap_or(false);
                let brief = Brief {
                    app: app_of(s),
                    title: props.Title().map(|t| t.to_string()).unwrap_or_default(),
                    artist: props.Artist().map(|t| t.to_string()).unwrap_or_default(),
                    playing,
                };
                Some((brief, props, session_key.clone()))
            })
            .collect();
        let briefs: Vec<Brief> = items.iter().map(|(b, _, _)| b.clone()).collect();
        let picked = extra_indices(
            &briefs,
            Some((
                shown.app.as_str(),
                shown.title.as_str(),
                shown.artist.as_str(),
            )),
        );
        if self.other_art.len() > 24 {
            self.other_art.clear();
        }
        picked
            .into_iter()
            .map(|i| {
                let (b, props, session_key) = &items[i];
                let art_key = format!("{}\u{1}{}\u{1}{}", b.app, b.title, b.artist);
                let entry = self.other_art.entry(art_key).or_insert((None, 0));
                if entry.0.is_none() && entry.1 < 5 {
                    entry.1 += 1;
                    entry.0 = read_thumbnail(props);
                }
                Other {
                    kind: "system".into(),
                    app: b.app.clone(),
                    title: b.title.clone(),
                    artist: b.artist.clone(),
                    art: entry.0.clone(),
                    key: session_key.clone(),
                }
            })
            .collect()
    }

    /// Fire a playback command at the current session. Errors are ignored:
    /// not every app supports every command.
    pub fn apply(&mut self, cmd: Cmd) {
        let Some(session) = self.session() else {
            return;
        };
        let _ = match cmd {
            Cmd::Toggle => session.TryTogglePlayPauseAsync().and_then(|op| op.get()),
            Cmd::Next => session.TrySkipNextAsync().and_then(|op| op.get()),
            Cmd::Prev => session.TrySkipPreviousAsync().and_then(|op| op.get()),
            Cmd::Seek(ms) => session
                .TryChangePlaybackPositionAsync(ms as i64 * 10_000)
                .and_then(|op| op.get()),
            // Only when the session says it can (the buttons are only shown then).
            Cmd::Shuffle => {
                let m = modes(&session);
                if !m.can_shuffle {
                    return;
                }
                session
                    .TryChangeShuffleActiveAsync(!m.shuffle)
                    .and_then(|op| op.get())
            }
            Cmd::Repeat => {
                let m = modes(&session);
                if !m.can_repeat {
                    return;
                }
                let next = match m.repeat.next() {
                    Repeat::Off => MediaPlaybackAutoRepeatMode::None,
                    Repeat::All => MediaPlaybackAutoRepeatMode::List,
                    Repeat::One => MediaPlaybackAutoRepeatMode::Track,
                };
                session
                    .TryChangeAutoRepeatModeAsync(next)
                    .and_then(|op| op.get())
            }
            // The player's own volume and Stop are VLC-only.
            Cmd::SwitchSource
            | Cmd::ShowSystem
            | Cmd::Volume(_)
            | Cmd::Stop
            | Cmd::SetVolume(_) => return,
            Cmd::Speed(rate) => session
                .TryChangePlaybackRateAsync(f64::from(rate))
                .and_then(|op| op.get()),
        };
    }

    /// Read the current state of the active media session.
    pub fn read(&mut self) -> MediaState {
        let (chosen, rest) = self.sessions();
        let Some((session, session_key)) = chosen else {
            self.forget_track();
            return MediaState::default();
        };
        let props = match session.TryGetMediaPropertiesAsync().and_then(|op| op.get()) {
            Ok(p) => p,
            Err(_) => return MediaState::default(),
        };

        let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
        let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
        let album = props
            .AlbumTitle()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let app = session
            .SourceAppUserModelId()
            .map(|s| s.to_string())
            .unwrap_or_default();

        // New track => drop the old cover. Some apps publish the thumbnail a
        // moment after the title, so keep trying for a while.
        let key = format!("{app}\u{1}{title}\u{1}{artist}\u{1}{album}");
        if key != self.track_key {
            self.track_key = key;
            self.art = None;
            self.art_tries = 0;
        }
        if self.art.is_none() && self.art_tries < MAX_ART_TRIES {
            self.art_tries += 1;
            self.art = read_thumbnail(&props);
        }

        let playing = session
            .GetPlaybackInfo()
            .and_then(|info| info.PlaybackStatus())
            .map(|s| s == Status::Playing)
            .unwrap_or(false);

        let modes = modes(&session);
        let (position_ms, duration_ms) = timeline(&session, playing, modes.rate);

        let mut state = MediaState {
            active: !title.is_empty() || !artist.is_empty(),
            title,
            artist,
            album,
            app,
            playing,
            position_ms,
            duration_ms,
            art: self.art.clone(),
            key: session_key,
            shuffle: modes.shuffle,
            repeat: modes.repeat,
            can_shuffle: modes.can_shuffle,
            can_repeat: modes.can_repeat,
            rate: modes.rate,
            can_rate: modes.can_rate,
            ..Default::default()
        };
        state.others = self.others(&rest, &state);
        state
    }

    fn forget_track(&mut self) {
        self.track_key.clear();
        self.art = None;
        self.art_tries = 0;
    }
}

/// What a session says about shuffle and repeat: whether it can change them, and how they are now.
#[derive(Default)]
struct Modes {
    can_shuffle: bool,
    can_repeat: bool,
    shuffle: bool,
    repeat: Repeat,
    /// Playback speed the session reports (1.0 when it doesn't say).
    rate: f32,
    /// Does the session accept a speed change (`IsPlaybackRateEnabled`)? Chrome and Edge say no.
    can_rate: bool,
}

fn modes(session: &Session) -> Modes {
    let Ok(info) = session.GetPlaybackInfo() else {
        return Modes::default();
    };
    let controls = info.Controls().ok();
    Modes {
        can_rate: controls
            .as_ref()
            .and_then(|c| c.IsPlaybackRateEnabled().ok())
            .unwrap_or(false),
        can_shuffle: controls
            .as_ref()
            .and_then(|c| c.IsShuffleEnabled().ok())
            .unwrap_or(false),
        can_repeat: controls
            .as_ref()
            .and_then(|c| c.IsRepeatEnabled().ok())
            .unwrap_or(false),
        shuffle: info
            .IsShuffleActive()
            .ok()
            .and_then(|r| r.Value().ok())
            .unwrap_or(false),
        repeat: info
            .AutoRepeatMode()
            .ok()
            .and_then(|r| r.Value().ok())
            .map(|m| match m {
                MediaPlaybackAutoRepeatMode::Track => Repeat::One,
                MediaPlaybackAutoRepeatMode::List => Repeat::All,
                _ => Repeat::Off,
            })
            .unwrap_or(Repeat::Off),
        rate: info
            .PlaybackRate()
            .ok()
            .and_then(|r| r.Value().ok())
            .filter(|r| *r > 0.0)
            .unwrap_or(1.0) as f32,
    }
}

/// Position and duration in milliseconds. While playing, the reported position
/// is extrapolated from `LastUpdatedTime`, since apps only refresh it sporadically.
fn timeline(session: &Session, playing: bool, rate: f32) -> (u64, u64) {
    let Ok(t) = session.GetTimelineProperties() else {
        return (0, 0);
    };
    let start = t.StartTime().map(|d| d.Duration).unwrap_or(0);
    let end = t.EndTime().map(|d| d.Duration).unwrap_or(0);
    let pos = t.Position().map(|d| d.Duration).unwrap_or(0);
    let updated = t.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0);

    let duration = (end - start).max(0);
    let mut position = (pos - start).max(0);
    let rate = if rate > 0.0 { rate } else { 1.0 };
    if playing && updated > 0 {
        position += ((now_ticks() - updated).max(0) as f64 * f64::from(rate)) as i64;
    }
    if duration > 0 {
        position = position.min(duration);
    }
    ((position / 10_000) as u64, (duration / 10_000) as u64)
}

/// Current time in Windows 100 ns ticks since 1601-01-01 (same epoch as `DateTime`).
fn now_ticks() -> i64 {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    (d.as_secs() as i64 + 11_644_473_600) * 10_000_000 + (d.subsec_nanos() / 100) as i64
}

/// Cover art as a `data:` URL, or None if the app doesn't provide any.
fn read_thumbnail(props: &MediaProps) -> Option<String> {
    let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
    let size = u32::try_from(stream.Size().ok()?).ok()?;
    if size == 0 || size > 8 * 1024 * 1024 {
        return None;
    }
    let mime = stream
        .ContentType()
        .map(|s| s.to_string())
        .ok()
        .filter(|s| s.starts_with("image/"))
        .unwrap_or_else(|| "image/png".to_string());

    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.LoadAsync(size).ok()?.get().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(format!("data:{mime};base64,{}", STANDARD.encode(buf)))
}

fn app_of(s: &Session) -> String {
    s.SourceAppUserModelId()
        .map(|a| a.to_string())
        .unwrap_or_default()
}
