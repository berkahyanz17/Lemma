//! Batch lookups: fetch lyrics or covers for everything in VLC's playlist, one track after another.
//! The loop is Tauri-free so it can be tested; `batchrun.rs` wires it to the tray.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::lyrics::lrc::Query;
use crate::media::vlc::PlaylistItem;

/// File-name extensions VLC leaves on the display name of untagged files.
const AUDIO_EXTS: &[&str] = &[
    "mp3", "flac", "m4a", "wav", "ogg", "opus", "aac", "wma", "mp4", "webm",
];

/// "Song.mp3" -> "Song"; anything else unchanged.
pub fn strip_audio_ext(name: &str) -> &str {
    let p = Path::new(name);
    match (
        p.file_stem().and_then(|s| s.to_str()),
        p.extension().and_then(|e| e.to_str()),
    ) {
        (Some(stem), Some(ext)) if AUDIO_EXTS.iter().any(|a| a.eq_ignore_ascii_case(ext)) => stem,
        _ => name,
    }
}

/// One lookup request per playlist item. Tags aren't available here, only VLC's display name
/// and the file, which the matching in `lrc::plans` is built to cope with.
pub fn queries(items: &[PlaylistItem]) -> Vec<Query> {
    items
        .iter()
        .map(|i| Query {
            key: format!("batch\u{2}{}", i.path.display()),
            title: strip_audio_ext(&i.name).to_string(),
            artist: String::new(),
            album: String::new(),
            duration_s: i.duration_s,
            file: Some(i.path.clone()),
        })
        .collect()
}

/// The `n` playlist items after the one that is playing, as lookup requests, so their lyrics and
/// covers are ready before they start. Empty when the playing file isn't in the list.
pub fn upcoming(items: &[PlaylistItem], playing: &Path, n: usize) -> Vec<Query> {
    match items.iter().position(|i| i.path == playing) {
        Some(at) => queries(&items[at + 1..items.len().min(at + 1 + n)]),
        None => Vec::new(),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub total: usize,
    pub done: usize,
    /// Lookups that ended with a result (already there, or newly downloaded).
    pub found: usize,
    pub stopped: bool,
}

/// Run `lookup` for each query (true = has a result), pausing `gap` between tracks so the
/// services aren't hammered, until done or `stop` is set. `progress(done, total, found)` is
/// called before the first track and after every one.
pub fn run(
    queries: &[Query],
    stop: &AtomicBool,
    gap: Duration,
    mut lookup: impl FnMut(&Query) -> bool,
    mut progress: impl FnMut(usize, usize, usize),
) -> Summary {
    let mut s = Summary {
        total: queries.len(),
        ..Default::default()
    };
    progress(0, s.total, 0);
    for q in queries {
        if stop.load(Ordering::Relaxed) {
            s.stopped = true;
            break;
        }
        if lookup(q) {
            s.found += 1;
        }
        s.done += 1;
        progress(s.done, s.total, s.found);
        if !gap.is_zero() && s.done < s.total {
            std::thread::sleep(gap);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn item(name: &str, dur: u64, path: &str) -> PlaylistItem {
        PlaylistItem {
            name: name.into(),
            duration_s: dur,
            path: PathBuf::from(path),
        }
    }

    #[test]
    fn builds_queries_from_the_playlist() {
        let qs = queries(&[
            item("Halo.mp3", 261, "C:/Music/Halo.mp3"),
            item("Beyoncé - Halo", 0, "C:/Music/b.m4a"),
            item("Weird.name.v2", 10, "C:/Music/Weird.name.v2.mp3"),
        ]);
        assert_eq!(qs[0].title, "Halo");
        assert_eq!(qs[0].duration_s, 261);
        assert_eq!(qs[0].file, Some(PathBuf::from("C:/Music/Halo.mp3")));
        assert_eq!(qs[1].title, "Beyoncé - Halo");
        assert_eq!(
            qs[2].title, "Weird.name.v2",
            "only real audio extensions are stripped"
        );
        assert!(qs.iter().all(|q| q.artist.is_empty()));
        assert_ne!(qs[0].key, qs[1].key);
    }

    #[test]
    fn upcoming_are_the_next_few_after_the_playing_one() {
        let items: Vec<PlaylistItem> = (0..6)
            .map(|i| item(&format!("S{i}"), 100, &format!("C:/M/{i}.mp3")))
            .collect();
        let titles = |qs: Vec<Query>| qs.into_iter().map(|q| q.title).collect::<Vec<_>>();
        assert_eq!(
            titles(upcoming(&items, Path::new("C:/M/1.mp3"), 3)),
            ["S2", "S3", "S4"]
        );
        assert_eq!(
            titles(upcoming(&items, Path::new("C:/M/4.mp3"), 3)),
            ["S5"],
            "stops at the end of the list"
        );
        assert!(upcoming(&items, Path::new("C:/M/5.mp3"), 3).is_empty());
        assert!(
            upcoming(&items, Path::new("C:/M/other.mp3"), 3).is_empty(),
            "unknown file: nothing guessed"
        );
        assert!(upcoming(&[], Path::new("C:/M/1.mp3"), 3).is_empty());
    }

    #[test]
    fn runs_everything_and_reports_progress() {
        let qs = queries(
            &(0..5)
                .map(|i| item(&format!("S{i}"), 100, &format!("C:/M/{i}.mp3")))
                .collect::<Vec<_>>(),
        );
        let stop = AtomicBool::new(false);
        let mut seen = Vec::new();
        let s = run(
            &qs,
            &stop,
            Duration::ZERO,
            |q| q.title != "S2",
            |d, t, f| seen.push((d, t, f)),
        );
        assert_eq!(
            s,
            Summary {
                total: 5,
                done: 5,
                found: 4,
                stopped: false
            }
        );
        assert_eq!(seen.first(), Some(&(0, 5, 0)));
        assert_eq!(seen.last(), Some(&(5, 5, 4)));
    }

    #[test]
    fn can_be_stopped_midway() {
        let qs = queries(
            &(0..10)
                .map(|i| item(&format!("S{i}"), 100, &format!("C:/M/{i}.mp3")))
                .collect::<Vec<_>>(),
        );
        let stop = AtomicBool::new(false);
        let mut calls = 0;
        let s = run(
            &qs,
            &stop,
            Duration::ZERO,
            |_| {
                calls += 1;
                if calls == 3 {
                    stop.store(true, Ordering::Relaxed);
                }
                true
            },
            |_, _, _| {},
        );
        assert!(s.stopped);
        assert_eq!((s.done, s.found), (3, 3));
    }

    #[test]
    fn empty_playlist_is_fine() {
        let s = run(
            &[],
            &AtomicBool::new(false),
            Duration::ZERO,
            |_| true,
            |_, _, _| {},
        );
        assert_eq!(s, Summary::default());
    }
}
