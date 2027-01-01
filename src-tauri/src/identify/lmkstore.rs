//! The landmark library on disk (Update 37): one small binary file per song in
//! `%APPDATA%\lemma\landmarks\`, named after a hash of the song's path. A file holds the song's
//! path, size, title, artist and its `(hash, frame)` list. A clip is compared with one file at a
//! time, so memory stays small however many songs there are.
//!
//! The same song can be stored more than once (one file reached through two path spellings, or
//! two copies of it). Matching treats those as one song (Update 46), and learning looks for every
//! spelling of a path before it stores another.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::identify::landmark::{Best, ClipIndex, MIN_VOTES};
use crate::lyrics::fit::norm;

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

/// One spelling for every way of writing the same file. Windows paths (a drive letter or a
/// network share) ignore case and take either slash; other paths are case-sensitive.
pub fn path_key(path: &str) -> String {
    let b = path.as_bytes();
    let windows =
        (b.len() > 1 && b[1] == b':') || path.starts_with("\\\\") || path.starts_with("//");
    if windows {
        path.replace('\\', "/").to_lowercase()
    } else {
        path.to_string()
    }
}

/// What is already stored, by `path_key`: the `.lmk` file and the song size it holds.
#[derive(Default)]
pub struct Known(HashMap<String, Vec<(PathBuf, u64)>>);

/// The path and size at the start of a stored file.
fn stored(file: &Path) -> Option<(String, u64)> {
    let mut head = Vec::new();
    fs::File::open(file)
        .ok()?
        .take(4200)
        .read_to_end(&mut head)
        .ok()?;
    let mut c = Cursor(&head);
    if c.take(4)? != MAGIC {
        return None;
    }
    Some((c.str()?, c.u64()?))
}

impl Known {
    pub fn load(dir: &Path) -> Self {
        let mut known = Self::default();
        let Ok(rd) = fs::read_dir(dir) else {
            return known;
        };
        for file in rd.filter_map(Result::ok).map(|e| e.path()) {
            if file.extension().is_none_or(|x| x != "lmk") {
                continue;
            }
            if let Some((path, size)) = stored(&file) {
                known
                    .0
                    .entry(path_key(&path))
                    .or_default()
                    .push((file, size));
            }
        }
        known
    }

    /// Is this song stored (under any spelling) with the same file size?
    pub fn is_current(&self, song_path: &str, size: u64) -> bool {
        self.0
            .get(&path_key(song_path))
            .is_some_and(|v| v.iter().any(|(_, s)| *s == size))
    }

    /// Is this song stored at all, whatever its size?
    pub fn has(&self, song_path: &str) -> bool {
        self.0.contains_key(&path_key(song_path))
    }
}

/// Save a song's landmarks (written to a temporary name, then renamed). A changed file replaces
/// its old entry, even one stored under another spelling of the path.
pub fn save(
    dir: &Path,
    known: &mut Known,
    song: &Song,
    hashes: &[(u32, u32)],
) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let entries = known.0.entry(path_key(&song.path)).or_default();
    let target = entries
        .first()
        .map_or_else(|| file_for(dir, &song.path), |(file, _)| file.clone());
    let tmp = target.with_extension("part");
    fs::write(&tmp, encode(song, hashes)).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    entries.retain(|(file, _)| *file != target);
    entries.insert(0, (target, song.size));
    Ok(())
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

/// Compare a clip with every stored song. Returns the song and the votes.
#[cfg(test)]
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

/// A number for a song's whole landmark list: equal for two stored copies of the same sound.
fn sound_of(entries: &[(u32, u32)]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &(a, t) in entries {
        for b in a.to_le_bytes().into_iter().chain(t.to_le_bytes()) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h
}

/// Two stored entries are one song: the same sound, or the same title with artists that do not
/// disagree (another encoding of the song, for example a saved download).
fn same_song(a: &(Song, u64), b: &(Song, u64)) -> bool {
    if a.1 == b.1 {
        return true;
    }
    let (ta, tb) = (norm(&a.0.title), norm(&b.0.title));
    let (aa, ab) = (norm(&a.0.artist), norm(&b.0.artist));
    !ta.is_empty() && ta == tb && (aa == ab || aa.is_empty() || ab.is_empty())
}

/// The leader, or a copy of it that knows the artist. A copy only lends its name when it is the
/// same sound or matched the clip well enough itself.
fn named(songs: &[(Song, u64)], ranked: &[Best], leader: u32) -> Option<Song> {
    let first = songs.get(leader as usize)?;
    if !first.0.artist.is_empty() {
        return Some(first.0.clone());
    }
    let with_artist = ranked.iter().find_map(|r| {
        let other = songs.get(r.track as usize)?;
        let close = other.1 == first.1 || r.votes >= MIN_VOTES;
        (close && !other.0.artist.is_empty() && same_song(first, other)).then_some(other)
    });
    Some(with_artist.unwrap_or(first).0.clone())
}

/// Like `find`, plus the closest song even when it was not accepted.
pub fn find_detail(dir: &Path, clip: &[(u32, u32)]) -> (Option<(Song, Best)>, Option<Closest>) {
    let mut index = ClipIndex::new(clip);
    let mut songs: Vec<(Song, u64)> = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return (None, None);
    };
    let mut files: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    files.sort();
    for file in files {
        if file.extension().is_none_or(|x| x != "lmk") {
            continue;
        }
        let Ok(bytes) = fs::read(&file) else {
            continue;
        };
        let Some((song, entries)) = decode(&bytes) else {
            continue;
        };
        let sound = sound_of(&entries);
        index.vote(songs.len() as u32, entries.into_iter());
        songs.push((song, sound));
    }
    let same = |a: u32, b: u32| same_song(&songs[a as usize], &songs[b as usize]);
    let ranked = index.ranked();
    let closest = index.top_by(same).and_then(|(b, second)| {
        named(&songs, &ranked, b.track).map(|s| Closest {
            title: s.title,
            artist: s.artist,
            votes: b.votes,
            runner_up: second,
        })
    });
    let found = index
        .best_by(same)
        .and_then(|b| named(&songs, &ranked, b.track).map(|s| (s, b)));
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
            save(&dir, &mut Known::load(&dir), &meta(&path, name), &h).unwrap();
            clips.push(pcm);
        }
        assert_eq!(count(&dir), 3);
        let known = Known::load(&dir);
        assert!(known.is_current("/m/Two.mp3", 1234));
        assert!(!known.is_current("/m/Two.mp3", 999), "size changed");
        assert!(!known.is_current("/m/Four.mp3", 1234));

        let start = 25 * 44_100 * 2;
        let clip = &clips[1][start..start + 10 * 44_100 * 2];
        let (song, best) = find(&dir, &hashes(&to_mono_8k(clip, 2, 44_100))).expect("match");
        assert_eq!(song.title, "Two");
        assert!(best.votes >= 8);

        let other = song_none();
        assert!(find(&dir, &other).is_none());
    }

    /// Store entries directly, the way older versions could: one file per path spelling.
    fn put(dir: &Path, path: &str, title: &str, artist: &str, h: &[(u32, u32)]) {
        let s = Song {
            artist: artist.into(),
            ..meta(path, title)
        };
        save(dir, &mut Known::default(), &s, h).unwrap();
    }

    fn prints(pcm: &[f32]) -> Vec<(u32, u32)> {
        hashes(&to_mono_8k(pcm, 2, 44_100))
    }

    #[test]
    fn a_song_stored_twice_is_still_found_with_its_artist() {
        let dir = tmp("twice");
        let pcm = song(41, 60, 44_100);
        let h = prints(&pcm);
        put(&dir, "E:\\Music\\a.mp3", "Tune", "", &h);
        put(&dir, "E:/Music/a.mp3", "Tune", "Band", &h);
        put(&dir, "e:/music/A.mp3", "a", "", &h);
        put(
            &dir,
            "/m/other.mp3",
            "Other",
            "Band",
            &prints(&song(42, 60, 44_100)),
        );
        assert_eq!(count(&dir), 4);

        let clip = prints(&pcm[20 * 44_100 * 2..30 * 44_100 * 2]);
        let (hit, closest) = find_detail(&dir, &clip);
        let (s, best) = hit.expect("copies must not cancel each other out");
        assert_eq!((s.title.as_str(), s.artist.as_str()), ("Tune", "Band"));
        assert!(closest.expect("closest").runner_up < best.votes);
    }

    #[test]
    fn another_encoding_of_the_song_is_not_a_competitor() {
        let dir = tmp("encoding");
        let pcm = song(43, 60, 44_100);
        let h = prints(&pcm);
        // Nearly the same landmarks, but not byte for byte.
        let most: Vec<(u32, u32)> = h.iter().copied().skip(3).collect();
        put(&dir, "/m/tune.mp3", "Tune", "Band", &h);
        put(&dir, "/m/Downloaded/Band - Tune.m4a", "tune", "BAND", &most);
        let clip = prints(&pcm[20 * 44_100 * 2..30 * 44_100 * 2]);
        assert_eq!(
            find(&dir, &clip).expect("match").0.title.to_lowercase(),
            "tune"
        );
    }

    #[test]
    fn two_different_names_with_near_equal_votes_stay_ambiguous() {
        let dir = tmp("ambiguous");
        let pcm = song(44, 60, 44_100);
        let h = prints(&pcm);
        let most: Vec<(u32, u32)> = h.iter().copied().skip(3).collect();
        put(&dir, "/m/a.mp3", "Tune", "Band", &h);
        put(&dir, "/m/b.mp3", "Tune (Live)", "Band", &most);
        let clip = prints(&pcm[20 * 44_100 * 2..30 * 44_100 * 2]);
        assert!(find(&dir, &clip).is_none());
    }

    #[test]
    fn every_spelling_of_a_windows_path_is_one_file() {
        assert_eq!(path_key("E:\\Music\\A.mp3"), path_key("e:/music/a.MP3"));
        assert_eq!(path_key("\\\\Nas\\m\\a.mp3"), path_key("//nas/M/a.mp3"));
        assert_ne!(
            path_key("/m/A.mp3"),
            path_key("/m/a.mp3"),
            "Linux keeps case"
        );

        let dir = tmp("spelling");
        let mut known = Known::load(&dir);
        let h = vec![(1, 2)];
        save(&dir, &mut known, &meta("E:\\Music\\a.mp3", "a"), &h).unwrap();
        let mut known = Known::load(&dir);
        assert!(known.has("e:/music/A.mp3"));
        assert!(known.is_current("E:/Music/a.mp3", 1234));
        // The file changed and is learned again under another spelling: still one entry.
        let changed = Song {
            size: 99,
            ..meta("E:/Music/a.mp3", "a")
        };
        save(&dir, &mut known, &changed, &h).unwrap();
        assert_eq!(count(&dir), 1);
        assert!(Known::load(&dir).is_current("e:\\music\\a.mp3", 99));
    }

    fn song_none() -> Vec<(u32, u32)> {
        let pcm = song(99, 15, 44_100);
        hashes(&to_mono_8k(&pcm, 2, 44_100))
    }
}
