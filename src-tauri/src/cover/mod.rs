//! Cover art for tracks whose player gives none (typically local files in VLC).
//!
//! Pure logic with no Tauri types, so it is unit-tested against a mock server.
//!
//! Lookup order for a track:
//!   1. an image next to the music file with the same name (`Song.jpg` / `.jpeg` / `.png`)
//!   2. Lemma's cache folder, `%APPDATA%\lemma\covers`
//!   3. the web: the iTunes Search API, then MusicBrainz + Cover Art Archive.
//!      A hit is saved next to the music file, or into the cache if that fails.
//!
//! Generic folder images (`Folder.jpg`, `AlbumArtSmall.jpg`, ...) are deliberately ignored: Windows
//! Media Player scatters them around and they are often the wrong picture for a flat music folder.
//! Deezer is not used: its developer FAQ says images may not be stored.
//!
//! Every lookup is written to `%APPDATA%\lemma\covers.log`.

pub mod coverwork;

use std::collections::HashSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::lyrics::lrc::{self, Plan, Query};

pub const ITUNES: &str = "https://itunes.apple.com";
pub const MUSICBRAINZ: &str = "https://musicbrainz.org/ws/2";
pub const CAA: &str = "https://coverartarchive.org";

const USER_AGENT: &str = concat!("Lemma/", env!("CARGO_PKG_VERSION"), " (local media overlay)");
const TIMEOUT: Duration = Duration::from_secs(8);
const MAX_IMAGE_BYTES: u64 = 3 * 1024 * 1024;
/// A store result only counts if its length is within this many seconds of the track's.
const DURATION_SLACK_S: f64 = 4.0;
/// iTunes asks for about 20 calls a minute; MusicBrainz for 1 a second.
const ITUNES_GAP: Duration = Duration::from_secs(3);
const MB_GAP: Duration = Duration::from_millis(1100);
/// Readings of a track tried against iTunes (each is one request).
const ITUNES_READINGS: usize = 2;
const MB_RELEASE_GROUPS: usize = 4;
const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png"];

/// Where the three services live. Overridable so tests can point at a local server.
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub itunes: String,
    pub musicbrainz: String,
    pub caa: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            itunes: ITUNES.into(),
            musicbrainz: MUSICBRAINZ.into(),
            caa: CAA.into(),
        }
    }
}

/// A downloaded or loaded image, already checked to be a JPEG or PNG.
#[derive(Clone, Debug, PartialEq)]
pub struct Cover {
    pub bytes: Vec<u8>,
    pub ext: &'static str,
}

impl Cover {
    pub fn from_bytes(bytes: Vec<u8>) -> Option<Cover> {
        let ext = sniff(&bytes)?;
        Some(Cover { bytes, ext })
    }

    pub fn mime(&self) -> &'static str {
        if self.ext == "png" {
            "image/png"
        } else {
            "image/jpeg"
        }
    }

    /// `data:` URL for the UI.
    pub fn data_url(&self) -> String {
        use base64::{engine::general_purpose::STANDARD, Engine};
        format!("data:{};base64,{}", self.mime(), STANDARD.encode(&self.bytes))
    }
}

/// JPEG or PNG by magic number; anything else (an HTML error page, say) is rejected.
fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.len() > 16 && b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if b.len() > 16 && b.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png")
    } else {
        None
    }
}

// --- matching ----------------------------------------------------------------

/// Lowercase letters and digits only, so "Halo (Live)" and "halo - live" compare alike.
fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Equal, or one contains the other (store titles carry "(Remastered)", "- Single"...).
fn similar(a: &str, b: &str) -> bool {
    let (a, b) = (norm(a), norm(b));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    a == b || (a.len().min(b.len()) >= 3 && (a.contains(&b) || b.contains(&a)))
}

/// One search hit from a store.
#[derive(Clone, Debug)]
struct Cand {
    title: String,
    artist: String,
    length_s: Option<f64>,
    art_url: String,
}

/// Index of the best candidate for this reading of the track, if any is convincing.
///
/// The title must match. Then either the artist matches or the length is within a few
/// seconds; a bare title (no artist known) must match on length. Both beats one.
fn best(cands: &[Cand], plan: &Plan, duration_s: u64) -> Option<usize> {
    let mut top: Option<(u8, usize)> = None;
    for (i, c) in cands.iter().enumerate() {
        let len_ok = match (c.length_s, duration_s) {
            (Some(l), d) if d > 0 => Some((l - d as f64).abs() <= DURATION_SLACK_S),
            _ => None,
        };
        // Readings are (title, artist) guesses; an untagged "A - B" has both orders in `pairs`.
        let mut score = 0u8;
        for (title, artist) in &plan.pairs {
            if !similar(&c.title, title) {
                continue;
            }
            let artist_ok = similar(&c.artist, artist);
            let s = match (artist_ok, len_ok) {
                (true, Some(true)) => 4,
                (true, None) => 3,
                (false, Some(true)) => 2,
                (true, Some(false)) => 1,
                _ => 0,
            };
            score = score.max(s);
        }
        if plan.pairs.is_empty() && similar(&c.title, &plan.free) && len_ok == Some(true) {
            score = 2;
        }
        if score > 0 && top.map_or(true, |(s, _)| score > s) {
            top = Some((score, i));
        }
    }
    top.map(|(_, i)| i)
}

/// iTunes returns `.../100x100bb.jpg`; the same path with a bigger size gives a bigger image.
fn itunes_large(url: &str) -> String {
    url.replace("100x100bb", "600x600bb")
}

// --- web clients -------------------------------------------------------------

struct Throttle {
    gap: Duration,
    last: Option<Instant>,
}

impl Throttle {
    fn new(gap: Duration) -> Self {
        Self { gap, last: None }
    }

    fn wait(&mut self) {
        if let Some(t) = self.last {
            let since = t.elapsed();
            if since < self.gap {
                std::thread::sleep(self.gap - since);
            }
        }
        self.last = Some(Instant::now());
    }
}

pub struct Web {
    agent: ureq::Agent,
    ep: Endpoints,
    itunes_gap: Throttle,
    mb_gap: Throttle,
    /// What each request did, for the log. Drained by `take_steps`.
    steps: Vec<String>,
}

enum Reply<T> {
    Ok(T),
    Missing,
    Failed(String),
}

impl Web {
    pub fn new(ep: Endpoints) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .user_agent(USER_AGENT)
            .build();
        Self {
            agent: config.into(),
            ep,
            itunes_gap: Throttle::new(ITUNES_GAP),
            mb_gap: Throttle::new(MB_GAP),
            steps: Vec::new(),
        }
    }

    /// Test hook: no waiting between requests.
    #[cfg(test)]
    fn without_throttle(mut self) -> Self {
        self.itunes_gap = Throttle::new(Duration::ZERO);
        self.mb_gap = Throttle::new(Duration::ZERO);
        self
    }

    pub fn take_steps(&mut self) -> Vec<String> {
        std::mem::take(&mut self.steps)
    }

    fn get_json(&mut self, url: &str, params: &[(&str, String)]) -> Reply<Value> {
        let shown = params
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("&");
        let mut req = self.agent.get(url);
        for (k, v) in params {
            req = req.query(k, v);
        }
        let out = match req.call() {
            Ok(mut r) => match r.body_mut().read_to_string() {
                Ok(b) => serde_json::from_str::<Value>(&b)
                    .map(Reply::Ok)
                    .unwrap_or_else(|e| Reply::Failed(format!("bad JSON: {e}"))),
                Err(e) => Reply::Failed(format!("reading response: {e}")),
            },
            Err(ureq::Error::StatusCode(404)) => Reply::Missing,
            Err(e) => Reply::Failed(e.to_string()),
        };
        let summary = match &out {
            Reply::Ok(_) => "200".to_string(),
            Reply::Missing => "404".to_string(),
            Reply::Failed(e) => format!("FAILED: {e}"),
        };
        self.steps.push(format!("GET {url}?{shown} -> {summary}"));
        out
    }

    fn get_image(&mut self, url: &str) -> Reply<Cover> {
        let out = match self.agent.get(url).call() {
            Ok(mut r) => match r.body_mut().with_config().limit(MAX_IMAGE_BYTES).read_to_vec() {
                Ok(b) => match Cover::from_bytes(b) {
                    Some(c) => Reply::Ok(c),
                    None => Reply::Failed("not a JPEG/PNG image".into()),
                },
                Err(e) => Reply::Failed(format!("reading image: {e}")),
            },
            Err(ureq::Error::StatusCode(404)) => Reply::Missing,
            Err(e) => Reply::Failed(e.to_string()),
        };
        let summary = match &out {
            Reply::Ok(c) => format!("200, {} bytes {}", c.bytes.len(), c.ext),
            Reply::Missing => "404".to_string(),
            Reply::Failed(e) => format!("FAILED: {e}"),
        };
        self.steps.push(format!("GET {url} -> {summary}"));
        out
    }

    /// Search iTunes for the reading and download the cover of the best match.
    fn itunes(&mut self, plan: &Plan, duration_s: u64) -> Reply<Cover> {
        self.itunes_gap.wait();
        let url = format!("{}/search", self.ep.itunes.trim_end_matches('/'));
        let params = [
            ("term", plan.free.clone()),
            ("media", "music".to_string()),
            ("entity", "song".to_string()),
            ("limit", "10".to_string()),
        ];
        let v = match self.get_json(&url, &params) {
            Reply::Ok(v) => v,
            Reply::Missing => return Reply::Missing,
            Reply::Failed(e) => return Reply::Failed(e),
        };
        let cands: Vec<Cand> = v
            .get("results")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|r| {
                        Some(Cand {
                            title: r.get("trackName")?.as_str()?.to_string(),
                            artist: r.get("artistName")?.as_str()?.to_string(),
                            length_s: r
                                .get("trackTimeMillis")
                                .and_then(Value::as_f64)
                                .map(|ms| ms / 1000.0),
                            art_url: itunes_large(r.get("artworkUrl100")?.as_str()?),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        match best(&cands, plan, duration_s) {
            Some(i) => {
                self.steps.push(format!(
                    "  matched {:?} by {:?}",
                    cands[i].title, cands[i].artist
                ));
                self.get_image(&cands[i].art_url.clone())
            }
            None => {
                self.steps.push(format!("  no convincing match among {} result(s)", cands.len()));
                Reply::Missing
            }
        }
    }

    /// MusicBrainz recording search, then the Cover Art Archive for each release group found.
    fn musicbrainz(&mut self, plan: &Plan, duration_s: u64) -> Reply<Cover> {
        self.mb_gap.wait();
        let query = match plan.pairs.first() {
            Some((title, artist)) => format!(
                "recording:\"{}\" AND artist:\"{}\"",
                lucene(title),
                lucene(artist)
            ),
            None => format!("recording:\"{}\"", lucene(&plan.free)),
        };
        let url = format!("{}/recording", self.ep.musicbrainz.trim_end_matches('/'));
        let params = [
            ("query", query),
            ("fmt", "json".to_string()),
            ("limit", "8".to_string()),
        ];
        let v = match self.get_json(&url, &params) {
            Reply::Ok(v) => v,
            Reply::Missing => return Reply::Missing,
            Reply::Failed(e) => return Reply::Failed(e),
        };
        let mut groups: Vec<String> = Vec::new();
        for rec in v.get("recordings").and_then(Value::as_array).into_iter().flatten() {
            let title = rec.get("title").and_then(Value::as_str).unwrap_or("");
            let artist = rec
                .get("artist-credit")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(|c| c.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let length_s = rec.get("length").and_then(Value::as_f64).map(|ms| ms / 1000.0);
            let cand = Cand {
                title: title.into(),
                artist: artist.into(),
                length_s,
                art_url: String::new(),
            };
            if best(std::slice::from_ref(&cand), plan, duration_s).is_none() {
                continue;
            }
            for rel in rec.get("releases").and_then(Value::as_array).into_iter().flatten() {
                if let Some(id) = rel
                    .get("release-group")
                    .and_then(|g| g.get("id"))
                    .and_then(Value::as_str)
                {
                    if !groups.iter().any(|g| g == id) {
                        groups.push(id.to_string());
                    }
                }
            }
        }
        if groups.is_empty() {
            self.steps.push("  no convincing recording".into());
            return Reply::Missing;
        }
        for id in groups.into_iter().take(MB_RELEASE_GROUPS) {
            let url = format!("{}/release-group/{id}/front-500", self.ep.caa.trim_end_matches('/'));
            match self.get_image(&url) {
                Reply::Ok(c) => return Reply::Ok(c),
                Reply::Missing => continue,
                Reply::Failed(e) => return Reply::Failed(e),
            }
        }
        Reply::Missing
    }
}

/// Escape what Lucene treats specially inside a quoted phrase.
fn lucene(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

// --- resolver ----------------------------------------------------------------

pub struct Resolver {
    web: Web,
    /// `<root>\Lemmabase\covers`, when a library folder is set (it can change while running).
    store: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    log: Option<PathBuf>,
    /// Tracks nobody has a cover for, so each is asked about once per run.
    misses: HashSet<String>,
    /// Set by `resolve`: the last call went to the network.
    pub used_network: bool,
    /// Set by `resolve`: the last call failed because of the network or server (worth retrying).
    pub failed: bool,
}

impl Resolver {
    pub fn new(ep: Endpoints, cache_dir: Option<PathBuf>) -> Self {
        Self {
            web: Web::new(ep),
            store: None,
            cache_dir,
            log: None,
            misses: HashSet::new(),
            used_network: false,
            failed: false,
        }
    }

    /// Where the library keeps covers (`None`: no library folder).
    pub fn set_store(&mut self, dir: Option<PathBuf>) {
        self.store = dir;
    }

    /// Give tracks that weren't found another chance (the tray's "retry" item).
    pub fn forget_misses(&mut self) {
        self.misses.clear();
    }

    pub fn with_log(mut self, path: Option<PathBuf>) -> Self {
        self.log = path;
        self
    }

    pub fn note(&self, msg: impl AsRef<str>) {
        if let Some(path) = &self.log {
            lrc::append_log(path, msg.as_ref());
        }
    }

    pub fn resolve(&mut self, q: &Query) -> Option<Cover> {
        self.used_network = false;
        self.failed = false;
        let plans = lrc::plans(&q.title, &q.artist, q.file.as_deref());
        if plans.is_empty() {
            return None;
        }
        self.note(format!(
            "track: title={:?} artist={:?} length={}s file={}",
            q.title,
            q.artist,
            q.duration_s,
            q.file.as_deref().map_or("-".into(), |f| f.display().to_string()),
        ));

        // The library first, under every reading of the track's name (see lrc::Resolver::resolve).
        let stored: Vec<PathBuf> = match &self.store {
            Some(dir) => plans.iter().flat_map(|p| candidates(dir, &p.name)).collect(),
            None => Vec::new(),
        };
        for (path, what) in stored
            .into_iter()
            .map(|p| (p, "the library"))
            .chain(self.beside_candidates(q).into_iter().map(|p| (p, "image next to the file")))
            .chain(self.cache_candidates(&plans[0].name).into_iter().map(|p| (p, "cached copy")))
        {
            if let Some(c) = read_image(&path) {
                self.note(format!("  using the {what}: {}", path.display()));
                return Some(c);
            }
        }

        if self.misses.contains(&q.key) {
            self.note("  skipped: already looked up this run, nothing found");
            return None;
        }

        self.used_network = true;
        let found = self.search_web(&plans, q.duration_s);
        for step in self.web.take_steps() {
            self.note(format!("  {step}"));
        }
        match found {
            Reply::Ok(cover) => {
                let saved = self.save(q, &plans[0].name, &cover);
                self.note(format!("  result: FOUND, {} bytes, {saved}", cover.bytes.len()));
                Some(cover)
            }
            Reply::Missing => {
                self.misses.insert(q.key.clone());
                self.note("  result: not found");
                None
            }
            Reply::Failed(why) => {
                self.failed = true;
                self.note(format!("  result: NETWORK/SERVER ERROR, will retry: {why}"));
                None
            }
        }
    }

    /// iTunes with the best readings, then MusicBrainz. A failure stops the search (the network
    /// is probably down); "nothing found" moves on to the next source.
    fn search_web(&mut self, plans: &[Plan], duration_s: u64) -> Reply<Cover> {
        for plan in plans.iter().take(ITUNES_READINGS) {
            match self.web.itunes(plan, duration_s) {
                Reply::Missing => {}
                other => return other,
            }
        }
        self.web.musicbrainz(&plans[0], duration_s)
    }

    fn beside_candidates(&self, q: &Query) -> Vec<PathBuf> {
        match &q.file {
            Some(f) => IMAGE_EXTS.iter().map(|e| f.with_extension(e)).collect(),
            None => Vec::new(),
        }
    }

    fn cache_candidates(&self, name: &str) -> Vec<PathBuf> {
        match &self.cache_dir {
            Some(d) => IMAGE_EXTS
                .iter()
                .map(|e| d.join(format!("{}.{e}", lrc::sanitize(name))))
                .collect(),
            None => Vec::new(),
        }
    }

    /// Save into the library; with no library folder, next to the music file; if that isn't
    /// possible use the cache. Never overwrites.
    fn save(&self, q: &Query, name: &str, cover: &Cover) -> String {
        let mut note = String::new();
        if let Some(dir) = &self.store {
            let p = dir.join(format!("{}.{}", lrc::sanitize(name), cover.ext));
            match write_new(&p, &cover.bytes) {
                Ok(()) => return format!("saved in the library: {}", p.display()),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    return format!("{} already exists, left untouched", p.display())
                }
                Err(e) => note = format!("couldn't write to the library ({e}); "),
            }
        }
        if let (Some(f), true) = (&q.file, self.store.is_none() || !note.is_empty()) {
            let p = f.with_extension(cover.ext);
            match write_new(&p, &cover.bytes) {
                Ok(()) => return format!("saved next to the music file: {}", p.display()),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    return format!("{} already exists, left untouched", p.display())
                }
                Err(e) => note = format!("couldn't write next to the file ({e}); "),
            }
        }
        if let Some(d) = &self.cache_dir {
            let p = d.join(format!("{}.{}", lrc::sanitize(name), cover.ext));
            let _ = fs::create_dir_all(d);
            return match fs::write(&p, &cover.bytes) {
                Ok(()) => format!("{note}saved to the cache: {}", p.display()),
                Err(e) => format!("{note}couldn't save to the cache either ({e})"),
            };
        }
        format!("{note}not saved anywhere")
    }
}

/// `<library covers folder>\Artist - Title.jpg` (or .jpeg/.png), the names a stored cover can have.
fn candidates(dir: &Path, name: &str) -> Vec<PathBuf> {
    IMAGE_EXTS
        .iter()
        .map(|e| dir.join(format!("{}.{e}", lrc::sanitize(name))))
        .collect()
}

fn read_image(path: &Path) -> Option<Cover> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_IMAGE_BYTES {
        return None;
    }
    Cover::from_bytes(fs::read(path).ok()?)
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    fn jpeg() -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0];
        v.extend((0..64u8).collect::<Vec<_>>());
        v
    }

    fn png() -> Vec<u8> {
        let mut v = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        v.extend((0..64u8).collect::<Vec<_>>());
        v
    }

    type Route = (&'static str, u16, Vec<u8>, &'static str);

    /// Tiny HTTP server: the first route whose pattern is contained in the request path answers.
    /// A 307 route's body is the Location target.
    fn serve(routes: Vec<Route>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 4096];
                let n = std::io::Read::read(&mut s, &mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.lines().next().unwrap_or("").split_whitespace().nth(1).unwrap_or("").to_string();
                log.lock().unwrap().push(path.clone());
                let hit = routes.iter().find(|(pat, ..)| path.contains(pat));
                let mut reply = match hit {
                    Some((_, 307, loc, _)) => format!(
                        "HTTP/1.1 307 Temporary Redirect\r\nLocation: {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        String::from_utf8_lossy(loc)
                    )
                    .into_bytes(),
                    Some((_, code, body, ctype)) => {
                        let mut r = format!(
                            "HTTP/1.1 {code} X\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        )
                        .into_bytes();
                        r.extend_from_slice(body);
                        r
                    }
                    None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                };
                let _ = s.write_all(&reply);
                reply.clear();
            }
        });
        (base, seen)
    }

    fn itunes_json(results: &[(&str, &str, u64, &str)]) -> Vec<u8> {
        let items: Vec<String> = results
            .iter()
            .map(|(t, a, ms, art)| {
                format!(
                    r#"{{"trackName":"{t}","artistName":"{a}","trackTimeMillis":{ms},"artworkUrl100":"{art}"}}"#
                )
            })
            .collect();
        format!(r#"{{"resultCount":{},"results":[{}]}}"#, items.len(), items.join(",")).into_bytes()
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lemma-cover-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn resolver(ep: Endpoints, cache: Option<PathBuf>) -> Resolver {
        let mut r = Resolver::new(ep, cache);
        r.web = Web::new(r.web.ep.clone()).without_throttle();
        r
    }

    fn query(dir: &Path, title: &str, artist: &str, secs: u64) -> Query {
        Query {
            key: format!("{title}|{artist}"),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration_s: secs,
            file: Some(dir.join(format!("{title}.mp3"))),
        }
    }

    // ---- matching ----

    #[test]
    fn titles_match_loosely_but_not_too_loosely() {
        assert!(similar("Halo", "Halo (Live)"));
        assert!(similar("Sunday Best", "sunday best"));
        assert!(!similar("Halo", "Hello"));
        assert!(!similar("It", "It's Time")); // too short to be a containment match
        assert!(!similar("", "x"));
    }

    #[test]
    fn sniffs_images_and_rejects_html() {
        assert_eq!(Cover::from_bytes(jpeg()).unwrap().ext, "jpg");
        assert_eq!(Cover::from_bytes(png()).unwrap().ext, "png");
        assert!(Cover::from_bytes(b"<html>oops, this is an error page</html>".to_vec()).is_none());
        assert!(Cover::from_bytes(vec![0xFF, 0xD8, 0xFF]).is_none());
    }

    fn plan_of(title: &str, artist: &str) -> Plan {
        lrc::plan(title, artist)
    }

    #[test]
    fn picks_the_same_song_not_a_cover_version() {
        let cands = vec![
            Cand { title: "Halo".into(), artist: "Some Cover Band".into(), length_s: Some(200.0), art_url: "a".into() },
            Cand { title: "Halo".into(), artist: "Beyoncé".into(), length_s: Some(261.0), art_url: "b".into() },
        ];
        // artist and length both agree with the second one
        assert_eq!(best(&cands, &plan_of("Halo", "Beyoncé"), 262), Some(1));
        // artist unknown: only the length can decide
        assert_eq!(best(&cands, &plan_of("Halo", ""), 262), Some(1));
    }

    #[test]
    fn bare_title_needs_the_length_to_agree() {
        let cands = vec![Cand { title: "Best Part".into(), artist: "Daniel Caesar".into(), length_s: Some(209.0), art_url: "a".into() }];
        assert_eq!(best(&cands, &plan_of("Best Part", ""), 209), Some(0));
        assert_eq!(best(&cands, &plan_of("Best Part", ""), 300), None);
        assert_eq!(best(&cands, &plan_of("Best Part", ""), 0), None);
    }

    #[test]
    fn rejects_a_different_song_by_the_same_artist() {
        let cands = vec![Cand { title: "Other Song".into(), artist: "Beyoncé".into(), length_s: Some(261.0), art_url: "a".into() }];
        assert_eq!(best(&cands, &plan_of("Halo", "Beyoncé"), 261), None);
    }

    #[test]
    fn upsizes_itunes_art() {
        assert_eq!(
            itunes_large("https://is1.mzstatic.com/x/100x100bb.jpg"),
            "https://is1.mzstatic.com/x/600x600bb.jpg"
        );
    }

    // ---- end to end against a mock ----

    #[test]
    fn downloads_from_itunes_and_saves_beside_the_file() {
        let dir = tmp("itunes");
        // the search result must point at the image server, so the image server starts first
        let (img_base, _) = serve(vec![("/600x600bb.jpg", 200, jpeg(), "image/jpeg")]);
        let (base2, seen2) = serve(vec![(
            "/search",
            200,
            itunes_json(&[
                ("Halo", "Beyoncé", 261_000, &format!("{img_base}/x/100x100bb.jpg")),
            ]),
            "application/json",
        )]);
        let ep = Endpoints { itunes: base2, musicbrainz: "http://127.0.0.1:1".into(), caa: "http://127.0.0.1:1".into() };
        let mut r = resolver(ep, Some(dir.join("cache")));
        let q = query(&dir, "Halo", "Beyoncé", 261);
        let got = r.resolve(&q).expect("cover");
        assert_eq!(got.ext, "jpg");
        assert_eq!(fs::read(dir.join("Halo.jpg")).unwrap(), jpeg());
        assert!(seen2.lock().unwrap()[0].contains("term=Beyonc"));

        // second time it comes from the file beside the song: no more requests
        let n = seen2.lock().unwrap().len();
        assert!(r.resolve(&q).is_some());
        assert_eq!(seen2.lock().unwrap().len(), n);
    }

    #[test]
    fn with_a_library_the_cover_goes_there_and_is_reused_from_another_folder() {
        let dir = tmp("lib");
        let store = dir.join("Lemmabase").join("covers");
        fs::create_dir_all(&store).unwrap();
        let (img_base, _) = serve(vec![("/600x600bb.jpg", 200, jpeg(), "image/jpeg")]);
        let (base, seen) = serve(vec![(
            "/search",
            200,
            itunes_json(&[("Halo", "Beyoncé", 261_000, &format!("{img_base}/x/100x100bb.jpg"))]),
            "application/json",
        )]);
        let ep = Endpoints { itunes: base, musicbrainz: "http://127.0.0.1:1".into(), caa: "http://127.0.0.1:1".into() };
        let mut r = resolver(ep, Some(dir.join("cache")));
        r.set_store(Some(store.clone()));
        let q = query(&dir, "Halo", "Beyoncé", 261);
        assert!(r.resolve(&q).is_some());
        assert!(r.used_network && !r.failed);
        assert_eq!(fs::read(store.join("Beyoncé - Halo.jpg")).unwrap(), jpeg());
        assert!(!dir.join("Halo.jpg").exists(), "nothing is written beside the file");
        let n = seen.lock().unwrap().len();

        // the same song somewhere else is answered from the library without a request
        let other = query(&dir.join("other"), "Halo", "Beyoncé", 261);
        assert!(r.resolve(&other).is_some());
        assert!(!r.used_network);
        assert_eq!(seen.lock().unwrap().len(), n);
    }

    #[test]
    fn a_dead_network_is_flagged_for_a_retry() {
        let dir = tmp("dead");
        let dead = "http://127.0.0.1:1".to_string();
        let ep = Endpoints { itunes: dead.clone(), musicbrainz: dead.clone(), caa: dead };
        let mut r = resolver(ep, None);
        assert!(r.resolve(&query(&dir, "Halo", "Beyoncé", 261)).is_none());
        assert!(r.used_network && r.failed);
    }

    #[test]
    fn never_overwrites_an_existing_image() {
        let dir = tmp("keep");
        fs::write(dir.join("Halo.jpg"), b"not a real image, the user's own file").unwrap();
        let (img_base, _) = serve(vec![("/600x600bb.jpg", 200, jpeg(), "image/jpeg")]);
        let (base, _) = serve(vec![(
            "/search",
            200,
            itunes_json(&[("Halo", "Beyoncé", 261_000, &format!("{img_base}/100x100bb.jpg"))]),
            "application/json",
        )]);
        let ep = Endpoints { itunes: base, musicbrainz: "http://127.0.0.1:1".into(), caa: "http://127.0.0.1:1".into() };
        let mut r = resolver(ep, None);
        // the existing file isn't a valid image, so it is ignored for display but not replaced
        assert!(r.resolve(&query(&dir, "Halo", "Beyoncé", 261)).is_some());
        assert_eq!(fs::read(dir.join("Halo.jpg")).unwrap(), b"not a real image, the user's own file");
    }

    #[test]
    fn falls_back_to_cache_when_the_folder_is_unusable() {
        let dir = tmp("cache");
        let (img_base, _) = serve(vec![("/600x600bb.jpg", 200, jpeg(), "image/jpeg")]);
        let (base, _) = serve(vec![(
            "/search",
            200,
            itunes_json(&[("Halo", "Beyoncé", 261_000, &format!("{img_base}/100x100bb.jpg"))]),
            "application/json",
        )]);
        let ep = Endpoints { itunes: base, musicbrainz: "http://127.0.0.1:1".into(), caa: "http://127.0.0.1:1".into() };
        let mut r = resolver(ep, Some(dir.join("cache")));
        let mut q = query(&dir, "Halo", "Beyoncé", 261);
        q.file = Some(dir.join("no-such-folder").join("Halo.mp3")); // can't write there
        assert!(r.resolve(&q).is_some());
        assert!(dir.join("cache").join("Beyoncé - Halo.jpg").exists());
    }

    #[test]
    fn falls_back_to_musicbrainz_and_follows_the_archive_redirect() {
        let dir = tmp("mb");
        let (img_base, _) = serve(vec![("/final.jpg", 200, jpeg(), "image/jpeg")]);
        let (caa, caa_seen) = serve(vec![(
            "/release-group/rg-1/front-500",
            307,
            format!("{img_base}/final.jpg").into_bytes(),
            "",
        )]);
        let mb_body = r#"{"recordings":[
            {"title":"Halo","length":261000,"artist-credit":[{"name":"Beyoncé"}],
             "releases":[{"id":"r1","release-group":{"id":"rg-0"}},{"id":"r2","release-group":{"id":"rg-1"}}]}]}"#.as_bytes().to_vec();
        let (mb, _) = serve(vec![("/recording", 200, mb_body, "application/json")]);
        let (itunes, _) = serve(vec![("/search", 200, itunes_json(&[]), "application/json")]);
        let mut r = resolver(Endpoints { itunes, musicbrainz: mb, caa }, None);
        let got = r.resolve(&query(&dir, "Halo", "Beyoncé", 261)).expect("cover via MusicBrainz");
        assert_eq!(got.bytes, jpeg());
        let seen = caa_seen.lock().unwrap().clone();
        assert!(seen[0].contains("rg-0"), "first release group has no art: {seen:?}");
        assert!(seen.iter().any(|p| p.contains("rg-1")));
        assert!(dir.join("Halo.jpg").exists());
    }

    #[test]
    fn remembers_misses_but_retries_after_network_trouble() {
        let dir = tmp("miss");
        let (itunes, seen) = serve(vec![("/search", 200, itunes_json(&[]), "application/json")]);
        let (mb, _) = serve(vec![("/recording", 200, br#"{"recordings":[]}"#.to_vec(), "application/json")]);
        let mut r = resolver(Endpoints { itunes, musicbrainz: mb, caa: "http://127.0.0.1:1".into() }, None);
        let q = query(&dir, "Nothing", "Nobody", 100);
        assert!(r.resolve(&q).is_none());
        let n = seen.lock().unwrap().len();
        assert!(r.resolve(&q).is_none());
        assert_eq!(seen.lock().unwrap().len(), n, "a known miss is not asked again");

        let mut down = resolver(
            Endpoints { itunes: "http://127.0.0.1:1".into(), musicbrainz: "http://127.0.0.1:1".into(), caa: "http://127.0.0.1:1".into() },
            None,
        );
        assert!(down.resolve(&q).is_none());
        assert!(!down.misses.contains(&q.key), "network errors are not remembered as misses");

        // the tray's retry item makes a remembered miss askable again
        r.forget_misses();
        assert!(r.resolve(&q).is_none());
        assert!(seen.lock().unwrap().len() > n, "after forgetting, it asks again");
    }

    #[test]
    fn a_non_image_reply_is_an_error_not_a_cover() {
        let dir = tmp("html");
        let (img_base, _) = serve(vec![("/600x600bb.jpg", 200, b"<html>blocked, sorry, nothing to see here</html>".to_vec(), "text/html")]);
        let (base, _) = serve(vec![(
            "/search",
            200,
            itunes_json(&[("Halo", "Beyoncé", 261_000, &format!("{img_base}/100x100bb.jpg"))]),
            "application/json",
        )]);
        let ep = Endpoints { itunes: base, musicbrainz: "http://127.0.0.1:1".into(), caa: "http://127.0.0.1:1".into() };
        let mut r = resolver(ep, None);
        assert!(r.resolve(&query(&dir, "Halo", "Beyoncé", 261)).is_none());
        assert!(!dir.join("Halo.jpg").exists());
    }

    #[test]
    fn data_url_has_the_right_mime() {
        let c = Cover::from_bytes(png()).unwrap();
        assert!(c.data_url().starts_with("data:image/png;base64,"));
    }
}
