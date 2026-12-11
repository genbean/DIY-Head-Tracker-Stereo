//! Checks GitHub for a newer release of this program and helps install it.
//!
//! At start (unless turned off in Settings) and when the user asks, the latest *published*
//! release of the repository is fetched from the GitHub API in the background. Its tag
//! (`v0.3.0` or `0.3.0`) is compared with this build's version as a semantic version. If it is
//! newer, the GUI offers to update in the way that suits how this copy was installed:
//!
//! * installed with the setup program: open the release's `*Setup*.exe` download in the browser;
//! * portable zip: open the release's `*portable*.zip` download in the browser;
//! * built from a git checkout: run `git pull --ff-only` in the checkout (then rebuild).
//!
//! Nothing downloaded is ever run by this program: the user runs the installer themselves.
//! Drafts and pre-releases are not seen (GitHub's "latest release" skips them).

use crate::net;
use crate::settings::log;
use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

pub const API_HOST: &str = "api.github.com";
pub const LATEST_PATH: &str = "/repos/genbean/DIY-Head-Tracker-Stereo/releases/latest";
/// Where people can see every release in a browser.
pub const RELEASES_PAGE: &str = "https://github.com/genbean/DIY-Head-Tracker-Stereo/releases";
/// This build's version.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Only links into GitHub are opened from the API answer.
const SAFE_URL: &str = "https://github.com/";
const MAX_BYTES: usize = 1 << 20;

// ---------------------------------------------------------------------------------------------
// Versions

/// A pre-release identifier ("rc", "1"): numbers sort before words, numbers by value.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Ident {
    Num(u64),
    Alpha(String),
}

/// A semantic version (major.minor.patch[-pre][+build]); build metadata is ignored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pre: Vec<Ident>,
}

impl Version {
    /// Parse "1.2.3", "v1.2.3", "1.2.3-rc.1+build5". A missing patch ("v1.2") counts as 0.
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim();
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        let s = s.split_once('+').map_or(s, |(v, _build)| v);
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let num = |p: &str| -> Option<u64> {
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            p.parse().ok()
        };
        let parts: Vec<&str> = core.split('.').collect();
        if !(2..=3).contains(&parts.len()) {
            return None;
        }
        let major = num(parts[0])?;
        let minor = num(parts[1])?;
        let patch = match parts.get(2) {
            Some(p) => num(p)?,
            None => 0,
        };
        let mut ids = Vec::new();
        if let Some(pre) = pre {
            for id in pre.split('.') {
                if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                    return None;
                }
                ids.push(match num(id) {
                    Some(n) => Ident::Num(n),
                    None => Ident::Alpha(id.to_string()),
                });
            }
        }
        Some(Version { major, minor, patch, pre: ids })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl Ord for Version {
    fn cmp(&self, o: &Self) -> Ordering {
        (self.major, self.minor, self.patch).cmp(&(o.major, o.minor, o.patch)).then_with(|| {
            // a release sorts after its pre-releases; pre-releases compare field by field,
            // and a shorter list sorts first when all its fields are equal
            match (self.pre.is_empty(), o.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&o.pre),
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// Whether release tag `tag` is a newer version than `current`. Unreadable versions are never newer.
pub fn is_newer(tag: &str, current: &str) -> bool {
    match (Version::parse(tag), Version::parse(current)) {
        (Some(t), Some(c)) => t > c,
        _ => false,
    }
}

// ---------------------------------------------------------------------------------------------
// The GitHub answer

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub tag: String,
    pub version: Version,
    /// Release title (the tag when it has none).
    pub name: String,
    /// The release's page on GitHub.
    pub page: String,
    /// Release notes (Markdown).
    pub notes: String,
    pub assets: Vec<Asset>,
}

/// Read GitHub's "latest release" JSON.
pub fn parse_release(json: &str) -> Result<Release> {
    let r: ApiRelease = serde_json::from_str(json).context("unexpected answer from GitHub")?;
    ensure!(!r.draft, "release {} is a draft", r.tag_name);
    let Some(version) = Version::parse(&r.tag_name) else {
        bail!("release tag \"{}\" is not a version number (expected e.g. v1.2.3)", r.tag_name);
    };
    let page = if r.html_url.starts_with(SAFE_URL) { r.html_url } else { RELEASES_PAGE.to_string() };
    let assets = r
        .assets
        .into_iter()
        .filter(|a| a.browser_download_url.starts_with(SAFE_URL))
        .map(|a| Asset { name: a.name, url: a.browser_download_url, size: a.size })
        .collect();
    let name = r.name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| r.tag_name.clone());
    Ok(Release { tag: r.tag_name, version, name, page, notes: r.body.unwrap_or_default(), assets })
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// The latest release (tag) is not newer than this build.
    UpToDate { latest: String },
    Available(Release),
    /// The repository has no published release yet.
    NoReleases,
    Failed(String),
}

/// Turn an HTTP answer into an outcome, comparing with version `current`.
pub fn interpret(status: u32, body: &[u8], current: &str) -> Outcome {
    match status {
        200 => {
            let text = String::from_utf8_lossy(body);
            match parse_release(&text) {
                Ok(r) if is_newer(&r.tag, current) => Outcome::Available(r),
                Ok(r) => Outcome::UpToDate { latest: r.tag },
                Err(e) => Outcome::Failed(format!("{e:#}")),
            }
        }
        404 => Outcome::NoReleases,
        403 | 429 => Outcome::Failed("GitHub's limit on checks was reached; try again in an hour".into()),
        s => Outcome::Failed(format!("GitHub answered HTTP {s}")),
    }
}

/// One check with the given fetcher (the network, or a stand-in in tests).
pub fn check_with(fetch: impl FnOnce() -> Result<net::Response>, current: &str) -> Outcome {
    match fetch() {
        Ok(r) => interpret(r.status, &r.body, current),
        Err(e) => Outcome::Failed(format!("{e:#}")),
    }
}

fn fetch_latest() -> Result<net::Response> {
    net::https_get(API_HOST, LATEST_PATH, &["Accept: application/vnd.github+json", "X-GitHub-Api-Version: 2022-11-28"], MAX_BYTES)
}

/// Ask GitHub for the latest release in the background.
pub fn spawn_check() -> Receiver<Outcome> {
    let (tx, rx) = channel();
    let _ = std::thread::Builder::new().name("update check".into()).spawn(move || {
        let r = check_with(fetch_latest, CURRENT);
        match &r {
            Outcome::Available(rel) => log(format!("update check: {} available (this is {CURRENT})", rel.tag)),
            Outcome::UpToDate { latest } => log(format!("update check: up to date (latest release {latest})")),
            Outcome::NoReleases => log("update check: no releases published"),
            Outcome::Failed(e) => log(format!("update check failed: {e}")),
        }
        let _ = tx.send(r);
    });
    rx
}

// ---------------------------------------------------------------------------------------------
// How this copy was installed, and how to update it

#[derive(Clone, Debug, PartialEq)]
pub enum Install {
    /// Built from a git checkout (the exe sits somewhere below a folder holding `.git`).
    Git { root: PathBuf },
    /// Installed by the setup program (its uninstaller sits next to the exe).
    Installer,
    /// Unzipped from the portable zip, or copied somewhere.
    Portable { dir: PathBuf },
}

impl Install {
    /// Work out how the program in `exe_dir` was installed.
    pub fn detect(exe_dir: &Path) -> Install {
        if let Some(root) = exe_dir.ancestors().find(|d| d.join(".git").exists()) {
            return Install::Git { root: root.to_path_buf() };
        }
        let uninstaller = std::fs::read_dir(exe_dir).into_iter().flatten().flatten().any(|e| {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            n.starts_with("unins") && n.ends_with(".exe")
        });
        if uninstaller {
            Install::Installer
        } else {
            Install::Portable { dir: exe_dir.to_path_buf() }
        }
    }

    /// How the running program was installed.
    pub fn current() -> Install {
        let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
        Install::detect(&dir)
    }

    pub fn describe(&self) -> String {
        match self {
            Install::Git { root } => format!("built from the git checkout in {}", root.display()),
            Install::Installer => "installed with the setup program".into(),
            Install::Portable { dir } => format!("portable copy in {}", dir.display()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// `git pull --ff-only` in this checkout.
    GitPull(PathBuf),
    /// Open this download in the browser.
    Download(Asset),
    /// Open the release page in the browser.
    OpenPage(String),
}

/// The simplest way to get `release` for this kind of install.
pub fn plan(release: &Release, install: &Install) -> Action {
    let find = |want: &str, ext: &str| {
        release.assets.iter().find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.contains(want) && n.ends_with(ext)
        })
    };
    let asset = match install {
        Install::Git { root } => return Action::GitPull(root.clone()),
        Install::Installer => find("setup", ".exe"),
        Install::Portable { .. } => find("portable", ".zip"),
    };
    match asset {
        Some(a) => Action::Download(a.clone()),
        None => Action::OpenPage(release.page.clone()),
    }
}

/// What `action` will do, for the confirmation dialog.
pub fn explain(action: &Action, install: &Install) -> String {
    match action {
        Action::GitPull(root) => format!(
            "This copy was built from the git checkout in {}.\n\nUpdate runs \"git pull --ff-only\" there. Then close this program and rebuild it with \"cargo build --release\" in the software folder (Cargo fetches any new dependencies), and start it again.",
            root.display()
        ),
        Action::Download(a) => {
            let size = if a.size > 0 { format!(" ({:.1} MB)", a.size as f64 / 1e6) } else { String::new() };
            let then = match install {
                Install::Portable { dir } => format!(
                    "Then close this program and unzip it over {} (or into a new folder). Settings and calibration are kept: they live in your user folder.",
                    dir.display()
                ),
                _ => "Then close this program and run the installer: it updates this copy in place and keeps your settings and calibration.".into(),
            };
            format!("Update opens the download of {}{size} from GitHub in your web browser. Nothing is run automatically.\n\n{then}", a.name)
        }
        Action::OpenPage(_) => "Update opens the release page on GitHub in your web browser, where you can download the new version.".into(),
    }
}

/// Open a GitHub link in the default browser.
pub fn open_url(url: &str) -> Result<()> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    ensure!(url.starts_with(SAFE_URL), "not a GitHub link: {url}");
    let h = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    // ShellExecute returns a value above 32 on success
    ensure!(h.0 as usize > 32, "couldn't open the web browser (error {})", h.0 as usize);
    Ok(())
}

/// Run `git pull --ff-only` in `root` in the background; the result is git's output.
pub fn spawn_git_pull(root: PathBuf) -> Receiver<std::result::Result<String, String>> {
    let (tx, rx) = channel();
    let _ = std::thread::Builder::new().name("git pull".into()).spawn(move || {
        let r = git_pull(&root).map_err(|e| format!("{e:#}"));
        log(format!("git pull in {}: {r:?}", root.display()));
        let _ = tx.send(r);
    });
    rx
}

fn git_pull(root: &Path) -> Result<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["pull", "--ff-only"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("couldn't run git (is it installed and on PATH?)")?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)).trim().to_string();
    ensure!(out.status.success(), "{text}");
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap_or_else(|| panic!("{s} should parse"))
    }

    #[test]
    fn parses_versions() {
        assert_eq!(v("0.2.1"), Version { major: 0, minor: 2, patch: 1, pre: vec![] });
        assert_eq!(v("v0.2.1"), v("0.2.1"));
        assert_eq!(v("V10.20.30"), Version { major: 10, minor: 20, patch: 30, pre: vec![] });
        assert_eq!(v(" v1.2 "), v("1.2.0"));
        assert_eq!(v("1.0.0-rc.1").pre, vec![Ident::Alpha("rc".into()), Ident::Num(1)]);
        assert_eq!(v("1.0.0+build.5"), v("1.0.0"));
        assert_eq!(v("1.0.0-beta+exp.sha.5114f85").pre, vec![Ident::Alpha("beta".into())]);
        assert!(v("1.0.0-alpha").is_prerelease());
        for bad in ["", "v", "1", "1.2.3.4", "1.x.0", "a.b.c", "1.2.-3", "1..3", "1.2.3-", "1.2.3-a..b", "1.2.3-a_b", "latest", "vv1.2.3"] {
            assert!(Version::parse(bad).is_none(), "{bad:?} should not parse");
        }
    }

    #[test]
    fn orders_versions_like_semver() {
        // the precedence example from semver.org, plus number-not-text comparisons
        let chain = [
            "0.9.9", "0.10.0", "1.0.0-alpha", "1.0.0-alpha.1", "1.0.0-alpha.beta", "1.0.0-beta", "1.0.0-beta.2",
            "1.0.0-beta.11", "1.0.0-rc.1", "1.0.0", "1.0.1", "1.1.0", "1.10.0", "2.0.0",
        ];
        for w in chain.windows(2) {
            assert!(v(w[0]) < v(w[1]), "{} < {}", w[0], w[1]);
            assert!(v(w[1]) > v(w[0]), "{} > {}", w[1], w[0]);
        }
        assert_eq!(v("1.0.0+a").cmp(&v("v1.0.0+b")), Ordering::Equal);
    }

    #[test]
    fn newer_ignores_leading_v_and_bad_tags() {
        assert!(is_newer("v0.2.2", "0.2.1"));
        assert!(is_newer("v0.10.0", "0.9.0"));
        assert!(is_newer("1.0.0", "1.0.0-rc.2"));
        assert!(!is_newer("v0.2.1", "0.2.1"));
        assert!(!is_newer("v0.2.0", "0.2.1"));
        assert!(!is_newer("v0.3.0-rc.1", "0.3.0"));
        assert!(!is_newer("nightly", "0.2.1"));
        assert!(!is_newer("v9.9.9", "not a version"));
        assert!(Version::parse(CURRENT).is_some(), "Cargo.toml version must parse");
    }

    /// Trimmed from a real `releases/latest` answer.
    const SAMPLE: &str = r#"{
      "url": "https://api.github.com/repos/genbean/DIY-Head-Tracker-Stereo/releases/1",
      "html_url": "https://github.com/genbean/DIY-Head-Tracker-Stereo/releases/tag/v0.3.0",
      "tag_name": "v0.3.0",
      "name": "Stereo Head Tracker 0.3.0",
      "draft": false,
      "prerelease": false,
      "body": "Fixes and an update check.",
      "assets": [
        {"name": "StereoHeadTracker-0.3.0-portable.zip", "size": 24463019, "content_type": "application/zip",
         "browser_download_url": "https://github.com/genbean/DIY-Head-Tracker-Stereo/releases/download/v0.3.0/StereoHeadTracker-0.3.0-portable.zip"},
        {"name": "StereoHeadTracker-Setup-0.3.0.exe", "size": 20798824, "content_type": "application/x-msdownload",
         "browser_download_url": "https://github.com/genbean/DIY-Head-Tracker-Stereo/releases/download/v0.3.0/StereoHeadTracker-Setup-0.3.0.exe"},
        {"name": "evil.exe", "size": 1, "browser_download_url": "https://example.com/evil.exe"}
      ]
    }"#;

    #[test]
    fn parses_a_release() {
        let r = parse_release(SAMPLE).unwrap();
        assert_eq!(r.tag, "v0.3.0");
        assert_eq!(r.version, v("0.3.0"));
        assert_eq!(r.name, "Stereo Head Tracker 0.3.0");
        assert_eq!(r.page, "https://github.com/genbean/DIY-Head-Tracker-Stereo/releases/tag/v0.3.0");
        assert_eq!(r.notes, "Fixes and an update check.");
        // links outside GitHub are dropped
        assert_eq!(r.assets.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["StereoHeadTracker-0.3.0-portable.zip", "StereoHeadTracker-Setup-0.3.0.exe"]);
        assert_eq!(r.assets[1].size, 20798824);
    }

    #[test]
    fn rejects_bad_releases() {
        assert!(parse_release("not json").is_err());
        assert!(parse_release(r#"{"message": "Not Found"}"#).is_err());
        assert!(parse_release(r#"{"tag_name": "nightly", "html_url": "https://github.com/x"}"#).is_err());
        assert!(parse_release(r#"{"tag_name": "v1.0.0", "html_url": "https://github.com/x", "draft": true}"#).is_err());
        // minimal answer: no name, notes or assets; a foreign page link falls back to ours
        let r = parse_release(r#"{"tag_name": "v1.0.0", "html_url": "https://evil.example/x"}"#).unwrap();
        assert_eq!(r.name, "v1.0.0");
        assert_eq!(r.page, RELEASES_PAGE);
        assert!(r.assets.is_empty());
    }

    fn answer(status: u32, body: &str) -> impl FnOnce() -> Result<net::Response> + '_ {
        move || Ok(net::Response { status, body: body.as_bytes().to_vec() })
    }

    #[test]
    fn interprets_github_answers() {
        match check_with(answer(200, SAMPLE), "0.2.1") {
            Outcome::Available(r) => assert_eq!(r.tag, "v0.3.0"),
            o => panic!("expected an update, got {o:?}"),
        }
        assert_eq!(check_with(answer(200, SAMPLE), "0.3.0"), Outcome::UpToDate { latest: "v0.3.0".into() });
        assert_eq!(check_with(answer(200, SAMPLE), "0.4.0-rc.1"), Outcome::UpToDate { latest: "v0.3.0".into() });
        assert_eq!(check_with(answer(404, r#"{"message": "Not Found"}"#), "0.2.1"), Outcome::NoReleases);
        assert!(matches!(check_with(answer(403, "{}"), "0.2.1"), Outcome::Failed(e) if e.contains("limit")));
        assert!(matches!(check_with(answer(429, ""), "0.2.1"), Outcome::Failed(e) if e.contains("limit")));
        assert!(matches!(check_with(answer(500, ""), "0.2.1"), Outcome::Failed(e) if e.contains("500")));
        assert!(matches!(check_with(answer(200, "<html>"), "0.2.1"), Outcome::Failed(_)));
        // offline
        assert!(matches!(check_with(|| bail!("sending the request (no internet?)"), "0.2.1"), Outcome::Failed(e) if e.contains("internet")));
    }

    #[test]
    fn plans_by_install_kind() {
        let r = parse_release(SAMPLE).unwrap();
        let root = PathBuf::from(r"C:\src\DIY-Head-Tracker-Stereo");
        assert_eq!(plan(&r, &Install::Git { root: root.clone() }), Action::GitPull(root));
        assert!(matches!(plan(&r, &Install::Installer), Action::Download(a) if a.name == "StereoHeadTracker-Setup-0.3.0.exe"));
        let portable = Install::Portable { dir: PathBuf::from(r"D:\Tracker") };
        assert!(matches!(plan(&r, &portable), Action::Download(a) if a.name.ends_with("portable.zip")));
        let bare = Release { assets: vec![], ..r.clone() };
        assert_eq!(plan(&bare, &Install::Installer), Action::OpenPage(r.page.clone()));
        for a in [plan(&r, &Install::Installer), plan(&r, &portable), plan(&bare, &portable)] {
            assert!(!explain(&a, &portable).is_empty());
        }
    }

    #[test]
    fn detects_install_kind() {
        let base = std::env::temp_dir().join(format!("sht-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        // git checkout: exe in software\target\release below a folder with .git
        let repo = base.join("repo");
        let exe_dir = repo.join("software").join("target").join("release");
        std::fs::create_dir_all(&exe_dir).unwrap();
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        assert_eq!(Install::detect(&exe_dir), Install::Git { root: repo.clone() });
        // installed: uninstaller next to the exe
        let inst = base.join("installed");
        std::fs::create_dir_all(&inst).unwrap();
        std::fs::write(inst.join("unins000.exe"), b"").unwrap();
        assert_eq!(Install::detect(&inst), Install::Installer);
        // anything else: portable
        let port = base.join("portable");
        std::fs::create_dir_all(&port).unwrap();
        std::fs::write(port.join("StereoHeadTracker.exe"), b"").unwrap();
        assert_eq!(Install::detect(&port), Install::Portable { dir: port.clone() });
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Asks the real GitHub API (needs internet): `cargo test --lib live_update_check -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_update_check() {
        let o = check_with(fetch_latest, "0.0.1");
        println!("{o:?}");
        assert!(matches!(o, Outcome::Available(_) | Outcome::NoReleases), "{o:?}");
    }

    #[test]
    fn opens_only_github_links() {
        assert!(open_url("https://example.com/x").is_err());
        assert!(open_url("file:///C:/Windows/notepad.exe").is_err());
    }
}
