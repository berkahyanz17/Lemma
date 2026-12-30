//! Lyric timing remembered per song (Update 40). Pure (files only), so it is unit-tested.
//!
//! Pressing "earlier" or "later" moves the lyrics of the song that is playing; the amount is kept
//! here, by the same song key as the hand-picked songs (`picks::key_for`), and comes back whenever
//! that song plays again. A song with no entry starts at 0. Stored in `offsets.json` next to
//! `picks.json` (the library folder when there is one, else Lemma's own folder).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const FILE_NAME: &str = "offsets.json";

/// Where the offsets live (same rule as the picks).
pub fn path(root: Option<&Path>, app_dir: Option<&Path>) -> Option<PathBuf> {
    match root {
        Some(r) if r.is_dir() => Some(r.join(crate::library::DIR_NAME).join(FILE_NAME)),
        _ => app_dir.map(|d| d.join(FILE_NAME)),
    }
}

fn read_all(path: &Path) -> Result<BTreeMap<String, i64>, String> {
    match fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(BTreeMap::new()),
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| format!("{} is damaged ({e}); left untouched", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(format!("can't read {}: {e}", path.display())),
    }
}

/// The saved offset in ms for a song; a missing or unreadable file means none.
pub fn get(path: &Path, key: &str) -> Option<i64> {
    read_all(path).ok()?.remove(key)
}

/// Save a song's offset; 0 forgets it (back to the default). Atomic; a damaged file is refused.
pub fn set(path: &Path, key: &str, ms: i64) -> Result<(), String> {
    let mut all = read_all(path)?;
    if ms == 0 {
        if all.remove(key).is_none() {
            return Ok(());
        }
    } else {
        all.insert(key.to_string(), ms);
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
        let d = std::env::temp_dir().join(format!("lemma-offsets-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn each_song_keeps_its_own_offset() {
        let p = scratch("own").join("offsets.json");
        assert_eq!(get(&p, "a"), None);
        set(&p, "a", 500).unwrap();
        set(&p, "b", -1250).unwrap();
        assert_eq!(get(&p, "a"), Some(500));
        assert_eq!(get(&p, "b"), Some(-1250));
        set(&p, "a", 750).unwrap();
        assert_eq!(get(&p, "a"), Some(750));
    }

    #[test]
    fn zero_forgets_the_song_and_a_missing_one_makes_no_file() {
        let d = scratch("zero");
        let p = d.join("offsets.json");
        set(&p, "never", 0).unwrap();
        assert!(!p.exists(), "nothing to forget, nothing written");
        set(&p, "a", 500).unwrap();
        set(&p, "a", 0).unwrap();
        assert_eq!(get(&p, "a"), None);
    }

    #[test]
    fn a_damaged_file_is_refused_and_left_as_it_was() {
        let d = scratch("bad");
        let p = d.join("offsets.json");
        fs::write(&p, "{not json").unwrap();
        assert_eq!(get(&p, "a"), None);
        assert!(set(&p, "a", 500).is_err());
        assert_eq!(fs::read_to_string(&p).unwrap(), "{not json");
    }

    #[test]
    fn the_file_sits_in_the_library_when_there_is_one() {
        let d = scratch("where");
        let lib = path(Some(&d), Some(Path::new("/app"))).unwrap();
        assert_eq!(lib, d.join(crate::library::DIR_NAME).join("offsets.json"));
        let none = path(Some(&d.join("missing")), Some(Path::new("/app"))).unwrap();
        assert_eq!(none, Path::new("/app").join("offsets.json"));
        assert_eq!(path(None, None), None);
    }
}
