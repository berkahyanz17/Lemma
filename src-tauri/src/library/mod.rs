//! The library folder: where Lemma keeps the lyrics and covers it downloads.
//!
//! The user picks a root such as `E:\Music Arch`; Lemma creates `Lemmabase` inside it, with a
//! `lyrics` and a `covers` folder. Tauri-free so it can be unit-tested.

pub mod batch;
pub mod batchrun;
pub mod fixcmd;
pub mod librarycmd;
pub mod offsetrun;
pub mod offsets;
pub mod playlist;
pub mod picks;
pub mod schedule;

use std::io;
use std::path::{Path, PathBuf};

/// Folder Lemma creates inside the chosen root.
pub const DIR_NAME: &str = "Lemmabase";

/// Folder for downloaded songs, inside the chosen root (next to `Lemmabase`, not in it).
pub const DOWNLOADED: &str = "Downloaded";

/// `<root>\Downloaded`, or `None` when there is no root or it isn't reachable. Not created here.
pub fn downloaded_dir(root: Option<&Path>) -> Option<PathBuf> {
    let root = root?;
    root.is_dir().then(|| root.join(DOWNLOADED))
}

/// The folders inside `<root>\Lemmabase`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dirs {
    pub lyrics: PathBuf,
    pub covers: PathBuf,
}

/// Turn what the user typed or picked into a root folder. Quotes (copied paths often have them)
/// and spaces around it are removed, and picking the `Lemmabase` folder itself means its parent.
pub fn validate_root(text: &str) -> Result<PathBuf, String> {
    let t = text.trim().trim_matches('"').trim();
    if t.is_empty() {
        return Err("Choose a folder first.".into());
    }
    let mut p = PathBuf::from(t);
    if !p.is_absolute() {
        return Err("Use the full path of a folder, for example E:\\Music.".into());
    }
    if p.file_name()
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(DIR_NAME))
    {
        if let Some(parent) = p.parent() {
            p = parent.to_path_buf();
        }
    }
    if !p.is_dir() {
        return Err("That folder doesn't exist (or isn't reachable right now).".into());
    }
    Ok(p)
}

/// Make sure `<root>\Lemmabase\lyrics` and `\covers` exist and return them. The root itself is
/// never created: if it is gone (an unplugged drive, a deleted folder) this fails instead of
/// quietly making a new tree somewhere unexpected.
pub fn ensure(root: &Path) -> io::Result<Dirs> {
    if !root.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the library folder isn't there",
        ));
    }
    let base = root.join(DIR_NAME);
    let dirs = Dirs {
        lyrics: base.join("lyrics"),
        covers: base.join("covers"),
    };
    std::fs::create_dir_all(&dirs.lyrics)?;
    std::fs::create_dir_all(&dirs.covers)?;
    Ok(dirs)
}

/// `ensure` for an optional setting: no root, or an unreachable one, means "no Lemmabase now".
pub fn dirs_for(root: Option<&Path>) -> Option<Dirs> {
    ensure(root?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lemma-library-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn creates_lemmabase_with_both_folders() {
        let root = scratch("make");
        let d = ensure(&root).unwrap();
        assert_eq!(d.lyrics, root.join("Lemmabase").join("lyrics"));
        assert_eq!(d.covers, root.join("Lemmabase").join("covers"));
        assert!(d.lyrics.is_dir() && d.covers.is_dir());
        ensure(&root).unwrap(); // doing it again is fine
    }

    #[test]
    fn downloaded_sits_next_to_lemmabase() {
        let root = scratch("dl");
        assert_eq!(downloaded_dir(Some(&root)), Some(root.join("Downloaded")));
        assert!(
            !root.join("Downloaded").exists(),
            "only a download creates it"
        );
        assert_eq!(downloaded_dir(Some(&root.join("gone"))), None);
        assert_eq!(downloaded_dir(None), None);
    }

    #[test]
    fn a_missing_root_is_not_created() {
        let root = scratch("gone").join("unplugged");
        assert!(ensure(&root).is_err());
        assert!(!root.exists());
        assert_eq!(dirs_for(Some(&root)), None);
        assert_eq!(dirs_for(None), None);
    }

    #[test]
    fn validation_cleans_what_was_typed() {
        let root = scratch("typed");
        let text = format!("  \"{}\"  ", root.display());
        assert_eq!(validate_root(&text).unwrap(), root);
        assert!(validate_root("").is_err());
        assert!(validate_root("   ").is_err());
        assert!(
            validate_root("Music").is_err(),
            "relative paths are refused"
        );
        assert!(validate_root(&root.join("nope").display().to_string()).is_err());
    }

    #[test]
    fn picking_lemmabase_itself_means_its_parent() {
        let root = scratch("self");
        ensure(&root).unwrap();
        let picked = root.join("Lemmabase");
        assert_eq!(validate_root(&picked.display().to_string()).unwrap(), root);
    }
}
