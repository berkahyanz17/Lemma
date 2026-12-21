//! Global hotkeys: which keys do what, and parsing combos like "Ctrl+Alt+L". Pure, so it is
//! tested here; `hotkeyrun.rs` registers them with Windows, `commands.rs` tells the UI which
//! ones are active.

pub mod commands;
#[cfg(any(windows, target_os = "linux"))]
pub mod hotkeyrun;

use std::collections::BTreeMap;
use std::sync::Mutex;

pub const MOD_ALT: u32 = 1;
pub const MOD_CONTROL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    ShowHide,
    Pin,
    Lyrics,
    ClickThrough,
    Earlier,
    Later,
    ResetTiming,
    Monitor,
    Position,
    SaveSongs,
    Retry,
    PlayPause,
    Prev,
    Next,
    Quit,
    Theme,
    Shuffle,
    Repeat,
    FullLyrics,
    VolumeUp,
    VolumeDown,
    Arrange,
    Islands,
    Stop,
    Sleep,
}

impl Action {
    pub const ALL: [Action; 25] = [
        Action::ShowHide,
        Action::Pin,
        Action::Lyrics,
        Action::ClickThrough,
        Action::Earlier,
        Action::Later,
        Action::ResetTiming,
        Action::Monitor,
        Action::Position,
        Action::SaveSongs,
        Action::Retry,
        Action::PlayPause,
        Action::Prev,
        Action::Next,
        Action::Quit,
        Action::Theme,
        Action::Shuffle,
        Action::Repeat,
        Action::FullLyrics,
        Action::VolumeUp,
        Action::VolumeDown,
        Action::Arrange,
        Action::Islands,
        Action::Stop,
        Action::Sleep,
    ];

    /// Name in `config.json` (`"hotkeys": { "showHide": "Ctrl+Alt+L" }`).
    pub fn key(self) -> &'static str {
        match self {
            Action::ShowHide => "showHide",
            Action::Pin => "pin",
            Action::Lyrics => "lyrics",
            Action::ClickThrough => "clickThrough",
            Action::Earlier => "earlier",
            Action::Later => "later",
            Action::ResetTiming => "resetTiming",
            Action::Monitor => "monitor",
            Action::Position => "position",
            Action::SaveSongs => "saveSongs",
            Action::Retry => "retry",
            Action::PlayPause => "playPause",
            Action::Prev => "prev",
            Action::Next => "next",
            Action::Quit => "quit",
            Action::Theme => "theme",
            Action::Shuffle => "shuffle",
            Action::Repeat => "repeat",
            Action::FullLyrics => "fullLyrics",
            Action::VolumeUp => "volumeUp",
            Action::VolumeDown => "volumeDown",
            Action::Arrange => "arrange",
            Action::Islands => "islands",
            Action::Stop => "stop",
            Action::Sleep => "sleep",
        }
    }

    pub fn default_combo(self) -> &'static str {
        match self {
            Action::ShowHide => "Ctrl+Alt+H",
            Action::Pin => "Ctrl+Alt+P",
            Action::Lyrics => "Ctrl+Alt+Y",
            Action::ClickThrough => "Ctrl+Alt+C",
            Action::Earlier => "Ctrl+Alt+[",
            Action::Later => "Ctrl+Alt+]",
            Action::ResetTiming => "Ctrl+Alt+0",
            Action::Monitor => "Ctrl+Alt+M",
            Action::Position => "Ctrl+Alt+A",
            Action::SaveSongs => "Ctrl+Alt+S",
            Action::Retry => "Ctrl+Alt+R",
            Action::PlayPause => "Ctrl+Alt+K",
            Action::Prev => "Ctrl+Alt+J",
            Action::Next => "Ctrl+Alt+L",
            Action::Quit => "Ctrl+Alt+Q",
            Action::Theme => "Ctrl+Alt+T",
            Action::Shuffle => "Ctrl+Alt+F",
            Action::Repeat => "Ctrl+Alt+O",
            Action::FullLyrics => "Ctrl+Alt+V",
            Action::VolumeUp => "Ctrl+Alt+=",
            Action::VolumeDown => "Ctrl+Alt+-",
            Action::Arrange => "Ctrl+Alt+N",
            Action::Islands => "Ctrl+Alt+I",
            Action::Stop => "Ctrl+Alt+X",
            Action::Sleep => "Ctrl+Alt+Z",
        }
    }
}

/// The hotkeys that are really in force (action key -> text like "Ctrl+Alt+H"), for the tray
/// labels and the button hints. Set at start from the config, then narrowed to the ones that
/// Windows accepted.
static ACTIVE: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

pub fn set_active(map: BTreeMap<String, String>) {
    if let Ok(mut active) = ACTIVE.lock() {
        *active = map;
    }
}

pub fn active() -> BTreeMap<String, String> {
    ACTIVE.lock().map(|a| a.clone()).unwrap_or_default()
}

/// Action key -> display text, for a list of bindings.
pub fn labels(binds: &[(Action, Combo, String)]) -> BTreeMap<String, String> {
    binds
        .iter()
        .map(|(action, combo, _)| (action.key().to_string(), display(*combo)))
        .collect()
}

/// "Ctrl+Alt+H" for a combo, always in the same order and spelling, whatever the user typed.
pub fn display(c: Combo) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (bit, name) in [
        (MOD_CONTROL, "Ctrl"),
        (MOD_ALT, "Alt"),
        (MOD_SHIFT, "Shift"),
        (MOD_WIN, "Win"),
    ] {
        if c.mods & bit != 0 {
            parts.push(name.to_string());
        }
    }
    parts.push(key_name(c.vk));
    parts.join("+")
}

fn key_name(vk: u32) -> String {
    let named = match vk {
        0xDB => "[",
        0xDD => "]",
        0xBA => ";",
        0xDE => "'",
        0xBC => ",",
        0xBE => ".",
        0xBF => "/",
        0xDC => "\\",
        0xBD => "-",
        0xBB => "=",
        0xC0 => "`",
        0x20 => "Space",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x24 => "Home",
        0x23 => "End",
        0x21 => "PageUp",
        0x22 => "PageDown",
        0x2D => "Insert",
        0x2E => "Delete",
        _ => "",
    };
    if !named.is_empty() {
        return named.to_string();
    }
    match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x70 + 1),
        _ => format!("0x{vk:X}"),
    }
}

/// Modifier bits (`MOD_*`) and a Windows virtual-key code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combo {
    pub mods: u32,
    pub vk: u32,
}

fn key_code(name: &str) -> Option<u32> {
    let n = name.to_uppercase();
    let b = n.as_bytes();
    if b.len() == 1 {
        return match b[0] {
            c @ b'A'..=b'Z' => Some(c as u32),
            c @ b'0'..=b'9' => Some(c as u32),
            b'[' => Some(0xDB),
            b']' => Some(0xDD),
            b';' => Some(0xBA),
            b'\'' => Some(0xDE),
            b',' => Some(0xBC),
            b'.' => Some(0xBE),
            b'/' => Some(0xBF),
            b'\\' => Some(0xDC),
            b'-' => Some(0xBD),
            b'=' => Some(0xBB),
            b'`' => Some(0xC0),
            _ => None,
        };
    }
    if let Some(num) = n.strip_prefix('F').and_then(|d| d.parse::<u32>().ok()) {
        if (1..=24).contains(&num) {
            return Some(0x70 + num - 1);
        }
    }
    match n.as_str() {
        "SPACE" => Some(0x20),
        "LEFT" => Some(0x25),
        "UP" => Some(0x26),
        "RIGHT" => Some(0x27),
        "DOWN" => Some(0x28),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PAGEUP" => Some(0x21),
        "PAGEDOWN" => Some(0x22),
        "INSERT" => Some(0x2D),
        "DELETE" => Some(0x2E),
        _ => None,
    }
}

/// "Ctrl+Alt+L", "ctrl + shift + F9", "Win+Alt+Left". At least one of Ctrl, Alt or Win is
/// required, so a hotkey can never steal ordinary typing.
pub fn parse_combo(text: &str) -> Result<Combo, String> {
    let parts: Vec<&str> = if text.trim().ends_with('+') && text.trim().len() > 1 {
        // "Ctrl+Alt++" means the plus key
        let t = text.trim().trim_end_matches('+');
        let mut v: Vec<&str> = t
            .split('+')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        v.push("+");
        v
    } else {
        text.split('+')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect()
    };
    let Some((key, mods_text)) = parts.split_last() else {
        return Err("empty".into());
    };
    let mut mods = 0;
    for m in mods_text {
        mods |= match m.to_lowercase().as_str() {
            "ctrl" | "control" => MOD_CONTROL,
            "alt" => MOD_ALT,
            "shift" => MOD_SHIFT,
            "win" | "windows" | "super" => MOD_WIN,
            other => return Err(format!("unknown modifier \"{other}\"")),
        };
    }
    if mods & (MOD_CONTROL | MOD_ALT | MOD_WIN) == 0 {
        return Err("needs Ctrl, Alt or Win".into());
    }
    let vk = key_code(key).ok_or_else(|| format!("unknown key \"{key}\""))?;
    Ok(Combo { mods, vk })
}

/// The combos to register: defaults, overridden per action by the `hotkeys` object in
/// `config.json`. An empty string (or "off" / "none") turns an action's hotkey off.
/// Returns the bindings and a list of problems (bad combos, two actions on one combo).
pub fn bindings(
    overrides: &BTreeMap<String, String>,
) -> (Vec<(Action, Combo, String)>, Vec<String>) {
    let mut out: Vec<(Action, Combo, String)> = Vec::new();
    let mut problems = Vec::new();
    for action in Action::ALL {
        let text = overrides
            .get(action.key())
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| action.default_combo().to_string());
        if matches!(text.to_lowercase().as_str(), "" | "off" | "none") {
            continue;
        }
        match parse_combo(&text) {
            Err(e) => problems.push(format!(
                "{}: \"{text}\" is not a valid hotkey ({e}); skipped",
                action.key()
            )),
            Ok(c) => {
                if let Some((other, _, _)) = out.iter().find(|(_, o, _)| *o == c) {
                    problems.push(format!(
                        "{}: \"{text}\" is already used by {}; skipped",
                        action.key(),
                        other.key()
                    ));
                } else {
                    out.push((action, c, text));
                }
            }
        }
    }
    for key in overrides.keys() {
        if !Action::ALL.iter().any(|a| a.key() == key) {
            problems.push(format!("hotkeys: unknown action \"{key}\" ignored"));
        }
    }
    (out, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_combos() {
        assert_eq!(
            parse_combo("Ctrl+Alt+L"),
            Ok(Combo {
                mods: MOD_CONTROL | MOD_ALT,
                vk: 0x4C
            })
        );
        assert_eq!(
            parse_combo(" ctrl + shift + f9 "),
            Ok(Combo {
                mods: MOD_CONTROL | MOD_SHIFT,
                vk: 0x78
            })
        );
        assert_eq!(
            parse_combo("Ctrl+Alt+["),
            Ok(Combo {
                mods: MOD_CONTROL | MOD_ALT,
                vk: 0xDB
            })
        );
        assert_eq!(
            parse_combo("Win+Left"),
            Ok(Combo {
                mods: MOD_WIN,
                vk: 0x25
            })
        );
        assert_eq!(
            parse_combo("Ctrl+Alt+0"),
            Ok(Combo {
                mods: MOD_CONTROL | MOD_ALT,
                vk: 0x30
            })
        );
    }

    #[test]
    fn rejects_unsafe_or_unknown_combos() {
        assert!(parse_combo("L").is_err(), "a bare key would steal typing");
        assert!(parse_combo("Shift+L").is_err(), "shift alone is not enough");
        assert!(parse_combo("Ctrl+Alt").is_err());
        assert!(parse_combo("Ctrl+Foo+L").is_err());
        assert!(parse_combo("Ctrl+Alt+Banana").is_err());
        assert!(parse_combo("").is_err());
    }

    #[test]
    fn display_round_trips_every_default() {
        for action in Action::ALL {
            let text = action.default_combo();
            let combo = parse_combo(text).unwrap();
            assert_eq!(display(combo), text, "{}", action.key());
        }
    }

    #[test]
    fn display_normalises_order_and_case() {
        let c = parse_combo("alt+ctrl+shift+f5").unwrap();
        assert_eq!(display(c), "Ctrl+Alt+Shift+F5");
    }

    #[test]
    fn quit_is_ctrl_alt_q_and_labels_cover_all() {
        assert_eq!(Action::Quit.default_combo(), "Ctrl+Alt+Q");
        let (b, _) = bindings(&BTreeMap::new());
        let l = labels(&b);
        assert_eq!(l.len(), Action::ALL.len());
        assert_eq!(l["quit"], "Ctrl+Alt+Q");
        assert_eq!(l["playPause"], "Ctrl+Alt+K");
    }

    #[test]
    fn active_set_and_get() {
        let mut m = BTreeMap::new();
        m.insert("pin".to_string(), "Ctrl+Alt+P".to_string());
        set_active(m.clone());
        assert_eq!(active(), m);
    }

    #[test]
    fn defaults_are_valid_and_distinct() {
        let (b, problems) = bindings(&BTreeMap::new());
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(b.len(), Action::ALL.len());
    }

    #[test]
    fn arrange_is_n_and_islands_is_i() {
        let (b, _) = bindings(&BTreeMap::new());
        let combo = |a: Action| {
            b.iter()
                .find(|(x, _, _)| *x == a)
                .map(|(_, c, _)| *c)
                .unwrap()
        };
        let ca = MOD_CONTROL | MOD_ALT;
        assert_eq!(combo(Action::Arrange), Combo { mods: ca, vk: 0x4E });
        assert_eq!(combo(Action::Islands), Combo { mods: ca, vk: 0x49 });
        assert_eq!(combo(Action::Position), Combo { mods: ca, vk: 0x41 });
    }

    #[test]
    fn media_keys_are_k_j_l_and_show_hide_moved_to_h() {
        let (b, _) = bindings(&BTreeMap::new());
        let combo = |a: Action| {
            b.iter()
                .find(|(x, _, _)| *x == a)
                .map(|(_, c, _)| *c)
                .unwrap()
        };
        let ca = MOD_CONTROL | MOD_ALT;
        assert_eq!(combo(Action::PlayPause), Combo { mods: ca, vk: 0x4B });
        assert_eq!(combo(Action::Prev), Combo { mods: ca, vk: 0x4A });
        assert_eq!(combo(Action::Next), Combo { mods: ca, vk: 0x4C });
        assert_eq!(combo(Action::ShowHide), Combo { mods: ca, vk: 0x48 });
    }

    #[test]
    fn an_old_show_hide_override_on_l_makes_next_skip_not_crash() {
        // A config that still binds showHide to Ctrl+Alt+L keeps it; next is then skipped and reported.
        let mut o = BTreeMap::new();
        o.insert("showHide".to_string(), "Ctrl+Alt+L".to_string());
        let (b, problems) = bindings(&o);
        assert!(b.iter().any(|(a, _, _)| *a == Action::ShowHide));
        assert!(!b.iter().any(|(a, _, _)| *a == Action::Next));
        assert_eq!(problems.len(), 1, "{problems:?}");
    }

    #[test]
    fn overrides_disable_replace_and_report_problems() {
        let mut o = BTreeMap::new();
        o.insert("pin".to_string(), "".to_string());
        o.insert("retry".to_string(), "Ctrl+Alt+F5".to_string());
        o.insert("monitor".to_string(), "nonsense".to_string());
        o.insert("position".to_string(), "Ctrl+Alt+H".to_string()); // taken by showHide
        o.insert("bogus".to_string(), "Ctrl+Alt+Q".to_string());
        let (b, problems) = bindings(&o);
        assert!(!b.iter().any(|(a, _, _)| *a == Action::Pin));
        assert!(!b.iter().any(|(a, _, _)| *a == Action::Monitor));
        assert!(!b.iter().any(|(a, _, _)| *a == Action::Position));
        assert!(b
            .iter()
            .any(|(a, c, _)| *a == Action::Retry && c.vk == 0x74));
        assert_eq!(problems.len(), 3, "{problems:?}");
    }
}
