//! VLC source via VLC's built-in HTTP interface. VLC 3.x doesn't publish to the
//! Windows media session, so Lemma talks to it directly on localhost.
//!
//! std-only HTTP/1.1 client: the only server it ever talks to is 127.0.0.1.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::Value;

use crate::media::model::{Cmd, MediaState, Repeat};

const CONNECT_TIMEOUT: Duration = Duration::from_millis(250);
const IO_TIMEOUT: Duration = Duration::from_millis(1500);
const MAX_BODY: usize = 8 * 1024 * 1024;
const MAX_ART_TRIES: u32 = 10;
const MAX_FILE_TRIES: u32 = 3;
/// After a failed request (VLC closed, wrong password, ...) don't try again for
/// this long. A refused connection can block for the whole connect timeout on
/// Windows, which would otherwise stall the media thread on every poll.
const RETRY_AFTER_FAILURE: Duration = Duration::from_secs(2);

#[derive(Clone, Debug)]
pub struct Config {
    pub port: u16,
    pub password: String,
}

impl Config {
    /// Reads `%APPDATA%\lemma\config.json` (`~/.config/lemma/config.json` elsewhere).
    /// On first run a template is written there. `LEMMA_VLC_PASSWORD` overrides the file.
    pub fn load() -> Self {
        let mut cfg = Config {
            port: 8080,
            password: String::new(),
        };
        if let Some(path) = config_path() {
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    if let Ok(v) = serde_json::from_str::<Value>(&text) {
                        if let Some(p) = v
                            .get("vlcPort")
                            .and_then(Value::as_u64)
                            .and_then(|p| u16::try_from(p).ok())
                        {
                            cfg.port = p;
                        }
                        if let Some(s) = v.get("vlcPassword").and_then(Value::as_str) {
                            cfg.password = s.to_string();
                        }
                    }
                }
                Err(_) => {
                    if let Some(dir) = path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let _ = std::fs::write(
                        &path,
                        "{\n  \"vlcPort\": 8080,\n  \"vlcPassword\": \"\"\n}\n",
                    );
                }
            }
        }
        // ISLAND_VLC_PASSWORD is the name from before the app was renamed.
        if let Ok(pw) =
            std::env::var("LEMMA_VLC_PASSWORD").or_else(|_| std::env::var("ISLAND_VLC_PASSWORD"))
        {
            cfg.password = pw;
        }
        cfg
    }
}

fn config_path() -> Option<PathBuf> {
    Some(crate::shell::paths::app_dir()?.join("config.json"))
}

/// What the last request to VLC's web interface told us.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// Nothing answered on the port (VLC closed, web interface off, wrong port).
    Down,
    /// Answered normally.
    Ok,
    /// Something answered but wants a different password (HTTP 401).
    BadPassword,
}

impl Link {
    pub fn as_str(self) -> &'static str {
        match self {
            Link::Down => "down",
            Link::Ok => "ok",
            Link::BadPassword => "password",
        }
    }

    pub fn to_u8(self) -> u8 {
        self as u8
    }
}

const MAX_PASSWORD_LEN: usize = 200;

/// Check and store the connection settings entered in the UI. The returned text is shown to the user.
pub fn save_connection(port: u32, password: &str) -> Result<(), String> {
    let path = config_path().ok_or_else(|| "Can't find the settings folder.".to_string())?;
    save_connection_at(&path, port, password)
}

fn save_connection_at(path: &std::path::Path, port: u32, password: &str) -> Result<(), String> {
    let port = u16::try_from(port)
        .ok()
        .filter(|p| *p != 0)
        .ok_or_else(|| "The port must be a number from 1 to 65535.".to_string())?;
    if password.chars().count() > MAX_PASSWORD_LEN || password.chars().any(char::is_control) {
        return Err(
            "That password can't be used (too long, or it contains control characters).".into(),
        );
    }
    crate::shell::settings::save_patch(
        path,
        &[
            ("vlcPort", serde_json::json!(port)),
            ("vlcPassword", serde_json::json!(password)),
        ],
    )
    .map_err(|e| format!("Couldn't save the settings: {e}"))
}

pub struct Vlc {
    cfg: Config,
    track_key: String,
    art: Option<String>,
    art_tries: u32,
    /// Full path of the playing file, from the playlist (status.json only has the name).
    file: Option<PathBuf>,
    file_tries: u32,
    /// Set after a failed request; no requests are made before this instant.
    retry_at: Option<Instant>,
    link: Link,
    /// The repeat state at the last read, so one press can move to the next one.
    repeat: Repeat,
}

/// VLC's volume runs 0..=512, where 256 is 100%. One wheel notch moves it by about 5%.
const VOLUME_STEP: i32 = 13;

/// VLC's `volume` command for a number of steps (positive = louder). `+` is sent as `%2B` so the
/// web server doesn't read it as a space.
pub fn volume_path(steps: i32) -> String {
    let by = steps.saturating_mul(VOLUME_STEP);
    let val = if by >= 0 {
        format!("%2B{by}")
    } else {
        by.to_string()
    };
    format!("/requests/status.json?command=volume&val={val}")
}

/// VLC's raw volume (0..=512, 256 = 100%) as a percent, capped at 200.
fn volume_percent(raw: f64) -> u8 {
    (raw.max(0.0) * 100.0 / 256.0).round().min(200.0) as u8
}

impl Vlc {
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            track_key: String::new(),
            art: None,
            art_tries: 0,
            file: None,
            file_tries: 0,
            retry_at: None,
            link: Link::Down,
            repeat: Repeat::Off,
        }
    }

    /// How the last request went.
    pub fn link(&self) -> Link {
        self.link
    }

    /// Use new connection settings (port, password) from now on, and ask again right away.
    pub fn reconfigure(&mut self, cfg: Config) {
        *self = Self::new(cfg);
    }

    /// Current VLC state, or None when VLC isn't running, isn't reachable,
    /// rejects the password, or is stopped.
    pub fn read(&mut self) -> Option<MediaState> {
        if self.retry_at.is_some_and(|t| Instant::now() < t) {
            return None;
        }
        let resp = match http_get(&self.cfg, "/requests/status.json") {
            Some(r) if r.status == 200 => r,
            other => {
                self.link = match other {
                    Some(r) if r.status == 401 => Link::BadPassword,
                    _ => Link::Down,
                };
                self.retry_at = Some(Instant::now() + RETRY_AFTER_FAILURE);
                return None;
            }
        };
        self.link = Link::Ok;
        self.retry_at = None;
        let json: Value = serde_json::from_slice(&resp.body).ok()?;
        let st = parse_status(&json)?;

        self.repeat = st.repeat;
        if st.key != self.track_key {
            self.track_key = st.key.clone();
            self.art = None;
            self.art_tries = 0;
            self.file = None;
            self.file_tries = 0;
        }
        if self.art.is_none() && self.art_tries < MAX_ART_TRIES {
            self.art_tries += 1;
            self.art = self.fetch_art();
        }
        if self.file.is_none() && self.file_tries < MAX_FILE_TRIES {
            self.file_tries += 1;
            self.file = self.fetch_file(st.plid);
        }

        Some(MediaState {
            active: true,
            title: st.title,
            artist: st.artist,
            album: st.album,
            app: "VLC".into(),
            playing: st.playing,
            position_ms: st.position_ms,
            duration_ms: st.duration_ms,
            art: self.art.clone(),
            track_key: String::new(),
            sources: 0,
            shuffle: st.shuffle,
            repeat: st.repeat,
            can_shuffle: true,
            can_repeat: true,
            volume: st.volume,
            rate: st.rate,
            can_rate: true,
            up_next: Vec::new(),
            others: Vec::new(),
            key: "VLC#0".into(),
            file: self.file.clone(),
        })
    }

    pub fn apply(&mut self, cmd: Cmd) {
        let path = match cmd {
            Cmd::Toggle => "/requests/status.json?command=pl_pause".to_string(),
            Cmd::Next => "/requests/status.json?command=pl_next".to_string(),
            Cmd::Prev => "/requests/status.json?command=pl_previous".to_string(),
            Cmd::Seek(ms) => format!("/requests/status.json?command=seek&val={}", ms / 1000),
            Cmd::Shuffle => "/requests/status.json?command=pl_random".to_string(),
            Cmd::Stop => "/requests/status.json?command=pl_stop".to_string(),
            Cmd::Speed(rate) => format!(
                "/requests/status.json?command=rate&val={}",
                rate.clamp(0.25, 4.0)
            ),
            Cmd::Volume(steps) => volume_path(steps),
            Cmd::SetVolume(raw) => format!(
                "/requests/status.json?command=volume&val={}",
                raw.clamp(0, 512)
            ),
            Cmd::Repeat => {
                // Two toggles make three states; send what moves it on by one, and remember where it is
                // until the next read says so.
                for command in self.repeat.press_commands() {
                    let _ = http_get(
                        &self.cfg,
                        &format!("/requests/status.json?command={command}"),
                    );
                }
                self.repeat = match self.repeat {
                    Repeat::Off => Repeat::All,
                    Repeat::All => Repeat::One,
                    Repeat::One => Repeat::Off,
                };
                return;
            }
            Cmd::SwitchSource | Cmd::ShowSystem => return,
        };
        let _ = http_get(&self.cfg, &path);
    }

    fn fetch_art(&self) -> Option<String> {
        let resp = http_get(&self.cfg, "/art")?;
        if resp.status != 200 || resp.body.is_empty() {
            return None;
        }
        let mime = if resp.content_type.starts_with("image/") {
            resp.content_type.as_str()
        } else {
            "image/png"
        };
        Some(format!(
            "data:{mime};base64,{}",
            STANDARD.encode(&resp.body)
        ))
    }

    /// Local path of the playing item, if it is a local file (not a stream).
    fn fetch_file(&self, plid: i64) -> Option<PathBuf> {
        let resp = http_get(&self.cfg, "/requests/playlist.json")?;
        if resp.status != 200 {
            return None;
        }
        let json: Value = serde_json::from_slice(&resp.body).ok()?;
        file_uri_to_path(&find_uri(&json, plid)?)
    }
}

/// One local file in VLC's playlist.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaylistItem {
    /// VLC's display name: the title tag, or the file name when there is none.
    pub name: String,
    /// 0 when VLC doesn't know it.
    pub duration_s: u64,
    pub path: PathBuf,
}

/// Every local file in the playlist (streams are skipped), each once, in playlist order.
pub fn playlist_items(root: &Value) -> Vec<PlaylistItem> {
    fn walk(v: &Value, out: &mut Vec<PlaylistItem>) {
        if let Some(path) = v
            .get("uri")
            .and_then(Value::as_str)
            .and_then(file_uri_to_path)
        {
            if !out.iter().any(|i| i.path == path) {
                let duration = v
                    .get("duration")
                    .and_then(Value::as_i64)
                    .unwrap_or(0)
                    .max(0) as u64;
                let name = v
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                out.push(PlaylistItem {
                    name,
                    duration_s: duration,
                    path,
                });
            }
        }
        for child in v
            .get("children")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    walk(root, &mut out);
    out
}

impl Vlc {
    /// The whole playlist, or None when VLC isn't reachable.
    pub fn playlist(&self) -> Option<Vec<PlaylistItem>> {
        let resp = http_get(&self.cfg, "/requests/playlist.json").filter(|r| r.status == 200)?;
        let json: Value = serde_json::from_slice(&resp.body).ok()?;
        Some(playlist_items(&json))
    }
}

/// Display names of the `n` playlist items after the one playing, in playlist order. Empty when the
/// playing file isn't in the list (nothing is guessed) or it is the last one.
pub fn next_names(items: &[PlaylistItem], playing: &std::path::Path, n: usize) -> Vec<String> {
    match items.iter().position(|i| i.path == playing) {
        Some(at) => items[at + 1..items.len().min(at + 1 + n)]
            .iter()
            .map(|i| i.name.clone())
            .collect(),
        None => Vec::new(),
    }
}

/// The playlist leaf with this id, else the one VLC flags as `current`.
fn find_uri(root: &Value, plid: i64) -> Option<String> {
    fn walk(v: &Value, plid: i64, flagged: &mut Option<String>) -> Option<String> {
        if let Some(uri) = v.get("uri").and_then(Value::as_str) {
            let id = v.get("id").and_then(|i| {
                i.as_str()
                    .and_then(|s| s.parse::<i64>().ok())
                    .or_else(|| i.as_i64())
            });
            if plid > 0 && id == Some(plid) {
                return Some(uri.to_string());
            }
            if v.get("current").is_some() && flagged.is_none() {
                *flagged = Some(uri.to_string());
            }
        }
        v.get("children")
            .and_then(Value::as_array)?
            .iter()
            .find_map(|c| walk(c, plid, flagged))
    }
    let mut flagged = None;
    walk(root, plid, &mut flagged).or(flagged)
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// `file:///C:/Music/a%20b.mp3` -> `C:/Music/a b.mp3`; `file://server/share/x.mp3` -> `\\server\share\x.mp3`.
/// Anything that isn't a local or network file (http streams, discs, ...) gives None.
fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.get(..7).filter(|p| p.eq_ignore_ascii_case("file://"))?;
    let rest = &uri[rest.len()..];
    let rest = percent_decode(rest)?;
    if rest.contains('\0') {
        return None;
    }
    let rest = rest.strip_prefix("localhost").unwrap_or(&rest);
    let b = rest.as_bytes();
    if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
        return Some(PathBuf::from(&rest[1..])); // /C:/dir/file
    }
    if rest.starts_with('/') {
        return Some(PathBuf::from(rest)); // POSIX path
    }
    if rest.is_empty() {
        return None;
    }
    Some(PathBuf::from(format!(r"\\{}", rest.replace('/', r"\")))) // server/share/file
}

struct Status {
    title: String,
    artist: String,
    album: String,
    playing: bool,
    position_ms: u64,
    duration_ms: u64,
    key: String,
    /// Playlist id of the playing item (`currentplid`), -1 if VLC didn't say.
    plid: i64,
    shuffle: bool,
    repeat: Repeat,
    volume: u8,
    /// Playback speed (`rate`), 1.0 normal.
    rate: f32,
}

fn parse_status(v: &Value) -> Option<Status> {
    let state = v.get("state")?.as_str()?;
    if state == "stopped" {
        return None;
    }
    let meta = v.pointer("/information/category/meta");
    let text = |k: &str| {
        meta.and_then(|m| m.get(k))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let mut title = text("title");
    if title.is_empty() {
        title = text("filename");
    }
    let artist = text("artist");
    let album = text("album");
    let ms = |k: &str| (v.get(k).and_then(Value::as_f64).unwrap_or(0.0).max(0.0) * 1000.0) as u64;
    let flag = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    let item = v.get("currentplid").and_then(Value::as_i64).unwrap_or(0);

    Some(Status {
        plid: item,
        key: format!("{title}\u{1}{artist}\u{1}{album}\u{1}{item}"),
        title,
        artist,
        album,
        playing: state == "playing",
        position_ms: ms("time"),
        duration_ms: ms("length"),
        shuffle: flag("random"),
        repeat: Repeat::from_flags(flag("loop"), flag("repeat")),
        volume: volume_percent(v.get("volume").and_then(Value::as_f64).unwrap_or(256.0)),
        rate: v
            .get("rate")
            .and_then(Value::as_f64)
            .filter(|r| *r > 0.0)
            .unwrap_or(1.0) as f32,
    })
}

// --- minimal HTTP/1.1 client -------------------------------------------------

struct Response {
    status: u16,
    content_type: String,
    body: Vec<u8>,
}

/// Send one VLC web-interface request (`/requests/status.json?command=...`); true when VLC took it.
pub fn command(cfg: &Config, path: &str) -> bool {
    http_get(cfg, path).is_some_and(|r| r.status == 200)
}

fn http_get(cfg: &Config, path: &str) -> Option<Response> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, cfg.port));
    let mut stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).ok()?;
    stream.set_read_timeout(Some(IO_TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(IO_TIMEOUT)).ok()?;

    // VLC's web interface uses Basic auth with an empty user name.
    let auth = STANDARD.encode(format!(":{}", cfg.password));
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Basic {auth}\r\nConnection: close\r\n\r\n",
        cfg.port
    );
    stream.write_all(request.as_bytes()).ok()?;

    // Read until the response is complete, EOF, or a timeout (VLC may keep the
    // socket open even with Connection: close).
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > MAX_BODY + 16 * 1024 {
                    return None;
                }
                if response_complete(&buf) {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    parse_response(&buf)
}

fn split_head(buf: &[u8]) -> Option<(String, &[u8])> {
    let end = buf.windows(4).position(|w| w == b"\r\n\r\n")?;
    Some((
        String::from_utf8_lossy(&buf[..end]).into_owned(),
        &buf[end + 4..],
    ))
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().skip(1).find_map(|line| {
        let (k, v) = line.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim())
    })
}

fn is_chunked(head: &str) -> bool {
    header(head, "transfer-encoding").is_some_and(|v| v.eq_ignore_ascii_case("chunked"))
}

fn content_length(head: &str) -> Option<usize> {
    header(head, "content-length").and_then(|v| v.parse().ok())
}

fn response_complete(buf: &[u8]) -> bool {
    let Some((head, body)) = split_head(buf) else {
        return false;
    };
    if is_chunked(&head) {
        return body.ends_with(b"0\r\n\r\n");
    }
    content_length(&head).is_some_and(|n| body.len() >= n)
}

fn parse_response(buf: &[u8]) -> Option<Response> {
    let (head, body) = split_head(buf)?;
    let status = head
        .lines()
        .next()?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()?;
    let content_type = header(&head, "content-type").unwrap_or("").to_string();
    let body = if is_chunked(&head) {
        dechunk(body)?
    } else {
        match content_length(&head) {
            Some(n) if n <= body.len() => body[..n].to_vec(),
            _ => body.to_vec(),
        }
    };
    Some(Response {
        status,
        content_type,
        body,
    })
}

fn dechunk(mut data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = data.windows(2).position(|w| w == b"\r\n")?;
        let size_text = std::str::from_utf8(&data[..line_end]).ok()?;
        let size = usize::from_str_radix(size_text.split(';').next()?.trim(), 16).ok()?;
        data = &data[line_end + 2..];
        if size == 0 {
            return Some(out);
        }
        if data.len() < size {
            return None;
        }
        out.extend_from_slice(&data[..size]);
        data = data.get(size + 2..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const STATUS: &str = r#"{"state":"playing","time":51,"length":213,"currentplid":5,
        "information":{"category":{"meta":{"title":"Song","artist":"Band","album":"LP","filename":"song.mp3"}}}}"#;

    const PLAYLIST: &str = r#"{"name":"Playlist","type":"node","id":"1","children":[
        {"name":"Playlist","type":"node","id":"2","children":[
            {"type":"leaf","id":"4","uri":"file:///C:/Music/Other.mp3"},
            {"type":"leaf","id":"5","uri":"file:///C:/Music/My%20Song.mp3","current":"current"}]},
        {"name":"Media Library","type":"node","id":"3","children":[]}]}"#;

    /// Fake VLC: checks the Basic auth header, serves canned JSON and art, and
    /// records every request line.
    fn serve(password: &'static str, chunked: bool) -> (u16, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = log.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let line = req.lines().next().unwrap_or("").to_string();
                seen.lock().unwrap().push(line.clone());

                let want = format!(
                    "Authorization: Basic {}",
                    STANDARD.encode(format!(":{password}"))
                );
                let (code, ctype, body): (&str, &str, Vec<u8>) = if !req.contains(&want) {
                    ("401 Unauthorized", "text/plain", b"no".to_vec())
                } else if line.contains("playlist.json") {
                    ("200 OK", "application/json", PLAYLIST.as_bytes().to_vec())
                } else if line.contains("/art") {
                    ("200 OK", "image/png", vec![1, 2, 3, 4])
                } else {
                    ("200 OK", "application/json", STATUS.as_bytes().to_vec())
                };
                let reply = if chunked {
                    let mut out = format!(
                        "HTTP/1.1 {code}\r\nContent-Type: {ctype}\r\nTransfer-Encoding: chunked\r\n\r\n"
                    )
                    .into_bytes();
                    for part in body.chunks(7) {
                        out.extend_from_slice(format!("{:x}\r\n", part.len()).as_bytes());
                        out.extend_from_slice(part);
                        out.extend_from_slice(b"\r\n");
                    }
                    out.extend_from_slice(b"0\r\n\r\n");
                    out
                } else {
                    let mut out = format!(
                        "HTTP/1.1 {code}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .into_bytes();
                    out.extend_from_slice(&body);
                    out
                };
                let _ = s.write_all(&reply);
            }
        });
        (port, log)
    }

    fn cfg(port: u16, password: &str) -> Config {
        Config {
            port,
            password: password.into(),
        }
    }

    #[test]
    fn reads_state_and_art() {
        let (port, _) = serve("pw", false);
        let s = Vlc::new(cfg(port, "pw")).read().expect("state");
        assert!(s.active && s.playing);
        assert_eq!(
            (s.title.as_str(), s.artist.as_str(), s.album.as_str()),
            ("Song", "Band", "LP")
        );
        assert_eq!((s.position_ms, s.duration_ms), (51_000, 213_000));
        assert_eq!(s.app, "VLC");
        assert_eq!(s.art.as_deref(), Some("data:image/png;base64,AQIDBA=="));
    }

    #[test]
    fn lists_every_local_file_once_and_skips_streams() {
        let json: Value = serde_json::from_str(
            r#"{"name":"","type":"node","children":[
                {"name":"Playlist","type":"node","id":"2","children":[
                    {"name":"My Song","type":"leaf","id":"4","duration":213,"uri":"file:///C:/Music/My%20Song.mp3"},
                    {"name":"Radio","type":"leaf","id":"5","duration":-1,"uri":"http://example.com/stream"},
                    {"name":"My Song again","type":"leaf","id":"6","duration":213,"uri":"file:///C:/Music/My%20Song.mp3"},
                    {"name":"B.flac","type":"leaf","id":"7","duration":-1,"uri":"file:///C:/Music/B.flac"}]},
                {"name":"Media Library","type":"node","id":"3","children":[]}]}"#,
        )
        .unwrap();
        let items = playlist_items(&json);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].path, PathBuf::from("C:/Music/My Song.mp3"));
        assert_eq!(
            (items[0].name.as_str(), items[0].duration_s),
            ("My Song", 213)
        );
        assert_eq!(items[1].duration_s, 0, "unknown duration (-1) becomes 0");
    }

    #[test]
    fn fetches_the_playlist_over_http() {
        let (port, _) = serve("pw", false);
        let items = Vlc::new(cfg(port, "pw")).playlist().expect("playlist");
        assert_eq!(items.len(), 2);
        let (port, _) = serve("pw", false);
        assert!(Vlc::new(cfg(port, "wrong")).playlist().is_none());
    }

    #[test]
    fn names_the_next_tracks() {
        let mk = |n: &str, p: &str| PlaylistItem {
            name: n.into(),
            duration_s: 1,
            path: PathBuf::from(p),
        };
        let items: Vec<PlaylistItem> = (0..5)
            .map(|i| mk(&format!("S{i}"), &format!("C:/M/{i}.mp3")))
            .collect();
        let at = |p: &str| next_names(&items, std::path::Path::new(p), 3);
        assert_eq!(at("C:/M/0.mp3"), ["S1", "S2", "S3"]);
        assert_eq!(at("C:/M/3.mp3"), ["S4"]);
        assert!(at("C:/M/4.mp3").is_empty(), "last track: nothing after it");
        assert!(
            at("C:/M/other.mp3").is_empty(),
            "unknown file: nothing guessed"
        );
    }

    #[test]
    fn finds_the_playing_file_in_the_playlist() {
        let (port, _) = serve("pw", false);
        let s = Vlc::new(cfg(port, "pw")).read().expect("state");
        assert_eq!(s.file, Some(PathBuf::from("C:/Music/My Song.mp3")));

        let json: Value = serde_json::from_str(PLAYLIST).unwrap();
        assert_eq!(
            find_uri(&json, 4).as_deref(),
            Some("file:///C:/Music/Other.mp3")
        );
        // Unknown id: fall back to the item VLC marks as current.
        assert_eq!(
            find_uri(&json, -1).as_deref(),
            Some("file:///C:/Music/My%20Song.mp3")
        );
        assert_eq!(find_uri(&Value::Null, 5), None);
    }

    #[test]
    fn converts_file_uris() {
        let p = |u: &str| file_uri_to_path(u);
        assert_eq!(
            p("file:///C:/Music/a%20b%26c.mp3"),
            Some(PathBuf::from("C:/Music/a b&c.mp3"))
        );
        assert_eq!(p("FILE:///d:/x.flac"), Some(PathBuf::from("d:/x.flac")));
        assert_eq!(
            p("file:///C:/%E6%9D%B1%E4%BA%AC.mp3"),
            Some(PathBuf::from("C:/東京.mp3"))
        );
        assert_eq!(
            p("file://server/share/dir/x.mp3"),
            Some(PathBuf::from(r"\\server\share\dir\x.mp3"))
        );
        assert_eq!(
            p("file:///home/me/x.mp3"),
            Some(PathBuf::from("/home/me/x.mp3"))
        );
        assert_eq!(p("http://example.com/stream.mp3"), None);
        assert_eq!(p("dvd:///dev/sr0"), None);
        assert_eq!(p("file:///C:/bad%2"), None);
        assert_eq!(p("file:///C:/nul%00.mp3"), None);
        assert_eq!(p("file://"), None);
    }

    #[test]
    fn handles_chunked_responses() {
        let (port, _) = serve("pw", true);
        let s = Vlc::new(cfg(port, "pw")).read().expect("state");
        assert_eq!(s.title, "Song");
        assert!(s.art.is_some());
    }

    #[test]
    fn wrong_password_or_no_server_gives_none() {
        let (port, _) = serve("pw", false);
        assert!(Vlc::new(cfg(port, "nope")).read().is_none());
        let free = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        assert!(Vlc::new(cfg(free, "pw")).read().is_none());
    }

    #[test]
    fn commands_hit_the_right_endpoints() {
        let (port, log) = serve("pw", false);
        let mut vlc = Vlc::new(cfg(port, "pw"));
        vlc.apply(Cmd::Toggle);
        vlc.apply(Cmd::Next);
        vlc.apply(Cmd::Prev);
        vlc.apply(Cmd::Seek(95_400));
        let lines = log.lock().unwrap().clone();
        let expect = [
            "GET /requests/status.json?command=pl_pause HTTP/1.1",
            "GET /requests/status.json?command=pl_next HTTP/1.1",
            "GET /requests/status.json?command=pl_previous HTTP/1.1",
            "GET /requests/status.json?command=seek&val=95 HTTP/1.1",
        ];
        assert_eq!(lines, expect);
    }

    #[test]
    fn repeat_steps_through_all_three_states() {
        assert_eq!(Repeat::Off.next(), Repeat::All);
        assert_eq!(Repeat::All.next(), Repeat::One);
        assert_eq!(Repeat::One.next(), Repeat::Off);
    }

    #[test]
    fn shuffle_repeat_and_volume_commands() {
        let (port, log) = serve("pw", false);
        let mut vlc = Vlc::new(cfg(port, "pw"));
        vlc.apply(Cmd::Stop);
        vlc.apply(Cmd::Shuffle);
        vlc.apply(Cmd::Volume(2));
        vlc.apply(Cmd::Volume(-1));
        // Repeat starts "off" (nothing read yet): one press loops the playlist, the next repeats one
        // track (VLC needs loop switched off again), the next switches repeat off.
        vlc.apply(Cmd::Repeat);
        vlc.apply(Cmd::Repeat);
        vlc.apply(Cmd::Repeat);
        let lines = log.lock().unwrap().clone();
        let expect = [
            "GET /requests/status.json?command=pl_stop HTTP/1.1",
            "GET /requests/status.json?command=pl_random HTTP/1.1",
            "GET /requests/status.json?command=volume&val=%2B26 HTTP/1.1",
            "GET /requests/status.json?command=volume&val=-13 HTTP/1.1",
            "GET /requests/status.json?command=pl_loop HTTP/1.1",
            "GET /requests/status.json?command=pl_loop HTTP/1.1",
            "GET /requests/status.json?command=pl_repeat HTTP/1.1",
            "GET /requests/status.json?command=pl_repeat HTTP/1.1",
        ];
        assert_eq!(lines, expect);
    }

    #[test]
    fn reads_shuffle_repeat_and_volume() {
        let st = |extra: &str| {
            let json = format!(
                r#"{{"state":"playing","time":1,"length":9,"currentplid":3,{extra}
                "information":{{"category":{{"meta":{{"title":"T"}}}}}}}}"#
            );
            parse_status(&serde_json::from_str::<Value>(&json).unwrap()).unwrap()
        };
        let plain = st("");
        assert!(!plain.shuffle);
        assert_eq!(
            (plain.repeat, plain.volume),
            (Repeat::Off, 100),
            "no flags: off, and VLC's default volume"
        );
        let looping = st(r#""random":true,"loop":true,"repeat":false,"volume":128,"#);
        assert!(looping.shuffle);
        assert_eq!((looping.repeat, looping.volume), (Repeat::All, 50));
        // VLC repeats one track even when loop is also on
        assert_eq!(st(r#""loop":true,"repeat":true,"#).repeat, Repeat::One);
        assert_eq!(st(r#""volume":512,"#).volume, 200);
        assert_eq!(st(r#""volume":-5,"#).volume, 0);
    }

    #[test]
    fn repeat_presses_walk_off_all_one_off() {
        // From each state, one press is what VLC needs to reach the next one.
        assert_eq!(Repeat::Off.press_commands(), ["pl_loop"]);
        assert_eq!(Repeat::All.press_commands(), ["pl_loop", "pl_repeat"]);
        assert_eq!(Repeat::One.press_commands(), ["pl_repeat"]);
    }

    #[test]
    fn backs_off_after_a_failure_then_recovers() {
        let free = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut vlc = Vlc::new(cfg(free, "pw"));
        assert!(vlc.read().is_none());
        assert!(vlc.retry_at.is_some(), "failure should schedule a retry");

        // Even with a server now listening, nothing is requested until the backoff ends.
        let (port, log) = serve("pw", false);
        vlc.cfg.port = port;
        assert!(vlc.read().is_none());
        assert!(log.lock().unwrap().is_empty());

        vlc.retry_at = Some(Instant::now());
        assert!(vlc.read().is_some());
        assert!(vlc.retry_at.is_none());
    }

    #[test]
    fn stopped_and_filename_fallback() {
        let stopped: Value = serde_json::from_str(r#"{"state":"stopped"}"#).unwrap();
        assert!(parse_status(&stopped).is_none());
        let bare: Value = serde_json::from_str(
            r#"{"state":"paused","time":3,"length":10,"information":{"category":{"meta":{"filename":"a.mp3"}}}}"#,
        )
        .unwrap();
        let s = parse_status(&bare).unwrap();
        assert_eq!(s.title, "a.mp3");
        assert!(!s.playing);
    }

    #[test]
    fn link_tells_closed_from_wrong_password_from_fine() {
        let (port, _) = serve("pw", false);
        let mut vlc = Vlc::new(cfg(port, "nope"));
        assert_eq!(vlc.link(), Link::Down, "before the first request");
        assert!(vlc.read().is_none());
        assert_eq!(vlc.link(), Link::BadPassword);

        let free = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut closed = Vlc::new(cfg(free, "pw"));
        assert!(closed.read().is_none());
        assert_eq!(closed.link(), Link::Down);

        let mut good = Vlc::new(cfg(port, "pw"));
        assert!(good.read().is_some());
        assert_eq!(good.link(), Link::Ok);
        assert_eq!(Link::BadPassword.as_str(), "password");
    }

    #[test]
    fn reconfigure_skips_the_backoff_and_uses_the_new_password() {
        let (port, _) = serve("pw", false);
        let mut vlc = Vlc::new(cfg(port, "wrong"));
        assert!(vlc.read().is_none());
        assert!(vlc.retry_at.is_some());
        vlc.reconfigure(cfg(port, "pw"));
        assert!(vlc.retry_at.is_none());
        assert!(
            vlc.read().is_some(),
            "asked again at once with the new password"
        );
        assert_eq!(vlc.link(), Link::Ok);
    }

    #[test]
    fn saving_the_connection_validates_and_keeps_other_keys() {
        let dir = std::env::temp_dir().join(format!("lemma-vlc-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        std::fs::write(
            &path,
            r#"{"covers": false, "vlcPort": 8080, "vlcPassword": ""}"#,
        )
        .unwrap();

        save_connection_at(&path, 9090, "pässword 1").unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["vlcPort"], 9090);
        assert_eq!(
            v["vlcPassword"], "pässword 1",
            "spaces and non-ASCII are kept as typed"
        );
        assert_eq!(v["covers"], false);

        for bad in [0u32, 65_536, 1_000_000] {
            assert!(save_connection_at(&path, bad, "x").is_err(), "port {bad}");
        }
        assert!(save_connection_at(&path, 8080, "a\nb").is_err());
        assert!(save_connection_at(&path, 8080, &"x".repeat(201)).is_err());
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["vlcPort"], 9090, "a rejected save changes nothing");
    }

    #[test]
    fn the_speed_is_read_and_set() {
        let st = |rate: &str| {
            let v: Value = serde_json::from_str(&format!(r#"{{"state":"playing","rate":{rate}}}"#)).unwrap();
            parse_status(&v).unwrap().rate
        };
        assert_eq!(st("1.5"), 1.5);
        assert_eq!(st("0"), 1.0, "a zero rate is no rate");
        let none: Value = serde_json::from_str(r#"{"state":"playing"}"#).unwrap();
        assert_eq!(parse_status(&none).unwrap().rate, 1.0);

        let (port, log) = serve("pw", false);
        let mut vlc = Vlc::new(cfg(port, "pw"));
        vlc.apply(Cmd::Speed(1.25));
        vlc.apply(Cmd::Speed(0.75));
        vlc.apply(Cmd::Speed(1.0));
        let lines = log.lock().unwrap().clone();
        assert_eq!(
            lines,
            [
                "GET /requests/status.json?command=rate&val=1.25 HTTP/1.1",
                "GET /requests/status.json?command=rate&val=0.75 HTTP/1.1",
                "GET /requests/status.json?command=rate&val=1 HTTP/1.1",
            ]
        );
    }
}
