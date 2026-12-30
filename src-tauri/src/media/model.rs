use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::Mutex;

use serde::Serialize;

/// VLC's repeat state, as one three-way switch: off, loop the playlist, repeat the current track.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    /// VLC's two toggles (`pl_loop` loops the playlist, `pl_repeat` repeats one track), in the order
    /// to send them so that one press moves to the next state: off, all, one, off...
    /// VLC's own `random`/`loop`/`repeat` flags are what `from_flags` reads back.
    pub fn press_commands(self) -> &'static [&'static str] {
        match self {
            Repeat::Off => &["pl_loop"],
            Repeat::All => &["pl_loop", "pl_repeat"],
            Repeat::One => &["pl_repeat"],
        }
    }

    /// The next state when the button is pressed: off, playlist, one track, off...
    pub fn next(self) -> Self {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }

    pub fn from_flags(looping: bool, repeating: bool) -> Self {
        if repeating {
            Repeat::One
        } else if looping {
            Repeat::All
        } else {
            Repeat::Off
        }
    }
}

/// Another player that is playing right now, shown as a small island beside the main one.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Other {
    /// "system" (another Windows media session) or "vlc".
    pub kind: String,
    /// AppUserModelId, what `media_focus` takes to bring it to the main island.
    pub app: String,
    pub title: String,
    pub artist: String,
    pub art: Option<String>,
    /// Stable id of the player (`session_keys`): what `media_focus` takes and the UI keeps its island by.
    pub key: String,
}

impl Other {
    pub fn from_state(s: &MediaState, kind: &str) -> Self {
        Self {
            kind: kind.into(),
            app: s.app.clone(),
            title: s.title.clone(),
            artist: s.artist.clone(),
            art: s.art.clone(),
            key: s.key.clone(),
        }
    }
}

/// At most this many extra islands.
pub const MAX_OTHERS: usize = 3;

/// What a media session shows, before deciding which ones are worth an island.
#[derive(Clone, Debug, PartialEq)]
pub struct Brief {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

/// The session the user picked (by `session_keys` key); the reader follows it instead of Windows'
/// own choice for as long as it exists.
pub static FOCUS_KEY: Mutex<Option<String>> = Mutex::new(None);

/// A stable key per session: the app id plus the number of earlier sessions of the same app, so two
/// browser tabs are told apart ("chrome.exe#0", "chrome.exe#1") and a key survives a change of title.
/// (The order Windows lists sessions in decides the numbers.)
pub fn session_keys(apps: &[String]) -> Vec<String> {
    apps.iter()
        .enumerate()
        .map(|(i, a)| format!("{a}#{}", apps[..i].iter().filter(|x| *x == a).count()))
        .collect()
}

/// Which of the sessions to show: the one asked for (by key), else Windows' current one (by app id,
/// the first session of that app), else the first. `None` when there are none.
pub fn choose_session(
    keys: &[String],
    apps: &[String],
    current: Option<&str>,
    focus: Option<&str>,
) -> Option<usize> {
    focus
        .and_then(|k| keys.iter().position(|x| x == k))
        .or_else(|| current.and_then(|n| apps.iter().position(|a| a == n)))
        .or(if apps.is_empty() { None } else { Some(0) })
}

/// Which sessions get an extra island: playing, with a title, not the one on show (same app, title
/// and artist) and not a duplicate of an earlier one. At most `MAX_OTHERS`.
pub fn extra_indices(briefs: &[Brief], shown: Option<(&str, &str, &str)>) -> Vec<usize> {
    let mut seen: Vec<(&str, &str, &str)> = shown.into_iter().collect();
    let mut out = Vec::new();
    for (i, b) in briefs.iter().enumerate() {
        let id = (b.app.as_str(), b.title.as_str(), b.artist.as_str());
        if !b.playing || b.title.is_empty() || seen.contains(&id) {
            continue;
        }
        seen.push(id);
        out.push(i);
        if out.len() == MAX_OTHERS {
            break;
        }
    }
    out
}

/// Snapshot of whatever Windows considers the current media session.
/// Serialised to the frontend as camelCase JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaState {
    /// False when nothing is playing or paused anywhere.
    pub active: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// AppUserModelId of the source app, e.g. "Spotify.exe" or "chrome.exe".
    pub app: String,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    /// Cover art as a `data:` URL, if the source app provides one.
    pub art: Option<String>,
    /// Identifies the track, so lyrics can be matched to it. Set by the media thread.
    pub track_key: String,
    /// How many players are available to show (system media session, VLC): 2 means the UI offers a switch.
    pub sources: u8,
    /// VLC only (the other players leave these at their defaults): shuffle on, repeat state, and the
    /// player's own volume in percent (100 = VLC's normal full volume, up to 200).
    pub shuffle: bool,
    pub repeat: Repeat,
    /// The player offers shuffle / repeat (VLC always; a Windows session only when it says so).
    pub can_shuffle: bool,
    pub can_repeat: bool,
    pub volume: u8,
    /// Playback speed (1.0 = normal). 0 or missing means 1.0; the UI scales the position clock by it.
    pub rate: f32,
    /// Does this player take a speed change from outside? (VLC yes; browsers and most apps no.)
    pub can_rate: bool,
    /// VLC only: display names of the next few playlist tracks ("Up next"), empty when unknown.
    pub up_next: Vec<String>,
    /// Other players that are playing too (other Windows sessions, VLC while another one is on show).
    pub others: Vec<Other>,
    /// Stable id of the player on show (`session_keys`; "VLC#0" for VLC), empty when nothing is active.
    pub key: String,
    /// Local file being played (VLC only). Lyrics are saved beside it. Not sent to the UI.
    #[serde(skip)]
    pub file: Option<PathBuf>,
}

impl MediaState {
    pub fn compute_track_key(&self) -> String {
        if !self.active {
            return String::new();
        }
        format!(
            "{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}",
            self.app,
            self.title,
            self.artist,
            self.album,
            self.duration_ms / 1000
        )
    }

    /// Equal in every field except the playback position. Compares in place:
    /// cloning the state would copy the (possibly large) cover art every poll.
    pub fn same_except_position(&self, other: &Self) -> bool {
        // Exhaustive destructuring: adding a field forces a decision here.
        let Self {
            active,
            title,
            artist,
            album,
            app,
            playing,
            position_ms: _,
            duration_ms,
            art,
            track_key,
            sources,
            shuffle,
            repeat,
            can_shuffle,
            can_repeat,
            volume,
            rate,
            can_rate,
            up_next,
            others,
            key,
            file,
        } = self;
        *active == other.active
            && *track_key == other.track_key
            && *sources == other.sources
            && *shuffle == other.shuffle
            && *repeat == other.repeat
            && *can_shuffle == other.can_shuffle
            && *can_repeat == other.can_repeat
            && *volume == other.volume
            && *rate == other.rate
            && *can_rate == other.can_rate
            && *up_next == other.up_next
            && *others == other.others
            && *key == other.key
            && *file == other.file
            && *title == other.title
            && *artist == other.artist
            && *album == other.album
            && *app == other.app
            && *playing == other.playing
            && *duration_ms == other.duration_ms
            && *art == other.art
    }
}

/// A short player name for messages: "Chrome.5WE5HL6CLOBE" -> "Chrome", "Spotify.exe" -> "Spotify".
pub fn player_name(app: &str) -> String {
    let tail = app.rsplit('!').next().unwrap_or(app);
    let name: String = tail
        .split(['.', '_'])
        .find(|p| !p.is_empty())
        .unwrap_or("")
        .to_string();
    if name.is_empty() {
        "This player".to_string()
    } else {
        name
    }
}

/// The speeds the Tools button steps through.
pub const SPEEDS: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

/// The next speed up from `current`; past the fastest it goes back to normal (1x).
pub fn next_speed(current: f32) -> f32 {
    let now = if current > 0.0 { current } else { 1.0 };
    SPEEDS
        .iter()
        .copied()
        .find(|s| *s > now + 0.01)
        .unwrap_or(1.0)
}

/// The next speed down from `current`; below the slowest it goes back to normal (1x).
pub fn prev_speed(current: f32) -> f32 {
    let now = if current > 0.0 { current } else { 1.0 };
    SPEEDS
        .iter()
        .copied()
        .rev()
        .find(|s| *s < now - 0.01)
        .unwrap_or(1.0)
}

/// Playback commands sent from the UI to the media thread.
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Toggle,
    Next,
    Prev,
    Seek(u64),
    /// VLC only: toggle shuffle; step repeat (off, all, one); change VLC's volume by this many steps.
    Shuffle,
    Repeat,
    Volume(i32),
    /// VLC only: stop playback (the track goes back to its start).
    Stop,
    /// VLC only: set the volume to a raw value (0..512, 256 = 100%); used by the sleep timer's fade.
    SetVolume(i32),
    /// Set the playback speed (1.0 = normal); players that can't change it ignore it.
    Speed(f32),
    /// Show the other player (handled by the media thread, not by the players).
    SwitchSource,
    /// Show the Windows media session (not VLC), handled by the media thread.
    ShowSystem,
}

/// Bumped by the tray's "retry" item: the media thread then asks again about the current track,
/// and the lyrics/cover workers forget which tracks they gave up on.
pub static RETRY_EPOCH: AtomicU64 = AtomicU64::new(0);

/// Bumped when new VLC connection settings were saved: the media thread then reloads them.
pub static VLC_RELOAD: AtomicU64 = AtomicU64::new(0);

/// The two places a track can come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    System,
    Vlc,
}

impl Source {
    pub fn other(self) -> Self {
        match self {
            Source::System => Source::Vlc,
            Source::Vlc => Source::System,
        }
    }
}

/// Which player to show.
///
/// Automatic rule: the system session wins ties; VLC takes over when it is playing and the system
/// session isn't, or when the system has nothing. A manual choice (`pinned`) holds for as long as
/// that player is still there; when it goes away the pin is dropped and the automatic rule applies.
/// Returns the player to show and the pin to keep.
pub fn choose_source(
    system_active: bool,
    system_playing: bool,
    vlc_playing: Option<bool>,
    pinned: Option<Source>,
) -> (Source, Option<Source>) {
    let auto = match vlc_playing {
        Some(v_playing) if (v_playing && !system_playing) || !system_active => Source::Vlc,
        _ => Source::System,
    };
    match pinned {
        Some(Source::Vlc) if vlc_playing.is_some() => (Source::Vlc, pinned),
        Some(Source::System) if system_active => (Source::System, pinned),
        _ => (auto, None),
    }
}

/// Should the overlay window ignore the mouse right now? Normally only away from the pill
/// (clicks go to the apps below); in click-through mode everywhere, except while a text panel
/// (VLC / library setup) is open and needs the mouse and keyboard.
pub fn ignore_mouse(click_through: bool, panel_open: bool, over_pill: bool) -> bool {
    (click_through && !panel_open) || !over_pill
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_except_position_ignores_only_position() {
        let a = MediaState {
            title: "t".into(),
            art: Some("data:image/png;base64,AA==".into()),
            position_ms: 1_000,
            ..Default::default()
        };
        let mut b = a.clone();
        b.position_ms = 99_000;
        assert!(a.same_except_position(&b));
        b.playing = true;
        assert!(!a.same_except_position(&b));
        b.playing = false;
        b.art = None;
        assert!(!a.same_except_position(&b));
    }

    fn brief(app: &str, title: &str, playing: bool) -> Brief {
        Brief {
            app: app.into(),
            title: title.into(),
            artist: "a".into(),
            playing,
        }
    }

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_asked_for_session_wins_then_windows_choice_then_the_first() {
        let apps = strings(&["spotify", "chrome", "edge"]);
        let keys = session_keys(&apps);
        assert_eq!(choose_session(&keys, &apps, Some("chrome"), None), Some(1));
        assert_eq!(
            choose_session(&keys, &apps, Some("chrome"), Some("edge#0")),
            Some(2)
        );
        assert_eq!(
            choose_session(&keys, &apps, Some("chrome"), Some("gone#0")),
            Some(1),
            "a vanished pick falls back"
        );
        assert_eq!(choose_session(&keys, &apps, None, None), Some(0));
        assert_eq!(choose_session(&keys, &apps, Some("unknown"), None), Some(0));
        assert_eq!(choose_session(&[], &[], Some("chrome"), None), None);
    }

    #[test]
    fn two_tabs_of_one_browser_get_their_own_keys_and_can_be_picked() {
        let apps = strings(&["chrome.exe", "Spotify.exe", "chrome.exe", "chrome.exe"]);
        let keys = session_keys(&apps);
        assert_eq!(
            keys,
            strings(&[
                "chrome.exe#0",
                "Spotify.exe#0",
                "chrome.exe#1",
                "chrome.exe#2"
            ])
        );
        assert_eq!(
            choose_session(&keys, &apps, Some("chrome.exe"), Some("chrome.exe#2")),
            Some(3)
        );
        assert_eq!(
            choose_session(&keys, &apps, Some("chrome.exe"), Some("chrome.exe#1")),
            Some(2)
        );
        // Windows' own choice only knows the app, so it resolves to that app's first session.
        assert_eq!(
            choose_session(&keys, &apps, Some("chrome.exe"), None),
            Some(0)
        );
    }

    #[test]
    fn only_other_playing_titled_unique_sessions_get_an_island() {
        let all = vec![
            brief("spotify", "Song", true),
            brief("chrome", "Video", true),
            brief("chrome", "Video", true),
            brief("edge", "Paused", false),
            brief("vlc", "", true),
            brief("firefox", "Radio", true),
        ];
        assert_eq!(
            extra_indices(&all, Some(("spotify", "Song", "a"))),
            vec![1, 5]
        );
        assert_eq!(extra_indices(&all, None), vec![0, 1, 5]);
        assert!(extra_indices(&[], None).is_empty());
    }

    #[test]
    fn at_most_three_extra_islands() {
        let all: Vec<Brief> = (0..8)
            .map(|i| brief(&format!("app{i}"), "t", true))
            .collect();
        assert_eq!(extra_indices(&all, None).len(), MAX_OTHERS);
    }

    #[test]
    fn a_change_in_the_others_counts_as_a_change() {
        let a = MediaState::default();
        let mut b = a.clone();
        b.others.push(Other {
            kind: "vlc".into(),
            app: "VLC".into(),
            title: "t".into(),
            artist: "".into(),
            art: None,
            key: "VLC#0".into(),
        });
        assert!(!a.same_except_position(&b));
    }

    #[test]
    fn track_key_ignores_playback_but_not_the_song() {
        let mut a = MediaState {
            active: true,
            title: "t".into(),
            app: "VLC".into(),
            duration_ms: 214_900,
            ..Default::default()
        };
        let k = a.compute_track_key();
        a.playing = true;
        a.position_ms = 5_000;
        assert_eq!(a.compute_track_key(), k);
        a.title = "u".into();
        assert_ne!(a.compute_track_key(), k);
        a.active = false;
        assert!(a.compute_track_key().is_empty());
    }

    #[test]
    fn automatic_rule_matches_the_old_behaviour() {
        use Source::*;
        // system wins ties
        assert_eq!(choose_source(true, true, Some(true), None), (System, None));
        assert_eq!(
            choose_source(true, false, Some(false), None),
            (System, None)
        );
        // VLC takes over when it plays and the system doesn't
        assert_eq!(choose_source(true, false, Some(true), None), (Vlc, None));
        // ... or when the system has nothing
        assert_eq!(choose_source(false, false, Some(false), None), (Vlc, None));
        // no VLC at all
        assert_eq!(choose_source(true, true, None, None), (System, None));
        assert_eq!(choose_source(false, false, None, None), (System, None));
    }

    #[test]
    fn a_manual_choice_sticks_until_that_player_goes_away() {
        use Source::*;
        // both playing: the system would win, the pin keeps VLC
        assert_eq!(
            choose_source(true, true, Some(true), Some(Vlc)),
            (Vlc, Some(Vlc))
        );
        // paused system pinned although VLC plays
        assert_eq!(
            choose_source(true, false, Some(true), Some(System)),
            (System, Some(System))
        );
        // pinned VLC quits: automatic rule again, pin dropped
        assert_eq!(choose_source(true, true, None, Some(Vlc)), (System, None));
        // pinned system session closes: VLC shows, pin dropped
        assert_eq!(
            choose_source(false, false, Some(true), Some(System)),
            (Vlc, None)
        );
    }

    #[test]
    fn other_flips() {
        assert_eq!(Source::System.other(), Source::Vlc);
        assert_eq!(Source::Vlc.other(), Source::System);
    }

    #[test]
    fn mouse_is_ignored_off_the_pill_and_everywhere_in_click_through() {
        assert!(ignore_mouse(false, false, false));
        assert!(
            !ignore_mouse(false, false, true),
            "normal mode: the pill takes clicks"
        );
        assert!(
            ignore_mouse(true, false, true),
            "click-through: even over the pill"
        );
        assert!(ignore_mouse(true, false, false));
        assert!(
            !ignore_mouse(true, true, true),
            "an open setup panel takes the mouse"
        );
        assert!(ignore_mouse(true, true, false));
    }

    #[test]
    fn the_speed_button_steps_up_and_wraps() {
        assert_eq!(next_speed(1.0), 1.25);
        assert_eq!(next_speed(0.0), 1.25);
        assert_eq!(next_speed(0.5), 0.75);
        assert_eq!(next_speed(1.2), 1.25);
        assert_eq!(next_speed(1.2499), 1.5, "close enough to 1.25 counts as 1.25");
        assert_eq!(next_speed(2.0), 1.0, "past the fastest goes back to normal");
        assert_eq!(next_speed(3.0), 1.0);
        assert_eq!(next_speed(1.1), 1.25);
    }

    #[test]
    fn the_slower_button_steps_down_and_wraps() {
        assert_eq!(prev_speed(1.0), 0.75);
        assert_eq!(prev_speed(0.0), 0.75);
        assert_eq!(prev_speed(2.0), 1.5);
        assert_eq!(prev_speed(1.25), 1.0);
        assert_eq!(prev_speed(1.2499), 1.0, "close enough to 1.25 counts as 1.25");
        assert_eq!(prev_speed(0.75), 0.5);
        assert_eq!(prev_speed(0.5), 1.0, "below the slowest goes back to normal");
        assert_eq!(prev_speed(0.3), 1.0);
        assert_eq!(prev_speed(1.1), 1.0);
    }

    #[test]
    fn player_names_are_short_for_messages() {
        assert_eq!(player_name("Chrome.5WE5HL6CLOBETOPE53DF5KG3V4"), "Chrome");
        assert_eq!(player_name("Spotify.exe"), "Spotify");
        assert_eq!(player_name("VLC"), "VLC");
        assert_eq!(player_name("Microsoft.Media!App"), "App");
        assert_eq!(player_name(""), "This player");
    }
}
