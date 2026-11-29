use std::path::PathBuf;

/// Island's per-user data folder: `%APPDATA%\island` (`~/.config/island` elsewhere).
pub fn app_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("island"))
}
