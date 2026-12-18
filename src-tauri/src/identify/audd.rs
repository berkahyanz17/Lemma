//! AudD recognition: upload a WAV, read the answer. Pure apart from the HTTP call, which the
//! tests point at a mock server. Free tier: the first 300 requests within 14 days of signup (the
//! token `test` works for 10 a day), then paid: the user's own token, never one shipped in the repo.

use std::time::Duration;

use serde_json::Value;

pub const ENDPOINT: &str = "https://api.audd.io/";
const TIMEOUT: Duration = Duration::from_secs(25);
const USER_AGENT: &str = concat!("Lemma/", env!("CARGO_PKG_VERSION"), " (github.com/berkahyanz17/Lemma)");

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Match {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Cover art URL from Apple Music, when AudD gave one.
    #[serde(skip)]
    pub artwork: Option<String>,
}

/// Why a request gave no match.
#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    /// Token missing, refused, or the free requests are used up: the user has to act.
    Blocked(String),
    /// Network or server trouble: worth another try.
    Other(String),
}

/// The multipart body for `api_token`, `return` and the audio `file`.
pub fn multipart(boundary: &str, token: &str, wav: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(wav.len() + 512);
    for (name, value) in [("api_token", token), ("return", "apple_music")] {
        b.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
    }
    b.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"listen.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes(),
    );
    b.extend_from_slice(wav);
    b.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    b
}

/// AudD's error codes that only the user can fix.
fn blocked_reason(code: i64) -> Option<&'static str> {
    match code {
        900 => Some("AudD refused the token"),
        901 => Some("AudD free requests are used up"),
        _ => None,
    }
}

/// Read AudD's JSON: `Ok(Some)` a match, `Ok(None)` no match, `Err` an error answer.
pub fn parse(v: &Value) -> Result<Option<Match>, Fail> {
    match v.get("status").and_then(Value::as_str) {
        Some("success") => {}
        Some("error") => {
            let code = v.pointer("/error/error_code").and_then(Value::as_i64).unwrap_or(0);
            let text = v.pointer("/error/error_message").and_then(Value::as_str).unwrap_or("unknown error");
            return Err(match blocked_reason(code) {
                Some(r) => Fail::Blocked(r.to_string()),
                None => Fail::Other(format!("AudD error {code}: {text}")),
            });
        }
        _ => return Err(Fail::Other("unexpected answer from AudD".into())),
    }
    let Some(r) = v.get("result").filter(|r| r.is_object()) else {
        return Ok(None);
    };
    let text = |k: &str| r.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let (title, artist) = (text("title"), text("artist"));
    if title.is_empty() {
        return Ok(None);
    }
    Ok(Some(Match { title, artist, album: text("album"), artwork: artwork_url(r) }))
}

/// Apple Music's artwork URL template ("...{w}x{h}bb.jpg") filled in at 300 px.
pub fn artwork_url(result: &Value) -> Option<String> {
    let url = result.pointer("/apple_music/artwork/url")?.as_str()?;
    let sized = url.replace("{w}", "300").replace("{h}", "300");
    sized.starts_with("https://").then_some(sized)
}

/// Upload `wav` and read the answer. `endpoint` is `ENDPOINT` outside the tests.
pub fn recognize(endpoint: &str, token: &str, wav: &[u8]) -> Result<Option<Match>, Fail> {
    if token.trim().is_empty() {
        return Err(Fail::Blocked("no AudD token".into()));
    }
    let boundary = "----lemma7d1c9f4a2b";
    let body = multipart(boundary, token.trim(), wav);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .user_agent(USER_AGENT)
        .build()
        .into();
    let mut resp = agent
        .post(endpoint)
        .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
        .send(&body[..])
        .map_err(|e| Fail::Other(format!("can't reach AudD: {e}")))?;
    let text = resp.body_mut().read_to_string().map_err(|e| Fail::Other(format!("reading AudD's answer: {e}")))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| Fail::Other(format!("bad JSON from AudD: {e}")))?;
    parse(&json)
}

/// The cover image (JPEG or PNG, at most 2 MB), for the island and for the saved file's tags.
pub fn fetch_artwork(url: &str) -> Option<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent(USER_AGENT)
        .build()
        .into();
    let mut resp = agent.get(url).call().ok()?;
    resp.body_mut().with_config().limit(2 * 1024 * 1024).read_to_vec().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[test]
    fn a_match_is_read_with_its_artwork() {
        let v = json!({"status":"success","result":{"artist":"Joji","title":"Glimpse of Us","album":"Smithereens",
            "apple_music":{"artwork":{"url":"https://is1.example/img/{w}x{h}bb.jpg"}}}});
        let m = parse(&v).unwrap().unwrap();
        assert_eq!((m.title.as_str(), m.artist.as_str(), m.album.as_str()), ("Glimpse of Us", "Joji", "Smithereens"));
        assert_eq!(m.artwork.as_deref(), Some("https://is1.example/img/300x300bb.jpg"));
    }

    #[test]
    fn no_result_is_no_match_not_an_error() {
        assert_eq!(parse(&json!({"status":"success","result":null})), Ok(None));
        assert_eq!(parse(&json!({"status":"success","result":[]})), Ok(None));
        assert_eq!(parse(&json!({"status":"success"})), Ok(None));
        assert_eq!(parse(&json!({"status":"success","result":{"artist":"x"}})), Ok(None), "no title");
    }

    #[test]
    fn token_and_quota_errors_need_the_user_other_errors_do_not() {
        let e = |code: i64| json!({"status":"error","error":{"error_code":code,"error_message":"m"}});
        assert!(matches!(parse(&e(900)), Err(Fail::Blocked(_))));
        assert!(matches!(parse(&e(901)), Err(Fail::Blocked(_))));
        assert!(matches!(parse(&e(300)), Err(Fail::Other(m)) if m.contains("300")));
        assert!(matches!(parse(&json!({"hello":1})), Err(Fail::Other(_))));
    }

    #[test]
    fn artwork_must_be_https() {
        assert_eq!(artwork_url(&json!({"apple_music":{"artwork":{"url":"http://x/{w}"}}})), None);
        assert_eq!(artwork_url(&json!({})), None);
    }

    #[test]
    fn the_body_has_the_token_and_the_audio_between_boundaries() {
        let b = multipart("BND", "tok", &[1, 2, 3]);
        let s = String::from_utf8_lossy(&b).to_string();
        assert!(s.contains("name=\"api_token\"\r\n\r\ntok\r\n"));
        assert!(s.contains("name=\"file\"; filename=\"listen.wav\""));
        assert!(s.ends_with("\r\n--BND--\r\n"));
        assert!(b.windows(3).any(|w| w == [1, 2, 3]));
    }

    /// One-shot mock: answers every POST with `body`, records the request.
    fn serve(body: &'static str) -> (String, Arc<Mutex<Vec<u8>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                let mut all = Vec::new();
                let mut buf = [0u8; 8192];
                s.set_read_timeout(Some(Duration::from_millis(400))).ok();
                while let Ok(n) = s.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    all.extend_from_slice(&buf[..n]);
                    if all.windows(7).any(|w| w == b"--\r\n\r\n\r") || all.ends_with(b"--\r\n") {
                        break;
                    }
                }
                *log.lock().unwrap() = all;
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(reply.as_bytes());
            }
        });
        (format!("http://127.0.0.1:{port}/"), seen)
    }

    #[test]
    fn recognize_uploads_the_audio_and_returns_the_match() {
        let (url, seen) = serve(r#"{"status":"success","result":{"artist":"A","title":"T","album":""}}"#);
        let m = recognize(&url, " tok ", &[9, 9, 9]).unwrap().unwrap();
        assert_eq!((m.title.as_str(), m.artist.as_str()), ("T", "A"));
        let req = String::from_utf8_lossy(&seen.lock().unwrap()).to_string();
        assert!(req.starts_with("POST / "));
        assert!(req.to_lowercase().contains("multipart/form-data; boundary="));
        assert!(req.contains("\r\n\r\ntok\r\n"), "the token is trimmed and sent");
    }

    #[test]
    fn recognize_reports_no_match_and_a_missing_token_without_any_request() {
        let (url, seen) = serve(r#"{"status":"success","result":null}"#);
        assert_eq!(recognize(&url, "tok", &[1]), Ok(None));
        let before = seen.lock().unwrap().len();
        assert!(matches!(recognize(&url, "  ", &[1]), Err(Fail::Blocked(_))));
        assert_eq!(seen.lock().unwrap().len(), before, "no token, no request");
    }

    #[test]
    fn a_dead_server_is_a_retryable_failure() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let r = recognize(&format!("http://127.0.0.1:{port}/"), "tok", &[1]);
        assert!(matches!(r, Err(Fail::Other(_))), "{r:?}");
    }
}
