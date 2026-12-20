use std::path::{Path, PathBuf};
use std::sync::Once;

/// Lemma's per-user data folder: `%APPDATA%\lemma` (`~/.config/lemma` elsewhere).
///
/// The app was called Island before. The first time this runs, an old `island` folder (settings,
/// VLC password, lyrics and cover caches, logs) is renamed to `lemma`, so nothing is lost.
pub fn app_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    let dir = base.join("lemma");
    static MIGRATE: Once = Once::new();
    MIGRATE.call_once(|| migrate_old_dir(&base.join("island"), &dir));
    Some(dir)
}

/// Move `old` to `new`, but only when `new` doesn't exist yet. A failed move is not an error:
/// the app then simply starts with an empty folder.
fn migrate_old_dir(old: &Path, new: &Path) {
    if !new.exists() && old.is_dir() {
        let _ = std::fs::rename(old, new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lemma-paths-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_old_folder_moves_over_once() {
        let base = scratch("move");
        let (old, new) = (base.join("island"), base.join("lemma"));
        std::fs::create_dir_all(old.join("lyrics")).unwrap();
        std::fs::write(old.join("config.json"), r#"{"vlcPassword":"pw"}"#).unwrap();

        migrate_old_dir(&old, &new);
        assert!(!old.exists());
        assert_eq!(
            std::fs::read_to_string(new.join("config.json")).unwrap(),
            r#"{"vlcPassword":"pw"}"#
        );
        assert!(new.join("lyrics").is_dir());
    }

    #[test]
    fn an_existing_new_folder_is_left_alone() {
        let base = scratch("keep");
        let (old, new) = (base.join("island"), base.join("lemma"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("config.json"), "new").unwrap();
        std::fs::write(old.join("config.json"), "old").unwrap();

        migrate_old_dir(&old, &new);
        assert_eq!(
            std::fs::read_to_string(new.join("config.json")).unwrap(),
            "new"
        );
        assert!(old.join("config.json").exists());
    }

    #[test]
    fn nothing_to_move_is_fine() {
        let base = scratch("none");
        migrate_old_dir(&base.join("island"), &base.join("lemma"));
        assert!(!base.join("lemma").exists());
    }
}
