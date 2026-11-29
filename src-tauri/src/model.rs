use std::path::PathBuf;

use serde::Serialize;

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
            file,
        } = self;
        *active == other.active
            && *track_key == other.track_key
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

/// Playback commands sent from the UI to the media thread.
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Toggle,
    Next,
    Prev,
    Seek(u64),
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
}
