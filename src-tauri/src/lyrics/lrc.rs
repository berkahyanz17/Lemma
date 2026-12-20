//! Synced lyrics: LRC parsing, LRCLIB lookup and on-disk storage.
//!
//! Pure logic with no Tauri types, so it is unit-tested against a mock server.
//!
//! Lookup order for a track:
//!   1. the library, `<root>\Lemmabase\lyrics` (when the user chose a library folder)
//!   2. a `.lrc` next to the music file (VLC only: the only source with a file path)
//!   3. Lemma's old cache folder, `%APPDATA%\lemma\lyrics`
//!   4. LRCLIB; a hit is saved into the library, or (with no library folder) next to the music
//!      file, or into the old cache if that fails
//!
//! Every lookup is written to `%APPDATA%\lemma\lyrics.log`, including why it failed.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use crate::library::picks;
use crate::lyrics::fit;

pub const API: &str = "https://lrclib.net/api";

const USER_AGENT: &str = concat!(
    "Lemma/",
    env!("CARGO_PKG_VERSION"),
    " (local media overlay)"
);
const TIMEOUT: Duration = Duration::from_secs(6);
const MAX_LRC_BYTES: u64 = 512 * 1024;
const MAX_LOG_BYTES: u64 = 256 * 1024;
/// A search result only counts if its length is within this many seconds of the track's.
const DURATION_SLACK_S: f64 = 3.0;
/// Results listed in "Fix this song".
const CANDIDATES: usize = 5;
const AUDIO_EXTS: &[&str] = &[
    "mp3", "flac", "wav", "m4a", "aac", "ogg", "opus", "wma", "aiff", "ape", "mka",
];

/// Words that mark a bracketed group as upload noise: "(Official Lyric Video)", "[320 kbps]".
const JUNK_WORDS: &[&str] = &[
    "official",
    "lyric",
    "lyrics",
    "lirik",
    "audio",
    "video",
    "kbps",
    "visualizer",
    "mv",
    "hd",
    "hq",
];
/// Trailing phrases that are upload noise when they are not in brackets.
const JUNK_SUFFIXES: &[&str] = &[
    "official lyric video",
    "official lyrics video",
    "official music video",
    "official audio",
    "official video",
    "lyric video",
    "lyrics video",
    "lirik video",
    "lyrics",
];

/// One timed lyric line. `t` is milliseconds from the start of the track.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Line {
    pub t: u64,
    pub text: String,
}

/// What to look up. `key` identifies the track (it is echoed back to the UI).
#[derive(Clone, Debug, Default)]
pub struct Query {
    pub key: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_s: u64,
    /// Local music file, when the source player gives us one.
    pub file: Option<PathBuf>,
}

// --- settings ----------------------------------------------------------------

// --- LRC parsing -------------------------------------------------------------

/// `mm:ss`, `mm:ss.x`, `mm:ss.xx` or `mm:ss.xxx` (also `,` before the fraction), in ms.
fn parse_stamp(tag: &str) -> Option<u64> {
    let (min, rest) = tag.split_once(':')?;
    if min.is_empty() || !min.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (sec, frac) = rest
        .split_once(|c| c == '.' || c == ',')
        .unwrap_or((rest, ""));
    if sec.is_empty() || sec.len() > 2 || !sec.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let frac_ms: u64 = match frac.len() {
        0 => 0,
        1 => frac.parse::<u64>().ok()? * 100,
        2 => frac.parse::<u64>().ok()? * 10,
        _ => frac[..3].parse().ok()?,
    };
    Some(min.parse::<u64>().ok()? * 60_000 + sec.parse::<u64>().ok()? * 1_000 + frac_ms)
}

/// Remove enhanced-LRC word timestamps like `<00:12.30>`.
fn strip_word_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('>') {
            Some(j) if parse_stamp(&after[..j]).is_some() => rest = &after[j + 1..],
            _ => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// Parse LRC text into time-sorted lines. Metadata tags (`[ar:..]`, `[ti:..]`) are
/// ignored except `[offset:..]`. Lines with no text are kept: they mark instrumental
/// gaps, where the UI should clear the previous line.
pub fn parse_lrc(text: &str) -> Vec<Line> {
    let text = text.trim_start_matches('\u{feff}');
    let mut offset: i64 = 0;
    let mut out: Vec<Line> = Vec::new();

    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps: Vec<u64> = Vec::new();
        while let Some(inner) = rest.strip_prefix('[') {
            let Some(end) = inner.find(']') else { break };
            let tag = &inner[..end];
            if let Some(ms) = parse_stamp(tag) {
                stamps.push(ms);
            } else if stamps.is_empty() {
                // header tag
                if let Some(v) = tag.strip_prefix("offset:") {
                    if let Ok(o) = v.trim().parse::<i64>() {
                        offset = o;
                    }
                }
            } else {
                break; // "[Chorus]" after a timestamp is lyric text
            }
            rest = inner[end + 1..].trim_start();
        }
        if stamps.is_empty() {
            continue;
        }
        let line = strip_word_tags(rest);
        for t in stamps {
            out.push(Line {
                t,
                text: line.clone(),
            });
        }
    }

    // Spec: a positive offset makes lines appear sooner.
    for l in &mut out {
        l.t = (l.t as i64 - offset).max(0) as u64;
    }
    out.sort_by_key(|l| l.t);
    out
}

// --- turning a title into a lookup plan --------------------------------------

fn strip_audio_ext(s: &str) -> &str {
    match s.rsplit_once('.') {
        Some((stem, ext)) if AUDIO_EXTS.iter().any(|e| ext.eq_ignore_ascii_case(e)) => stem,
        _ => s,
    }
}

fn has_junk_word(s: &str) -> bool {
    s.split(|c: char| !c.is_alphanumeric())
        .any(|w| JUNK_WORDS.contains(&w.to_lowercase().as_str()))
}

/// Drop trailing `| Lirik Lagu` style segments (the first segment is always kept).
fn drop_junk_segments(s: &str) -> String {
    let kept: Vec<&str> = s
        .split(" | ")
        .enumerate()
        .filter(|(i, part)| *i == 0 || !has_junk_word(part))
        .map(|(_, part)| part)
        .collect();
    kept.join(" | ")
}

/// Drop `(...)` / `[...]` groups that only describe the upload.
fn drop_junk_groups(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(|c: char| c == '(' || c == '[') {
        out.push_str(&rest[..i]);
        let open = &rest[i..];
        let close = if open.starts_with('(') { ')' } else { ']' };
        match open.find(close) {
            Some(j) => {
                if !has_junk_word(&open[1..j]) {
                    out.push_str(&open[..=j]);
                }
                rest = &open[j + 1..];
            }
            None => {
                out.push_str(open);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Remove upload noise from a file name or title: "(Official Lyric Video)", "(320 kbps)",
/// "| Lirik Lagu", a trailing "Official Audio" / "Lyrics", underscores (which downloaders
/// put where `?` and `:` were), en/em dashes (made plain) and doubled spaces.
pub fn clean(s: &str) -> String {
    let text = drop_junk_segments(&drop_junk_groups(s))
        .replace('_', " ")
        .replace(|c| c == '–' || c == '—', "-");
    let mut words: Vec<&str> = text.split_whitespace().collect();
    'again: loop {
        for suffix in JUNK_SUFFIXES {
            let sw: Vec<&str> = suffix.split(' ').collect();
            let n = sw.len();
            if words.len() > n
                && words[words.len() - n..]
                    .iter()
                    .zip(&sw)
                    .all(|(a, b)| a.eq_ignore_ascii_case(b))
            {
                words.truncate(words.len() - n);
                while words.last() == Some(&"-") {
                    words.pop();
                }
                continue 'again;
            }
        }
        break;
    }
    words.join(" ")
}

/// YouTube auto-channels are named "Artist - Topic".
fn clean_artist(artist: &str) -> String {
    let a = clean(artist);
    match a.strip_suffix(" - Topic") {
        Some(x) => x.trim().to_string(),
        None => a,
    }
}

/// How to look a track up.
#[derive(Debug, PartialEq)]
pub struct Plan {
    /// Where this reading came from: "tags", "file name", "title tag" or "title".
    pub source: &'static str,
    /// "Artist - Title" as best we know it. Names the cache file.
    pub name: String,
    /// The artist came from the player's tags, so the artist/title split is trustworthy.
    pub tagged: bool,
    /// (title, artist) guesses for the exact lookup, most likely first.
    pub pairs: Vec<(String, String)>,
    /// Free-text query for the search endpoint (works whichever order the name is in).
    pub free: String,
}

/// Build the plan. With tags it's simple. Without them the title is the file name, which
/// can be "Artist - Title", "Title - Artist" or a bare title, so every reading is tried.
pub fn plan(title: &str, artist: &str) -> Plan {
    let t = clean(strip_audio_ext(title.trim()));
    let a = clean_artist(artist);
    if !a.is_empty() {
        return Plan {
            source: "tags",
            name: format!("{a} - {t}"),
            tagged: true,
            free: format!("{a} {t}"),
            pairs: vec![(t, a)],
        };
    }
    let split = t
        .split_once(" - ")
        .map(|(x, y)| (x.trim().to_string(), y.trim().to_string()))
        .filter(|(x, y)| !x.is_empty() && !y.is_empty());
    match split {
        Some((x, y)) => Plan {
            source: "title",
            name: t.clone(),
            tagged: false,
            free: format!("{x} {y}").replace(" - ", " "),
            pairs: vec![(y.clone(), x.clone()), (x, y)],
        },
        None => Plan {
            source: "title",
            name: t.clone(),
            tagged: false,
            free: t,
            pairs: vec![],
        },
    }
}

/// Uploader channels end up in the artist tag of YouTube rips ("Indolirik", "Lily del lyric").
fn channel_like(artist: &str) -> bool {
    let a = artist.to_lowercase();
    ["lyric", "lirik", "official"].iter().any(|w| a.contains(w))
}

/// Order readings by how much they know: trustworthy tags, then readings that contain an
/// artist and a title, then bare titles (which rely on the length check), and tags whose
/// artist looks like an uploader channel last.
fn rank(p: &Plan) -> u8 {
    if p.tagged {
        if p.pairs
            .first()
            .is_some_and(|(_, artist)| channel_like(artist))
        {
            3
        } else {
            0
        }
    } else if !p.pairs.is_empty() {
        1
    } else {
        2
    }
}

/// Streaming services decorate titles: "Song - Remastered 2011", "Song - Radio Edit",
/// "Song (feat. X)". Drop that tail so the lookup matches the plain recording.
pub fn simplify_title(title: &str) -> String {
    fn tail_like(text: &str) -> bool {
        let l = text.to_lowercase();
        ["single version", "radio edit", "album version"]
            .iter()
            .any(|p| l.contains(p))
            || l.split(|c: char| !c.is_alphanumeric()).any(|w| {
                w.starts_with("remaster")
                    || ["live", "feat", "featuring", "ft", "mono", "stereo"].contains(&w)
            })
    }
    let mut t = clean(strip_audio_ext(title.trim()));
    // " - Remastered 2011" style tail
    if let Some((head, tail)) = t.rsplit_once(" - ") {
        if !head.trim().is_empty() && tail_like(tail) {
            t = head.trim().to_string();
        }
    }
    // "(feat. X)" / "[Remastered]" groups
    let mut out = String::new();
    let mut rest = t.as_str();
    while let Some(i) = rest.find(|c: char| c == '(' || c == '[') {
        out.push_str(&rest[..i]);
        let open = &rest[i..];
        let close = if open.starts_with('(') { ')' } else { ']' };
        match open.find(close) {
            Some(j) => {
                if !tail_like(&open[1..j]) {
                    out.push_str(&open[..=j]);
                }
                rest = &open[j + 1..];
            }
            None => {
                out.push_str(open);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "A, B", "A & B", "A; B", "A feat. B" -> "A". Only used as an extra reading.
pub fn first_artist(artist: &str) -> String {
    let a = clean_artist(artist);
    let lower = a.to_lowercase();
    let mut cut = a.len();
    for sep in [
        ", ", " & ", "; ", " feat. ", " feat ", " ft. ", " x ", " and ",
    ] {
        if let Some(i) = lower.find(sep) {
            cut = cut.min(i);
        }
    }
    a[..cut].trim().to_string()
}

/// Every reasonable reading of a track, best first: the tags, the file name (VLC only),
/// and the title tag on its own (its text often holds "Artist - Title" while the artist
/// tag holds the uploader). Duplicates are dropped.
pub fn plans(title: &str, artist: &str, file: Option<&Path>) -> Vec<Plan> {
    let mut all: Vec<Plan> = Vec::new();
    let mut add = |mut p: Plan, source: &'static str| {
        p.source = source;
        if !p.free.is_empty() && !all.iter().any(|q| q.free.eq_ignore_ascii_case(&p.free)) {
            all.push(p);
        }
    };
    let by_tags = plan(title, artist);
    let tagged = by_tags.tagged;
    add(by_tags, if tagged { "tags" } else { "title" });
    if let Some(stem) = file.and_then(Path::file_stem) {
        add(plan(&stem.to_string_lossy(), ""), "file name");
    }
    if tagged {
        add(plan(title, ""), "title tag");
        // Streaming metadata: first artist only, version suffixes dropped.
        let t = simplify_title(title);
        let a = first_artist(artist);
        if !t.is_empty() && !a.is_empty() {
            add(plan(&t, &a), "simplified");
        }
    }
    all.sort_by_key(rank); // stable: ties keep the order above
    all
}

// --- LRCLIB client -----------------------------------------------------------

#[derive(Debug, PartialEq)]
pub enum Fetch {
    /// Raw LRC text.
    Found(String),
    /// No synced lyrics under any reading, but the server has plain (untimed) lyrics for the right song.
    Plain(String),
    /// The server answered and has no synced lyrics for this track.
    NotFound,
    /// Network or server trouble (with the reason). Worth retrying later.
    Failed(String),
}

pub struct Api {
    agent: ureq::Agent,
    base: String,
    /// What each request did, for the log. Drained by `take_steps`.
    steps: RefCell<Vec<String>>,
    /// Plain lyrics seen in a response while looking for synced ones (first one wins).
    plain: RefCell<Option<String>>,
}

impl Api {
    pub fn new(base: &str) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .user_agent(USER_AGENT)
            .build();
        Self {
            agent: config.into(),
            base: base.trim_end_matches('/').to_string(),
            steps: RefCell::new(Vec::new()),
            plain: RefCell::new(None),
        }
    }

    pub fn take_steps(&self) -> Vec<String> {
        std::mem::take(&mut *self.steps.borrow_mut())
    }

    fn step(&self, msg: String) {
        self.steps.borrow_mut().push(msg);
    }

    /// GET `{base}{path}` with query params. Ok(None) for 404, Err(reason) for anything else wrong.
    fn get(&self, path: &str, params: &[(&str, String)]) -> Result<Option<Value>, String> {
        let shown = params
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("&");
        let mut req = self.agent.get(format!("{}{}", self.base, path));
        for (k, v) in params {
            req = req.query(k, v);
        }
        let outcome = match req.call() {
            Ok(mut resp) => resp
                .body_mut()
                .read_to_string()
                .map_err(|e| format!("reading response: {e}"))
                .and_then(|b| {
                    serde_json::from_str::<Value>(&b)
                        .map(Some)
                        .map_err(|e| format!("bad JSON: {e}"))
                }),
            Err(ureq::Error::StatusCode(404)) => Ok(None),
            Err(e) => Err(e.to_string()),
        };
        let summary = match &outcome {
            Ok(None) => "404 not found".to_string(),
            Ok(Some(Value::Array(a))) => format!("200, {} result(s)", a.len()),
            Ok(Some(v)) => format!(
                "200, synced lyrics: {}",
                if synced_of(v).is_some() { "yes" } else { "no" }
            ),
            Err(e) => format!("FAILED: {e}"),
        };
        self.step(format!("GET {path}?{shown} -> {summary}"));
        outcome
    }

    /// Exact lookup by title + artist (+ album).
    fn exact(
        &self,
        title: &str,
        artist: &str,
        album: Option<&str>,
        duration_s: u64,
    ) -> Result<Option<String>, String> {
        let mut p = vec![
            ("track_name", title.to_string()),
            ("artist_name", artist.to_string()),
        ];
        if let Some(a) = album {
            p.push(("album_name", a.to_string()));
        }
        if duration_s > 0 {
            p.push(("duration", duration_s.to_string()));
        }
        let reply = self.get("/get", &p)?;
        if let Some(text) = reply.as_ref().and_then(plain_of) {
            self.keep_plain(text);
        }
        Ok(reply.and_then(|v| synced_of(&v)))
    }

    fn keep_plain(&self, text: String) {
        let mut slot = self.plain.borrow_mut();
        if slot.is_none() {
            *slot = Some(text);
        }
    }

    /// Search and keep the best hit that is the right song (title and artist), the right length,
    /// and preferably on the right album.
    fn search(
        &self,
        params: Vec<(&str, String)>,
        plan: &Plan,
        album: &str,
        duration_s: u64,
    ) -> Result<Option<String>, String> {
        Ok(match self.get("/search", &params)? {
            Some(Value::Array(items)) => {
                if let Some(text) = pick_with(&items, plan, album, duration_s, plain_of) {
                    self.keep_plain(text);
                }
                pick(&items, plan, album, duration_s)
            }
            _ => None,
        })
    }

    /// Results for the "Fix this song" list: what LRCLIB knows under this text, synced ones first.
    pub fn candidates(&self, text: &str) -> Result<Vec<Candidate>, String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(Vec::new());
        }
        let Some(Value::Array(items)) = self.get("/search", &[("q", text.to_string())])? else {
            return Ok(Vec::new());
        };
        let mut out: Vec<Candidate> = Vec::new();
        for it in &items {
            let (Some(title), Some(artist)) = (
                it.get("trackName").and_then(Value::as_str),
                it.get("artistName").and_then(Value::as_str),
            ) else {
                continue;
            };
            let c = Candidate {
                title: title.to_string(),
                artist: artist.to_string(),
                album: it
                    .get("albumName")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                duration_s: it
                    .get("duration")
                    .and_then(Value::as_f64)
                    .map_or(0, |d| d.round().max(0.0) as u64),
                synced: synced_of(it).is_some(),
            };
            // LRCLIB often lists the same recording several times.
            let same = |o: &Candidate| {
                fit::norm(&o.title) == fit::norm(&c.title)
                    && fit::norm(&o.artist) == fit::norm(&c.artist)
                    && o.duration_s.abs_diff(c.duration_s) <= 1
            };
            match out.iter_mut().find(|o| same(o)) {
                Some(o) => o.synced |= c.synced,
                None => out.push(c),
            }
        }
        out.sort_by_key(|c| !c.synced); // stable: synced ones first, LRCLIB's order otherwise
        out.truncate(CANDIDATES);
        Ok(out)
    }

    fn find(&self, plan: &Plan, album: &str, dur: u64) -> Result<Option<String>, String> {
        if plan.tagged {
            // Tags are reliable: exact lookups first, then fuzzier searches.
            let (title, artist) = &plan.pairs[0];
            if !album.is_empty() {
                if let Some(s) = self.exact(title, artist, Some(album), dur)? {
                    return Ok(Some(s));
                }
            }
            if let Some(s) = self.exact(title, artist, None, dur)? {
                return Ok(Some(s));
            }
            let by_fields = vec![
                ("track_name", title.clone()),
                ("artist_name", artist.clone()),
            ];
            if let Some(s) = self.search(by_fields, plan, album, dur)? {
                return Ok(Some(s));
            }
            return self.search(vec![("q", plan.free.clone())], plan, album, dur);
        }

        // File name only: one free-text search covers either order, then try each reading.
        if let Some(s) = self.search(vec![("q", plan.free.clone())], plan, album, dur)? {
            return Ok(Some(s));
        }
        for (title, artist) in &plan.pairs {
            if let Some(s) = self.exact(title, artist, None, dur)? {
                return Ok(Some(s));
            }
        }
        Ok(None)
    }

    /// Find synced lyrics for the plan.
    pub fn fetch_synced(&self, plan: &Plan, album: &str, duration_s: u64) -> Fetch {
        if plan.free.is_empty() {
            return Fetch::NotFound;
        }
        if !plan.tagged && duration_s == 0 {
            // Without an artist the track length is the only safeguard against a wrong song.
            self.step("skipped: no artist tag and no track length, a title alone would match the wrong song".into());
            return Fetch::NotFound;
        }
        match self.find(plan, album, duration_s) {
            Ok(Some(text)) => Fetch::Found(text),
            Ok(None) => Fetch::NotFound,
            Err(e) => Fetch::Failed(e),
        }
    }

    /// Try each reading in order until one finds lyrics. A network error stops the whole
    /// attempt (the next reading would fail the same way).
    pub fn fetch_any(&self, plans: &[Plan], album: &str, duration_s: u64) -> Fetch {
        self.plain.borrow_mut().take();
        for (i, p) in plans.iter().enumerate() {
            self.step(format!(
                "reading {} of {}: {} {:?}",
                i + 1,
                plans.len(),
                p.source,
                p.name
            ));
            match self.fetch_synced(p, album, duration_s) {
                Fetch::NotFound => {}
                done => return done,
            }
        }
        // Synced lyrics win under any reading; plain ones only when there are none at all.
        match self.plain.borrow_mut().take() {
            Some(text) => {
                self.step("no synced lyrics anywhere, using plain lyrics".into());
                Fetch::Plain(text)
            }
            None => Fetch::NotFound,
        }
    }
}

fn synced_of(v: &Value) -> Option<String> {
    v.get("syncedLyrics")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

fn plain_of(v: &Value) -> Option<String> {
    v.get("plainLyrics")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

fn pick(items: &[Value], plan: &Plan, album: &str, duration_s: u64) -> Option<String> {
    pick_with(items, plan, album, duration_s, synced_of)
}

/// Does a search hit name the song this reading is after? A hit without names can't be judged
/// (LRCLIB always has them) and passes, so only the length speaks for it.
fn hit_fits(hit: &Value, plan: &Plan) -> bool {
    let Some(title) = hit.get("trackName").and_then(Value::as_str) else {
        return true;
    };
    let artist = hit.get("artistName").and_then(Value::as_str);
    if plan.pairs.is_empty() {
        // A bare title: no artist to compare, so the title and the length have to do it.
        return fit::similar(title, &plan.free);
    }
    // An untagged "A - B" has both orders in `pairs`; either one may be the right reading.
    plan.pairs.iter().any(|(t, a)| {
        fit::similar(title, t) && artist.map_or(true, |hit_artist| fit::artist_fits(hit_artist, a))
    })
}

/// Plain lyrics as lines (untimed, `t` is 0): trailing spaces dropped, runs of blank lines
/// collapsed to one, blank lines at both ends removed.
pub fn plain_lines(text: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end();
        if line.is_empty() && out.last().map_or(true, |l| l.text.is_empty()) {
            continue;
        }
        out.push(Line {
            t: 0,
            text: line.to_string(),
        });
    }
    while out.last().is_some_and(|l| l.text.is_empty()) {
        out.pop();
    }
    out
}

/// Best search hit that `field` has lyrics for, that is the right song (see `hit_fits`) and,
/// when we know the length, is within a few seconds of it. A hit on the known album wins over
/// one that isn't; after that the closest length wins.
fn pick_with(
    items: &[Value],
    plan: &Plan,
    album: &str,
    duration_s: u64,
    field: fn(&Value) -> Option<String>,
) -> Option<String> {
    let want = duration_s as f64;
    items
        .iter()
        .filter_map(|it| {
            if !hit_fits(it, plan) {
                return None;
            }
            let lyrics = field(it)?;
            let off_album = album.is_empty()
                || !it
                    .get("albumName")
                    .and_then(Value::as_str)
                    .is_some_and(|a| fit::similar(a, album));
            if duration_s == 0 {
                return Some((off_album, 0.0, lyrics));
            }
            let diff = (it.get("duration").and_then(Value::as_f64)? - want).abs();
            (diff <= DURATION_SLACK_S).then_some((off_album, diff, lyrics))
        })
        .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
        .map(|(_, _, lyrics)| lyrics)
}

/// What the user picked by hand for a track: the only reading that is tried for it.
pub fn pick_plan(title: &str, artist: &str) -> Plan {
    Plan {
        source: "your pick",
        name: format!("{artist} - {title}"),
        tagged: true,
        free: format!("{artist} {title}"),
        pairs: vec![(title.to_string(), artist.to_string())],
    }
}

/// One result in the "Fix this song" list.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_s: u64,
    /// LRCLIB has synced lyrics for it (the list shows these first).
    pub synced: bool,
}

/// Look text up on LRCLIB for the "Fix this song" list.
pub fn search_candidates(base: &str, text: &str) -> Result<Vec<Candidate>, String> {
    Api::new(base).candidates(text)
}

// --- resolving and storing ---------------------------------------------------

pub struct Resolver {
    api: Api,
    /// `<root>\Lemmabase\lyrics`, when a library folder is set (it can change while running).
    store: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    log: Option<PathBuf>,
    /// Songs picked by hand in "Fix this song" (`library::picks`), when there is a place for them.
    picks: Option<PathBuf>,
    /// Tracks the server definitively has nothing for, so each is asked about once per run.
    misses: HashSet<String>,
    /// Set by `resolve`: the last call went to the network.
    pub used_network: bool,
    /// Set by `resolve`: the last call failed because of the network or server (worth retrying).
    pub failed: bool,
    /// Set by `resolve`: the lines returned are plain lyrics (no timing), not synced ones.
    pub plain: bool,
}

impl Resolver {
    pub fn new(api_base: &str, cache_dir: Option<PathBuf>) -> Self {
        Self {
            api: Api::new(api_base),
            store: None,
            cache_dir,
            log: None,
            picks: None,
            misses: HashSet::new(),
            used_network: false,
            failed: false,
            plain: false,
        }
    }

    /// Where the songs picked by hand are kept (`None`: nowhere, so no picks apply).
    pub fn set_picks(&mut self, path: Option<PathBuf>) {
        self.picks = path;
    }

    /// Where the library keeps lyrics (`None`: no library folder).
    pub fn set_store(&mut self, dir: Option<PathBuf>) {
        self.store = dir;
    }

    /// Write a line per lookup step to this file (see `note`).
    /// Give tracks that weren't found another chance (the tray's "retry" item).
    pub fn forget_misses(&mut self) {
        self.misses.clear();
    }

    pub fn with_log(mut self, path: Option<PathBuf>) -> Self {
        self.log = path;
        self
    }

    /// Append a line to the log, if one is configured.
    pub fn note(&self, msg: impl AsRef<str>) {
        if let Some(path) = &self.log {
            append_log(path, msg.as_ref());
        }
    }

    pub fn resolve(&mut self, q: &Query) -> Option<Vec<Line>> {
        self.used_network = false;
        self.failed = false;
        self.plain = false;
        // A song the user picked by hand replaces every automatic guess for this track: it is the
        // only reading, with its own album and length, and nothing stored under the old guesses
        // (library, next to the file, cache) is used.
        let pick = self
            .picks
            .as_deref()
            .and_then(|p| picks::get(p, &picks::key_for(q.file.as_deref(), &q.title, &q.artist)));
        let (plans, album, duration_s) = match &pick {
            Some(p) => (
                vec![pick_plan(&p.title, &p.artist)],
                p.album.trim().to_string(),
                if p.duration_s > 0 {
                    p.duration_s
                } else {
                    q.duration_s
                },
            ),
            None => (
                plans(&q.title, &q.artist, q.file.as_deref()),
                q.album.trim().to_string(),
                q.duration_s,
            ),
        };
        if plans.is_empty() {
            return None;
        }
        self.note(format!(
            "track: title={:?} artist={:?} album={:?} length={}s file={}",
            q.title,
            q.artist,
            q.album,
            q.duration_s,
            q.file
                .as_deref()
                .map_or("-".into(), |f| f.display().to_string()),
        ));
        if let Some(p) = &pick {
            self.note(format!(
                "  your pick: {} - {} ({}s)",
                p.artist, p.title, duration_s
            ));
        }
        self.note(format!(
            "  readings to try: {}",
            plans
                .iter()
                .map(|p| format!("{} {:?}", p.source, p.name))
                .collect::<Vec<_>>()
                .join(" | ")
        ));

        let beside = if pick.is_some() {
            None
        } else {
            q.file.as_ref().map(|f| f.with_extension("lrc"))
        };
        let cached = self.cache_path(&plans[0].name);
        // Every reading of the track is tried in the library: the file may have been stored
        // under the name the file gave it, or the name the tags gave it.
        let stored: Vec<PathBuf> = match &self.store {
            Some(dir) => plans.iter().map(|p| store_path(dir, &p.name)).collect(),
            None => Vec::new(),
        };
        for (path, what) in stored
            .iter()
            .map(|p| (p, "the library"))
            .chain(beside.iter().map(|p| (p, ".lrc next to the file")))
            .chain(cached.iter().map(|p| (p, "cached copy")))
        {
            if let Some(lines) = read_lrc(path) {
                self.note(format!("  using the {what}: {}", path.display()));
                return Some(lines);
            }
        }

        // Plain lyrics saved earlier (never preferred over synced ones, which were looked for above).
        let plain_files: Vec<PathBuf> = self
            .store
            .iter()
            .flat_map(|dir| plans.iter().map(move |p| plain_path(dir, &p.name)))
            .chain(self.cache_dir.iter().map(|d| plain_path(d, &plans[0].name)))
            .collect();
        for path in &plain_files {
            if let Some(lines) = read_plain(path) {
                self.note(format!("  using saved plain lyrics: {}", path.display()));
                self.plain = true;
                return Some(lines);
            }
        }

        if self.misses.contains(&q.key) {
            self.note("  skipped: already looked up this run, nothing found");
            return None;
        }
        self.used_network = true;
        let fetched = self.api.fetch_any(&plans, &album, duration_s);
        for step in self.api.take_steps() {
            self.note(format!("  {step}"));
        }
        match fetched {
            Fetch::Found(text) => {
                let lines = parse_lrc(&text);
                if lines.is_empty() {
                    self.misses.insert(q.key.clone());
                    self.note("  result: server returned lyrics that couldn't be parsed");
                    return None;
                }
                let saved = match self.store.as_deref() {
                    Some(dir) => save_in_store(
                        dir,
                        &plans[0].name,
                        &text,
                        beside.as_deref(),
                        cached.as_deref(),
                    ),
                    None => save(beside.as_deref(), cached.as_deref(), &text),
                };
                self.note(format!("  result: FOUND, {} lines, {saved}", lines.len()));
                Some(lines)
            }
            Fetch::Plain(text) => {
                let lines = plain_lines(&text);
                if lines.is_empty() {
                    self.misses.insert(q.key.clone());
                    self.note("  result: plain lyrics were empty");
                    return None;
                }
                let saved = save_plain(
                    self.store.as_deref(),
                    self.cache_dir.as_deref(),
                    &plans[0].name,
                    &text,
                );
                self.note(format!(
                    "  result: FOUND plain lyrics (no timing), {} lines, {saved}",
                    lines.len()
                ));
                self.plain = true;
                Some(lines)
            }
            Fetch::NotFound => {
                self.misses.insert(q.key.clone());
                self.note("  result: not found (no synced lyrics on LRCLIB for this track)");
                None
            }
            Fetch::Failed(why) => {
                self.failed = true;
                self.note(format!("  result: NETWORK/SERVER ERROR, will retry: {why}"));
                None
            }
        }
    }

    fn cache_path(&self, name: &str) -> Option<PathBuf> {
        let dir = self.cache_dir.as_ref()?;
        Some(dir.join(format!("{}.lrc", sanitize(name))))
    }
}

/// `<folder>\Artist - Title.txt`: plain lyrics, kept apart from the synced `.lrc` files.
fn plain_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{}.txt", sanitize(name)))
}

fn read_plain(path: &Path) -> Option<Vec<Line>> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_LRC_BYTES {
        return None;
    }
    let lines = plain_lines(&String::from_utf8_lossy(&fs::read(path).ok()?));
    (!lines.is_empty()).then_some(lines)
}

/// Save plain lyrics in the library, else in the cache. Never next to the music (a `.txt` there
/// would clutter the folder), never over an existing file.
fn save_plain(store: Option<&Path>, cache: Option<&Path>, name: &str, text: &str) -> String {
    for dir in store.into_iter().chain(cache) {
        let path = plain_path(dir, name);
        let _ = fs::create_dir_all(dir);
        match write_new(&path, text) {
            Ok(()) => return format!("saved {}", path.display()),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                return format!("{} already exists, left untouched", path.display())
            }
            Err(_) => continue,
        }
    }
    "not saved (no writable folder)".to_string()
}

/// `<library lyrics folder>\Artist - Title.lrc`
fn store_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{}.lrc", sanitize(name)))
}

/// Save into the library. If that fails (unplugged drive, no permission) fall back to the
/// old places so the lyrics are not lost.
fn save_in_store(
    dir: &Path,
    name: &str,
    text: &str,
    beside: Option<&Path>,
    cached: Option<&Path>,
) -> String {
    let path = store_path(dir, name);
    match write_new(&path, text) {
        Ok(()) => format!("saved in the library: {}", path.display()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            format!("{} already exists, left untouched", path.display())
        }
        Err(e) => format!(
            "couldn't write to the library ({e}); {}",
            save(beside, cached, text)
        ),
    }
}

pub(crate) fn sanitize(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed: String = cleaned
        .trim()
        .trim_end_matches('.')
        .chars()
        .take(120)
        .collect();
    if trimmed.is_empty() {
        "untitled".to_string()
    } else {
        trimmed
    }
}

fn read_lrc(path: &Path) -> Option<Vec<Line>> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_LRC_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let lines = parse_lrc(&String::from_utf8_lossy(&bytes));
    (!lines.is_empty()).then_some(lines)
}

/// Create the file only if it doesn't exist: never overwrite a lyrics file the user made.
fn write_new(path: &Path, text: &str) -> io::Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    f.write_all(text.as_bytes())
}

/// Save next to the music file; if that isn't possible (read-only folder, network
/// share, removed drive) use the cache folder instead. Returns where it went, for the log.
fn save(beside: Option<&Path>, cached: Option<&Path>, text: &str) -> String {
    let mut note = String::new();
    if let Some(p) = beside {
        match write_new(p, text) {
            Ok(()) => return format!("saved next to the music file: {}", p.display()),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                return format!("{} already exists, left untouched", p.display())
            }
            Err(e) => note = format!("couldn't write next to the file ({e}); "),
        }
    }
    if let Some(p) = cached {
        if let Some(dir) = p.parent() {
            let _ = fs::create_dir_all(dir);
        }
        return match fs::write(p, text) {
            Ok(()) => format!("{note}saved to the cache: {}", p.display()),
            Err(e) => format!("{note}couldn't save to the cache either ({e})"),
        };
    }
    format!("{note}not saved anywhere")
}

/// Append a line to the log, starting over when it gets big.
pub(crate) fn append_log(path: &Path, text: &str) {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if fs::metadata(path)
        .map(|m| m.len() > MAX_LOG_BYTES)
        .unwrap_or(false)
    {
        let _ = fs::remove_file(path);
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{text}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    // ---- parsing ----

    #[test]
    fn parses_stamps_fractions_and_multiple_stamps() {
        let lrc = "[ar:Band]\n[ti:Song]\n[00:01.5]one\n[00:02.50][01:03.123]two\n[00:04]three\n";
        let l = parse_lrc(lrc);
        let got: Vec<(u64, &str)> = l.iter().map(|x| (x.t, x.text.as_str())).collect();
        assert_eq!(
            got,
            vec![
                (1_500, "one"),
                (2_500, "two"),
                (4_000, "three"),
                (63_123, "two")
            ]
        );
    }

    #[test]
    fn keeps_empty_lines_strips_word_tags_and_bom() {
        let lrc =
            "\u{feff}[00:10.00]<00:10.00>he<00:10.40>llo\n[00:20.00]\n[00:30.00][Chorus] la\n";
        let l = parse_lrc(lrc);
        assert_eq!(l[0].text, "hello");
        assert_eq!(
            l[1],
            Line {
                t: 20_000,
                text: String::new()
            }
        );
        assert_eq!(l[2].text, "[Chorus] la");
    }

    #[test]
    fn applies_offset_tag_and_ignores_garbage() {
        let l =
            parse_lrc("[offset:+500]\n[00:01.00]a\nnot a lyric line\n[xx:yy]b\n[00:00.20]early\n");
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].t, l[0].text.as_str()), (0, "early")); // clamped at 0
        assert_eq!((l[1].t, l[1].text.as_str()), (500, "a"));
        assert!(parse_lrc("just words\nno stamps").is_empty());
    }

    // ---- cleaning and planning (names taken from a real library) ----

    #[test]
    fn cleans_upload_junk() {
        let c = |s: &str| clean(strip_audio_ext(s));
        assert_eq!(c("TULUS  Diri Official Lyric Video.mp3"), "TULUS Diri");
        assert_eq!(
            c("Badut Pt.2_ Tak apa - Raavfy (Official Lyric Video) (320 kbps).mp3"),
            "Badut Pt.2 Tak apa - Raavfy"
        );
        assert_eq!(
            c("FUR - If You Know That I'm Lonely (Official Video) (320 kbps).mp3"),
            "FUR - If You Know That I'm Lonely"
        );
        assert_eq!(
            c("John Michael Howell - Happy Song [Official Music Video] (320 kbps).mp3"),
            "John Michael Howell - Happy Song"
        );
        assert_eq!(c("keshi - LIMBO (Lyric Video).mp3"), "keshi - LIMBO");
        assert_eq!(c("Low Mana  Black Book Lyrics.mp3"), "Low Mana Black Book");
        assert_eq!(c("Ruel - Face To Face Lyrics.mp3"), "Ruel - Face To Face");
        assert_eq!(
            c("Kala Itu - Raavfy ( Lirik video ) (320 kbps).mp3"),
            "Kala Itu - Raavfy"
        );
    }

    #[test]
    fn cleans_the_junk_seen_in_real_youtube_rip_tags() {
        let c = |s: &str| clean(s);
        assert_eq!(
            c("Bernadya - Apa Mungkin | Lirik Lagu"),
            "Bernadya - Apa Mungkin"
        );
        assert_eq!(
            c("A Piece Of You – Nathaniel Constantin (Lyrics)"),
            "A Piece Of You - Nathaniel Constantin"
        );
        assert_eq!(
            c("Angau by Fahimi (Delulu Version)"),
            "Angau by Fahimi (Delulu Version)"
        );
        assert_eq!(c("Song | Remix"), "Song | Remix"); // a pipe alone is not junk
    }

    #[test]
    fn readings_are_ranked_and_deduplicated() {
        let order = |t: &str, a: &str, f: Option<&str>| -> Vec<String> {
            plans(t, a, f.map(Path::new))
                .iter()
                .map(|p| format!("{}:{}", p.source, p.name))
                .collect()
        };
        // good tags first, then the file name
        assert_eq!(
            order("Song", "Band", Some("/m/My Song.mp3")),
            vec!["tags:Band - Song", "file name:My Song", "title tag:Song"]
        );
        // uploader as artist: the artist hidden in the title tag wins, the junk tags go last
        assert_eq!(
            order(
                "A Piece Of You – Nathaniel Constantin (Lyrics)",
                "Lily del lyric",
                Some("/m/A Piece of You.mp3")
            ),
            vec![
                "title tag:A Piece Of You - Nathaniel Constantin",
                "file name:A Piece of You",
                "tags:Lily del lyric - A Piece Of You - Nathaniel Constantin",
            ]
        );
        // untagged: VLC shows the file name as the title, so both readings are one
        assert_eq!(
            order("blue.mp3", "", Some("/m/blue.mp3")),
            vec!["title:blue"]
        );
        assert!(order("", "", None).is_empty());
    }

    #[test]
    fn keeps_parts_of_a_title_that_matter() {
        let c = |s: &str| clean(strip_audio_ext(s));
        // featuring / version info is part of the track name on LRCLIB
        assert_eq!(
            c("Let Her Go (feat. Ed Sheeran) - Anniversary Edition - Passenger.mp3"),
            "Let Her Go (feat. Ed Sheeran) - Anniversary Edition - Passenger"
        );
        assert_eq!(
            c("Mata Ke Hati (Acoustic Version).mp3"),
            "Mata Ke Hati (Acoustic Version)"
        );
        assert_eq!(c("夜に駆ける - YOASOBI.mp3"), "夜に駆ける - YOASOBI");
        assert_eq!(c("Lyrics.mp3"), "Lyrics"); // never reduce a name to nothing
        assert_eq!(c("Unclosed (bracket.mp3"), "Unclosed (bracket");
    }

    #[test]
    fn streaming_titles_and_artists_simplify() {
        assert_eq!(simplify_title("Hey Jude - Remastered 2015"), "Hey Jude");
        assert_eq!(simplify_title("Song (feat. Someone)"), "Song");
        assert_eq!(simplify_title("Song - Radio Edit"), "Song");
        assert_eq!(
            simplify_title("Alive (Spanish Version)"),
            "Alive (Spanish Version)"
        );
        assert_eq!(simplify_title("Plain"), "Plain");
        assert_eq!(first_artist("Lorde, Bleachers"), "Lorde");
        assert_eq!(first_artist("A & B"), "A");
        assert_eq!(first_artist("Solo Artist"), "Solo Artist");
        let p = plans("Hey Jude - Remastered 2015", "The Beatles, Someone", None);
        assert!(p
            .iter()
            .any(|x| x.source == "simplified" && x.name == "The Beatles - Hey Jude"));
        // nothing extra when the tags are already plain
        assert!(!plans("Plain", "Solo", None)
            .iter()
            .any(|x| x.source == "simplified"));
    }

    #[test]
    fn plans_cover_every_naming_style() {
        // tags win
        let p = plan("Afterthought", "Joji");
        assert!(p.tagged);
        assert_eq!(
            p.pairs,
            vec![("Afterthought".to_string(), "Joji".to_string())]
        );
        assert_eq!(p.name, "Joji - Afterthought");

        // "Title - Artist" and "Artist - Title" both end up in the guesses
        let p = plan("Afterthought - Joji.mp3", "");
        assert!(!p.tagged);
        assert_eq!(p.free, "Afterthought Joji");
        assert_eq!(
            p.pairs,
            vec![
                ("Joji".to_string(), "Afterthought".to_string()),
                ("Afterthought".to_string(), "Joji".to_string())
            ]
        );

        // bare title
        let p = plan("Best Part.mp3", "");
        assert_eq!((p.free.as_str(), p.pairs.len()), ("Best Part", 0));

        // junk is gone before anything is asked
        assert_eq!(
            plan("TULUS  Diri Official Lyric Video.mp3", "").free,
            "TULUS Diri"
        );
    }

    // ---- mock LRCLIB ----

    /// First route whose pattern occurs in the request path answers; default is 404.
    fn serve(routes: Vec<(&'static str, u16, String)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = log.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 4096];
                let n = std::io::Read::read(&mut s, &mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req
                    .lines()
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("")
                    .to_string();
                seen.lock().unwrap().push(path.clone());
                let (code, body) = routes
                    .iter()
                    .find(|(pat, _, _)| path.contains(pat))
                    .map(|(_, c, b)| (*c, b.clone()))
                    .unwrap_or((404, "{}".to_string()));
                let reason = if code == 200 { "OK" } else { "Not Found" };
                let reply = format!(
                    "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(reply.as_bytes());
            }
        });
        (format!("http://127.0.0.1:{port}/api"), log)
    }

    const SYNCED: &str = "[00:01.00]hello\n[00:05.00]world\n";

    fn hit(duration: f64, synced: Option<&str>) -> Value {
        serde_json::json!({ "duration": duration, "syncedLyrics": synced, "plainLyrics": "x" })
    }

    fn dead_base() -> String {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        format!("http://127.0.0.1:{port}/api")
    }

    #[test]
    fn exact_match_sends_the_right_query() {
        let (base, log) = serve(vec![(
            "/api/get",
            200,
            hit(200.0, Some(SYNCED)).to_string(),
        )]);
        let got = Api::new(&base).fetch_synced(&plan("Song", "Band"), "LP", 200);
        assert_eq!(got, Fetch::Found(SYNCED.into()));
        let req = log.lock().unwrap()[0].clone();
        for part in [
            "track_name=Song",
            "artist_name=Band",
            "album_name=LP",
            "duration=200",
        ] {
            assert!(req.contains(part), "{req} should contain {part}");
        }
    }

    #[test]
    fn tagged_track_falls_back_to_search_and_picks_by_duration() {
        let items = serde_json::json!([
            hit(200.0, None), // right length, no synced lyrics
            hit(400.0, Some("[00:01.00]wrong version")),
            hit(202.5, Some(SYNCED)), // within slack
        ]);
        let (base, log) = serve(vec![("/api/search", 200, items.to_string())]);
        let got = Api::new(&base).fetch_synced(&plan("Song", "Band"), "LP", 200);
        assert_eq!(got, Fetch::Found(SYNCED.into()));
        let paths = log.lock().unwrap().clone();
        assert_eq!(paths.len(), 3); // get with album, get without, search
        assert!(paths[0].contains("album_name") && !paths[1].contains("album_name"));
        assert!(paths[2].contains("/api/search"));
    }

    #[test]
    fn no_synced_lyrics_is_not_found_and_dead_server_is_failed() {
        let (base, _) = serve(vec![
            ("/api/get", 200, hit(200.0, None).to_string()),
            (
                "/api/search",
                200,
                serde_json::json!([hit(200.0, None)]).to_string(),
            ),
        ]);
        assert_eq!(
            Api::new(&base).fetch_synced(&plan("Song", "Band"), "", 200),
            Fetch::NotFound
        );
        let dead = Api::new(&dead_base());
        assert!(matches!(
            dead.fetch_synced(&plan("Song", "Band"), "", 200),
            Fetch::Failed(_)
        ));
        let steps = dead.take_steps();
        assert!(steps[0].contains("FAILED"), "{steps:?}");
    }

    #[test]
    fn bare_title_without_length_is_not_looked_up() {
        let (base, log) = serve(vec![]);
        assert_eq!(
            Api::new(&base).fetch_synced(&plan("blue.mp3", ""), "", 0),
            Fetch::NotFound
        );
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn title_artist_file_name_is_found_with_one_search() {
        // "Afterthought - Joji.mp3": title first, artist second. One free-text search handles it.
        let items = serde_json::json!([
            hit(150.0, Some("[00:01.00]wrong song")),
            hit(214.0, Some(SYNCED))
        ]);
        let (base, log) = serve(vec![("/api/search", 200, items.to_string())]);
        let got = Api::new(&base).fetch_synced(&plan("Afterthought - Joji.mp3", ""), "", 214);
        assert_eq!(got, Fetch::Found(SYNCED.into()));
        let paths = log.lock().unwrap().clone();
        assert_eq!(paths.len(), 1);
        assert!(
            paths[0].contains("Afterthought") && paths[0].contains("Joji"),
            "{paths:?}"
        );
    }

    #[test]
    fn file_name_search_miss_tries_both_readings_of_the_name() {
        let (base, log) = serve(vec![
            ("/api/search", 200, "[]".into()),
            (
                "track_name=Afterthought",
                200,
                hit(214.0, Some(SYNCED)).to_string(),
            ), // 2nd reading is right
            ("/api/get", 404, "{}".into()),
        ]);
        let got = Api::new(&base).fetch_synced(&plan("Afterthought - Joji.mp3", ""), "", 214);
        assert_eq!(got, Fetch::Found(SYNCED.into()));
        let paths = log.lock().unwrap().clone();
        assert_eq!(paths.len(), 3); // search, get(title=Joji), get(title=Afterthought)
        assert!(
            paths[1].contains("track_name=Joji") && paths[2].contains("track_name=Afterthought")
        );
    }

    #[test]
    fn untagged_file_is_found_by_search_with_matching_length() {
        let items = serde_json::json!([hit(214.0, Some(SYNCED))]);
        let (base, log) = serve(vec![("/api/search", 200, items.to_string())]);
        let got = Api::new(&base).fetch_synced(&plan("blue.mp3", ""), "", 214);
        assert_eq!(got, Fetch::Found(SYNCED.into()));
        let req = log.lock().unwrap()[0].clone();
        assert!(req.contains("q=blue"));
    }

    // ---- resolving / storing ----

    fn tmp(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let p =
            std::env::temp_dir().join(format!("lemma-test-{name}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn query(file: Option<PathBuf>) -> Query {
        Query {
            key: "k".into(),
            title: "Song".into(),
            artist: "Band".into(),
            album: "LP".into(),
            duration_s: 200,
            file,
        }
    }

    fn plain_only(duration: f64) -> Value {
        serde_json::json!({ "duration": duration, "syncedLyrics": null, "plainLyrics": "line one\n\n\nline two  \n" })
    }

    #[test]
    fn plain_lines_are_tidied() {
        let l = plain_lines("\n\nfirst  \n\n\n\nsecond\n  \n");
        let t: Vec<&str> = l.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(t, vec!["first", "", "second"]);
        assert!(l.iter().all(|x| x.t == 0));
        assert!(plain_lines("   \n\n").is_empty());
    }

    #[test]
    fn plain_lyrics_are_used_only_when_nothing_is_synced_and_are_saved_as_txt() {
        let dir = tmp("plain");
        let (base, log) = serve(vec![("/api/get", 200, plain_only(200.0).to_string())]);
        let store = dir.join("lyrics");
        fs::create_dir_all(&store).unwrap();
        let mut r = Resolver::new(&base, Some(dir.join("cache")));
        r.set_store(Some(store.clone()));
        let lines = r
            .resolve(&query(Some(dir.join("My Song.mp3"))))
            .expect("plain lyrics");
        assert!(r.plain);
        assert_eq!(lines.len(), 3); // line one, blank, line two
        assert_eq!(
            fs::read_to_string(store.join("Band - Song.txt")).unwrap(),
            "line one\n\n\nline two  \n"
        );
        assert!(
            !dir.join("My Song.txt").exists() && !dir.join("My Song.lrc").exists(),
            "nothing next to the music"
        );
        let requests = log.lock().unwrap().len();

        // A new run reads the saved .txt without asking the server.
        let mut again = Resolver::new(&base, Some(dir.join("cache")));
        again.set_store(Some(store));
        assert_eq!(again.resolve(&query(None)).unwrap(), lines);
        assert!(again.plain);
        assert_eq!(log.lock().unwrap().len(), requests);
    }

    #[test]
    fn synced_lyrics_found_under_a_later_step_beat_plain_ones() {
        let dir = tmp("plain-vs-synced");
        let items = serde_json::json!([hit(200.0, Some(SYNCED))]);
        let (base, _) = serve(vec![
            ("/api/get", 200, plain_only(200.0).to_string()),
            ("/api/search", 200, items.to_string()),
        ]);
        let mut r = Resolver::new(&base, Some(dir.join("cache")));
        let lines = r.resolve(&query(None)).unwrap();
        assert!(!r.plain);
        assert_eq!(lines.len(), 2);
        assert!(!dir.join("cache").join("Band - Song.txt").exists());
    }

    #[test]
    fn plain_search_hits_of_the_wrong_length_are_ignored() {
        let items = serde_json::json!([plain_only(400.0)]);
        let (base, _) = serve(vec![("/api/search", 200, items.to_string())]);
        assert_eq!(
            Api::new(&base).fetch_any(&plans("Song", "Band", None), "", 200),
            Fetch::NotFound
        );
    }

    #[test]
    fn downloads_next_to_the_music_then_reuses_it_offline() {
        let dir = tmp("beside");
        let file = dir.join("My Song.mp3");
        let (base, log) = serve(vec![(
            "/api/get",
            200,
            hit(200.0, Some(SYNCED)).to_string(),
        )]);

        let mut r = Resolver::new(&base, Some(dir.join("cache")));
        let lines = r.resolve(&query(Some(file.clone()))).expect("lyrics");
        assert_eq!(lines.len(), 2);
        assert_eq!(fs::read_to_string(dir.join("My Song.lrc")).unwrap(), SYNCED);
        assert!(!dir.join("cache").exists(), "cache is only a fallback");
        let requests = log.lock().unwrap().len();

        // A fresh resolver (new run of the app) uses the saved file and makes no request.
        let mut r2 = Resolver::new(&base, Some(dir.join("cache")));
        assert_eq!(r2.resolve(&query(Some(file))).unwrap(), lines);
        assert_eq!(log.lock().unwrap().len(), requests);
    }

    #[test]
    fn untagged_track_is_saved_beside_the_file_via_search() {
        let dir = tmp("untagged");
        let file = dir.join("Afterthought - Joji.mp3");
        let items = serde_json::json!([hit(214.0, Some(SYNCED))]);
        let (base, _) = serve(vec![("/api/search", 200, items.to_string())]);

        let q = Query {
            key: "u".into(),
            title: "Afterthought - Joji.mp3".into(), // what VLC shows for an untagged file
            artist: String::new(),
            album: String::new(),
            duration_s: 214,
            file: Some(file),
        };
        assert!(Resolver::new(&base, None).resolve(&q).is_some());
        assert_eq!(
            fs::read_to_string(dir.join("Afterthought - Joji.lrc")).unwrap(),
            SYNCED
        );
    }

    fn rip_query(title: &str, artist: &str, secs: u64, file: PathBuf) -> Query {
        Query {
            key: "rip".into(),
            title: title.into(),
            artist: artist.into(),
            album: title.into(), // rips put the video title in the album tag too
            duration_s: secs,
            file: Some(file),
        }
    }

    #[test]
    fn junk_tags_fall_back_to_the_file_name() {
        // From a real log: artist tag "Indolirik" (the channel), title tag "... | Lirik Lagu".
        let dir = tmp("junk-tags");
        let file = dir.join("Apa Mungkin - Bernadya.mp3");
        let hits = serde_json::json!([hit(237.0, Some(SYNCED))]);
        let (base, log) = serve(vec![("q=Apa", 200, hits.to_string())]);

        let q = rip_query(
            "Bernadya - Apa Mungkin | Lirik Lagu",
            "Indolirik",
            237,
            file,
        );
        assert!(Resolver::new(&base, None).resolve(&q).is_some());

        let paths = log.lock().unwrap().clone();
        assert_eq!(paths.len(), 1, "found by the first reading: {paths:?}");
        assert!(paths.iter().all(|p| !p.contains("Indolirik")));
        assert_eq!(
            fs::read_to_string(dir.join("Apa Mungkin - Bernadya.lrc")).unwrap(),
            SYNCED
        );
    }

    #[test]
    fn uploader_as_artist_uses_the_artist_in_the_title_tag() {
        // From a real log: file "A Piece of You.mp3" has no artist, the artist tag is the uploader.
        let dir = tmp("uploader");
        let hits = serde_json::json!([hit(236.0, Some(SYNCED))]);
        let (base, log) = serve(vec![("Nathaniel", 200, hits.to_string())]);

        let q = rip_query(
            "A Piece Of You – Nathaniel Constantin (Lyrics)",
            "Lily del lyric",
            236,
            dir.join("A Piece of You.mp3"),
        );
        assert!(Resolver::new(&base, None).resolve(&q).is_some());
        let paths = log.lock().unwrap().clone();
        assert_eq!(paths.len(), 1, "{paths:?}");
        assert!(!paths[0].contains("Lily"));
    }

    #[test]
    fn a_wrong_length_hit_is_never_accepted_from_any_reading() {
        let dir = tmp("wrong-length");
        let hits = serde_json::json!([hit(300.0, Some(SYNCED))]); // a different song with the same name
        let (base, _) = serve(vec![("/api/search", 200, hits.to_string())]);
        let q = rip_query("Best Part", "", 236, dir.join("Best Part.mp3"));
        assert!(Resolver::new(&base, None).resolve(&q).is_none());
        assert!(!dir.join("Best Part.lrc").exists());
    }

    #[test]
    fn never_overwrites_an_existing_lrc() {
        let dir = tmp("keep");
        fs::write(dir.join("Other.lrc"), "[00:09.00]mine\n").unwrap();
        let (base, log) = serve(vec![(
            "/api/get",
            200,
            hit(200.0, Some(SYNCED)).to_string(),
        )]);

        let mut r = Resolver::new(&base, None);
        let lines = r.resolve(&query(Some(dir.join("Other.mp3")))).unwrap();
        assert_eq!(
            lines,
            vec![Line {
                t: 9_000,
                text: "mine".into()
            }]
        );
        assert!(log.lock().unwrap().is_empty());
        assert_eq!(
            fs::read_to_string(dir.join("Other.lrc")).unwrap(),
            "[00:09.00]mine\n"
        );
    }

    #[test]
    fn falls_back_to_the_cache_when_the_music_folder_is_not_writable() {
        let dir = tmp("fallback");
        let (base, _) = serve(vec![(
            "/api/get",
            200,
            hit(200.0, Some(SYNCED)).to_string(),
        )]);
        let mut r = Resolver::new(&base, Some(dir.join("cache")));

        // The folder doesn't exist, so creating the .lrc there fails.
        let lines = r
            .resolve(&query(Some(dir.join("gone").join("x.mp3"))))
            .unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(
            fs::read_to_string(dir.join("cache").join("Band - Song.lrc")).unwrap(),
            SYNCED
        );
    }

    #[test]
    fn online_only_sources_use_the_cache() {
        let dir = tmp("cache");
        let (base, log) = serve(vec![(
            "/api/get",
            200,
            hit(200.0, Some(SYNCED)).to_string(),
        )]);
        let mut r = Resolver::new(&base, Some(dir.join("cache")));
        assert!(r.resolve(&query(None)).is_some());
        assert!(dir.join("cache").join("Band - Song.lrc").exists());
        let n = log.lock().unwrap().len();
        assert!(Resolver::new(&base, Some(dir.join("cache")))
            .resolve(&query(None))
            .is_some());
        assert_eq!(log.lock().unwrap().len(), n);
    }

    #[test]
    fn with_a_library_lyrics_go_there_and_not_beside_the_file() {
        let dir = tmp("lib");
        let store = dir.join("Lemmabase").join("lyrics");
        fs::create_dir_all(&store).unwrap();
        let file = dir.join("music").join("My Song.mp3");
        fs::create_dir_all(dir.join("music")).unwrap();
        let (base, log) = serve(vec![(
            "/api/get",
            200,
            hit(200.0, Some(SYNCED)).to_string(),
        )]);

        let mut r = Resolver::new(&base, Some(dir.join("cache")));
        r.set_store(Some(store.clone()));
        assert!(r.resolve(&query(Some(file.clone()))).is_some());
        assert!(r.used_network && !r.failed);
        assert_eq!(
            fs::read_to_string(store.join("Band - Song.lrc")).unwrap(),
            SYNCED
        );
        assert!(
            !dir.join("music").join("My Song.lrc").exists(),
            "nothing is written beside the file"
        );
        assert!(!dir.join("cache").exists());
        let n = log.lock().unwrap().len();

        // next run, same song from a different folder: found in the library, no request
        let mut r2 = Resolver::new(&base, None);
        r2.set_store(Some(store));
        assert!(r2
            .resolve(&query(Some(dir.join("elsewhere").join("copy.mp3"))))
            .is_some());
        assert!(!r2.used_network);
        assert_eq!(log.lock().unwrap().len(), n);
    }

    #[test]
    fn the_library_is_found_under_any_reading_of_the_track() {
        // stored while the file was untagged (named after the file name), played later with tags
        let dir = tmp("libreading");
        let store = dir.join("lyrics");
        fs::create_dir_all(&store).unwrap();
        fs::write(store.join("Joji - Afterthought.lrc"), SYNCED).unwrap();
        let (base, log) = serve(vec![]);
        let mut r = Resolver::new(&base, None);
        r.set_store(Some(store));
        let q = Query {
            key: "t".into(),
            title: "Afterthought".into(),
            artist: "Some Uploader".into(),
            album: String::new(),
            duration_s: 214,
            file: Some(dir.join("Joji - Afterthought.mp3")),
        };
        assert!(r.resolve(&q).is_some());
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn a_library_that_cannot_be_written_falls_back_to_the_old_places() {
        let dir = tmp("libbroken");
        let (base, _) = serve(vec![(
            "/api/get",
            200,
            hit(200.0, Some(SYNCED)).to_string(),
        )]);
        let mut r = Resolver::new(&base, Some(dir.join("cache")));
        r.set_store(Some(dir.join("unplugged").join("Lemmabase").join("lyrics")));
        assert!(r.resolve(&query(None)).is_some());
        assert!(dir.join("cache").join("Band - Song.lrc").exists());
    }

    #[test]
    fn network_failure_is_flagged_for_a_retry_but_a_miss_is_not() {
        let mut offline = Resolver::new(&dead_base(), None);
        assert!(offline.resolve(&query(None)).is_none());
        assert!(offline.used_network && offline.failed);

        let (base, _) = serve(vec![]);
        let mut r = Resolver::new(&base, None);
        assert!(r.resolve(&query(None)).is_none());
        assert!(
            r.used_network && !r.failed,
            "not found is final, not a failure"
        );
        r.resolve(&query(None)); // remembered miss: no request at all
        assert!(!r.used_network && !r.failed);
    }

    #[test]
    fn remembers_misses_but_retries_after_network_failures() {
        let (base, log) = serve(vec![]); // everything 404
        let mut r = Resolver::new(&base, None);
        assert!(r.resolve(&query(None)).is_none());
        let n = log.lock().unwrap().len();
        assert!(n > 0);
        assert!(r.resolve(&query(None)).is_none());
        assert_eq!(
            log.lock().unwrap().len(),
            n,
            "a miss is not asked about twice"
        );

        let mut offline = Resolver::new(&dead_base(), None);
        assert!(offline.resolve(&query(None)).is_none());
        assert!(offline.misses.is_empty(), "a network failure is not a miss");

        // the tray's retry item makes a remembered miss askable again
        r.forget_misses();
        assert!(r.resolve(&query(None)).is_none());
        assert!(
            log.lock().unwrap().len() > n,
            "after forgetting, it asks again"
        );
    }

    #[test]
    fn the_log_says_what_happened_and_why() {
        let dir = tmp("log");
        let log_path = dir.join("lyrics.log");
        let (base, _) = serve(vec![(
            "/api/get",
            200,
            hit(200.0, Some(SYNCED)).to_string(),
        )]);

        let mut ok = Resolver::new(&base, None).with_log(Some(log_path.clone()));
        ok.resolve(&query(Some(dir.join("a.mp3")))).unwrap();
        let mut miss = Resolver::new(&serve(vec![]).0, None).with_log(Some(log_path.clone()));
        let mut q = query(None);
        q.title = "Nothing".into();
        assert!(miss.resolve(&q).is_none());
        let mut offline = Resolver::new(&dead_base(), None).with_log(Some(log_path.clone()));
        assert!(offline.resolve(&query(None)).is_none());

        let text = fs::read_to_string(&log_path).unwrap();
        for want in [
            "track: title=\"Song\" artist=\"Band\"",
            "readings to try: tags \"Band - Song\"",
            "GET /get?track_name=Song&artist_name=Band&album_name=LP&duration=200 -> 200, synced lyrics: yes",
            "result: FOUND, 2 lines, saved next to the music file",
            "result: not found",
            "result: NETWORK/SERVER ERROR",
            "FAILED:",
        ] {
            assert!(text.contains(want), "log should contain {want:?}\n---\n{text}");
        }
    }

    #[test]
    fn cache_file_names_are_safe() {
        assert_eq!(
            sanitize("AC/DC - Back: In Black?"),
            "AC_DC - Back_ In Black_"
        );
        assert_eq!(sanitize("..."), "untitled");
        assert!(sanitize(&"x".repeat(500)).len() <= 120);
    }

    // ---- Update 22: the right song, not just the right length ----

    fn named(title: &str, artist: &str, album: &str, duration: f64, synced: &str) -> Value {
        serde_json::json!({
            "trackName": title, "artistName": artist, "albumName": album,
            "duration": duration, "syncedLyrics": synced, "plainLyrics": "x"
        })
    }

    #[test]
    fn a_search_hit_by_another_artist_is_rejected_even_with_the_right_length() {
        let items = serde_json::json!([named(
            "Song",
            "Cover Band",
            "Tribute",
            200.0,
            "[00:01.00]wrong"
        )]);
        let (base, _) = serve(vec![("/api/search", 200, items.to_string())]);
        assert_eq!(
            Api::new(&base).fetch_synced(&plan("Song", "Band"), "", 200),
            Fetch::NotFound
        );
    }

    #[test]
    fn a_live_or_remixed_hit_is_rejected_but_a_remaster_is_fine() {
        let items = serde_json::json!([
            named("Song (Live)", "Band", "Live at X", 200.0, "[00:01.00]live"),
            named("Song - Remix", "Band", "Remixes", 200.0, "[00:01.00]remix"),
            named("Song (Remastered 2011)", "Band", "LP", 201.0, SYNCED),
        ]);
        let (base, _) = serve(vec![("/api/search", 200, items.to_string())]);
        assert_eq!(
            Api::new(&base).fetch_synced(&plan("Song", "Band"), "", 200),
            Fetch::Found(SYNCED.into())
        );
    }

    #[test]
    fn several_artists_on_either_side_still_fit() {
        let items = serde_json::json!([named("Get Lucky", "Daft Punk", "RAM", 248.0, SYNCED)]);
        let (base, _) = serve(vec![("/api/search", 200, items.to_string())]);
        let got = Api::new(&base).fetch_synced(
            &plan("Get Lucky", "Daft Punk, Pharrell Williams"),
            "",
            248,
        );
        assert_eq!(got, Fetch::Found(SYNCED.into()));
    }

    #[test]
    fn the_known_album_wins_over_a_closer_length() {
        let items = serde_json::json!([
            named(
                "Song",
                "Band",
                "Greatest Hits",
                200.0,
                "[00:01.00]compilation"
            ),
            named("Song", "Band", "LP", 202.0, SYNCED),
        ]);
        let (base, _) = serve(vec![("/api/search", 200, items.to_string())]);
        assert_eq!(
            Api::new(&base).fetch_synced(&plan("Song", "Band"), "LP", 200),
            Fetch::Found(SYNCED.into())
        );
        // no album known: the closest length decides, as before
        let (base, _) = serve(vec![("/api/search", 200, items.to_string())]);
        assert_eq!(
            Api::new(&base).fetch_synced(&plan("Song", "Band"), "", 200),
            Fetch::Found("[00:01.00]compilation".into())
        );
    }

    #[test]
    fn a_file_name_search_only_takes_the_song_the_name_says() {
        // "Afterthought - Joji.mp3": a different Joji song of about the same length must not win.
        let items = serde_json::json!([
            named(
                "Slow Dancing in the Dark",
                "Joji",
                "Ballads 1",
                214.0,
                "[00:01.00]wrong song"
            ),
            named("Afterthought", "Joji", "Nectar", 213.0, SYNCED),
        ]);
        let (base, _) = serve(vec![("/api/search", 200, items.to_string())]);
        let got = Api::new(&base).fetch_synced(&plan("Afterthought - Joji.mp3", ""), "", 214);
        assert_eq!(got, Fetch::Found(SYNCED.into()));
    }

    #[test]
    fn candidates_are_deduplicated_and_synced_ones_come_first() {
        let items = serde_json::json!([
            named("Song", "Band", "LP", 200.0, ""),
            named("Song", "Band", "LP", 200.4, SYNCED), // the same recording again, now with lyrics
            named("Other", "Band", "LP", 180.0, SYNCED),
            serde_json::json!({ "albumName": "no names" }),
        ]);
        let (base, log) = serve(vec![("/api/search", 200, items.to_string())]);
        let got = search_candidates(&base, " band song ").unwrap();
        assert_eq!(got.len(), 2);
        assert!(got.iter().all(|c| c.synced));
        assert_eq!((got[0].title.as_str(), got[0].duration_s), ("Song", 200));
        assert!(log.lock().unwrap()[0].contains("q=band"));
        assert!(search_candidates(&base, "   ").unwrap().is_empty());
        assert!(search_candidates(&dead_base(), "x").is_err());
    }

    #[test]
    fn a_picked_song_replaces_the_guess_and_ignores_what_was_stored_for_it() {
        let dir = tmp("pick");
        let file = dir.join("Rip 01.mp3");
        fs::write(dir.join("Rip 01.lrc"), "[00:09.00]the wrong song\n").unwrap(); // stored for the old guess
        let picks_file = dir.join("picks.json");
        let q = Query {
            key: "k".into(),
            title: "Rip 01".into(),
            artist: "Some Channel".into(),
            album: "Wrong Album".into(),
            duration_s: 250, // the file's length is not what the picked record says
            file: Some(file.clone()),
        };
        // without a pick the old file is used
        let (base, log) = serve(vec![(
            "/api/get",
            200,
            named("Song", "Band", "LP", 200.0, SYNCED).to_string(),
        )]);
        let mut r = Resolver::new(&base, Some(dir.join("cache")));
        r.set_picks(Some(picks_file.clone()));
        assert_eq!(r.resolve(&q).unwrap()[0].text, "the wrong song");

        // with a pick the track is looked up as the picked song, with its album and length
        let pick = picks::Pick {
            title: "Song".into(),
            artist: "Band".into(),
            album: "LP".into(),
            duration_s: 200,
        };
        picks::set(
            &picks_file,
            &picks::key_for(Some(&file), "Rip 01", "Some Channel"),
            Some(&pick),
        )
        .unwrap();
        let lines = r.resolve(&q).unwrap();
        assert_eq!(lines[0].text, "hello");
        let req = log.lock().unwrap()[0].clone();
        for part in [
            "track_name=Song",
            "artist_name=Band",
            "album_name=LP",
            "duration=200",
        ] {
            assert!(req.contains(part), "{req} should contain {part}");
        }
        // the old file is untouched, and the new lyrics are kept under the picked name, not beside the file
        assert_eq!(
            fs::read_to_string(dir.join("Rip 01.lrc")).unwrap(),
            "[00:09.00]the wrong song\n"
        );
        assert_eq!(
            fs::read_to_string(dir.join("cache").join("Band - Song.lrc")).unwrap(),
            SYNCED
        );

        // and it is found offline the next time
        let before = log.lock().unwrap().len();
        let mut again = Resolver::new(&base, Some(dir.join("cache")));
        again.set_picks(Some(picks_file.clone()));
        assert_eq!(again.resolve(&q).unwrap()[0].text, "hello");
        assert_eq!(log.lock().unwrap().len(), before);

        // forgetting the pick brings the old behaviour back
        picks::set(
            &picks_file,
            &picks::key_for(Some(&file), "Rip 01", "Some Channel"),
            None,
        )
        .unwrap();
        assert_eq!(again.resolve(&q).unwrap()[0].text, "the wrong song");
    }
}
