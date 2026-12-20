//! Update check against GitHub Releases. No signing keys and no extra dependencies: it asks the
//! GitHub API for the latest release of `updateRepo` (config.json), compares versions, and can
//! download the installer (`*-setup.exe`) that the release workflow attaches.
//!
//! Tauri-free so it can be tested; `updaterun.rs` ties it to the tray.

use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;

pub const API: &str = "https://api.github.com";
pub const WEB: &str = "https://github.com";
/// Where releases are looked for unless config.json says otherwise (`"updateRepo"`).
pub const DEFAULT_REPO: &str = "berkahyanz17/Lemma";

const USER_AGENT: &str = concat!("Lemma/", env!("CARGO_PKG_VERSION"), " (update check)");
const TIMEOUT: Duration = Duration::from_secs(10);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_INSTALLER_BYTES: u64 = 300 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// Without the leading `v`.
    pub version: String,
    pub page_url: String,
    /// The `*-setup.exe` asset, if the release has one.
    pub installer_url: Option<String>,
}

/// The configured repo, or the default one when none is set. A configured but invalid name is kept,
/// so the check reports it instead of silently looking somewhere else.
pub fn repo_or_default(configured: Option<&str>) -> String {
    configured.map_or_else(|| DEFAULT_REPO.to_string(), str::to_string)
}

/// What the latest-release request found.
#[derive(Clone, Debug, PartialEq)]
pub enum Latest {
    /// The repo has no published release (GitHub answers 404).
    NoRelease,
    /// There is a "latest" release but it isn't a version Lemma can read (the tag).
    Unusable(String),
    Found(Release),
}

/// The outcome of one check, with the words for the island and the log.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Available(Release),
    UpToDate,
    NoRelease,
    Unusable(String),
    Failed(String),
}

pub fn verdict(result: Result<Latest, String>, current: &str) -> Verdict {
    match result {
        Ok(Latest::Found(r)) if is_newer(&r.version, current) => Verdict::Available(r),
        Ok(Latest::Found(_)) => Verdict::UpToDate,
        Ok(Latest::NoRelease) => Verdict::NoRelease,
        Ok(Latest::Unusable(tag)) => Verdict::Unusable(tag),
        Err(e) => Verdict::Failed(e),
    }
}

impl Verdict {
    /// Title and detail for the message on the island.
    pub fn message(&self, current: &str) -> (String, String) {
        match self {
            Verdict::Available(r) => (
                format!("Update v{} available", r.version),
                "Tray > System > Update to install".into(),
            ),
            Verdict::UpToDate => ("Lemma is up to date".into(), format!("You have v{current}")),
            Verdict::NoRelease => (
                "No release published yet".into(),
                "Nothing to update to".into(),
            ),
            Verdict::Unusable(tag) => (
                "Can't read the latest release".into(),
                format!("Its tag is \"{tag}\""),
            ),
            Verdict::Failed(_) => ("Couldn't check for updates".into(), "See update.log".into()),
        }
    }

    /// One line for update.log.
    pub fn log_line(&self, repo: &str, current: &str) -> String {
        match self {
            Verdict::Available(r) => {
                format!("{repo}: update available {} (running {current})", r.version)
            }
            Verdict::UpToDate => format!("{repo}: up to date (running {current})"),
            Verdict::NoRelease => format!("{repo}: no release published yet (running {current})"),
            Verdict::Unusable(tag) => format!("{repo}: latest release tag {tag:?} isn't a version"),
            Verdict::Failed(e) => format!("{repo}: check failed: {e}"),
        }
    }
}

/// "owner/name": letters, digits, `-`, `_`, `.`, one slash. Guards what ends up in URLs.
pub fn valid_repo(s: &str) -> bool {
    let mut parts = s.split('/');
    let ok = |p: &str| {
        !p.is_empty()
            && p != "."
            && p != ".."
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    matches!((parts.next(), parts.next(), parts.next()), (Some(a), Some(b), None) if ok(a) && ok(b))
}

/// "v1.2.3" or "1.2" -> (1, 2, 3) / (1, 2, 0). Pre-release tags ("1.2.3-beta") are not versions here.
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    if s.contains(['-', '+']) {
        return None;
    }
    let mut it = s.split('.');
    let major = it.next()?.parse().ok()?;
    let minor = it.next().map_or(Some(0), |p| p.parse().ok())?;
    let patch = it.next().map_or(Some(0), |p| p.parse().ok())?;
    if it.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(c), Some(cur)) => c > cur,
        _ => false,
    }
}

/// Read a release from GitHub's JSON. Only a download URL under `{web}/{repo}/releases/download/`
/// is accepted as the installer, so a tampered response can't point the updater elsewhere.
pub fn parse_release(json: &Value, repo: &str, web: &str) -> Option<Release> {
    if json.get("draft").and_then(Value::as_bool) == Some(true)
        || json.get("prerelease").and_then(Value::as_bool) == Some(true)
    {
        return None;
    }
    let tag = json.get("tag_name")?.as_str()?;
    parse_version(tag)?;
    let allowed = format!("{}/{repo}/releases/download/", web.trim_end_matches('/'));
    let installer_url = json
        .get("assets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|a| {
            a.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.to_ascii_lowercase().ends_with("-setup.exe"))
        })
        .filter_map(|a| a.get("browser_download_url").and_then(Value::as_str))
        .find(|u| u.starts_with(&allowed))
        .map(str::to_string);
    let page_url = json
        .get("html_url")
        .and_then(Value::as_str)
        .filter(|u| u.starts_with(&format!("{}/{repo}/", web.trim_end_matches('/'))))
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}/{repo}/releases/latest", web.trim_end_matches('/')));
    Some(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        page_url,
        installer_url,
    })
}

pub struct Updater {
    agent: ureq::Agent,
    download_agent: ureq::Agent,
    api: String,
    web: String,
}

impl Updater {
    pub fn new(api: &str, web: &str) -> Self {
        let build = |timeout| -> ureq::Agent {
            ureq::Agent::config_builder()
                .timeout_global(Some(timeout))
                .user_agent(USER_AGENT)
                .build()
                .into()
        };
        Self {
            agent: build(TIMEOUT),
            download_agent: build(DOWNLOAD_TIMEOUT),
            api: api.trim_end_matches('/').into(),
            web: web.trim_end_matches('/').into(),
        }
    }

    /// The latest published release; `NoRelease` if the repo has none, `Err` on network or server trouble.
    pub fn latest(&self, repo: &str) -> Result<Latest, String> {
        if !valid_repo(repo) {
            return Err(format!("updateRepo {repo:?} isn't of the form owner/name"));
        }
        let url = format!("{}/repos/{repo}/releases/latest", self.api);
        let mut resp = match self
            .agent
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .call()
        {
            Ok(r) => r,
            Err(ureq::Error::StatusCode(404)) => return Ok(Latest::NoRelease),
            Err(e) => return Err(e.to_string()),
        };
        let body = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| e.to_string())?;
        let json: Value = serde_json::from_str(&body).map_err(|e| format!("bad JSON: {e}"))?;
        Ok(match parse_release(&json, repo, &self.web) {
            Some(r) => Latest::Found(r),
            None => Latest::Unusable(
                json.get("tag_name")
                    .and_then(Value::as_str)
                    .unwrap_or("?")
                    .to_string(),
            ),
        })
    }

    /// Download the installer to `dest` (via a temp file, so a cut-off download never leaves a
    /// half-written installer behind). Only URLs under the repo's release downloads are accepted.
    pub fn download(&self, repo: &str, url: &str, dest: &Path) -> Result<(), String> {
        let allowed = format!("{}/{repo}/releases/download/", self.web);
        if !valid_repo(repo) || !url.starts_with(&allowed) {
            return Err("refusing to download from outside the repo's releases".into());
        }
        let mut resp = self
            .download_agent
            .get(url)
            .call()
            .map_err(|e| e.to_string())?;
        let tmp = dest.with_extension("part");
        let result = (|| -> io::Result<u64> {
            let mut out = fs::File::create(&tmp)?;
            let mut reader = resp
                .body_mut()
                .with_config()
                .limit(MAX_INSTALLER_BYTES)
                .reader();
            io::copy(&mut reader, &mut out)
        })();
        match result {
            Ok(n) if n > 0 => fs::rename(&tmp, dest).map_err(|e| e.to_string()),
            Ok(_) => {
                let _ = fs::remove_file(&tmp);
                Err("downloaded file is empty".into())
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                Err(format!("download failed: {e}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn versions_parse_and_compare() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("0.10.0"), Some((0, 10, 0)));
        assert_eq!(parse_version("1.2.3-beta.1"), None);
        assert_eq!(parse_version("nightly"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.10.0", "0.9.9"), "numeric, not text, comparison");
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("garbage", "0.1.0"));
    }

    #[test]
    fn repo_names_are_checked() {
        assert!(valid_repo("berkah/island"));
        assert!(valid_repo("a-b_c.d/e.f"));
        for bad in [
            "", "island", "a/b/c", "/b", "a/", "../x", "a/..", "a b/c", "a/b?x=1", "a/b#",
        ] {
            assert!(!valid_repo(bad), "{bad:?}");
        }
    }

    fn release_json(tag: &str, asset_url: &str) -> Value {
        json!({
            "tag_name": tag,
            "html_url": "https://github.com/me/lemma/releases/tag/v0.2.0",
            "assets": [
                {"name": "lemma.exe", "browser_download_url": "https://github.com/me/lemma/releases/download/v0.2.0/lemma.exe"},
                {"name": "Lemma_0.2.0_x64-setup.exe", "browser_download_url": asset_url},
            ]
        })
    }

    #[test]
    fn picks_the_setup_exe_from_the_repos_own_releases() {
        let good = "https://github.com/me/lemma/releases/download/v0.2.0/Lemma_0.2.0_x64-setup.exe";
        let r = parse_release(&release_json("v0.2.0", good), "me/lemma", WEB).unwrap();
        assert_eq!(r.version, "0.2.0");
        assert_eq!(r.installer_url.as_deref(), Some(good));
        assert!(r.page_url.ends_with("/tag/v0.2.0"));
    }

    #[test]
    fn rejects_installers_hosted_elsewhere_and_odd_releases() {
        let evil = "https://evil.example/Lemma-setup.exe";
        let r = parse_release(&release_json("v0.2.0", evil), "me/lemma", WEB).unwrap();
        assert_eq!(r.installer_url, None, "foreign URL is not trusted");
        let other_repo = "https://github.com/someone/else/releases/download/v1/Lemma-setup.exe";
        assert_eq!(
            parse_release(&release_json("v0.2.0", other_repo), "me/lemma", WEB)
                .unwrap()
                .installer_url,
            None
        );

        let mut j = release_json("v0.2.0", evil);
        j["html_url"] = json!("https://evil.example/page");
        assert_eq!(
            parse_release(&j, "me/lemma", WEB).unwrap().page_url,
            "https://github.com/me/lemma/releases/latest"
        );

        assert!(parse_release(&release_json("nightly", evil), "me/lemma", WEB).is_none());
        let mut pre = release_json("v0.3.0", evil);
        pre["prerelease"] = json!(true);
        assert!(parse_release(&pre, "me/lemma", WEB).is_none());
        let mut draft = release_json("v0.3.0", evil);
        draft["draft"] = json!(true);
        assert!(parse_release(&draft, "me/lemma", WEB).is_none());
    }

    /// Tiny server: path substring -> (status, body).
    fn serve(routes: Vec<(&'static str, u16, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req
                    .lines()
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("")
                    .to_string();
                let (code, body) = routes
                    .iter()
                    .find(|(p, ..)| path.contains(p))
                    .map(|(_, c, b)| (*c, b.clone()))
                    .unwrap_or((404, Vec::new()));
                let mut reply = format!(
                    "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .into_bytes();
                reply.extend_from_slice(&body);
                let _ = s.write_all(&reply);
            }
        });
        base
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("lemma-upd-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn asks_github_for_the_latest_release() {
        let body = serde_json::to_vec(&json!({
            "tag_name": "v0.3.0", "html_url": "https://github.com/me/lemma/releases/tag/v0.3.0", "assets": []
        }))
        .unwrap();
        let api = serve(vec![("/repos/me/lemma/releases/latest", 200, body)]);
        let u = Updater::new(&api, WEB);
        assert!(matches!(u.latest("me/lemma").unwrap(), Latest::Found(r) if r.version == "0.3.0"));
        // a repo without releases is not an error, and is told apart from "up to date"
        assert_eq!(u.latest("me/other").unwrap(), Latest::NoRelease);
        // a broken repo name never reaches the network
        assert!(u.latest("not a repo").is_err());
    }

    #[test]
    fn server_errors_and_bad_json_are_errors() {
        let api = serve(vec![
            ("/repos/me/a/", 500, b"oops".to_vec()),
            ("/repos/me/b/", 200, b"not json".to_vec()),
        ]);
        let u = Updater::new(&api, WEB);
        assert!(u.latest("me/a").is_err());
        assert!(u.latest("me/b").is_err());
        assert!(Updater::new("http://127.0.0.1:1", WEB)
            .latest("me/a")
            .is_err());
    }

    #[test]
    fn downloads_atomically_and_only_from_the_repo() {
        let installer = vec![b'M', b'Z', 1, 2, 3, 4, 5, 6];
        let web = serve(vec![(
            "/me/lemma/releases/download/v0.2.0/Lemma-setup.exe",
            200,
            installer.clone(),
        )]);
        let u = Updater::new("http://127.0.0.1:1", &web);
        let dir = tmp("dl");
        let dest = dir.join("Lemma-setup.exe");
        let url = format!("{web}/me/lemma/releases/download/v0.2.0/Lemma-setup.exe");
        u.download("me/lemma", &url, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), installer);
        assert!(!dest.with_extension("part").exists());

        // outside the repo's release downloads: refused before any request
        let other = dir.join("x.exe");
        assert!(u
            .download("me/lemma", "https://evil.example/Lemma-setup.exe", &other)
            .is_err());
        assert!(u
            .download(
                "me/lemma",
                &format!("{web}/someone/else/releases/download/v1/a.exe"),
                &other
            )
            .is_err());
        assert!(!other.exists());

        // 404 leaves nothing behind
        let missing = dir.join("m.exe");
        assert!(u
            .download(
                "me/lemma",
                &format!("{web}/me/lemma/releases/download/v9/none.exe"),
                &missing
            )
            .is_err());
        assert!(!missing.exists() && !missing.with_extension("part").exists());
    }

    fn rel(version: &str) -> Release {
        Release {
            version: version.into(),
            page_url: "https://github.com/me/lemma/releases/latest".into(),
            installer_url: None,
        }
    }

    #[test]
    fn no_repo_set_means_the_default_repo() {
        assert_eq!(repo_or_default(None), "berkahyanz17/Lemma");
        assert!(valid_repo(DEFAULT_REPO));
        assert_eq!(repo_or_default(Some("me/lemma")), "me/lemma");
    }

    #[test]
    fn verdicts_tell_the_cases_apart() {
        assert_eq!(
            verdict(Ok(Latest::Found(rel("0.16.5"))), "0.16.5"),
            Verdict::UpToDate
        );
        assert_eq!(
            verdict(Ok(Latest::Found(rel("0.16.4"))), "0.16.5"),
            Verdict::UpToDate
        );
        assert_eq!(
            verdict(Ok(Latest::Found(rel("0.16.6"))), "0.16.5"),
            Verdict::Available(rel("0.16.6"))
        );
        // a local 0.1.0 build is older than any published 0.N.build
        assert!(matches!(
            verdict(Ok(Latest::Found(rel("0.16.1"))), "0.1.0"),
            Verdict::Available(_)
        ));
        assert_eq!(verdict(Ok(Latest::NoRelease), "0.1.0"), Verdict::NoRelease);
        assert_eq!(
            verdict(Ok(Latest::Unusable("nightly".into())), "0.1.0"),
            Verdict::Unusable("nightly".into())
        );
        assert_eq!(
            verdict(Err("timeout".into()), "0.1.0"),
            Verdict::Failed("timeout".into())
        );
    }

    #[test]
    fn every_verdict_has_words_and_a_log_line() {
        let all = [
            Verdict::Available(rel("0.16.6")),
            Verdict::UpToDate,
            Verdict::NoRelease,
            Verdict::Unusable("nightly".into()),
            Verdict::Failed("timeout".into()),
        ];
        let mut titles = std::collections::HashSet::new();
        for v in &all {
            let (title, detail) = v.message("0.16.5");
            assert!(!title.is_empty() && !detail.is_empty());
            assert!(titles.insert(title), "each case reads differently");
            assert!(v.log_line("me/lemma", "0.16.5").starts_with("me/lemma:"));
        }
        assert!(Verdict::Failed("timeout".into())
            .log_line("me/lemma", "1")
            .contains("timeout"));
    }

    #[test]
    fn a_prerelease_or_odd_tag_is_unusable_not_missing() {
        let body = serde_json::to_vec(&json!({"tag_name": "nightly", "assets": []})).unwrap();
        let api = serve(vec![("/repos/me/lemma/releases/latest", 200, body)]);
        assert_eq!(
            Updater::new(&api, WEB).latest("me/lemma").unwrap(),
            Latest::Unusable("nightly".into())
        );
    }
}
