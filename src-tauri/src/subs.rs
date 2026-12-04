//! Subtitle files (WebVTT and SRT) to timed lines, the same shape as lyrics. Pure.

use std::path::{Path, PathBuf};

use crate::lrc::Line;

/// "00:01:02.500", "01:02,500" or "1:02.5" to milliseconds.
fn parse_time(s: &str) -> Option<u64> {
    let s = s.trim().replace(',', ".");
    let (whole, frac) = s.split_once('.').unwrap_or((&s, "0"));
    let parts: Vec<u64> = whole.split(':').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let secs = match parts.as_slice() {
        [m, s] => m * 60 + s,
        [h, m, s] => h * 3600 + m * 60 + s,
        _ => return None,
    };
    let digits: String = frac.chars().take(3).collect();
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let ms: u64 = format!("{digits:0<3}").parse().ok()?;
    Some(secs * 1000 + ms)
}

/// Remove `<c>`, `</c>`, `<00:00:01.000>`, `{\\an8}` and decode the few entities that show up.
fn clean_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    let mut in_brace = false;
    for c in s.chars() {
        match c {
            '<' if !in_brace => in_tag = true,
            '>' if in_tag => in_tag = false,
            '{' if !in_tag => in_brace = true,
            '}' if in_brace => in_brace = false,
            _ if in_tag || in_brace => {}
            _ => out.push(c),
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace('\u{a0}', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

struct Cue {
    start: u64,
    end: u64,
    lines: Vec<String>,
}

fn cues(text: &str) -> Vec<Cue> {
    let text = text.trim_start_matches('\u{feff}');
    let mut out: Vec<Cue> = Vec::new();
    let mut cur: Option<Cue> = None;
    for raw in text.lines() {
        let line = raw.trim_end();
        if let Some((a, b)) = line.split_once("-->") {
            if let Some(c) = cur.take() {
                out.push(c);
            }
            // The end time may be followed by cue settings ("align:start position:0%").
            let end = b.trim().split_whitespace().next().unwrap_or("");
            if let (Some(start), Some(end)) = (parse_time(a), parse_time(end)) {
                cur = Some(Cue { start, end, lines: Vec::new() });
            }
        } else if line.trim().is_empty() {
            if let Some(c) = cur.take() {
                out.push(c);
            }
        } else if let Some(c) = cur.as_mut() {
            let t = clean_text(line);
            if !t.is_empty() {
                c.lines.push(t);
            }
        }
        // Anything outside a cue (header, NOTE blocks, cue numbers) is ignored.
    }
    if let Some(c) = cur {
        out.push(c);
    }
    out
}

/// Parse VTT or SRT text. YouTube's automatic captions repeat the previous line inside each new
/// cue and contain near-zero-length cues; both are cleaned up. A blank line is added where one
/// cue ends well before the next starts, so the island clears it.
pub fn parse(text: &str) -> Vec<Line> {
    let mut all = cues(text);
    all.sort_by_key(|c| c.start);
    let mut out: Vec<Line> = Vec::new();
    let mut prev_last = String::new();
    let mut prev_end = 0u64;
    for c in all {
        if c.end.saturating_sub(c.start) <= 50 {
            continue;
        }
        let mut lines = c.lines;
        if lines.len() > 1 && lines[0] == prev_last {
            lines.remove(0);
        }
        let text = lines.join(" ");
        if text.is_empty() {
            continue;
        }
        prev_last = lines.last().cloned().unwrap_or_default();
        if let Some(last) = out.last() {
            if last.text == text {
                prev_end = prev_end.max(c.end);
                continue;
            }
            if c.start > prev_end + 400 && !last.text.is_empty() {
                out.push(Line { t: prev_end, text: String::new() });
            }
        }
        out.push(Line { t: c.start, text });
        prev_end = c.end;
    }
    if let Some(last) = out.last() {
        if !last.text.is_empty() {
            out.push(Line { t: prev_end, text: String::new() });
        }
    }
    out
}

/// Language tag of `<stem>.<lang>.vtt`, if `file` is one.
fn lang_of(file: &Path, stem: &str) -> Option<String> {
    let name = file.file_name()?.to_string_lossy().into_owned();
    let ext = file.extension()?.to_string_lossy().to_lowercase();
    if ext != "vtt" && ext != "srt" {
        return None;
    }
    let mid = name.strip_prefix(stem)?.strip_prefix('.')?;
    let lang = mid.rsplit_once('.')?.0;
    (!lang.is_empty()).then(|| lang.to_string())
}

/// How much we want a language: English first, then Indonesian, then the video's own
/// (YouTube names an automatic caption in the spoken language `xx-orig`), then anything else.
pub fn rank(lang: &str) -> u8 {
    let l = lang.to_lowercase();
    let base = l.split(['-', '_']).next().unwrap_or("");
    if l == "en" {
        0
    } else if base == "en" && !l.ends_with("-orig") {
        1
    } else if base == "id" && !l.ends_with("-orig") {
        2
    } else if l.ends_with("-orig") {
        3
    } else {
        4
    }
}

/// The best subtitle file for `stem` among `files`.
pub fn pick(files: &[PathBuf], stem: &str) -> Option<PathBuf> {
    files
        .iter()
        .filter_map(|f| lang_of(f, stem).map(|l| (rank(&l), f)))
        .min_by_key(|(r, f)| (*r, f.as_os_str().len()))
        .map(|(_, f)| f.clone())
}

/// The subtitle files for `stem` in `dir`.
pub fn files_for(dir: &Path, stem: &str) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && lang_of(p, stem).is_some())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(l: &[Line]) -> Vec<(u64, &str)> {
        l.iter().map(|x| (x.t, x.text.as_str())).collect()
    }

    #[test]
    fn parses_srt() {
        let srt = "1\n00:00:01,000 --> 00:00:03,500\nHello <i>there</i>\n\n2\n00:00:04,000 --> 00:00:06,000\nline one\nline two\n";
        assert_eq!(
            texts(&parse(srt)),
            vec![(1000, "Hello there"), (3500, ""), (4000, "line one line two"), (6000, "")]
        );
    }

    #[test]
    fn parses_vtt_with_settings_notes_and_short_times() {
        let vtt = "\u{feff}WEBVTT\nKind: captions\n\nNOTE a comment\n\n00:01.000 --> 00:02.000 align:start position:0%\n<c.colorE5E5E5>Hi</c> &amp; bye\n\n";
        assert_eq!(texts(&parse(vtt)), vec![(1000, "Hi & bye"), (2000, "")]);
    }

    #[test]
    fn youtube_auto_captions_roll_without_repeating() {
        let vtt = "WEBVTT\n\n\
00:00:01.000 --> 00:00:03.000\nfirst line\n\n\
00:00:03.000 --> 00:00:03.010\nfirst line\n\n\
00:00:03.010 --> 00:00:05.000\nfirst line\nsecond line\n\n\
00:00:05.000 --> 00:00:05.010\nsecond line\n\n\
00:00:05.010 --> 00:00:07.000\nsecond line\nthird<00:00:06.000><c> line</c>\n";
        assert_eq!(
            texts(&parse(vtt)),
            vec![(1000, "first line"), (3010, "second line"), (5010, "third line"), (7000, "")]
        );
    }

    #[test]
    fn garbage_gives_nothing() {
        assert!(parse("").is_empty());
        assert!(parse("not a subtitle file\nat all").is_empty());
    }

    #[test]
    fn language_choice_is_english_then_indonesian_then_own() {
        let f = |n: &str| PathBuf::from(format!("/s/{n}"));
        let stem = "Video [600]";
        let all = vec![f("Video [600].ja-orig.vtt"), f("Video [600].id.vtt"), f("Video [600].en-US.vtt"), f("Video [600].en.vtt")];
        assert_eq!(pick(&all, stem), Some(f("Video [600].en.vtt")));
        assert_eq!(pick(&all[..3], stem), Some(f("Video [600].en-US.vtt")));
        assert_eq!(pick(&all[..2], stem), Some(f("Video [600].id.vtt")));
        assert_eq!(pick(&all[..1], stem), Some(f("Video [600].ja-orig.vtt")));
        assert_eq!(pick(&[f("Other.en.vtt")], stem), None);
        assert_eq!(pick(&[f("Video [600].en.json")], stem), None);
    }
}
