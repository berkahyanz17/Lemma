//! User settings, kept in `%APPDATA%\lemma\config.json` next to the VLC keys.
//! Tauri-free so it can be unit-tested. Changes made from the tray are applied live and
//! written back, leaving every other key in the file (`vlcPort`, `vlcPassword`, ...) untouched.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use serde_json::{json, Map, Value};

const MAX_OFFSET_MS: i64 = 30_000;

/// Look of the island. The UI maps each to a block of CSS variables (src/styles/themes.css).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Default,
    Mint,
    Glossy,
    Vibrant,
    Rose,
    Midnight,
    Ocean,
    Ember,
}

impl Theme {
    pub const ALL: [Theme; 8] = [
        Theme::Default,
        Theme::Mint,
        Theme::Glossy,
        Theme::Vibrant,
        Theme::Rose,
        Theme::Midnight,
        Theme::Ocean,
        Theme::Ember,
    ];

    /// The next one in the list, wrapping around.
    pub fn next(self) -> Theme {
        let at = Theme::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Theme::ALL[(at + 1) % Theme::ALL.len()]
    }

    /// Name in `config.json` and in the UI's `data-theme`.
    pub fn key(self) -> &'static str {
        match self {
            Theme::Default => "default",
            Theme::Mint => "mint",
            Theme::Glossy => "glossy",
            Theme::Vibrant => "vibrant",
            Theme::Rose => "rose",
            Theme::Midnight => "midnight",
            Theme::Ocean => "ocean",
            Theme::Ember => "ember",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Theme::Default => "Default",
            Theme::Mint => "Mint",
            Theme::Glossy => "Glossy",
            Theme::Vibrant => "Vibrant (follows the cover)",
            Theme::Rose => "Rose",
            Theme::Midnight => "Midnight",
            Theme::Ocean => "Deep Ocean",
            Theme::Ember => "Ember",
        }
    }

    pub fn parse(text: &str) -> Option<Theme> {
        let t = text.trim().to_ascii_lowercase();
        // "light" was renamed to "mint": an old config keeps working.
        if t == "light" {
            return Some(Theme::Mint);
        }
        Theme::ALL.into_iter().find(|th| th.key() == t)
    }
}

/// Where the island sits and how extra pills (Up next, ...) are arranged around the main one.
/// Which cover the islands draw (Update 42). Original = the song's own cover, a generated flower
/// when it has none; Flower = always the generated flower; None = no picture, just the note.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CoverMode {
    #[default]
    Original,
    Flower,
    None,
}

impl CoverMode {
    pub const ALL: [CoverMode; 3] = [CoverMode::Original, CoverMode::Flower, CoverMode::None];

    pub fn key(self) -> &'static str {
        match self {
            CoverMode::Original => "original",
            CoverMode::Flower => "flower",
            CoverMode::None => "none",
        }
    }

    pub fn parse(text: &str) -> Option<CoverMode> {
        let t = text.trim().to_ascii_lowercase();
        CoverMode::ALL.into_iter().find(|m| m.key() == t)
    }

    /// The next one in the list, wrapping around.
    pub fn next(self) -> CoverMode {
        let at = CoverMode::ALL.iter().position(|m| *m == self).unwrap_or(0);
        CoverMode::ALL[(at + 1) % CoverMode::ALL.len()]
    }
}

/// Left / Right put the window flush with that screen edge; the others centre it. The pill
/// positions inside the window are the UI's job (src/lib/arrange.ts).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Center,
    Left,
    Right,
    Row,
    Staggered,
    Fan,
}

impl Align {
    pub const ALL: [Align; 6] = [
        Align::Center,
        Align::Left,
        Align::Right,
        Align::Row,
        Align::Staggered,
        Align::Fan,
    ];

    pub fn next(self) -> Self {
        let at = Align::ALL.iter().position(|a| *a == self).unwrap_or(0);
        Align::ALL[(at + 1) % Align::ALL.len()]
    }

    /// For a single island: Centre, Left, Right, and round again. The group layouts count as Centre.
    pub fn next_side(self) -> Self {
        match self {
            Align::Center => Align::Left,
            Align::Left => Align::Right,
            _ => Align::Center,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Align::Left => "Left",
            Align::Center => "Centre",
            Align::Right => "Right",
            Align::Row => "Row",
            Align::Staggered => "Staggered V",
            Align::Fan => "Fan",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
            Align::Row => "row",
            Align::Staggered => "staggered",
            Align::Fan => "fan",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "left" => Some(Align::Left),
            "center" | "centre" => Some(Align::Center),
            "right" => Some(Align::Right),
            "row" => Some(Align::Row),
            "staggered" => Some(Align::Staggered),
            "fan" => Some(Align::Fan),
            _ => None,
        }
    }

    /// Left edge of the window (px, relative to the monitor) for a window `width_px` wide.
    pub fn window_x(self, monitor_w: i32, width_px: i32) -> i32 {
        match self {
            Align::Left => 0,
            Align::Right => monitor_w - width_px,
            _ => (monitor_w - width_px) / 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub lyrics: bool,
    pub covers: bool,
    /// Live equalizer from the system audio (otherwise a decorative animation).
    pub visualizer: bool,
    /// Positive delays the lyrics, negative shows them earlier.
    pub lyrics_offset_ms: i64,
    /// Name of the monitor the island lives on; `None` is the primary one.
    pub monitor: Option<String>,
    pub align: Align,
    /// GitHub repo ("owner/name") the update check looks at. Read from config.json, never written by the app.
    pub update_repo: Option<String>,
    /// The folder the user chose for the library; lyrics and covers go to `<root>\Lemmabase`.
    pub library_root: Option<PathBuf>,
    /// The first-launch question about the library folder has been answered (or skipped).
    pub library_asked: bool,
    /// Save the Spotify / YouTube Music song that is playing into `<root>\Downloaded` (off by default).
    pub downloads: bool,
    /// Clock in the small (compact) pill.
    pub clock: bool,
    /// Show "Up next" (VLC playlist) in the expanded island.
    pub up_next: bool,
    /// The Up next island beside the main one (VLC only).
    pub queue_island: bool,
    /// The Identify island (Lemma logo) beside the main one.
    pub identify_island: bool,
    /// The user's own AcoustID application key (Identify setup), for naming files and for Identify. Never sent to the UI, never written to the repo.
    #[serde(skip)]
    pub acoustid_key: Option<String>,
    /// The user's own Google AI Studio key for the optional Gemini guess in Identify. Same rules as the AcoustID key.
    #[serde(skip)]
    pub gemini_key: Option<String>,
    /// The island ignores the mouse and fades to half while the cursor is over it.
    pub click_through: bool,
    pub theme: Theme,
    /// Which cover the islands draw (original, flower, none).
    pub cover_mode: CoverMode,
    /// Animated background of the full-screen lyrics: the file (video or picture), how strong it
    /// shows (0..100), how much it is darkened (0..100), blur in px, and how it fills the screen.
    pub bg_file: Option<PathBuf>,
    pub bg_opacity: u8,
    pub bg_dim: u8,
    pub bg_blur: u8,
    pub bg_fit: crate::background::Fit,
    /// The wheel was used over the island once, so the "Scroll to change volume" hint stays away.
    pub volume_hint_seen: bool,
    /// Hotkey overrides from config.json (`"hotkeys": {"retry": "Ctrl+Alt+F5"}`). Read only, never written by the app.
    pub hotkeys: std::collections::BTreeMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            lyrics: true,
            covers: true,
            visualizer: true,
            lyrics_offset_ms: 0,
            monitor: None,
            align: Align::Center,
            update_repo: None,
            library_root: None,
            library_asked: false,
            downloads: false,
            clock: true,
            up_next: true,
            queue_island: true,
            identify_island: true,
            acoustid_key: None,
            gemini_key: None,
            click_through: false,
            theme: Theme::Default,
            cover_mode: CoverMode::Original,
            bg_file: None,
            bg_opacity: crate::background::DEFAULT_OPACITY,
            bg_dim: crate::background::DEFAULT_DIM,
            bg_blur: 0,
            bg_fit: crate::background::Fit::Fill,
            volume_hint_seen: false,
            hotkeys: Default::default(),
        }
    }
}

impl Config {
    pub fn from_json(v: &Value) -> Self {
        let mut c = Config::default();
        if let Some(b) = v.get("lyrics").and_then(Value::as_bool) {
            c.lyrics = b;
        }
        if let Some(b) = v.get("covers").and_then(Value::as_bool) {
            c.covers = b;
        }
        if let Some(b) = v.get("visualizer").and_then(Value::as_bool) {
            c.visualizer = b;
        }
        if let Some(o) = v.get("lyricsOffsetMs").and_then(Value::as_i64) {
            c.lyrics_offset_ms = o.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS);
        }
        if let Some(m) = v
            .get("monitor")
            .and_then(Value::as_str)
            .filter(|m| !m.is_empty())
        {
            c.monitor = Some(m.to_string());
        }
        if let Some(r) = v
            .get("updateRepo")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|r| crate::update::updater::valid_repo(r))
        {
            c.update_repo = Some(r.to_string());
        }
        if let Some(r) = v
            .get("libraryRoot")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|r| !r.is_empty())
        {
            c.library_root = Some(PathBuf::from(r));
        }
        if let Some(b) = v.get("libraryAsked").and_then(Value::as_bool) {
            c.library_asked = b;
        }
        if let Some(b) = v.get("downloads").and_then(Value::as_bool) {
            c.downloads = b;
        }
        if let Some(b) = v.get("upNext").and_then(Value::as_bool) {
            c.up_next = b;
        }
        if let Some(b) = v.get("queueIsland").and_then(Value::as_bool) {
            c.queue_island = b;
        }
        if let Some(b) = v.get("identifyIsland").and_then(Value::as_bool) {
            c.identify_island = b;
        }
        if let Some(t) = v
            .get("acoustidKey")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            c.acoustid_key = Some(t.to_string());
        }
        if let Some(t) = v
            .get("geminiKey")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            c.gemini_key = Some(t.to_string());
        }
        if let Some(b) = v.get("clock").and_then(Value::as_bool) {
            c.clock = b;
        }
        if let Some(b) = v.get("clickThrough").and_then(Value::as_bool) {
            c.click_through = b;
        }
        if let Some(b) = v.get("volumeHintSeen").and_then(Value::as_bool) {
            c.volume_hint_seen = b;
        }
        if let Some(t) = v
            .get("theme")
            .and_then(Value::as_str)
            .and_then(Theme::parse)
        {
            c.theme = t;
        }
        if let Some(m) = v
            .get("coverMode")
            .and_then(Value::as_str)
            .and_then(CoverMode::parse)
        {
            c.cover_mode = m;
        }
        if let Some(p) = v
            .get("bgFile")
            .and_then(Value::as_str)
            .filter(|p| !p.trim().is_empty())
        {
            c.bg_file = Some(PathBuf::from(p));
        }
        if let Some(n) = v.get("bgOpacity").and_then(Value::as_i64) {
            c.bg_opacity = crate::background::clamp_percent(n);
        }
        if let Some(n) = v.get("bgDim").and_then(Value::as_i64) {
            c.bg_dim = crate::background::clamp_percent(n);
        }
        if let Some(n) = v.get("bgBlur").and_then(Value::as_i64) {
            c.bg_blur = crate::background::clamp_blur(n);
        }
        if let Some(f) = v
            .get("bgFit")
            .and_then(Value::as_str)
            .and_then(crate::background::Fit::parse)
        {
            c.bg_fit = f;
        }
        if let Some(map) = v.get("hotkeys").and_then(Value::as_object) {
            for (k, val) in map {
                if let Some(text) = val.as_str() {
                    c.hotkeys.insert(k.clone(), text.to_string());
                }
            }
        }
        if let Some(a) = v
            .get("align")
            .and_then(Value::as_str)
            .and_then(Align::parse)
        {
            c.align = a;
        }
        c
    }

    /// The keys this config owns, as written to the file. `monitor: null` removes the key.
    fn patch(&self) -> Vec<(&'static str, Value)> {
        vec![
            ("lyrics", json!(self.lyrics)),
            ("covers", json!(self.covers)),
            ("visualizer", json!(self.visualizer)),
            ("lyricsOffsetMs", json!(self.lyrics_offset_ms)),
            (
                "monitor",
                self.monitor.as_ref().map_or(Value::Null, |m| json!(m)),
            ),
            ("align", json!(self.align.key())),
            (
                "libraryRoot",
                self.library_root
                    .as_ref()
                    .map_or(Value::Null, |r| json!(r.to_string_lossy())),
            ),
            ("libraryAsked", json!(self.library_asked)),
            ("downloads", json!(self.downloads)),
            ("clock", json!(self.clock)),
            ("upNext", json!(self.up_next)),
            ("queueIsland", json!(self.queue_island)),
            ("identifyIsland", json!(self.identify_island)),
            (
                "acoustidKey",
                self.acoustid_key.as_ref().map_or(Value::Null, |t| json!(t)),
            ),
            (
                "geminiKey",
                self.gemini_key.as_ref().map_or(Value::Null, |t| json!(t)),
            ),
            ("clickThrough", json!(self.click_through)),
            ("theme", json!(self.theme.key())),
            ("coverMode", json!(self.cover_mode.key())),
            (
                "bgFile",
                self.bg_file
                    .as_ref()
                    .map_or(Value::Null, |p| json!(p.to_string_lossy())),
            ),
            ("bgOpacity", json!(self.bg_opacity)),
            ("bgDim", json!(self.bg_dim)),
            ("bgBlur", json!(self.bg_blur)),
            ("bgFit", json!(self.bg_fit.key())),
            ("volumeHintSeen", json!(self.volume_hint_seen)),
        ]
    }
}

/// Merge `patch` into the JSON object stored at `path` (creating it), keeping other keys.
/// A `null` value deletes the key. Written to a temp file first so a crash can't truncate the config.
pub fn save_patch(path: &Path, patch: &[(&str, Value)]) -> io::Result<()> {
    let mut obj: Map<String, Value> = fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    for (k, v) in patch {
        if v.is_null() {
            obj.remove(*k);
        } else {
            obj.insert((*k).to_string(), v.clone());
        }
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(&Value::Object(obj))?)?;
    fs::rename(&tmp, path)
}

/// Shared, live settings. Registered as Tauri state.
pub struct Settings {
    config: Mutex<Config>,
    path: Option<PathBuf>,
}

impl Settings {
    pub fn load() -> Self {
        let path = crate::shell::paths::app_dir().map(|d| d.join("config.json"));
        Self::from_path(path)
    }

    pub fn from_path(path: Option<PathBuf>) -> Self {
        let config = path
            .as_ref()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|v| Config::from_json(&v))
            .unwrap_or_default();
        Self {
            config: Mutex::new(config),
            path,
        }
    }

    pub fn get(&self) -> Config {
        self.config.lock().map(|c| c.clone()).unwrap_or_default()
    }

    /// Change the settings, save them, and return the new values. A failed save still applies
    /// the change for this run.
    pub fn update(&self, f: impl FnOnce(&mut Config)) -> Config {
        let Ok(mut guard) = self.config.lock() else {
            return Config::default();
        };
        f(&mut guard);
        guard.lyrics_offset_ms = guard.lyrics_offset_ms.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS);
        if let Some(path) = &self.path {
            let _ = save_patch(path, &guard.patch());
        }
        guard.clone()
    }
}

/// Ctrl+Alt+I: both islands, identify only, queue only, neither, and round again.
/// Takes and returns `(queue, identify)`.
pub fn islands_next(queue: bool, identify: bool) -> (bool, bool) {
    match (queue, identify) {
        (true, true) => (false, true),
        (false, true) => (true, false),
        (true, false) => (false, false),
        (false, false) => (true, true),
    }
}

/// Next monitor in a cycle: `names` are the monitors in system order, `current` the saved name.
/// Unknown or missing `current` counts as the first (primary) one. Returns the name to save.
pub fn next_monitor(names: &[String], current: Option<&str>) -> Option<String> {
    if names.len() < 2 {
        return None;
    }
    let at = current
        .and_then(|c| names.iter().position(|n| n == c))
        .unwrap_or(0);
    Some(names[(at + 1) % names.len()].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lemma-settings-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d.join("config.json")
    }

    #[test]
    fn defaults_when_nothing_is_set() {
        assert_eq!(Config::from_json(&json!({})), Config::default());
    }

    #[test]
    fn reads_every_key_and_clamps_the_offset() {
        let c = Config::from_json(&json!({
            "lyrics": false, "covers": false, "visualizer": false, "lyricsOffsetMs": 999999,
            "monitor": "\\\\.\\DISPLAY2", "align": "right"
        }));
        assert!(!c.lyrics && !c.covers && !c.visualizer);
        assert_eq!(c.lyrics_offset_ms, 30_000);
        assert_eq!(c.monitor.as_deref(), Some("\\\\.\\DISPLAY2"));
        assert_eq!(c.align, Align::Right);
    }

    #[test]
    fn update_repo_is_read_but_only_when_valid_and_never_written() {
        let c = Config::from_json(&json!({"updateRepo": " me/lemma "}));
        assert_eq!(c.update_repo.as_deref(), Some("me/lemma"));
        assert_eq!(
            Config::from_json(&json!({"updateRepo": "not a repo"})).update_repo,
            None
        );

        let path = tmp("repo");
        fs::write(&path, r#"{"updateRepo": "me/lemma"}"#).unwrap();
        let s = Settings::from_path(Some(path.clone()));
        s.update(|c| c.covers = false);
        let v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            v["updateRepo"], "me/lemma",
            "saving other settings keeps it"
        );
    }

    #[test]
    fn the_library_folder_is_remembered_and_can_be_cleared() {
        let path = tmp("library");
        fs::write(&path, r#"{"vlcPassword": "pw"}"#).unwrap();
        let s = Settings::from_path(Some(path.clone()));
        assert_eq!(s.get().library_root, None);
        assert!(!s.get().library_asked);

        s.update(|c| {
            c.library_root = Some(PathBuf::from("E:/Music Arch"));
            c.library_asked = true;
        });
        let again = Settings::from_path(Some(path.clone())).get();
        assert_eq!(again.library_root, Some(PathBuf::from("E:/Music Arch")));
        assert!(again.library_asked);

        s.update(|c| c.library_root = None);
        let v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(
            v.get("libraryRoot").is_none(),
            "cleared means the key is removed"
        );
        assert_eq!(v["libraryAsked"], true);
        assert_eq!(v["vlcPassword"], "pw");
        assert_eq!(
            Config::from_json(&json!({"libraryRoot": "  "})).library_root,
            None
        );
    }

    #[test]
    fn downloads_are_off_until_turned_on_and_stay_saved() {
        let path = tmp("downloads");
        let s = Settings::from_path(Some(path.clone()));
        assert!(!s.get().downloads);
        s.update(|c| c.downloads = true);
        assert!(Settings::from_path(Some(path)).get().downloads);
    }

    #[test]
    fn an_old_subtitles_key_is_ignored_and_left_alone() {
        let path = tmp("oldsubs");
        fs::write(&path, r#"{"subtitles": true, "vlcPassword": "pw"}"#).unwrap();
        let s = Settings::from_path(Some(path.clone()));
        s.update(|c| c.clock = false);
        let v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["vlcPassword"], "pw");
        assert_eq!(v["clock"], false);
    }

    #[test]
    fn volume_hint_is_pending_until_seen_and_then_persists() {
        assert!(!Config::default().volume_hint_seen);
        let path = tmp("volhint");
        let s = Settings::from_path(Some(path.clone()));
        s.update(|c| c.volume_hint_seen = true);
        assert!(Settings::from_path(Some(path)).get().volume_hint_seen);
    }

    #[test]
    fn up_next_is_on_by_default_and_can_be_turned_off() {
        let path = tmp("upnext");
        let s = Settings::from_path(Some(path.clone()));
        assert!(s.get().up_next);
        s.update(|c| c.up_next = false);
        assert!(!Settings::from_path(Some(path)).get().up_next);
    }

    #[test]
    fn clock_is_on_and_click_through_off_by_default_and_both_persist() {
        let path = tmp("clock");
        let s = Settings::from_path(Some(path.clone()));
        assert!(s.get().clock);
        assert!(!s.get().click_through);
        s.update(|c| {
            c.clock = false;
            c.click_through = true;
        });
        let again = Settings::from_path(Some(path)).get();
        assert!(!again.clock && again.click_through);
    }

    #[test]
    fn hotkey_overrides_are_read_but_never_written() {
        let c =
            Config::from_json(&json!({"hotkeys": {"retry": "Ctrl+Alt+F5", "pin": "", "bad": 3}}));
        assert_eq!(
            c.hotkeys.get("retry").map(String::as_str),
            Some("Ctrl+Alt+F5")
        );
        assert_eq!(c.hotkeys.get("pin").map(String::as_str), Some(""));
        assert!(!c.hotkeys.contains_key("bad"));

        let path = tmp("hotkeys");
        fs::write(&path, r#"{"hotkeys": {"retry": "Ctrl+Alt+F5"}}"#).unwrap();
        let s = Settings::from_path(Some(path.clone()));
        s.update(|c| c.covers = false);
        let v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            v["hotkeys"]["retry"], "Ctrl+Alt+F5",
            "saving other settings keeps them"
        );
    }

    #[test]
    fn ignores_wrong_types_and_empty_monitor() {
        let c = Config::from_json(
            &json!({"lyrics": "yes", "monitor": "", "align": "diagonal", "lyricsOffsetMs": "x"}),
        );
        assert_eq!(c, Config::default());
    }

    #[test]
    fn saving_keeps_the_vlc_keys_and_removes_a_cleared_monitor() {
        let path = tmp("keep");
        fs::write(
            &path,
            r#"{"vlcPort": 8080, "vlcPassword": "secret", "monitor": "OLD"}"#,
        )
        .unwrap();
        let s = Settings::from_path(Some(path.clone()));
        assert_eq!(s.get().monitor.as_deref(), Some("OLD"));
        s.update(|c| {
            c.monitor = None;
            c.lyrics_offset_ms = -250;
            c.align = Align::Left;
        });
        let v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["vlcPort"], 8080);
        assert_eq!(v["vlcPassword"], "secret");
        assert_eq!(v["lyricsOffsetMs"], -250);
        assert_eq!(v["align"], "left");
        assert!(v.get("monitor").is_none());
        // and it round-trips
        assert_eq!(Settings::from_path(Some(path)).get().lyrics_offset_ms, -250);
    }

    #[test]
    fn creates_the_file_and_survives_garbage() {
        let path = tmp("fresh");
        let s = Settings::from_path(Some(path.clone()));
        s.update(|c| c.covers = false);
        assert!(path.exists());
        fs::write(&path, "{ not json").unwrap();
        let s = Settings::from_path(Some(path.clone()));
        assert_eq!(s.get(), Config::default());
        s.update(|c| c.lyrics = false);
        assert!(serde_json::from_str::<Value>(&fs::read_to_string(&path).unwrap()).is_ok());
    }

    #[test]
    fn offset_is_clamped_on_update() {
        let s = Settings::from_path(None);
        assert_eq!(
            s.update(|c| c.lyrics_offset_ms = 10_000_000)
                .lyrics_offset_ms,
            30_000
        );
    }

    #[test]
    fn layouts_cycle_through_all_six_in_order() {
        let mut a = Align::Center;
        let mut seen = vec![a];
        for _ in 0..5 {
            a = a.next();
            seen.push(a);
        }
        assert_eq!(seen, Align::ALL.to_vec());
        assert_eq!(Align::Fan.next(), Align::Center);
        for a in Align::ALL {
            assert_eq!(Align::parse(a.key()), Some(a));
        }
    }

    #[test]
    fn a_single_island_cycles_centre_left_right() {
        assert_eq!(Align::Center.next_side(), Align::Left);
        assert_eq!(Align::Left.next_side(), Align::Right);
        assert_eq!(Align::Right.next_side(), Align::Center);
        assert_eq!(Align::Fan.next_side(), Align::Center);
    }

    #[test]
    fn the_window_hugs_an_edge_or_is_centred() {
        assert_eq!(Align::Left.window_x(1920, 860), 0);
        assert_eq!(Align::Right.window_x(1920, 860), 1060);
        for a in [Align::Center, Align::Row, Align::Staggered, Align::Fan] {
            assert_eq!(a.window_x(1920, 860), 530);
        }
    }

    #[test]
    fn the_islands_key_cycles_both_identify_queue_none() {
        let mut s = (true, true);
        let mut seen = vec![s];
        for _ in 0..4 {
            s = islands_next(s.0, s.1);
            seen.push(s);
        }
        assert_eq!(
            seen,
            vec![
                (true, true),
                (false, true),
                (true, false),
                (false, false),
                (true, true)
            ]
        );
    }

    #[test]
    fn the_acoustid_key_is_saved_cleared_and_kept_out_of_the_ui_json() {
        let path = tmp("acoustid");
        let s = Settings::from_path(Some(path.clone()));
        assert_eq!(s.get().acoustid_key, None);
        s.update(|c| c.acoustid_key = Some("k3y".into()));
        let again = Settings::from_path(Some(path.clone())).get();
        assert_eq!(again.acoustid_key.as_deref(), Some("k3y"));
        let ui = serde_json::to_string(&again).unwrap();
        assert!(
            !ui.contains("k3y") && !ui.contains("acoustid"),
            "the UI never sees the key: {ui}"
        );
        s.update(|c| c.acoustid_key = None);
        let v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(v.get("acoustidKey").is_none());
    }

    #[test]
    fn the_queue_island_is_on_by_default_and_persists() {
        let path = tmp("queue");
        let s = Settings::from_path(Some(path.clone()));
        assert!(s.get().queue_island);
        s.update(|c| c.queue_island = false);
        assert!(!Settings::from_path(Some(path)).get().queue_island);
    }

    #[test]
    fn monitor_cycle() {
        let names: Vec<String> = ["A", "B", "C"].iter().map(|s| s.to_string()).collect();
        assert_eq!(next_monitor(&names, None).as_deref(), Some("B"));
        assert_eq!(next_monitor(&names, Some("B")).as_deref(), Some("C"));
        assert_eq!(next_monitor(&names, Some("C")).as_deref(), Some("A"));
        assert_eq!(next_monitor(&names, Some("gone")).as_deref(), Some("B"));
        assert_eq!(next_monitor(&names[..1], None), None);
    }

    #[test]
    fn themes_cycle_parse_and_persist() {
        assert_eq!(Theme::default(), Theme::Default);
        let mut t = Theme::Default;
        for _ in 0..Theme::ALL.len() {
            t = t.next();
        }
        assert_eq!(
            t,
            Theme::Default,
            "cycling all of them comes back to the start"
        );
        assert_eq!(Theme::Ember.next(), Theme::Default);
        for th in Theme::ALL {
            assert_eq!(Theme::parse(th.key()), Some(th));
        }
        assert_eq!(Theme::parse(" Mint "), Some(Theme::Mint));
        assert_eq!(
            Theme::parse("light"),
            Some(Theme::Mint),
            "the old name of Mint still loads"
        );
        assert_eq!(Theme::parse("ocean"), Some(Theme::Ocean));
        assert_eq!(Theme::Ocean.label(), "Deep Ocean");
        assert_eq!(Theme::parse("neon"), None);
        let c = Config::from_json(&json!({"theme": "neon"}));
        assert_eq!(c.theme, Theme::Default, "an unknown name keeps the default");
        let c = Config::from_json(&json!({"theme": "midnight"}));
        assert_eq!(c.theme, Theme::Midnight);
        assert!(c
            .patch()
            .iter()
            .any(|(k, v)| *k == "theme" && v == &json!("midnight")));
    }

    #[test]
    fn the_cover_mode_is_read_cycled_and_saved() {
        assert_eq!(CoverMode::default(), CoverMode::Original);
        assert_eq!(Config::from_json(&json!({})).cover_mode, CoverMode::Original);
        assert_eq!(Config::from_json(&json!({"coverMode": "banana"})).cover_mode, CoverMode::Original);
        let c = Config::from_json(&json!({"coverMode": " Flower "}));
        assert_eq!(c.cover_mode, CoverMode::Flower);
        assert!(c.patch().iter().any(|(k, v)| *k == "coverMode" && v == &json!("flower")));
        let mut m = CoverMode::Original;
        let mut seen = vec![];
        for _ in 0..3 {
            m = m.next();
            seen.push(m);
        }
        assert_eq!(seen, [CoverMode::Flower, CoverMode::None, CoverMode::Original]);
    }

    #[test]
    fn the_background_settings_are_read_clamped_and_saved() {
        let d = Config::from_json(&json!({}));
        assert_eq!((d.bg_file.clone(), d.bg_opacity, d.bg_dim, d.bg_blur), (None, 70, 35, 0));
        assert_eq!(d.bg_fit, crate::background::Fit::Fill);
        let c = Config::from_json(&json!({
            "bgFile": "/v/loop.mp4", "bgOpacity": 150, "bgDim": -3, "bgBlur": 99, "bgFit": "center"
        }));
        assert_eq!(c.bg_file.as_deref(), Some(Path::new("/v/loop.mp4")));
        assert_eq!((c.bg_opacity, c.bg_dim, c.bg_blur), (100, 0, 40));
        assert_eq!(c.bg_fit, crate::background::Fit::Center);
        let blank = Config::from_json(&json!({"bgFile": "  "}));
        assert_eq!(blank.bg_file, None);
        let patch = c.patch();
        assert!(patch.iter().any(|(k, v)| *k == "bgFile" && v == &json!("/v/loop.mp4")));
        assert!(patch.iter().any(|(k, v)| *k == "bgFit" && v == &json!("center")));
        assert!(d.patch().iter().any(|(k, v)| *k == "bgFile" && v.is_null()), "no file removes the key");
    }
}
