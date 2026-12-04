//! yt-dlp driver: fetch and verify the tool, search YouTube for a song by name and length, save
//! its audio as m4a (no ffmpeg). Tauri-free; the process and HTTP parts are tested with stubs
//! and a mock server.

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::sha256;

pub const EXE: &str = "yt-dlp.exe";
pub const RELEASE_BASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
const SUMS: &str = "SHA2-256SUMS";
const MAX_EXE_BYTES: u64 = 120 * 1024 * 1024;
const AUDIO_EXTS: [&str; 6] = ["m4a", "mp3", "opus", "webm", "ogg", "aac"];

/// A song to fetch.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub duration_s: u64,
}

/// File name (no extension): "Artist - Title", safe on Windows.
pub fn stem(song: &Song) -> String {
    crate::lrc::sanitize(&format!(
        "{} - {}",
        crate::lrc::first_artist(&song.artist),
        crate::lrc::simplify_title(&song.title)
    ))
}

/// Is a file for this song already in `dir` (any audio extension, any case)?
pub fn existing(dir: &Path, stem: &str) -> Option<PathBuf> {
    let rd = fs::read_dir(dir).ok()?;
    rd.flatten().map(|e| e.path()).find(|p| {
        p.is_file()
            && p.file_stem().is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(stem))
            && p.extension()
                .is_some_and(|e| AUDIO_EXTS.iter().any(|x| e.to_string_lossy().eq_ignore_ascii_case(x)))
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    Deno,
    Node,
}

impl Runtime {
    /// Extra yt-dlp argument pair. Deno is yt-dlp's default, Node must be named.
    fn args(self) -> &'static [&'static str] {
        match self {
            Runtime::Deno => &[],
            Runtime::Node => &["--js-runtimes", "node"],
        }
    }
}

fn version_parts(text: &str) -> Option<(u32, u32)> {
    let tok = text.split_whitespace().find_map(|w| {
        let w = w.trim_start_matches('v');
        w.chars().next().filter(char::is_ascii_digit).map(|_| w)
    })?;
    let mut it = tok.split('.');
    let major = it.next()?.parse().ok()?;
    let minor = it.next().and_then(|m| m.parse().ok()).unwrap_or(0);
    Some((major, minor))
}

/// Pick a JavaScript runtime yt-dlp can use. `probe(name)` returns the output of `name --version`.
/// Deno 2.3+ or Node 22+.
pub fn detect_runtime(probe: impl Fn(&str) -> Option<String>) -> Option<Runtime> {
    if let Some((maj, min)) = probe("deno").and_then(|t| version_parts(&t)) {
        if (maj, min) >= (2, 3) {
            return Some(Runtime::Deno);
        }
    }
    if let Some((maj, _)) = probe("node").and_then(|t| version_parts(&t)) {
        if maj >= 22 {
            return Some(Runtime::Node);
        }
    }
    None
}

/// Arguments for "find this song on YouTube, matched by length, save the audio".
pub fn args(song: &Song, dir: &Path, runtime: Option<Runtime>) -> Vec<String> {
    let name = stem(song).replace('%', "%%");
    let template = dir.join(format!("{name}.%(ext)s"));
    let query = format!(
        "ytsearch5:{} {}",
        crate::lrc::first_artist(&song.artist),
        crate::lrc::simplify_title(&song.title)
    );
    let mut a: Vec<String> = ["--ignore-config", "--no-playlist", "--no-progress", "--newline", "--windows-filenames", "--no-mtime"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    a.extend(["-f".into(), "bestaudio[ext=m4a]/bestaudio".into()]);
    if song.duration_s > 0 {
        let lo = song.duration_s.saturating_sub(4);
        a.extend([
            "--match-filter".into(),
            format!("duration >= {lo} & duration <= {}", song.duration_s + 4),
        ]);
    }
    a.extend(["--max-downloads".into(), "1".into()]);
    if let Some(r) = runtime {
        a.extend(r.args().iter().map(|s| s.to_string()));
    }
    a.extend(["-o".into(), template.to_string_lossy().into_owned(), query]);
    a
}

/// A video whose subtitles we want.
#[derive(Clone, Debug, PartialEq)]
pub struct Video {
    pub title: String,
    /// The channel, as the browser reports it (may be empty).
    pub channel: String,
    pub duration_s: u64,
}

/// Cache name for a video's subtitles: "Title [seconds]" (the length tells apart videos that share a title).
pub fn video_stem(v: &Video) -> String {
    crate::lrc::sanitize(&format!("{} [{}]", v.title.trim(), v.duration_s))
}

/// Arguments for "find this video by title and length, save only its subtitles".
pub fn subs_args(v: &Video, dir: &Path, runtime: Option<Runtime>) -> Vec<String> {
    let name = video_stem(v).replace('%', "%%");
    let template = dir.join(format!("{name}.%(ext)s"));
    let mut a: Vec<String> = [
        "--ignore-config",
        "--no-playlist",
        "--no-progress",
        "--newline",
        "--windows-filenames",
        "--skip-download",
        "--write-subs",
        "--write-auto-subs",
        "--sub-format",
        "vtt",
        // English, Indonesian, and an automatic caption in the video's own spoken language.
        "--sub-langs",
        "en,en-US,en-GB,id,.*-orig",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let lo = v.duration_s.saturating_sub(3);
    a.extend([
        "--match-filter".into(),
        format!("duration >= {lo} & duration <= {}", v.duration_s + 3),
        "--max-downloads".into(),
        "1".into(),
    ]);
    if let Some(r) = runtime {
        a.extend(r.args().iter().map(|s| s.to_string()));
    }
    a.extend([
        "-o".into(),
        template.to_string_lossy().into_owned(),
        format!("ytsearch5:{} {}", v.title.trim(), v.channel.trim()).trim().to_string(),
    ]);
    a
}

#[derive(Debug, PartialEq)]
pub enum SubOutcome {
    /// Subtitle files for the video are in the folder (best one picked with `subs::pick`).
    Found(Vec<PathBuf>),
    NotFound,
    Failed(String),
    Stopped,
}

/// Fetch a video's subtitles into `dir`, unless they are already there.
pub fn fetch_subs(exe: &Path, v: &Video, dir: &Path, runtime: Option<Runtime>, timeout: Duration, stop: &AtomicBool) -> SubOutcome {
    let name = video_stem(v);
    let have = crate::subs::files_for(dir, &name);
    if !have.is_empty() {
        return SubOutcome::Found(have);
    }
    if let Err(e) = fs::create_dir_all(dir) {
        return SubOutcome::Failed(format!("can't create {}: {e}", dir.display()));
    }
    match exec(exe, &subs_args(v, dir, runtime), timeout, stop) {
        Err(e) => SubOutcome::Failed(format!("can't run yt-dlp: {e}")),
        Ok(x) if x.killed => SubOutcome::Stopped,
        Ok(x) if x.timed_out => SubOutcome::Failed("yt-dlp took too long".into()),
        Ok(x) => {
            let found = crate::subs::files_for(dir, &name);
            if !found.is_empty() {
                SubOutcome::Found(found)
            } else if matches!(x.code, Some(0) | Some(101)) {
                SubOutcome::NotFound
            } else {
                SubOutcome::Failed(last_error(&x.tail))
            }
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Saved(PathBuf),
    /// Ran fine but no search result had the right length.
    NotFound,
    Failed(String),
    Stopped,
}

pub struct Exec {
    pub code: Option<i32>,
    /// Last output lines (stdout and stderr together).
    pub tail: String,
    pub killed: bool,
    pub timed_out: bool,
}

/// Run a program, collecting the last lines of output. Killed on `stop` or after `timeout`.
pub fn exec(exe: &Path, args: &[String], timeout: Duration, stop: &AtomicBool) -> std::io::Result<Exec> {
    let mut cmd = Command::new(exe);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn()?;
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    let mut readers = Vec::new();
    fn pump<R: Read + Send + 'static>(r: R, lines: Arc<Mutex<Vec<String>>>) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            for line in BufReader::new(r).lines().map_while(Result::ok) {
                if let Ok(mut v) = lines.lock() {
                    v.push(line);
                    if v.len() > 40 {
                        v.remove(0);
                    }
                }
            }
        })
    }
    if let Some(o) = child.stdout.take() {
        readers.push(pump(o, lines.clone()));
    }
    if let Some(e) = child.stderr.take() {
        readers.push(pump(e, lines.clone()));
    }
    let started = Instant::now();
    let (mut killed, mut timed_out) = (false, false);
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if stop.load(Ordering::Relaxed) {
            killed = true;
        } else if started.elapsed() > timeout {
            timed_out = true;
        }
        if killed || timed_out {
            let _ = child.kill();
            break child.wait()?;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    // After a kill, a child of the tool may still hold the pipes open; don't wait for them.
    if !killed && !timed_out {
        for r in readers {
            let _ = r.join();
        }
    }
    let tail = lines.lock().map(|v| v.join("\n")).unwrap_or_default();
    Ok(Exec { code: status.code(), tail, killed, timed_out })
}

/// Fetch one song into `dir`.
pub fn fetch(exe: &Path, song: &Song, dir: &Path, runtime: Option<Runtime>, timeout: Duration, stop: &AtomicBool) -> Outcome {
    let name = stem(song);
    if let Some(p) = existing(dir, &name) {
        return Outcome::Saved(p);
    }
    if let Err(e) = fs::create_dir_all(dir) {
        return Outcome::Failed(format!("can't create {}: {e}", dir.display()));
    }
    match exec(exe, &args(song, dir, runtime), timeout, stop) {
        Err(e) => Outcome::Failed(format!("can't run yt-dlp: {e}")),
        Ok(x) if x.killed => Outcome::Stopped,
        Ok(x) if x.timed_out => Outcome::Failed("yt-dlp took too long".into()),
        Ok(x) => match existing(dir, &name) {
            Some(p) => Outcome::Saved(p),
            // 101 = --max-downloads reached; 0 = ran but the filter rejected every result.
            None if matches!(x.code, Some(0) | Some(101)) => Outcome::NotFound,
            None => Outcome::Failed(last_error(&x.tail)),
        },
    }
}

/// The most useful line of yt-dlp's output: its last "ERROR:" line, else the last line.
pub fn last_error(tail: &str) -> String {
    tail.lines()
        .rev()
        .find(|l| l.contains("ERROR"))
        .or_else(|| tail.lines().last())
        .unwrap_or("yt-dlp failed without output")
        .trim()
        .to_string()
}

/// Find `asset` in a `SHA2-256SUMS` file ("<hash>  <name>" per line).
pub fn expected_hash(sums: &str, asset: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let (h, n) = (it.next()?, it.next()?);
        (n.trim_start_matches('*') == asset && h.len() == 64).then(|| h.to_lowercase())
    })
}

fn get_bytes(agent: &ureq::Agent, url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut resp = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
    resp.body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| format!("{url}: {e}"))
}

/// Download yt-dlp into `tools` and check it against the release's published SHA-256 sums.
/// Writes a temp file first, so a failed or tampered download never leaves a bad exe behind.
pub fn install(tools: &Path, base: &str) -> Result<PathBuf, String> {
    let base = base.trim_end_matches('/');
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .user_agent(concat!("Lemma/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let sums = String::from_utf8_lossy(&get_bytes(&agent, &format!("{base}/{SUMS}"), 1 << 20)?).into_owned();
    let want = expected_hash(&sums, EXE).ok_or("the release has no checksum for yt-dlp.exe")?;
    let exe = get_bytes(&agent, &format!("{base}/{EXE}"), MAX_EXE_BYTES)?;
    let got = sha256::hex(&exe);
    if got != want {
        return Err("yt-dlp download failed its checksum; not installed".into());
    }
    fs::create_dir_all(tools).map_err(|e| format!("can't create {}: {e}", tools.display()))?;
    let tmp = tools.join(format!("{EXE}.part"));
    let dest = tools.join(EXE);
    fs::write(&tmp, &exe).map_err(|e| format!("can't write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, &dest).map_err(|e| format!("can't install {}: {e}", dest.display()))?;
    Ok(dest)
}

/// `yt-dlp -U`: YouTube changes often, so the tool updates itself before the first download of a session.
pub fn self_update(exe: &Path, stop: &AtomicBool) -> String {
    match exec(exe, &["-U".to_string()], Duration::from_secs(180), stop) {
        Ok(x) => x.tail.lines().last().unwrap_or("").to_string(),
        Err(e) => format!("update failed: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lemma-ytdlp-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn song() -> Song {
        Song { title: "Hey Jude - Remastered 2015".into(), artist: "The Beatles, Someone".into(), duration_s: 431 }
    }

    #[test]
    fn name_and_args() {
        assert_eq!(stem(&song()), "The Beatles - Hey Jude");
        let a = args(&song(), Path::new("/m/Downloaded"), Some(Runtime::Node));
        assert!(a.contains(&"duration >= 427 & duration <= 435".to_string()));
        assert!(a.windows(2).any(|w| w == ["--js-runtimes", "node"]));
        assert_eq!(a.last().unwrap(), "ytsearch5:The Beatles Hey Jude");
        assert!(a.iter().any(|x| x.ends_with("The Beatles - Hey Jude.%(ext)s")));
        let none = args(&song(), Path::new("/m"), None);
        assert!(!none.iter().any(|x| x == "--js-runtimes"));
        // a percent sign in a title must not become a yt-dlp template field
        let p = Song { title: "100% Pure".into(), artist: "A".into(), duration_s: 0 };
        assert!(args(&p, Path::new("/m"), None).iter().any(|x| x.contains("100%% Pure.%(ext)s")));
    }

    #[test]
    fn subtitle_args_and_stem() {
        let v = Video { title: "Talk: part 1".into(), channel: "Some Channel".into(), duration_s: 600 };
        assert_eq!(video_stem(&v), "Talk_ part 1 [600]");
        let a = subs_args(&v, Path::new("/s"), None);
        assert!(a.contains(&"--skip-download".to_string()));
        assert!(a.windows(2).any(|w| w == ["--sub-langs", "en,en-US,en-GB,id,.*-orig"]));
        assert!(a.contains(&"duration >= 597 & duration <= 603".to_string()));
        assert_eq!(a.last().unwrap(), "ytsearch5:Talk: part 1 Some Channel");
    }

    #[cfg(unix)]
    #[test]
    fn fetch_subs_finds_caches_and_misses() {
        let d = scratch("subs");
        let out = d.join("subtitles");
        let stop = AtomicBool::new(false);
        let t = Duration::from_secs(10);
        let v = Video { title: "Talk".into(), channel: "C".into(), duration_s: 600 };
        let ok = stub(&d, r#"while [ $# -gt 0 ]; do [ "$1" = "-o" ] && o="$2"; shift; done; base="$(echo "$o" | sed 's/%(ext)s//')"; echo WEBVTT > "${base}en.vtt"; echo WEBVTT > "${base}id.vtt"; exit 101"#);
        match fetch_subs(&ok, &v, &out, None, t, &stop) {
            SubOutcome::Found(f) => assert_eq!(f.len(), 2),
            o => panic!("{o:?}"),
        }
        // cached: the tool isn't needed again
        assert!(matches!(fetch_subs(Path::new("/nonexistent"), &v, &out, None, t, &stop), SubOutcome::Found(_)));
        let other = Video { title: "Other".into(), channel: String::new(), duration_s: 90 };
        assert_eq!(fetch_subs(&stub(&d, "exit 0"), &other, &out, None, t, &stop), SubOutcome::NotFound);
        let bad = stub(&d, "echo 'ERROR: nope' >&2; exit 1");
        assert_eq!(fetch_subs(&bad, &other, &out, None, t, &stop), SubOutcome::Failed("ERROR: nope".into()));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn runtime_detection() {
        let probe = |d: Option<&'static str>, n: Option<&'static str>| {
            move |name: &str| match name {
                "deno" => d.map(String::from),
                _ => n.map(String::from),
            }
        };
        assert_eq!(detect_runtime(probe(Some("deno 2.5.0 (stable)"), None)), Some(Runtime::Deno));
        assert_eq!(detect_runtime(probe(Some("deno 1.46.3"), None)), None);
        assert_eq!(detect_runtime(probe(None, Some("v22.11.0"))), Some(Runtime::Node));
        assert_eq!(detect_runtime(probe(None, Some("v20.9.0"))), None);
        assert_eq!(detect_runtime(probe(Some("deno 2.3.1"), Some("v18.0.0"))), Some(Runtime::Deno));
        assert_eq!(detect_runtime(probe(None, None)), None);
    }

    #[test]
    fn existing_ignores_case_and_partials() {
        let d = scratch("exist");
        fs::write(d.join("a - b.m4a.part"), b"x").unwrap();
        assert!(existing(&d, "a - b").is_none());
        fs::write(d.join("A - B.M4A"), b"x").unwrap();
        assert!(existing(&d, "a - b").is_some());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn checksum_lookup() {
        let sums = format!("{}  yt-dlp\n{}  yt-dlp.exe\n", "a".repeat(64), "B".repeat(64));
        assert_eq!(expected_hash(&sums, "yt-dlp.exe"), Some("b".repeat(64)));
        assert_eq!(expected_hash(&sums, "nope"), None);
    }

    #[test]
    fn error_line_choice() {
        assert_eq!(last_error("a\nERROR: Sign in to confirm\nb"), "ERROR: Sign in to confirm");
        assert_eq!(last_error("one\ntwo"), "two");
    }

    #[cfg(unix)]
    fn stub(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join("stub.sh");
        fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[cfg(unix)]
    #[test]
    fn fetch_saves_reports_and_stops() {
        let d = scratch("fetch");
        let out = d.join("Downloaded");
        let stop = AtomicBool::new(false);
        let t = Duration::from_secs(10);
        // writes the file named by -o, like yt-dlp
        let ok = stub(&d, r#"while [ $# -gt 0 ]; do [ "$1" = "-o" ] && o="$2"; shift; done; echo hi > "$(echo "$o" | sed 's/%(ext)s/m4a/')"; exit 101"#);
        match fetch(&ok, &song(), &out, None, t, &stop) {
            Outcome::Saved(p) => assert!(p.ends_with("The Beatles - Hey Jude.m4a")),
            o => panic!("{o:?}"),
        }
        // second call: already there, the tool is not needed
        assert!(matches!(fetch(Path::new("/nonexistent"), &song(), &out, None, t, &stop), Outcome::Saved(_)));

        let other = Song { title: "Other".into(), artist: "X".into(), duration_s: 100 };
        let none = stub(&d, "exit 0");
        assert_eq!(fetch(&none, &other, &out, None, t, &stop), Outcome::NotFound);
        let bad = stub(&d, "echo 'ERROR: video unavailable' >&2; exit 1");
        assert_eq!(fetch(&bad, &other, &out, None, t, &stop), Outcome::Failed("ERROR: video unavailable".into()));
        let slow = stub(&d, "sleep 5");
        assert_eq!(
            fetch(&slow, &other, &out, None, Duration::from_millis(300), &stop),
            Outcome::Failed("yt-dlp took too long".into())
        );
        stop.store(true, Ordering::Relaxed);
        assert_eq!(fetch(&slow, &other, &out, None, t, &stop), Outcome::Stopped);
        assert!(matches!(fetch(Path::new("/nonexistent"), &other, &out, None, t, &AtomicBool::new(false)), Outcome::Failed(_)));
        let _ = fs::remove_dir_all(&d);
    }

    /// One-shot HTTP server answering by path.
    fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let mut s = s;
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                match files.iter().find(|(p, _)| *p == path) {
                    Some((_, body)) => {
                        let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                        let _ = s.write_all(body);
                    }
                    None => {
                        let _ = write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                }
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn install_verifies_checksum() {
        let exe = b"MZ fake exe bytes".to_vec();
        let good = format!("{}  {EXE}\n", sha256::hex(&exe));
        let base = serve(vec![("/yt-dlp.exe", exe.clone()), ("/SHA2-256SUMS", good.into_bytes())]);
        let d = scratch("install");
        let path = install(&d.join("tools"), &base).unwrap();
        assert_eq!(fs::read(&path).unwrap(), exe);
        assert!(!d.join("tools").join("yt-dlp.exe.part").exists());

        let bad = format!("{}  {EXE}\n", "0".repeat(64));
        let base = serve(vec![("/yt-dlp.exe", exe), ("/SHA2-256SUMS", bad.into_bytes())]);
        let d2 = scratch("install-bad");
        let err = install(&d2.join("tools"), &base).unwrap_err();
        assert!(err.contains("checksum"), "{err}");
        assert!(!d2.join("tools").join("yt-dlp.exe").exists());

        let base = serve(vec![]);
        assert!(install(&d2.join("tools"), &base).is_err());
        let _ = fs::remove_dir_all(&d);
        let _ = fs::remove_dir_all(&d2);
    }
}
