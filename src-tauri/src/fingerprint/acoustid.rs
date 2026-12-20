//! AcoustID lookup: send a fingerprint (never audio), read the best recording. Pure apart from the
//! HTTP call, which the tests point at a mock server. Free; needs the user's own application key
//! (acoustid.org/new-application), never one shipped in the repo.

use std::time::Duration;

use serde_json::Value;

pub const ENDPOINT: &str = "https://api.acoustid.org/v2/lookup";
const TIMEOUT: Duration = Duration::from_secs(25);
const USER_AGENT: &str = concat!(
    "Lemma/",
    env!("CARGO_PKG_VERSION"),
    " (github.com/berkahyanz17/Lemma)"
);
/// AcoustID's own advice: scores under about 0.8 are guesses.
pub const MIN_SCORE: f64 = 0.8;

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub score: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    /// The key is missing or refused: the user has to act.
    Blocked(String),
    /// Network or server trouble: worth another try later.
    Other(String),
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The form body (POST, so a long fingerprint is fine).
pub fn form(key: &str, duration_s: u64, fingerprint: &str) -> String {
    format!(
        "client={}&duration={}&meta=recordings+releasegroups&fingerprint={}",
        encode(key.trim()),
        duration_s,
        encode(fingerprint)
    )
}

fn artist_of(rec: &Value) -> String {
    let mut out = String::new();
    for a in rec
        .get("artists")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        out.push_str(a.get("name").and_then(Value::as_str).unwrap_or(""));
        out.push_str(a.get("joinphrase").and_then(Value::as_str).unwrap_or(""));
    }
    out.trim().to_string()
}

/// The studio album when there is one (not a compilation, live album or single), else any release group.
fn album_of(rec: &Value) -> String {
    let groups: Vec<&Value> = rec
        .get("releasegroups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    let title = |g: &Value| {
        g.get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let plain_album = |g: &Value| {
        g.get("type").and_then(Value::as_str) == Some("Album")
            && g.get("secondarytypes")
                .and_then(Value::as_array)
                .map_or(true, Vec::is_empty)
    };
    groups
        .iter()
        .find(|g| plain_album(g))
        .or_else(|| groups.first())
        .map(|g| title(g))
        .unwrap_or_default()
}

/// Read AcoustID's JSON: `Ok(Some)` the best match, `Ok(None)` nothing sure enough.
pub fn parse(v: &Value) -> Result<Option<Found>, Fail> {
    parse_detail(v).map(|(found, _)| found)
}

/// Like `parse`, plus the best score AcoustID gave (even a weak one), so a miss can be logged with
/// how close it came.
pub fn parse_detail(v: &Value) -> Result<(Option<Found>, f64), Fail> {
    match v.get("status").and_then(Value::as_str) {
        Some("ok") => {}
        Some("error") => {
            let code = v
                .pointer("/error/code")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let text = v
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("unknown error");
            // 3 = invalid fingerprint, 4 = invalid API key, 5 and 6 = ours to fix; 4 is the user's.
            return Err(if code == 4 {
                Fail::Blocked("AcoustID refused the key".into())
            } else {
                Fail::Other(format!("AcoustID error {code}: {text}"))
            });
        }
        _ => return Err(Fail::Other("unexpected answer from AcoustID".into())),
    }
    let mut best: Option<Found> = None;
    let mut top = 0.0f64;
    for r in v
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let score = r.get("score").and_then(Value::as_f64).unwrap_or(0.0);
        top = top.max(score);
        if score < MIN_SCORE || best.as_ref().is_some_and(|b| b.score >= score) {
            continue;
        }
        for rec in r
            .get("recordings")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let title = rec
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if title.is_empty() {
                continue;
            }
            best = Some(Found {
                title,
                artist: artist_of(rec),
                album: album_of(rec),
                score,
            });
            break;
        }
    }
    Ok((best, top))
}

/// Ask AcoustID. `endpoint` is `ENDPOINT` outside the tests.
pub fn lookup(
    endpoint: &str,
    key: &str,
    duration_s: u64,
    fingerprint: &str,
) -> Result<Option<Found>, Fail> {
    lookup_detail(endpoint, key, duration_s, fingerprint).map(|(found, _)| found)
}

/// `lookup` plus the best score seen.
pub fn lookup_detail(
    endpoint: &str,
    key: &str,
    duration_s: u64,
    fingerprint: &str,
) -> Result<(Option<Found>, f64), Fail> {
    if key.trim().is_empty() {
        return Err(Fail::Blocked("no AcoustID key".into()));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .user_agent(USER_AGENT)
        .http_status_as_error(false)
        .build()
        .into();
    let body = form(key, duration_s, fingerprint);
    let mut resp = agent
        .post(endpoint)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(body.as_bytes())
        .map_err(|e| Fail::Other(format!("can't reach AcoustID: {e}")))?;
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| Fail::Other(format!("reading AcoustID's answer: {e}")))?;
    let json: Value = serde_json::from_str(&text)
        .map_err(|e| Fail::Other(format!("bad JSON from AcoustID: {e}")))?;
    parse_detail(&json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    fn answer() -> Value {
        json!({"status":"ok","results":[
          {"score":0.55,"recordings":[{"title":"Wrong","artists":[{"name":"Nobody"}]}]},
          {"score":0.97,"recordings":[{"title":"Glimpse of Us","artists":[{"name":"Joji"}],
            "releasegroups":[{"title":"Now That's Pop","type":"Album","secondarytypes":["Compilation"]},
                             {"title":"Smithereens","type":"Album"}]}]}]})
    }

    #[test]
    fn the_best_sure_match_is_read_with_the_studio_album() {
        let f = parse(&answer()).unwrap().unwrap();
        assert_eq!(
            (f.title.as_str(), f.artist.as_str(), f.album.as_str()),
            ("Glimpse of Us", "Joji", "Smithereens")
        );
    }

    #[test]
    fn weak_scores_and_empty_results_are_no_match() {
        assert_eq!(
            parse(&json!({"status":"ok","results":[{"score":0.5,"recordings":[{"title":"x"}]}]})),
            Ok(None)
        );
        assert_eq!(parse(&json!({"status":"ok","results":[]})), Ok(None));
        assert_eq!(
            parse(&json!({"status":"ok","results":[{"score":0.99}]})),
            Ok(None)
        );
    }

    #[test]
    fn the_best_score_is_reported_even_when_too_weak() {
        let v = json!({"status":"ok","results":[{"score":0.42,"recordings":[{"title":"x"}]},{"score":0.61}]});
        let (found, top) = parse_detail(&v).unwrap();
        assert_eq!(found, None);
        assert!((top - 0.61).abs() < 1e-9);
    }

    #[test]
    fn artists_are_joined_and_a_refused_key_is_blocked() {
        let v = json!({"status":"ok","results":[{"score":0.9,"recordings":[{"title":"T","artists":[
            {"name":"A","joinphrase":" feat. "},{"name":"B"}]}]}]});
        assert_eq!(parse(&v).unwrap().unwrap().artist, "A feat. B");
        let bad = json!({"status":"error","error":{"code":4,"message":"invalid API key"}});
        assert!(matches!(parse(&bad), Err(Fail::Blocked(_))));
        let other = json!({"status":"error","error":{"code":3,"message":"invalid fingerprint"}});
        assert!(matches!(parse(&other), Err(Fail::Other(_))));
        assert!(matches!(parse(&json!({"nope":1})), Err(Fail::Other(_))));
    }

    #[test]
    fn the_form_is_escaped_and_keeps_the_fingerprint_whole() {
        let f = form(" k&y ", 215, "AQAA-_x9");
        assert_eq!(
            f,
            "client=k%26y&duration=215&meta=recordings+releasegroups&fingerprint=AQAA-_x9"
        );
    }

    fn mock(body: &'static str) -> (String, Arc<Mutex<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v2/lookup", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(String::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut s = stream.unwrap();
                // Read until the whole body is in (headers and body can arrive separately).
                let mut got: Vec<u8> = Vec::new();
                let mut chunk = [0u8; 2048];
                loop {
                    let n = s.read(&mut chunk).unwrap_or(0);
                    got.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&got).to_string();
                    let want = text
                        .split("\r\n\r\n")
                        .next()
                        .and_then(|h| {
                            h.lines().find_map(|l| {
                                l.to_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                        })
                        .unwrap_or(0);
                    let have = text.split("\r\n\r\n").nth(1).map_or(0, str::len);
                    if n == 0 || have >= want {
                        break;
                    }
                }
                *log.lock().unwrap() = String::from_utf8_lossy(&got).to_string();
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            }
        });
        (url, seen)
    }

    #[test]
    fn lookup_posts_the_form_and_reads_the_answer() {
        let (url, seen) = mock(
            r#"{"status":"ok","results":[{"score":0.95,"recordings":[{"title":"Song","artists":[{"name":"Band"}]}]}]}"#,
        );
        let f = lookup(&url, "KEY1", 200, "FPRINT").unwrap().unwrap();
        assert_eq!((f.title.as_str(), f.artist.as_str()), ("Song", "Band"));
        let req = seen.lock().unwrap().clone();
        assert!(req.starts_with("POST /v2/lookup"), "{req}");
        assert!(
            req.contains("client=KEY1&duration=200") && req.contains("fingerprint=FPRINT"),
            "{req}"
        );
    }

    #[test]
    fn no_key_and_no_server_are_told_apart() {
        assert!(matches!(
            lookup("http://127.0.0.1:1/", " ", 1, "x"),
            Err(Fail::Blocked(_))
        ));
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        assert!(matches!(
            lookup(&format!("http://127.0.0.1:{port}/"), "k", 1, "x"),
            Err(Fail::Other(_))
        ));
    }
}
