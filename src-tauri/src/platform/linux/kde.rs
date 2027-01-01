//! Global hotkeys on KDE Plasma (Update 48), through KDE's own shortcut service
//! (`org.kde.kglobalaccel`, over D-Bus with zbus). Works on X11 and Wayland sessions. Every Lemma
//! hotkey is an action of the component "lemma", listed in System Settings > Shortcuts.
//! `config.json` decides the keys: they are set again at every start. A key that KDE or another
//! app already holds is not taken over; it is reported and goes to `hotkeys.log`.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::{message::Type, MatchRule};

use crate::hotkeys::{Combo, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};

const SERVICE: &str = "org.kde.kglobalaccel";
const PATH: &str = "/kglobalaccel";
const IFACE: &str = "org.kde.KGlobalAccel";
const COMPONENT: &str = "lemma";
const COMPONENT_PATH: &str = "/component/lemma";
const COMPONENT_IFACE: &str = "org.kde.kglobalaccel.Component";
/// `setShortcut` flags: the action is in use now, and our key replaces a remembered one.
const SET_PRESENT: u32 = 2;
const NO_AUTOLOADING: u32 = 4;

/// Is the session KDE? `XDG_CURRENT_DESKTOP` is a colon-separated list.
pub fn is_kde(desktop: &str) -> bool {
    desktop.split(':').any(|d| d.eq_ignore_ascii_case("kde"))
}

pub fn session_is_kde() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| is_kde(&d))
}

/// A combo as Qt writes it: the key code with the modifier bits on top.
pub fn qt_key(c: Combo) -> Option<i32> {
    let key: i32 = match c.vk {
        0x30..=0x39 | 0x41..=0x5A => c.vk as i32,
        0x70..=0x87 => 0x0100_0030 + (c.vk - 0x70) as i32,
        0xDB => '[' as i32,
        0xDD => ']' as i32,
        0xBA => ';' as i32,
        0xDE => '\'' as i32,
        0xBC => ',' as i32,
        0xBE => '.' as i32,
        0xBF => '/' as i32,
        0xDC => '\\' as i32,
        0xBD => '-' as i32,
        0xBB => '=' as i32,
        0xC0 => '`' as i32,
        0x20 => 0x20,
        0x2D => 0x0100_0006,
        0x2E => 0x0100_0007,
        0x24 => 0x0100_0010,
        0x23 => 0x0100_0011,
        0x25 => 0x0100_0012,
        0x26 => 0x0100_0013,
        0x27 => 0x0100_0014,
        0x28 => 0x0100_0015,
        0x21 => 0x0100_0016,
        0x22 => 0x0100_0017,
        _ => return None,
    };
    let mut out = key;
    for (bit, qt) in [
        (MOD_SHIFT, 0x0200_0000),
        (MOD_CONTROL, 0x0400_0000),
        (MOD_ALT, 0x0800_0000),
        (MOD_WIN, 0x1000_0000),
    ] {
        if c.mods & bit != 0 {
            out |= qt;
        }
    }
    Some(out)
}

/// "playPause" -> "Play pause", the name System Settings shows.
pub fn friendly(action: &str) -> String {
    let mut out = String::new();
    for (i, c) in action.chars().enumerate() {
        if i == 0 {
            out.extend(c.to_uppercase());
        } else if c.is_uppercase() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// KDE identifies an action by these four strings.
fn action_id(action: &str) -> [String; 4] {
    [
        COMPONENT.into(),
        action.into(),
        "Lemma".into(),
        friendly(action),
    ]
}

/// One connection to the shortcut service, with the actions registered through it.
pub struct Client {
    conn: Connection,
    /// Action name -> Lemma's hotkey number.
    ids: std::sync::Arc<Mutex<HashMap<String, i32>>>,
}

impl Client {
    /// Connect and start listening; `on_press` gets the hotkey number.
    pub fn new(on_press: impl Fn(i32) + Send + 'static) -> Result<Self, String> {
        let conn = Connection::session().map_err(|e| e.to_string())?;
        let ids: std::sync::Arc<Mutex<HashMap<String, i32>>> = Default::default();
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(SERVICE)
            .and_then(|r| r.path(COMPONENT_PATH))
            .and_then(|r| r.interface(COMPONENT_IFACE))
            .and_then(|r| r.member("globalShortcutPressed"))
            .map_err(|e| e.to_string())?
            .build();
        // Subscribed before anything is registered, so no press is missed.
        let signals =
            MessageIterator::for_match_rule(rule, &conn, Some(64)).map_err(|e| e.to_string())?;
        let known = ids.clone();
        std::thread::Builder::new()
            .name("kde-hotkeys".into())
            .spawn(move || {
                for message in signals.filter_map(Result::ok) {
                    let Ok((component, action, _)) =
                        message.body().deserialize::<(String, String, i64)>()
                    else {
                        continue;
                    };
                    if component != COMPONENT {
                        continue;
                    }
                    let id = known.lock().ok().and_then(|k| k.get(&action).copied());
                    if let Some(id) = id {
                        on_press(id);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { conn, ids })
    }

    fn proxy(&self) -> Result<Proxy<'_>, String> {
        Proxy::new(&self.conn, SERVICE, PATH, IFACE).map_err(|e| e.to_string())
    }

    pub fn register(&self, id: i32, action: &str, c: Combo) -> Result<(), String> {
        let key = qt_key(c).ok_or("this key has no KDE code")?;
        let proxy = self.proxy()?;
        let full = action_id(action);
        proxy
            .call::<_, _, ()>("doRegister", &(&full[..],))
            .map_err(|e| format!("KDE's shortcut service did not answer: {e}"))?;
        if let Ok(mut k) = self.ids.lock() {
            k.insert(action.to_string(), id);
        }
        // The answer is the keys now active: without ours, someone else holds it.
        let active: Vec<i32> = proxy
            .call(
                "setShortcut",
                &(&full[..], vec![key], SET_PRESENT | NO_AUTOLOADING),
            )
            .map_err(|e| format!("KDE could not set the shortcut: {e}"))?;
        if !active.contains(&key) {
            return Err("KDE already uses this key".into());
        }
        Ok(())
    }

    /// Remove actions that are switched off now but may be left from an earlier run.
    pub fn forget(&self, actions: &[&str]) {
        let Ok(proxy) = self.proxy() else { return };
        for action in actions {
            let _ = proxy.call::<_, _, ()>("unRegister", &(&action_id(action)[..],));
        }
    }

    /// Give the keys back when Lemma quits (KDE remembers the actions).
    pub fn release(&self) {
        let Ok(proxy) = self.proxy() else { return };
        let Ok(ids) = self.ids.lock() else { return };
        for action in ids.keys() {
            let _ = proxy.call::<_, _, ()>("setInactive", &(&action_id(action)[..],));
        }
    }

    fn registered(&self, action: &str) -> bool {
        self.ids.lock().is_ok_and(|k| k.contains_key(action))
    }
}

static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();

fn client() -> Result<&'static Client, String> {
    CLIENT
        .get_or_init(|| Client::new(crate::platform::linux::gnome::push))
        .as_ref()
        .map_err(Clone::clone)
}

pub fn register(id: i32, action: &str, c: Combo) -> Result<(), String> {
    client()?.register(id, action, c)
}

/// Once all are registered: drop the actions that were not.
pub fn forget_unused() {
    let Ok(client) = client() else { return };
    let unused: Vec<&str> = crate::hotkeys::Action::ALL
        .iter()
        .map(|a| a.key())
        .filter(|a| !client.registered(a))
        .collect();
    client.forget(&unused);
}

pub fn release() {
    if let Some(Ok(client)) = CLIENT.get() {
        client.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(mods: u32, vk: u32) -> Combo {
        Combo { mods, vk }
    }

    #[test]
    fn combos_become_qt_key_codes() {
        let ctrl_alt = MOD_CONTROL | MOD_ALT;
        assert_eq!(qt_key(combo(ctrl_alt, b'K' as u32)), Some(0x0C00_004B));
        assert_eq!(qt_key(combo(ctrl_alt, 0xDB)), Some(0x0C00_005B));
        assert_eq!(qt_key(combo(MOD_WIN | MOD_SHIFT, 0x70)), Some(0x1300_0030));
        assert_eq!(qt_key(combo(MOD_ALT, 0x25)), Some(0x0900_0012));
        assert_eq!(qt_key(combo(MOD_ALT, 0x07)), None);
        for action in crate::hotkeys::Action::ALL {
            let c = crate::hotkeys::parse_combo(action.default_combo()).unwrap();
            assert!(qt_key(c).is_some(), "{}", action.key());
        }
    }

    #[test]
    fn desktop_and_action_names() {
        assert!(is_kde("KDE"));
        assert!(is_kde("ubuntu:kde"));
        assert!(!is_kde("ubuntu:GNOME"));
        assert!(!is_kde(""));
        assert_eq!(friendly("playPause"), "Play pause");
        assert_eq!(friendly("pin"), "Pin");
    }

    /// Against the real KDE daemon (X server and session bus needed, see CLAUDE.md "Verification").
    /// Run alone with `LEMMA_TEST_KDE=1`; `xdotool` presses the key.
    #[test]
    fn the_real_kde_daemon_reports_a_press() {
        if std::env::var_os("LEMMA_TEST_KDE").is_none() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let client = Client::new(move |id| {
            let _ = tx.send(id);
        })
        .unwrap();
        let ctrl_alt = MOD_CONTROL | MOD_ALT;
        client
            .register(3, "playPause", combo(ctrl_alt, b'K' as u32))
            .unwrap();
        client
            .register(4, "earlier", combo(ctrl_alt, 0xDB))
            .unwrap();
        client
            .register(5, "volumeUp", combo(ctrl_alt, 0xBB))
            .unwrap();
        let clash = client.register(6, "next", combo(ctrl_alt, b'K' as u32));
        assert_eq!(clash, Err("KDE already uses this key".into()));

        let wait = std::time::Duration::from_secs(3);
        let press = |keys: &str| {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let done = std::process::Command::new("xdotool")
                .args(["key", keys])
                .status()
                .unwrap();
            assert!(done.success());
        };
        for (keys, id) in [
            ("ctrl+alt+k", 3),
            ("ctrl+alt+bracketleft", 4),
            ("ctrl+alt+equal", 5),
        ] {
            press(keys);
            assert_eq!(rx.recv_timeout(wait), Ok(id), "{keys}");
        }
        client.release();
        press("ctrl+alt+k");
        assert!(rx.recv_timeout(wait).is_err(), "released keys stay quiet");
        // The next start sets the key again; a changed config wins over the remembered key.
        client
            .register(3, "playPause", combo(ctrl_alt, b'U' as u32))
            .unwrap();
        press("ctrl+alt+u");
        assert_eq!(rx.recv_timeout(wait), Ok(3));
        client.forget(&["playPause", "earlier", "volumeUp", "next"]);
    }
}
