//! MPRIS media sessions on Linux (the counterpart of `win/gsmtc.rs`): every player that shows up on
//! the D-Bus session bus as `org.mpris.MediaPlayer2.*` (Spotify, browsers, Rhythmbox, mpv, ...) is a
//! session. Pure parsing (`raw_from`, `state_from`, `app_name`, `art_from_url`) is tested here;
//! the bus calls are tested against a fake player on a private bus. VLC is left out: Lemma talks
//! to VLC through its own HTTP interface (`media/vlc.rs`).

use std::collections::HashMap;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use zbus::blocking::{fdo::DBusProxy, Connection, Proxy};
use zbus::zvariant::{OwnedValue, Value};

use crate::media::model::{
    choose_session, extra_indices, session_keys, Brief, Cmd, MediaState, Other, Repeat, FOCUS_KEY,
};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const MAX_ART_BYTES: usize = 8 * 1024 * 1024;
const MAX_ART_TRIES: u32 = 5;

/// What one player says about itself, as plain Rust values.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Raw {
    pub status: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: String,
    pub art_url: String,
    pub length_us: i64,
    pub position_us: i64,
    pub can_control: bool,
    pub can_next: bool,
    pub can_prev: bool,
    /// `Shuffle` / `LoopStatus` exist only on players that support them.
    pub shuffle: Option<bool>,
    pub loop_status: Option<String>,
    /// `Rate` (playback speed), only on players that have it.
    pub rate: Option<f64>,
}

/// "org.mpris.MediaPlayer2.chromium.instance4242" -> "chromium".
pub fn app_name(bus: &str) -> String {
    let rest = bus.strip_prefix(PREFIX).unwrap_or(bus);
    match rest.split_once(".instance") {
        Some((name, _)) => name.to_string(),
        None => rest.to_string(),
    }
}

fn s(v: &Value) -> Option<String> {
    match v {
        Value::Str(x) => Some(x.to_string()),
        Value::ObjectPath(p) => Some(p.to_string()),
        Value::Value(inner) => s(inner),
        _ => None,
    }
}

fn i(v: &Value) -> Option<i64> {
    match v {
        Value::I64(x) => Some(*x),
        Value::U64(x) => i64::try_from(*x).ok(),
        Value::I32(x) => Some(i64::from(*x)),
        Value::U32(x) => Some(i64::from(*x)),
        Value::Value(inner) => i(inner),
        _ => None,
    }
}

fn f(v: &Value) -> Option<f64> {
    match v {
        Value::F64(x) => Some(*x),
        Value::Value(inner) => f(inner),
        _ => None,
    }
}

fn b(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(x) => Some(*x),
        Value::Value(inner) => b(inner),
        _ => None,
    }
}

fn strings(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().filter_map(s).collect(),
        Value::Str(x) => vec![x.to_string()],
        Value::Value(inner) => strings(inner),
        _ => Vec::new(),
    }
}

/// Read a player's `GetAll` answer.
pub fn raw_from(props: &HashMap<String, OwnedValue>) -> Raw {
    let get = |k: &str| props.get(k).map(|v| &**v);
    let mut raw = Raw {
        status: get("PlaybackStatus").and_then(s).unwrap_or_default(),
        position_us: get("Position").and_then(i).unwrap_or(0),
        can_control: get("CanControl").and_then(b).unwrap_or(false),
        can_next: get("CanGoNext").and_then(b).unwrap_or(false),
        can_prev: get("CanGoPrevious").and_then(b).unwrap_or(false),
        shuffle: get("Shuffle").and_then(b),
        loop_status: get("LoopStatus").and_then(s),
        rate: get("Rate").and_then(f),
        ..Raw::default()
    };
    if let Some(Value::Dict(meta)) = get("Metadata") {
        let field = |k: &str| -> Option<Value<'_>> {
            meta.iter().find_map(|(key, val)| {
                (s(key).as_deref() == Some(k)).then(|| val.try_clone().ok()).flatten()
            })
        };
        raw.title = field("xesam:title").and_then(|v| s(&v)).unwrap_or_default();
        raw.artists = field("xesam:artist").map(|v| strings(&v)).unwrap_or_default();
        raw.album = field("xesam:album").and_then(|v| s(&v)).unwrap_or_default();
        raw.art_url = field("mpris:artUrl").and_then(|v| s(&v)).unwrap_or_default();
        raw.length_us = field("mpris:length").and_then(|v| i(&v)).unwrap_or(0);
    }
    raw
}

fn repeat_of(loop_status: Option<&str>) -> Repeat {
    match loop_status {
        Some("Track") => Repeat::One,
        Some("Playlist") => Repeat::All,
        _ => Repeat::Off,
    }
}

/// The `MediaState` for one player (no art, no others).
pub fn state_from(raw: &Raw, app: &str, key: &str) -> MediaState {
    let artist = raw.artists.join(", ");
    MediaState {
        active: !raw.title.is_empty() || !artist.is_empty(),
        title: raw.title.clone(),
        artist,
        album: raw.album.clone(),
        app: app.to_string(),
        playing: raw.status == "Playing",
        position_ms: (raw.position_us.max(0) / 1000) as u64,
        duration_ms: (raw.length_us.max(0) / 1000) as u64,
        key: key.to_string(),
        shuffle: raw.shuffle.unwrap_or(false),
        repeat: repeat_of(raw.loop_status.as_deref()),
        can_shuffle: raw.shuffle.is_some() && raw.can_control,
        can_repeat: raw.loop_status.is_some() && raw.can_control,
        rate: raw.rate.filter(|r| *r > 0.0).unwrap_or(1.0) as f32,
        can_rate: raw.rate.is_some() && raw.can_control,
        ..Default::default()
    }
}

/// `file:///home/me/a%20b.jpg` to a path; anything else is None.
pub fn file_of(url: &str) -> Option<std::path::PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let mut out = Vec::new();
    let bytes = rest.as_bytes();
    let mut k = 0;
    while k < bytes.len() {
        if bytes[k] == b'%' && k + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[k + 1..k + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            k += 3;
        } else {
            out.push(bytes[k]);
            k += 1;
        }
    }
    Some(std::path::PathBuf::from(String::from_utf8(out).ok()?))
}

/// A `data:` URL for image bytes, guessing the type from the first bytes.
pub fn data_url(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_ART_BYTES {
        return None;
    }
    let mime = if bytes.starts_with(&[0xff, 0xd8]) {
        "image/jpeg"
    } else if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        return None;
    };
    Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

/// Fetch cover art from a `file://` or `http(s)://` URL.
fn load_art(url: &str) -> Option<String> {
    if let Some(path) = file_of(url) {
        return data_url(&std::fs::read(path).ok()?);
    }
    if url.starts_with("https://") || url.starts_with("http://") {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(4)))
            .build()
            .into();
        let mut resp = agent.get(url).call().ok()?;
        let bytes = resp
            .body_mut()
            .with_config()
            .limit(MAX_ART_BYTES as u64)
            .read_to_vec()
            .ok()?;
        return data_url(&bytes);
    }
    None
}

struct Player {
    bus: String,
    app: String,
    raw: Raw,
}

pub struct Reader {
    conn: Option<Connection>,
    /// Covers by URL with the number of tries so far.
    art: HashMap<String, (Option<String>, u32)>,
}

impl Reader {
    pub fn new() -> Self {
        Self {
            conn: None,
            art: HashMap::new(),
        }
    }

    fn conn(&mut self) -> Option<&Connection> {
        if self.conn.is_none() {
            self.conn = Connection::session().ok();
        }
        self.conn.as_ref()
    }

    /// Every MPRIS player on the bus (VLC excluded), in bus-name order so keys stay stable.
    fn players(&mut self) -> Vec<Player> {
        let Some(conn) = self.conn() else {
            return Vec::new();
        };
        let Ok(dbus) = DBusProxy::new(conn) else {
            self.conn = None;
            return Vec::new();
        };
        let Ok(names) = dbus.list_names() else {
            self.conn = None;
            return Vec::new();
        };
        let mut buses: Vec<String> = names
            .into_iter()
            .map(|n| n.to_string())
            .filter(|n| n.starts_with(PREFIX))
            .collect();
        buses.sort();
        let conn = self.conn.as_ref().unwrap();
        buses
            .into_iter()
            .filter(|bus| !app_name(bus).eq_ignore_ascii_case("vlc"))
            .filter_map(|bus| {
                let props = zbus::blocking::fdo::PropertiesProxy::builder(conn)
                    .destination(bus.clone())
                    .ok()?
                    .path(PATH)
                    .ok()?
                    .build()
                    .ok()?;
                let all = props
                    .get_all(PLAYER.try_into().ok()?)
                    .ok()?;
                Some(Player {
                    app: app_name(&bus),
                    raw: raw_from(&all),
                    bus,
                })
            })
            .collect()
    }

    fn proxy(&self, bus: &str) -> Option<Proxy<'static>> {
        Proxy::new(
            self.conn.as_ref()?,
            bus.to_string(),
            PATH,
            PLAYER,
        )
        .ok()
    }

    /// The player on show and the others with their keys.
    fn pick(&mut self) -> (Option<(Player, String)>, Vec<(Player, String)>) {
        let mut list = self.players();
        if list.is_empty() {
            return (None, Vec::new());
        }
        let apps: Vec<String> = list.iter().map(|p| p.app.clone()).collect();
        let keys = session_keys(&apps);
        let focus = FOCUS_KEY.lock().ok().and_then(|f| f.clone());
        if focus.as_ref().is_some_and(|f| !keys.contains(f)) {
            if let Ok(mut f) = FOCUS_KEY.lock() {
                *f = None;
            }
        }
        // Without a pick: the first player that is playing, else the first with a title.
        let preferred = list
            .iter()
            .position(|p| p.raw.status == "Playing")
            .or_else(|| list.iter().position(|p| !p.raw.title.is_empty()));
        let current = preferred.map(|k| apps[k].as_str());
        let shown = choose_session(&keys, &apps, current, focus.as_deref()).unwrap_or(0);
        let chosen = list.remove(shown);
        let mut keys = keys;
        let key = keys.remove(shown);
        (Some((chosen, key)), list.into_iter().zip(keys).collect())
    }

    fn art_for(&mut self, url: &str) -> Option<String> {
        if url.is_empty() {
            return None;
        }
        if self.art.len() > 32 {
            self.art.clear();
        }
        let entry = self.art.entry(url.to_string()).or_insert((None, 0));
        if entry.0.is_none() && entry.1 < MAX_ART_TRIES {
            entry.1 += 1;
            entry.0 = load_art(url);
        }
        entry.0.clone()
    }

    pub fn read(&mut self) -> MediaState {
        let (chosen, rest) = self.pick();
        let Some((player, key)) = chosen else {
            return MediaState::default();
        };
        let mut state = state_from(&player.raw, &player.app, &key);
        state.art = self.art_for(&player.raw.art_url);
        let briefs: Vec<Brief> = rest
            .iter()
            .map(|(p, _)| Brief {
                app: p.app.clone(),
                title: p.raw.title.clone(),
                artist: p.raw.artists.join(", "),
                playing: p.raw.status == "Playing",
            })
            .collect();
        let picked = extra_indices(
            &briefs,
            Some((state.app.as_str(), state.title.as_str(), state.artist.as_str())),
        );
        for k in picked {
            let (p, pkey) = &rest[k];
            let art = self.art_for(&p.raw.art_url);
            state.others.push(Other {
                kind: "system".into(),
                app: p.app.clone(),
                title: p.raw.title.clone(),
                artist: p.raw.artists.join(", "),
                art,
                key: pkey.clone(),
            });
        }
        state
    }

    /// Send a command to the player on show. Players ignore what they can't do.
    pub fn apply(&mut self, cmd: Cmd) {
        let (chosen, _) = self.pick();
        let Some((player, _)) = chosen else {
            return;
        };
        let Some(proxy) = self.proxy(&player.bus) else {
            return;
        };
        let _ = match cmd {
            Cmd::Toggle => proxy.call_method("PlayPause", &()).map(drop),
            Cmd::Next => proxy.call_method("Next", &()).map(drop),
            Cmd::Prev => proxy.call_method("Previous", &()).map(drop),
            Cmd::Seek(ms) => {
                let target = ms as i64 * 1000;
                let now: i64 = proxy.get_property("Position").unwrap_or(player.raw.position_us);
                proxy.call_method("Seek", &(target - now)).map(drop)
            }
            Cmd::Shuffle => match player.raw.shuffle {
                Some(on) => proxy.set_property("Shuffle", !on).map_err(Into::into),
                None => Ok(()),
            },
            Cmd::Repeat => match player.raw.loop_status.as_deref() {
                Some(_) => {
                    let next = match repeat_of(player.raw.loop_status.as_deref()).next() {
                        Repeat::Off => "None",
                        Repeat::All => "Playlist",
                        Repeat::One => "Track",
                    };
                    proxy.set_property("LoopStatus", next).map_err(Into::into)
                }
                None => Ok(()),
            },
            Cmd::Speed(rate) => match player.raw.rate {
                Some(_) => proxy
                    .set_property("Rate", f64::from(rate))
                    .map_err(Into::into),
                None => Ok(()),
            },
            Cmd::Volume(_)
            | Cmd::Stop
            | Cmd::SetVolume(_)
            | Cmd::SwitchSource
            | Cmd::ShowSystem => Ok(()),
        } as Result<(), zbus::Error>;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::{Dict, ObjectPath};

    fn ov(v: Value<'_>) -> OwnedValue {
        OwnedValue::try_from(v).unwrap()
    }

    fn props(title: &str, status: &str) -> HashMap<String, OwnedValue> {
        let mut meta = HashMap::new();
        meta.insert("xesam:title", Value::from(title));
        meta.insert("xesam:artist", Value::from(vec!["Joji", "Someone"]));
        meta.insert("xesam:album", Value::from("Nectar"));
        meta.insert("mpris:length", Value::from(215_000_000i64));
        meta.insert("mpris:artUrl", Value::from("file:///tmp/a%20b.jpg"));
        meta.insert(
            "mpris:trackid",
            Value::from(ObjectPath::try_from("/track/1").unwrap()),
        );
        let dict = Dict::from(meta);
        let mut p = HashMap::new();
        p.insert("PlaybackStatus".into(), ov(Value::from(status)));
        p.insert("Position".into(), ov(Value::from(12_500_000i64)));
        p.insert("CanControl".into(), ov(Value::from(true)));
        p.insert("Shuffle".into(), ov(Value::from(true)));
        p.insert("LoopStatus".into(), ov(Value::from("Playlist")));
        p.insert("Metadata".into(), ov(Value::Dict(dict)));
        p
    }

    #[test]
    fn a_players_answer_becomes_a_media_state() {
        let raw = raw_from(&props("Glimpse of Us", "Playing"));
        assert_eq!(raw.artists, vec!["Joji", "Someone"]);
        let st = state_from(&raw, "spotify", "spotify#0");
        assert!(st.active && st.playing);
        assert_eq!(
            (st.title.as_str(), st.artist.as_str(), st.album.as_str()),
            ("Glimpse of Us", "Joji, Someone", "Nectar")
        );
        assert_eq!((st.position_ms, st.duration_ms), (12_500, 215_000));
        assert!(st.shuffle && st.can_shuffle && st.can_repeat);
        assert_eq!(st.repeat, Repeat::All);
        assert_eq!(st.key, "spotify#0");
        assert_eq!(raw.art_url, "file:///tmp/a%20b.jpg");
    }

    #[test]
    fn a_paused_player_without_modes_offers_no_shuffle_or_repeat() {
        let mut p = props("x", "Paused");
        p.remove("Shuffle");
        p.remove("LoopStatus");
        let st = state_from(&raw_from(&p), "mpv", "mpv#0");
        assert!(!st.playing && !st.can_shuffle && !st.can_repeat);
        assert!(!state_from(&Raw::default(), "a", "a#0").active);
    }

    #[test]
    fn bus_names_become_app_names() {
        assert_eq!(app_name("org.mpris.MediaPlayer2.spotify"), "spotify");
        assert_eq!(app_name("org.mpris.MediaPlayer2.chromium.instance4242"), "chromium");
    }

    #[test]
    fn file_urls_and_image_bytes() {
        assert_eq!(
            file_of("file:///home/me/a%20b.jpg").unwrap(),
            std::path::PathBuf::from("/home/me/a b.jpg")
        );
        assert!(file_of("https://x/y.png").is_none());
        let jpg = [0xff, 0xd8, 0xff, 0xe0, 1, 2];
        assert!(data_url(&jpg).unwrap().starts_with("data:image/jpeg;base64,"));
        assert!(data_url(b"not an image").is_none());
        assert!(data_url(&[]).is_none());
    }

    use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
    use std::sync::Arc;

    struct Fake {
        calls: Arc<AtomicU32>,
        seek: Arc<AtomicI64>,
        status: String,
        title: String,
    }

    #[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
    impl Fake {
        fn play_pause(&self) {
            self.calls.fetch_add(1, Ordering::SeqCst);
        }
        fn next(&self) {
            self.calls.fetch_add(10, Ordering::SeqCst);
        }
        fn seek(&self, offset: i64) {
            self.seek.store(offset, Ordering::SeqCst);
        }
        #[zbus(property)]
        fn playback_status(&self) -> String {
            self.status.clone()
        }
        #[zbus(property)]
        fn position(&self) -> i64 {
            10_000_000
        }
        #[zbus(property)]
        fn can_control(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn metadata(&self) -> HashMap<String, OwnedValue> {
            let mut m = HashMap::new();
            m.insert("xesam:title".to_string(), ov(Value::from(self.title.as_str())));
            m.insert("xesam:artist".to_string(), ov(Value::from(vec!["Band"])));
            m.insert("mpris:length".to_string(), ov(Value::from(200_000_000i64)));
            m
        }
    }

    /// Needs a session bus: run as `dbus-run-session -- cargo test`. Skipped without one.
    #[test]
    fn players_on_the_bus_are_listed_shown_and_controlled() {
        if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
            return;
        }
        let calls = Arc::new(AtomicU32::new(0));
        let seek = Arc::new(AtomicI64::new(0));
        let serve = |name: &str, status: &str, title: &str| {
            zbus::blocking::connection::Builder::session()
                .unwrap()
                .name(name.to_string())
                .unwrap()
                .serve_at(
                    PATH,
                    Fake {
                        calls: calls.clone(),
                        seek: seek.clone(),
                        status: status.into(),
                        title: title.into(),
                    },
                )
                .unwrap()
                .build()
                .unwrap()
        };
        let _a = serve("org.mpris.MediaPlayer2.aaa", "Paused", "Quiet Song");
        let _b = serve("org.mpris.MediaPlayer2.bbb.instance7", "Playing", "Loud Song");
        let _vlc = serve("org.mpris.MediaPlayer2.vlc", "Playing", "VLC is not read here");

        let mut r = Reader::new();
        let st = r.read();
        // The player that is playing is on show; the paused one is not an extra island; VLC is skipped.
        assert_eq!((st.app.as_str(), st.title.as_str()), ("bbb", "Loud Song"));
        assert!(st.playing && st.active);
        assert_eq!(st.artist, "Band");
        assert_eq!(st.duration_ms, 200_000);
        assert_eq!(st.key, "bbb#0");
        assert!(st.others.is_empty());

        r.apply(Cmd::Toggle);
        r.apply(Cmd::Next);
        r.apply(Cmd::Seek(25_000));
        assert_eq!(calls.load(Ordering::SeqCst), 11);
        assert_eq!(seek.load(Ordering::SeqCst), 15_000_000, "relative to the 10 s position");

        // Picking the other one by key.
        *FOCUS_KEY.lock().unwrap() = Some("aaa#0".into());
        let st = r.read();
        assert_eq!(st.title, "Quiet Song");
        assert_eq!(st.others.len(), 1, "the playing one is an extra island");
        *FOCUS_KEY.lock().unwrap() = None;
    }

    #[test]
    fn the_rate_is_read_and_missing_means_normal_speed() {
        let mut p = props("x", "Playing");
        p.insert("Rate".into(), ov(Value::from(1.5f64)));
        let raw = raw_from(&p);
        assert_eq!(raw.rate, Some(1.5));
        assert_eq!(state_from(&raw, "mpv", "mpv#0").rate, 1.5);
        let none = raw_from(&props("x", "Playing"));
        assert_eq!(none.rate, None);
        assert_eq!(state_from(&none, "mpv", "mpv#0").rate, 1.0);
        assert!(state_from(&raw, "mpv", "mpv#0").can_rate == raw.can_control);
        assert!(!state_from(&none, "mpv", "mpv#0").can_rate, "no Rate property, no speed control");
    }
}
