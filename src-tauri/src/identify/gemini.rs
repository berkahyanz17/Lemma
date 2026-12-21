//! The optional "ask Gemini" fallback (Update 37), for songs that are not in the local library.
//! Off until the user pastes their own free Google AI Studio key (never one in the repo). The clip
//! goes to Google, the answer is a guess from a language model and is shown as one. Plain REST
//! through `ureq`, no extra crate. Pure apart from the HTTP call, which the tests aim at a mock.

use std::time::Duration;

use base64::Engine;
use serde_json::{json, Value};

pub const ENDPOINT: &str = "https://generativelanguage.googleapis.com/v1beta/models";
pub const MODEL: &str = "gemini-2.5-flash";
const TIMEOUT: Duration = Duration::from_secs(40);

const PROMPT: &str = "Identify the song playing in this audio clip. Answer only if you actually \
recognise this exact recording. If you are not sure, set title to \"unknown\". Never invent a \
title or an artist.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guess {
    pub title: String,
    pub artist: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    /// The key is missing or refused.
    Blocked(String),
    /// Limit reached, network or server trouble.
    Other(String),
}

/// The request body for a WAV clip.
pub fn body(wav: &[u8]) -> Value {
    json!({
        "contents": [{"parts": [
            {"text": PROMPT},
            {"inline_data": {
                "mime_type": "audio/wav",
                "data": base64::engine::general_purpose::STANDARD.encode(wav),
            }},
        ]}],
        "generationConfig": {
            "temperature": 0,
            "responseMimeType": "application/json",
            "responseSchema": {
                "type": "OBJECT",
                "properties": {
                    "title": {"type": "STRING"},
                    "artist": {"type": "STRING"},
                },
                "required": ["title", "artist"],
            },
        },
    })
}

/// The song in Gemini's answer; None when it says unknown or gives nothing usable.
pub fn parse(answer: &Value) -> Option<Guess> {
    let text = answer
        .pointer("/candidates/0/content/parts/0/text")?
        .as_str()?;
    let v: Value = serde_json::from_str(text).ok()?;
    let title = v.get("title")?.as_str()?.trim().to_string();
    let artist = v
        .get("artist")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let unknown = |s: &str| {
        let l = s.to_lowercase();
        l.is_empty() || l == "unknown" || l == "n/a" || l == "none"
    };
    if unknown(&title) || title.len() > 200 || artist.len() > 200 {
        return None;
    }
    Some(Guess {
        title,
        artist: if unknown(&artist) { String::new() } else { artist },
    })
}

/// Ask Gemini. `endpoint` is `ENDPOINT` (the model name is appended).
pub fn ask(endpoint: &str, key: &str, wav: &[u8]) -> Result<Option<Guess>, Fail> {
    if key.trim().is_empty() {
        return Err(Fail::Blocked("no Gemini key".into()));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .build()
        .into();
    let url = format!("{endpoint}/{MODEL}:generateContent");
    let mut resp = agent
        .post(&url)
        .header("x-goog-api-key", key.trim())
        .header("Content-Type", "application/json")
        .send(body(wav).to_string().as_bytes())
        .map_err(|e| Fail::Other(format!("can't reach Gemini: {e}")))?;
    let status = resp.status().as_u16();
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| Fail::Other(format!("reading Gemini's answer: {e}")))?;
    match status {
        200 => {}
        400 | 401 | 403 => return Err(Fail::Blocked(format!("Gemini refused the key ({status})"))),
        429 => return Err(Fail::Other("Gemini's free limit is reached for now".into())),
        s => return Err(Fail::Other(format!("Gemini answered {s}"))),
    }
    let json: Value = serde_json::from_str(&text)
        .map_err(|e| Fail::Other(format!("bad JSON from Gemini: {e}")))?;
    Ok(parse(&json))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    fn answer(inner: &str) -> Value {
        json!({"candidates":[{"content":{"parts":[{"text": inner}]}}]})
    }

    #[test]
    fn a_named_song_is_read_and_unknown_is_not_a_song() {
        let g = parse(&answer(r#"{"title":" Glimpse of Us ","artist":"Joji"}"#)).unwrap();
        assert_eq!((g.title.as_str(), g.artist.as_str()), ("Glimpse of Us", "Joji"));
        assert!(parse(&answer(r#"{"title":"unknown","artist":"unknown"}"#)).is_none());
        assert!(parse(&answer(r#"{"title":"","artist":"x"}"#)).is_none());
        assert!(parse(&answer("not json")).is_none());
        assert!(parse(&json!({"candidates":[]})).is_none());
        let only_title = parse(&answer(r#"{"title":"Song","artist":"Unknown"}"#)).unwrap();
        assert_eq!(only_title.artist, "");
    }

    #[test]
    fn the_request_carries_the_clip_inline() {
        let b = body(b"RIFFdata");
        let data = b.pointer("/contents/0/parts/1/inline_data/data").unwrap();
        assert_eq!(data, "UklGRmRhdGE=");
        assert_eq!(b.pointer("/generationConfig/temperature").unwrap(), 0);
    }

    fn mock(status: u16, reply: &'static str) -> (String, Arc<Mutex<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1beta/models", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(String::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut s = stream.unwrap();
                let mut got: Vec<u8> = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let n = s.read(&mut chunk).unwrap_or(0);
                    got.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&got).to_string();
                    let want = text
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    let have = text.split("\r\n\r\n").nth(1).map_or(0, str::len);
                    if n == 0 || have >= want {
                        break;
                    }
                }
                *log.lock().unwrap() = String::from_utf8_lossy(&got).to_string();
                let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
            }
        });
        (url, seen)
    }

    #[test]
    fn ask_sends_the_key_in_a_header_and_reads_the_guess() {
        let (url, seen) = mock(
            200,
            r#"{"candidates":[{"content":{"parts":[{"text":"{\"title\":\"Song\",\"artist\":\"Band\"}"}]}}]}"#,
        );
        let g = ask(&url, " KEY9 ", b"wav").unwrap().unwrap();
        assert_eq!((g.title.as_str(), g.artist.as_str()), ("Song", "Band"));
        let req = seen.lock().unwrap().clone();
        assert!(req.starts_with("POST /v1beta/models/gemini-2.5-flash:generateContent"), "{req}");
        assert!(req.to_lowercase().contains("x-goog-api-key: key9"), "{req}");
        assert!(!req.lines().next().unwrap().contains("KEY9"), "the key is not in the URL");
    }

    #[test]
    fn refused_limited_and_missing_keys_are_told_apart() {
        let (u1, _) = mock(403, "{}");
        assert!(matches!(ask(&u1, "k", b"w"), Err(Fail::Blocked(_))));
        let (u2, _) = mock(429, "{}");
        assert!(matches!(ask(&u2, "k", b"w"), Err(Fail::Other(_))));
        assert!(matches!(ask("http://127.0.0.1:1", " ", b"w"), Err(Fail::Blocked(_))));
        assert!(matches!(ask("http://127.0.0.1:1", "k", b"w"), Err(Fail::Other(_))));
    }
}
