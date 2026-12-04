//! Which playing items are songs from a streaming service worth saving. Pure.

const BROWSERS: [&str; 7] = ["chrome", "msedge", "edge", "firefox", "brave", "opera", "vivaldi"];

/// Shortest and longest item treated as a song (seconds). Podcasts and hour-long mixes are skipped.
pub const MIN_SECS: u64 = 30;
pub const MAX_SECS: u64 = 15 * 60;

/// A browser, or a web app a browser installed (those get an opaque all-caps id such as
/// "5WE5HL6CLOBETOPE53DF5KG3V4" as their media-session id).
fn is_web(app: &str) -> bool {
    let id = app.to_lowercase();
    BROWSERS.iter().any(|b| id.contains(b))
        || (app.len() >= 16 && app.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
}

/// Is this a Spotify or YouTube Music song? `app` is the media session's AppUserModelId.
///
/// - Spotify (desktop or Store app): any item with a title and an artist, except ads.
/// - Browsers: only when the page reports an album (YouTube Music does, plain YouTube does not)
///   or the artist is a YouTube "Artist - Topic" channel. This is a heuristic.
pub fn downloadable(app: &str, title: &str, artist: &str, album: &str, duration_s: u64) -> bool {
    if title.trim().is_empty() || artist.trim().is_empty() || !(MIN_SECS..=MAX_SECS).contains(&duration_s) {
        return false;
    }
    let id = app.to_lowercase();
    if id.contains("spotify") {
        let t = title.trim().to_lowercase();
        return t != "advertisement" && t != "spotify" && artist.trim().to_lowercase() != "spotify";
    }
    if is_web(app) {
        return !album.trim().is_empty() || artist.trim().ends_with(" - Topic");
    }
    false
}

/// Longest video we look subtitles up for (seconds); shorter than this and longer than a minute.
const SUBS_MIN_SECS: u64 = 60;
const SUBS_MAX_SECS: u64 = 4 * 3600;

/// A video in a browser (YouTube and the like) that is not a streamed song: worth looking up subtitles for.
pub fn subtitle_candidate(app: &str, title: &str, artist: &str, album: &str, duration_s: u64) -> bool {
    is_web(app)
        && !title.trim().is_empty()
        && (SUBS_MIN_SECS..=SUBS_MAX_SECS).contains(&duration_s)
        && !downloadable(app, title, artist, album, duration_s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotify_songs_yes_ads_and_podcasts_no() {
        assert!(downloadable("Spotify.exe", "Song", "Artist", "", 200));
        assert!(downloadable("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Song", "Artist", "Album", 200));
        assert!(!downloadable("Spotify.exe", "Advertisement", "Spotify", "", 30));
        assert!(!downloadable("Spotify.exe", "Episode", "Show", "", 3600));
        assert!(!downloadable("Spotify.exe", "Song", "", "", 200));
    }

    #[test]
    fn browsers_need_music_signs() {
        assert!(downloadable("chrome.exe", "Song", "Artist", "Album", 200));
        assert!(downloadable("msedge.exe", "Song", "Artist - Topic", "", 200));
        assert!(!downloadable("chrome.exe", "Funny video", "Some Channel", "", 200));
        assert!(!downloadable("VLC", "Song", "Artist", "Album", 200));
    }

    #[test]
    fn web_apps_with_opaque_ids_count_as_browsers() {
        let id = "5WE5HL6CLOBETOPE53DF5KG3V4";
        assert!(downloadable(id, "Song", "Artist", "Album", 200));
        assert!(subtitle_candidate(id, "Lecture", "Channel", "", 1800));
        assert!(!downloadable("VLC", "Song", "Artist", "Album", 200));
    }

    #[test]
    fn videos_are_subtitle_candidates_music_is_not() {
        assert!(subtitle_candidate("chrome.exe", "Lecture", "Channel", "", 1800));
        assert!(subtitle_candidate("msedge.exe", "Lecture", "", "", 90));
        assert!(!subtitle_candidate("chrome.exe", "Song", "Artist", "Album", 200), "music, handled elsewhere");
        assert!(!subtitle_candidate("chrome.exe", "Short", "C", "", 20));
        assert!(!subtitle_candidate("chrome.exe", "Stream", "C", "", 20 * 3600));
        assert!(!subtitle_candidate("VLC", "Movie", "", "", 3000));
        assert!(!subtitle_candidate("Spotify.exe", "Episode", "Show", "", 3000));
    }
}
