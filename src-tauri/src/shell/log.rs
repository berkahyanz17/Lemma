//! One place for every log file (std only). Each line gets a UTC time stamp; a file that grows
//! past `MAX_BYTES` is moved to `<name>.log.1` (replacing the older one) instead of being deleted,
//! so the last lines before the roll are still there.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const MAX_BYTES: u64 = 256 * 1024;

/// The log files Lemma writes, all in the data folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Log {
    Crash,
    Covers,
    Downloads,
    Fingerprint,
    Fullscreen,
    Hotkeys,
    Identify,
    Lyrics,
    Startup,
    Update,
}

impl Log {
    pub fn file(self) -> &'static str {
        match self {
            Log::Crash => "crash.log",
            Log::Covers => "covers.log",
            Log::Downloads => "downloads.log",
            Log::Fingerprint => "fingerprint.log",
            Log::Fullscreen => "fullscreen.log",
            Log::Hotkeys => "hotkeys.log",
            Log::Identify => "identify.log",
            Log::Lyrics => "lyrics.log",
            Log::Startup => "startup.log",
            Log::Update => "update.log",
        }
    }

    /// Where this log lives (None when there is no data folder).
    pub fn path(self) -> Option<PathBuf> {
        crate::shell::paths::app_dir().map(|d| d.join(self.file()))
    }
}

/// Add one line to a log, with a time stamp. Never fails loudly: a log must not break the app.
pub fn write(log: Log, msg: &str) {
    if let Some(path) = log.path() {
        append_to(&path, msg);
    }
}

/// `write` for a file that is not in the data folder (tests, or a path chosen by the caller).
pub fn append_to(path: &Path, msg: &str) {
    append_at(path, msg, now_secs(), MAX_BYTES);
}

fn append_at(path: &Path, msg: &str, secs: u64, max: u64) {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if fs::metadata(path).map(|m| m.len() > max).unwrap_or(false) {
        let _ = fs::rename(path, rolled(path));
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} {msg}", stamp(secs));
    }
}

fn rolled(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".1");
    path.with_file_name(name)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `2026-12-21 01:28:05` (UTC) from seconds since the epoch.
pub fn stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    // Civil date from a day count (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lemma-log-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn stamps_are_utc_dates() {
        assert_eq!(stamp(0), "1970-01-01 00:00:00");
        assert_eq!(stamp(951_782_400), "2000-02-29 00:00:00");
        assert_eq!(stamp(1_766_280_485), "2025-12-21 01:28:05");
        assert_eq!(stamp(1_798_000_000), "2026-12-23 04:26:40");
    }

    #[test]
    fn file_names_are_unique() {
        let all = [
            Log::Crash,
            Log::Covers,
            Log::Downloads,
            Log::Fingerprint,
            Log::Fullscreen,
            Log::Hotkeys,
            Log::Identify,
            Log::Lyrics,
            Log::Startup,
            Log::Update,
        ];
        let mut names: Vec<_> = all.iter().map(|l| l.file()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all.len());
    }

    #[test]
    fn lines_get_a_time_and_a_big_file_is_rolled_not_deleted() {
        let dir = tmp("roll");
        let p = dir.join("x.log");
        append_at(&p, "first", 0, 40);
        append_at(&p, "second line that is long", 60, 40);
        // Over the limit now: the next write moves it aside.
        append_at(&p, "third", 120, 40);
        let old = fs::read_to_string(dir.join("x.log.1")).unwrap();
        assert!(old.contains("1970-01-01 00:00:00 first"), "{old}");
        assert!(old.contains("00:01:00 second line"), "{old}");
        let now = fs::read_to_string(&p).unwrap();
        assert_eq!(now, "1970-01-01 00:02:00 third\n");
    }
}
