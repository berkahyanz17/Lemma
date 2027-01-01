//! Global hotkeys on GNOME (KDE has `kde.rs`), through GNOME's own custom shortcuts (std only, no extra crate, works
//! on Wayland as well as X11): for every Lemma hotkey a custom keybinding is written with
//! `gsettings`, whose command is `lemma --hotkey <number>`. That command finds the running Lemma
//! through its loopback port and sends the number (`shell::startup::serve`), and `next()` below
//! hands it to the hotkey thread. The entries are rewritten at every start; stale ones are reset.
//! `LEMMA_GSETTINGS` can name another program (the tests do).

use std::process::Command;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, Once, OnceLock};

use crate::hotkeys::{Combo, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};

const LIST_SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const LIST_KEY: &str = "custom-keybindings";
const ITEM_SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
const BASE: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/";
const OURS: &str = "lemma-";

fn gsettings() -> String {
    std::env::var("LEMMA_GSETTINGS").unwrap_or_else(|_| "gsettings".into())
}

/// GNOME's spelling of a combo: `<Control><Alt>k`.
pub fn accel(c: Combo) -> Option<String> {
    let key = match c.vk {
        0x41..=0x5A => ((c.vk as u8 + 32) as char).to_string(),
        0x30..=0x39 => (c.vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", c.vk - 0x70 + 1),
        0xDB => "bracketleft".into(),
        0xDD => "bracketright".into(),
        0xBA => "semicolon".into(),
        0xDE => "apostrophe".into(),
        0xBC => "comma".into(),
        0xBE => "period".into(),
        0xBF => "slash".into(),
        0xDC => "backslash".into(),
        0xBD => "minus".into(),
        0xBB => "equal".into(),
        0xC0 => "grave".into(),
        0x20 => "space".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "Page_Up".into(),
        0x22 => "Page_Down".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        _ => return None,
    };
    let mut out = String::new();
    for (bit, name) in [
        (MOD_CONTROL, "<Control>"),
        (MOD_ALT, "<Alt>"),
        (MOD_SHIFT, "<Shift>"),
        (MOD_WIN, "<Super>"),
    ] {
        if c.mods & bit != 0 {
            out.push_str(name);
        }
    }
    out.push_str(&key);
    Some(out)
}

/// `['/a/', '/b/']` or `@as []` -> the strings.
pub fn parse_list(text: &str) -> Vec<String> {
    text.split('\'')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// The strings as a GVariant array.
pub fn format_list(items: &[String]) -> String {
    if items.is_empty() {
        return "@as []".into();
    }
    let quoted: Vec<String> = items.iter().map(|i| format!("'{i}'")).collect();
    format!("[{}]", quoted.join(", "))
}

pub fn path_for(id: i32) -> String {
    format!("{BASE}{OURS}{id}/")
}

fn is_ours(path: &str) -> bool {
    path.strip_prefix(BASE).is_some_and(|r| r.starts_with(OURS))
}

/// The list to write: other programs' entries untouched, then ours.
pub fn merged(existing: &[String], ours: &[String]) -> Vec<String> {
    let mut out: Vec<String> = existing.iter().filter(|p| !is_ours(p)).cloned().collect();
    out.extend(ours.iter().cloned());
    out
}

/// A string for `gsettings set`.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn run(args: &[&str]) -> Option<String> {
    let out = Command::new(gsettings()).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Is GNOME's shortcut store there?
fn available() -> bool {
    run(&["get", LIST_SCHEMA, LIST_KEY]).is_some()
}

static PENDING: Mutex<Vec<(i32, String)>> = Mutex::new(Vec::new());

/// Queue one hotkey; they are all written together by the first `next()`.
pub fn register(id: i32, c: Combo) -> Result<(), String> {
    if !available() {
        return Err("global hotkeys need GNOME's shortcut settings (gsettings)".into());
    }
    let a = accel(c).ok_or("this key has no GNOME name")?;
    PENDING
        .lock()
        .map_err(|_| "poisoned")?
        .push((id, a));
    Ok(())
}

/// Write the queued hotkeys and reset the ones from an earlier run that are no longer used.
pub fn flush(command_for: &dyn Fn(i32) -> String) -> Result<(), String> {
    let pending: Vec<(i32, String)> = std::mem::take(&mut *PENDING.lock().map_err(|_| "poisoned")?);
    let existing = run(&["get", LIST_SCHEMA, LIST_KEY])
        .map(|t| parse_list(&t))
        .unwrap_or_default();
    let ours: Vec<String> = pending.iter().map(|(id, _)| path_for(*id)).collect();
    for stale in existing.iter().filter(|p| is_ours(p) && !ours.contains(p)) {
        let schema = format!("{ITEM_SCHEMA}:{stale}");
        for key in ["name", "command", "binding"] {
            let _ = run(&["reset", &schema, key]);
        }
    }
    for (id, accel) in &pending {
        let schema = format!("{ITEM_SCHEMA}:{}", path_for(*id));
        let name = format!("Lemma hotkey {id}");
        for (key, value) in [
            ("name", name.as_str()),
            ("command", command_for(*id).as_str()),
            ("binding", accel.as_str()),
        ] {
            run(&["set", &schema, key, &quote(value)])
                .ok_or_else(|| format!("gsettings could not set {key} for hotkey {id}"))?;
        }
    }
    let list = format_list(&merged(&existing, &ours));
    run(&["set", LIST_SCHEMA, LIST_KEY, &list]).ok_or("gsettings could not save the list")?;
    Ok(())
}

fn channel_pair() -> &'static (Sender<i32>, Mutex<Receiver<i32>>) {
    static CH: OnceLock<(Sender<i32>, Mutex<Receiver<i32>>)> = OnceLock::new();
    CH.get_or_init(|| {
        let (tx, rx) = channel();
        (tx, Mutex::new(rx))
    })
}

/// A `lemma --hotkey N` arrived.
pub fn push(id: i32) {
    let _ = channel_pair().0.send(id);
}

/// The command GNOME runs for hotkey `id`.
pub fn command_for(id: i32) -> String {
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "lemma".into());
    format!("\"{exe}\" --hotkey {id}")
}

/// Write the queued hotkeys once, then wait for the next one pressed.
pub fn next() -> Option<i32> {
    static FLUSH: Once = Once::new();
    FLUSH.call_once(|| {
        if let Err(e) = flush(&command_for) {
            crate::shell::log::write(crate::shell::log::Log::Hotkeys, &format!("hotkeys: {e}"));
        }
    });
    wait()
}

/// Wait for the next number pushed, by a `--hotkey` call or by `kde.rs`.
pub fn wait() -> Option<i32> {
    channel_pair().1.lock().ok()?.recv().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(mods: u32, vk: u32) -> Combo {
        Combo { mods, vk }
    }

    #[test]
    fn combos_get_gnome_names() {
        assert_eq!(accel(combo(MOD_CONTROL | MOD_ALT, b'K' as u32)).unwrap(), "<Control><Alt>k");
        assert_eq!(accel(combo(MOD_CONTROL | MOD_ALT, 0xDB)).unwrap(), "<Control><Alt>bracketleft");
        assert_eq!(accel(combo(MOD_CONTROL | MOD_ALT, 0xBB)).unwrap(), "<Control><Alt>equal");
        assert_eq!(accel(combo(MOD_WIN | MOD_SHIFT, 0x70)).unwrap(), "<Shift><Super>F1");
        assert_eq!(accel(combo(MOD_ALT, b'0' as u32)).unwrap(), "<Alt>0");
        assert!(accel(combo(MOD_ALT, 0x07)).is_none());
    }

    #[test]
    fn the_list_round_trips_and_keeps_other_programs_entries() {
        assert!(parse_list("@as []").is_empty());
        let l = parse_list("['/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/custom0/', '/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/lemma-3/']");
        assert_eq!(l.len(), 2);
        let m = merged(&l, &[path_for(1), path_for(2)]);
        assert_eq!(m.len(), 3);
        assert!(m[0].ends_with("custom0/") && m[1] == path_for(1) && m[2] == path_for(2));
        assert_eq!(format_list(&[]), "@as []");
        assert_eq!(format_list(&["/a/".into(), "/b/".into()]), "['/a/', '/b/']");
        assert_eq!(quote("a'b\\c"), "'a\\'b\\\\c'");
    }

    /// A fake gsettings that logs every call and answers `get` with one foreign and one stale entry.
    #[test]
    fn the_queued_hotkeys_are_written_and_stale_ones_reset() {
        let dir = std::env::temp_dir().join(format!("lemma-gs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("calls.txt");
        let _ = std::fs::remove_file(&log);
        let script = dir.join("gsettings");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\necho \"$@\" >> {}\nif [ \"$1\" = get ]; then echo \"['{}custom0/', '{}lemma-9/']\"; fi\n",
                log.display(),
                BASE,
                BASE
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("LEMMA_GSETTINGS", &script);

        register(1, combo(MOD_CONTROL | MOD_ALT, b'K' as u32)).unwrap();
        register(2, combo(MOD_CONTROL | MOD_ALT, 0xDD)).unwrap();
        flush(&|id| format!("\"/x/lemma\" --hotkey {id}")).unwrap();

        let calls = std::fs::read_to_string(&log).unwrap();
        assert!(calls.contains(&format!("reset {ITEM_SCHEMA}:{}lemma-9/ command", BASE)), "{calls}");
        assert!(calls.contains(&format!("set {ITEM_SCHEMA}:{}lemma-1/ binding '<Control><Alt>k'", BASE)), "{calls}");
        assert!(calls.contains("command '\"/x/lemma\" --hotkey 2'"), "{calls}");
        let last = calls.lines().last().unwrap();
        assert!(last.starts_with(&format!("set {LIST_SCHEMA} {LIST_KEY} ['{BASE}custom0/', '{BASE}lemma-1/', '{BASE}lemma-2/']")), "{last}");
        std::env::remove_var("LEMMA_GSETTINGS");
    }

    #[test]
    fn a_pressed_hotkey_number_comes_through() {
        push(7);
        assert_eq!(channel_pair().1.lock().unwrap().recv().unwrap(), 7);
    }
}
