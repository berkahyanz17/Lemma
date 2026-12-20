//! Names AcoustID gave to local files. Same file format as the hand picks (`picks.rs`), kept in
//! `names.json` next to it, so a file is only fingerprinted once, also after a restart.

use std::path::{Path, PathBuf};

use crate::library::picks::{self, Pick};

const FILE_NAME: &str = "names.json";

/// `names.json` beside the picks: in Lemmabase when there is a library, else Lemma's own folder.
pub fn path(root: Option<&Path>, app_dir: Option<&Path>) -> Option<PathBuf> {
    picks::path(root, app_dir).map(|p| p.with_file_name(FILE_NAME))
}

pub fn get(path: &Path, file: &Path) -> Option<Pick> {
    picks::get(path, &picks::key_for(Some(file), "", ""))
}

pub fn set(path: &Path, file: &Path, found: Option<&Pick>) -> Result<(), String> {
    picks::set(path, &picks::key_for(Some(file), "", ""), found)
}

/// Whether the file's own tags are too thin to trust for lookups: no artist, or no title.
pub fn untagged(title: &str, artist: &str) -> bool {
    title.trim().is_empty() || artist.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_live_beside_the_picks_and_round_trip_per_file() {
        let dir = std::env::temp_dir().join(format!("lemma-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = path(None, Some(&dir)).unwrap();
        assert_eq!(p.file_name().unwrap(), "names.json");
        let file = Path::new("C:\\Music\\track01.mp3");
        assert_eq!(get(&p, file), None);
        let pick = Pick {
            title: "Song".into(),
            artist: "Band".into(),
            album: "LP".into(),
            duration_s: 200,
        };
        set(&p, file, Some(&pick)).unwrap();
        assert_eq!(get(&p, file), Some(pick));
        assert_eq!(get(&p, Path::new("C:\\Music\\track02.mp3")), None);
        set(&p, file, None).unwrap();
        assert_eq!(get(&p, file), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn thin_tags_are_untagged() {
        assert!(untagged("Track 01", ""));
        assert!(untagged("", "Band"));
        assert!(!untagged("Song", "Band"));
    }
}
