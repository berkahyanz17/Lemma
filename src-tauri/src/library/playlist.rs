//! VLC playlist maker (Update 43): the songs of a folder, in order, into VLC's playlist.
//! Pure (a folder scan and VLC's web-interface requests), so it is tested against a mock VLC.

use std::fs;
use std::path::{Path, PathBuf};

use crate::media::vlc::{self, Config};

/// File types VLC plays that Lemma treats as songs.
pub const AUDIO: [&str; 12] = [
    "mp3", "m4a", "flac", "ogg", "oga", "opus", "wav", "aac", "wma", "aif", "aiff", "mka",
];

/// A folder deeper than this is not followed (symlink loops, odd trees).
const MAX_DEPTH: usize = 6;

fn is_song(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO.contains(&e.to_ascii_lowercase().as_str()))
}

/// "Track 2" before "Track 10": digits compare as numbers, the rest as lower-case text.
fn natural(name: &str) -> Vec<(bool, u64, String)> {
    let mut out = Vec::new();
    let mut chars = name.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            let mut n = 0u64;
            while let Some(d) = chars.peek().and_then(|c| c.to_digit(10)) {
                n = n.saturating_mul(10).saturating_add(u64::from(d));
                chars.next();
            }
            out.push((true, n, String::new()));
        } else {
            let mut t = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_ascii_digit() {
                    break;
                }
                t.extend(c.to_lowercase());
                chars.next();
            }
            out.push((false, 0, t));
        }
    }
    out
}

/// Every song under `dir` (subfolders too), album folders and track numbers in natural order,
/// at most `max` of them.
pub fn scan(dir: &Path, max: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    walk(dir, 0, &mut found);
    found.sort_by_key(|p| natural(&p.to_string_lossy()));
    found.truncate(max);
    found
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.filter_map(Result::ok) {
        let path = entry.path();
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            walk(&path, depth + 1, out);
        } else if kind.is_file() && is_song(&path) {
            out.push(path);
        }
    }
}

fn encode(text: &str, keep: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        let c = b as char;
        if c.is_ascii_alphanumeric() || "-._~".contains(c) || keep.contains(c) {
            out.push(c);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The web-interface request that adds (or plays) one file. VLC reads the `input` value once from
/// the query and then treats it as a `file:///` address, so the path is encoded twice.
pub fn request(file: &Path, play: bool) -> String {
    let p = file.to_string_lossy().replace('\\', "/");
    let uri = if p.as_bytes().get(1) == Some(&b':') {
        format!("file:///{}", encode(&p, "/:"))
    } else {
        format!("file://{}", encode(&p, "/"))
    };
    let command = if play { "in_play" } else { "in_enqueue" };
    format!(
        "/requests/status.json?command={command}&input={}",
        encode(&uri, "/:")
    )
}

/// What came of adding a folder.
#[derive(Debug, PartialEq, Eq)]
pub struct Added {
    pub added: usize,
    pub failed: usize,
    /// VLC stopped answering, so the rest was not tried.
    pub gave_up: bool,
}

/// Add the songs to VLC's playlist. The first one is played right away when `start` is true
/// (nothing was playing), the rest are queued. Three failures in a row mean VLC is gone: stop.
pub fn add(cfg: &Config, songs: &[PathBuf], start: bool) -> Added {
    let mut r = Added {
        added: 0,
        failed: 0,
        gave_up: false,
    };
    let mut streak = 0;
    for (i, song) in songs.iter().enumerate() {
        if vlc::command(cfg, &request(song, start && i == 0)) {
            r.added += 1;
            streak = 0;
        } else {
            r.failed += 1;
            streak += 1;
            if streak >= 3 {
                r.gave_up = true;
                break;
            }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lemma-playlist-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn touch(d: &Path, rel: &str) {
        let p = d.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"x").unwrap();
    }

    #[test]
    fn songs_are_found_in_subfolders_and_sorted_naturally() {
        let d = scratch("scan");
        for f in [
            "Album/Track 10.mp3",
            "Album/Track 2.MP3",
            "Album/Track 1.flac",
            "Album/cover.jpg",
            "Album/notes.txt",
            "B Side/x.m4a",
            ".hidden/secret.mp3",
            "loose.ogg",
        ] {
            touch(&d, f);
        }
        let got: Vec<String> = scan(&d, 100)
            .iter()
            .map(|p| p.strip_prefix(&d).unwrap().to_string_lossy().replace('\\', "/"))
            .collect();
        assert_eq!(
            got,
            ["Album/Track 1.flac", "Album/Track 2.MP3", "Album/Track 10.mp3", "B Side/x.m4a", "loose.ogg"]
        );
        assert_eq!(scan(&d, 2).len(), 2, "the cap cuts the list");
        assert!(scan(&d.join("missing"), 10).is_empty());
    }

    #[test]
    fn a_file_becomes_an_encoded_vlc_request() {
        assert_eq!(
            request(Path::new(r"C:\Music\My Song #1.mp3"), false),
            "/requests/status.json?command=in_enqueue&input=file:///C:/Music/My%2520Song%2520%25231.mp3"
        );
        assert_eq!(
            request(Path::new("/home/me/a b.mp3"), true),
            "/requests/status.json?command=in_play&input=file:///home/me/a%2520b.mp3"
        );
        assert!(request(Path::new("/m/é.mp3"), false).ends_with("%25C3%25A9.mp3"));
    }

    /// A VLC that answers 200 to the first `ok` requests and 500 afterwards.
    fn vlc(ok: usize) -> (Config, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = log.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut s = stream.unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let first = text.lines().next().unwrap_or("").to_string();
                let mut l = seen.lock().unwrap();
                l.push(first);
                let status = if l.len() <= ok { 200 } else { 500 };
                drop(l);
                let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}");
            }
        });
        (Config { port, password: "pw".into() }, log)
    }

    #[test]
    fn the_first_song_plays_when_nothing_was_playing_and_the_rest_queue() {
        let (cfg, log) = vlc(99);
        let songs: Vec<PathBuf> = ["/m/a.mp3", "/m/b.mp3", "/m/c.mp3"].iter().map(PathBuf::from).collect();
        let r = add(&cfg, &songs, true);
        assert_eq!(r, Added { added: 3, failed: 0, gave_up: false });
        let lines = log.lock().unwrap().clone();
        assert!(lines[0].contains("in_play") && lines[0].contains("a.mp3"), "{lines:?}");
        assert!(lines[1].contains("in_enqueue") && lines[2].contains("in_enqueue"), "{lines:?}");
        let (cfg2, log2) = vlc(99);
        add(&cfg2, &songs, false);
        assert!(log2.lock().unwrap().iter().all(|l| l.contains("in_enqueue")));
    }

    #[test]
    fn it_gives_up_after_three_failures_in_a_row() {
        let (cfg, log) = vlc(1);
        let songs: Vec<PathBuf> = (0..10).map(|i| PathBuf::from(format!("/m/{i}.mp3"))).collect();
        let r = add(&cfg, &songs, false);
        assert_eq!(r, Added { added: 1, failed: 3, gave_up: true });
        assert_eq!(log.lock().unwrap().len(), 4);
    }
}
