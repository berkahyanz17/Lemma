//! "Start with the desktop" on Linux: a `.desktop` file in `~/.config/autostart` (XDG), which
//! GNOME, KDE and the others all read. Also the menu/launcher side is the `.deb`'s own entry.

use std::path::{Path, PathBuf};

const FILE: &str = "lemma.desktop";

/// `$XDG_CONFIG_HOME/autostart` or `~/.config/autostart`.
pub fn dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|d| d.join("autostart"))
}

/// A `.desktop` `Exec` value: the path in double quotes with the characters the spec escapes.
fn exec_quote(path: &Path) -> String {
    let mut out = String::from("\"");
    for c in path.to_string_lossy().chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            out.push('\\');
        }
        if c == '%' {
            out.push('%');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// The file's text, with the login flag so Lemma waits for the desktop.
pub fn entry(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Lemma\nComment=Dynamic island media overlay\nExec={} {}\nIcon=lemma\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exec_quote(exe),
        crate::shell::startup::AUTOSTART_FLAG
    )
}

fn file() -> Option<PathBuf> {
    dir().map(|d| d.join(FILE))
}

pub fn enabled() -> bool {
    file().is_some_and(|f| f.is_file())
}

pub fn set(on: bool) -> bool {
    let Some(path) = file() else {
        return false;
    };
    if on {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        std::fs::write(&path, entry(&exe)).is_ok()
    } else {
        !path.exists() || std::fs::remove_file(&path).is_ok()
    }
}

/// At every start: when autostart is on, rewrite the file if the app moved.
pub fn refresh() {
    let (Some(path), Ok(exe)) = (file(), std::env::current_exe()) else {
        return;
    };
    if path.is_file() && std::fs::read_to_string(&path).ok().as_deref() != Some(&entry(&exe)) {
        let _ = std::fs::write(&path, entry(&exe));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_quotes_the_path_and_has_the_login_flag() {
        let e = entry(Path::new("/opt/My Apps/lemma"));
        assert!(e.contains("Exec=\"/opt/My Apps/lemma\" --autostart\n"), "{e}");
        assert!(e.starts_with("[Desktop Entry]\n"));
        assert_eq!(exec_quote(Path::new("/a$b\"c")), "\"/a\\$b\\\"c\"");
    }

    #[test]
    fn turning_it_on_and_off_writes_and_removes_the_file() {
        let home = std::env::temp_dir().join(format!("lemma-xdg-{}", std::process::id()));
        std::env::set_var("XDG_CONFIG_HOME", &home);
        assert!(!enabled());
        assert!(set(true));
        assert!(enabled());
        assert!(std::fs::read_to_string(home.join("autostart/lemma.desktop"))
            .unwrap()
            .contains("--autostart"));
        assert!(set(false));
        assert!(!enabled());
        assert!(set(false), "already off counts as success");
        std::env::remove_var("XDG_CONFIG_HOME");
    }
}
