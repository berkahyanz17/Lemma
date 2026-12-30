//! The landmark library on disk (Update 37): one small binary file per song in
//! `%APPDATA%\lemma\landmarks\`, named after a hash of the song's path. A file holds the song's
//! path, size, title, artist and its `(hash, frame)` list. A clip is compared with one file at a
//! time, so memory stays small however many songs there are.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::identify::landmark::{Best, ClipIndex};

const MAGIC: &[u8; 4] = b"LMK1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Song {
    pub path: String,
    pub size: u64,
    pub title: String,
    pub artist: String,
}

fn fnv(text: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn file_for(dir: &Path, song_path: &str) -> PathBuf {
    dir.join(format!("{:016x}.lmk", fnv(song_path)))
}

fn put_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn encode(song: &Song, hashes: &[(u32, u32)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + hashes.len() * 8);
    out.extend_from_slice(MAGIC);
    put_str(&mut out, &song.path);
    out.extend_from_slice(&song.size.to_le_bytes());
    put_str(&mut out, &song.title);
    put_str(&mut out, &song.artist);
    out.extend_from_slice(&(hashes.len() as u32).to_le_bytes());
    for (h, t) in hashes {
        out.extend_from_slice(&h.to_le_bytes());
        out.extend_from_slice(&t.to_le_bytes());
    }
    out
}

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.0.len() < n {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn str(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        if n > 4096 {
            return None;
        }
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
}

/// The header of a file's bytes, and the cursor positioned at the first entry with its count.
fn header(bytes: &[u8]) -> Option<(Song, u32, &[u8])> {
    let mut c = Cursor(bytes);
    if c.take(4)? != MAGIC {
        return None;
    }
    let song = Song {
        path: c.str()?,
        size: c.u64()?,
        title: c.str()?,
        artist: c.str()?,
    };
    let n = c.u32()?;
    Some((song, n, c.0))
}

/// `(song, entries)` of a whole file; None when it is damaged or cut short.
pub fn decode(bytes: &[u8]) -> Option<(Song, Vec<(u32, u32)>)> {
    let (song, n, rest) = header(bytes)?;
    if rest.len() != n as usize * 8 {
        return None;
    }
    let entries = rest
        .chunks_exact(8)
        .map(|e| {
            (
                u32::from_le_bytes([e[0], e[1], e[2], e[3]]),
                u32::from_le_bytes([e[4], e[5], e[6], e[7]]),
            )
        })
        .collect();
    Some((song, entries))
}

/// Save a song's landmarks (written to a temporary name, then renamed).
pub fn save(dir: &Path, song: &Song, hashes: &[(u32, u32)]) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let target = file_for(dir, &song.path);
    let tmp = target.with_extension("part");
    fs::write(&tmp, encode(song, hashes)).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &target).map_err(|e| e.to_string())
}

/// Is this song already stored with the same file size?
pub fn is_current(dir: &Path, song_path: &str, size: u64) -> bool {
    let Ok(mut f) = fs::File::open(file_for(dir, song_path)) else {
        return false;
    };
    let mut head = vec![0u8; 4200];
    let n = f.read(&mut head).unwrap_or(0);
    head.truncate(n);
    let mut c = Cursor(&head);
    (|| {
        if c.take(4)? != MAGIC {
            return None;
        }
        let path = c.str()?;
        let stored = c.u64()?;
        Some(path == song_path && stored == size)
    })()
    .unwrap_or(false)
}

/// How many songs are stored.
pub fn count(dir: &Path) -> usize {
    fs::read_dir(dir)
        .map(|d| {
            d.filter_map(Result::ok)
                .filter(|e| e.path().extension().is_some_and(|x| x == "lmk"))
                .count()
        })
        .unwrap_or(0)
}

/// Is a file for this exact song path stored (whatever its size)?
pub fn has(dir: &Path, song_path: &str) -> bool {
    file_for(dir, song_path).is_file()
}

/// Compare a clip with every stored song. Returns the song and the votes.
pub fn find(dir: &Path, clip: &[(u32, u32)]) -> Option<(Song, Best)> {
    find_detail(dir, clip).0
}

/// What the closest song was, for the log when nothing was accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closest {
    pub title: String,
    pub artist: String,
    pub votes: u32,
    pub runner_up: u32,
}

/// Like `find`, plus the closest song even when it was not accepted.
pub fn find_detail(dir: &Path, clip: &[(u32, u32)]) -> (Option<(Song, Best)>, Option<Closest>) {
    let mut index = ClipIndex::new(clip);
    let mut songs: Vec<Song> = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return (None, None);
    };
    for entry in rd.filter_map(Result::ok) {
        if entry.path().extension().is_none_or(|x| x != "lmk") {
            continue;
        }
        let Ok(bytes) = fs::read(entry.path()) else {
            continue;
        };
        let Some((song, entries)) = decode(&bytes) else {
            continue;
        };
        index.vote(songs.len() as u32, entries.into_iter());
        songs.push(song);
    }
    let closest = index.top().and_then(|(b, second)| {
        songs.get(b.track as usize).map(|s| Closest {
            title: s.title.clone(),
            artist: s.artist.clone(),
            votes: b.votes,
            runner_up: second,
        })
    });
    let found = index
        .best()
        .and_then(|b| songs.get(b.track as usize).cloned().map(|s| (s, b)));
    (found, closest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identify::landmark::{hashes, tests::song, to_mono_8k};

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lemma-lmk-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    fn meta(path: &str, title: &str) -> Song {
        Song {
            path: path.into(),
            size: 1234,
            title: title.into(),
            artist: "Band".into(),
        }
    }

    #[test]
    fn a_file_round_trips_and_a_damaged_one_is_refused() {
        let s = meta("E:\\Music\\a.mp3", "Äpple");
        let h = vec![(1, 2), (3, 4), (0xffffff, 99)];
        let bytes = encode(&s, &h);
        assert_eq!(decode(&bytes), Some((s, h)));
        assert!(decode(&bytes[..bytes.len() - 3]).is_none());
        assert!(decode(b"nope").is_none());
    }

    #[test]
    fn stored_songs_are_found_by_a_clip_and_changed_files_are_redone() {
        let dir = tmp("find");
        let mut clips = Vec::new();
        for (seed, name) in [(21u64, "One"), (22, "Two"), (23, "Three")] {
            let pcm = song(seed, 60, 44_100);
            let h = hashes(&to_mono_8k(&pcm, 2, 44_100));
            let path = format!("/m/{name}.mp3");
            save(&dir, &meta(&path, name), &h).unwrap();
            clips.push(pcm);
        }
        assert_eq!(count(&dir), 3);
        assert!(is_current(&dir, "/m/Two.mp3", 1234));
        assert!(!is_current(&dir, "/m/Two.mp3", 999), "size changed");
        assert!(!is_current(&dir, "/m/Four.mp3", 1234));

        let start = 25 * 44_100 * 2;
        let clip = &clips[1][start..start + 10 * 44_100 * 2];
        let (song, best) = find(&dir, &hashes(&to_mono_8k(clip, 2, 44_100))).expect("match");
        assert_eq!(song.title, "Two");
        assert!(best.votes >= 8);

        let other = song_none();
        assert!(find(&dir, &other).is_none());
    }

    fn song_none() -> Vec<(u32, u32)> {
        let pcm = song(99, 15, 44_100);
        hashes(&to_mono_8k(&pcm, 2, 44_100))
    }
}
