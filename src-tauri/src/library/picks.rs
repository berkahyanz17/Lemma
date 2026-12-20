//! Songs the user picked by hand in "Fix this song". Pure (files only), so it is unit-tested.
//!
//! A pick says "this track is really *that* song". It is stored in `<root>\Lemmabase\picks.json`
//! (or `%APPDATA%\lemma\picks.json` when there is no library folder) and beats the automatic
//! guess for that track in both the lyrics and the cover lookup, also after a restart.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::lyrics::fit::norm;

const FILE_NAME: &str = "picks.json";

/// The song the user chose.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pick {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_s: u64,
}

/// What identifies a track across runs: its file when the player gives one (VLC; the tags of a
/// bad rip are what is wrong, so they make a poor key), else its title and artist.
pub fn key_for(file: Option<&Path>, title: &str, artist: &str) -> String {
    match file {
        Some(f) => format!("file:{}", norm(&f.to_string_lossy())),
        None => format!("song:{}|{}", norm(title), norm(artist)),
    }
}

/// Where the picks live: the library when there is one and it is reachable, else Lemma's own folder.
pub fn path(root: Option<&Path>, app_dir: Option<&Path>) -> Option<PathBuf> {
    match root {
        Some(r) if r.is_dir() => Some(r.join(crate::library::DIR_NAME).join(FILE_NAME)),
        _ => app_dir.map(|d| d.join(FILE_NAME)),
    }
}

fn read_all(path: &Path) -> Result<BTreeMap<String, Pick>, String> {
    match fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(BTreeMap::new()),
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| format!("{} is damaged ({e}); left untouched", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(format!("can't read {}: {e}", path.display())),
    }
}

/// The pick for a track, if there is one. A missing or unreadable file means "no pick".
pub fn get(path: &Path, key: &str) -> Option<Pick> {
    read_all(path)
        .ok()?
        .remove(key)
        .filter(|p| !p.title.trim().is_empty())
}

/// Save a pick, or with `None` forget it (back to automatic matching). The file is replaced
/// atomically; a damaged file is refused rather than overwritten.
pub fn set(path: &Path, key: &str, pick: Option<&Pick>) -> Result<(), String> {
    let mut all = read_all(path)?;
    match pick {
        Some(p) => {
            all.insert(key.to_string(), p.clone());
        }
        None => {
            all.remove(key);
        }
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text).map_err(|e| format!("can't write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("can't save {}: {e}", path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lemma-picks-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn pick(title: &str) -> Pick {
        Pick {
            title: title.into(),
            artist: "Band".into(),
            album: "LP".into(),
            duration_s: 200,
        }
    }

    #[test]
    fn a_file_is_the_key_when_there_is_one_and_tags_are_not() {
        let a = key_for(Some(Path::new("E:\\Music\\My Song.mp3")), "x", "y");
        let b = key_for(Some(Path::new("e:/music/my song.MP3")), "other", "tags");
        assert_eq!(a, b, "same file, whatever the tags and the slashes say");
        assert_ne!(
            a,
            key_for(Some(Path::new("E:\\Music\\Other.mp3")), "x", "y")
        );
        assert_eq!(
            key_for(None, "Halo", "Beyoncé"),
            key_for(None, " halo ", "BEYONCÉ")
        );
        assert_ne!(key_for(None, "Halo", "A"), key_for(None, "Halo", "B"));
    }

    #[test]
    fn picks_are_kept_between_runs_and_can_be_forgotten() {
        let d = scratch("roundtrip");
        let file = d.join("Lemmabase").join("picks.json");
        assert_eq!(get(&file, "k"), None, "no file, no pick");
        set(&file, "k", Some(&pick("Song"))).unwrap();
        set(&file, "other", Some(&pick("Else"))).unwrap();
        assert_eq!(get(&file, "k"), Some(pick("Song")));
        set(&file, "k", Some(&pick("Changed"))).unwrap();
        assert_eq!(get(&file, "k").unwrap().title, "Changed");
        set(&file, "k", None).unwrap();
        assert_eq!(get(&file, "k"), None);
        assert_eq!(get(&file, "other"), Some(pick("Else")), "the others stay");
        assert!(!file.with_extension("json.tmp").exists());
    }

    #[test]
    fn a_damaged_file_is_never_overwritten() {
        let d = scratch("damaged");
        let file = d.join("picks.json");
        fs::write(&file, "{ not json").unwrap();
        assert_eq!(get(&file, "k"), None);
        assert!(set(&file, "k", Some(&pick("Song")))
            .unwrap_err()
            .contains("damaged"));
        assert_eq!(fs::read_to_string(&file).unwrap(), "{ not json");
    }

    #[test]
    fn a_pick_without_a_title_is_ignored() {
        let d = scratch("empty");
        let file = d.join("picks.json");
        fs::write(&file, r#"{"k": {"artist": "Band"}}"#).unwrap();
        assert_eq!(get(&file, "k"), None);
    }

    #[test]
    fn the_library_is_preferred_and_an_unplugged_one_falls_back() {
        let d = scratch("where");
        let app = d.join("app");
        assert_eq!(
            path(Some(&d), Some(&app)),
            Some(d.join("Lemmabase").join("picks.json"))
        );
        assert_eq!(
            path(Some(&d.join("gone")), Some(&app)),
            Some(app.join("picks.json"))
        );
        assert_eq!(path(None, Some(&app)), Some(app.join("picks.json")));
        assert_eq!(path(None, None), None);
    }
}
