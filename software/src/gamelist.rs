//! Keeps the TrackIR game list current from opentrack's "facetracknoir supported games.csv".
//!
//! The program ships with a short built-in list. A check fetches opentrack's list from GitHub
//! (in the background, at most once a day unless asked) and compares it with the list in use.
//! If it has games we don't know, or different keys, the GUI offers to update. An accepted list
//! is saved in the data folder and loaded at every start, laid over the built-in list.

use crate::game::{builtin_games, game_table, parse_game_csv, set_game_table, GameTable};
use crate::settings::{app_data_dir, log};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const HOST: &str = "raw.githubusercontent.com";
pub const PATH: &str = "/opentrack/opentrack/master/settings/facetracknoir%20supported%20games.csv";
/// Where people can read the list in a browser.
pub const PAGE: &str = "https://github.com/opentrack/opentrack/blob/master/settings/facetracknoir%20supported%20games.csv";
const MAX_BYTES: usize = 4 << 20;
/// A real list has hundreds of games; fewer means we got something else (an error page...).
const MIN_GAMES: usize = 100;
const CHECK_EVERY: Duration = Duration::from_secs(24 * 3600);

fn saved_path() -> PathBuf {
    app_data_dir().join("opentrack games.csv")
}

fn state_path() -> PathBuf {
    app_data_dir().join("game list.json")
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// Unix seconds of the last check (successful or not).
    last_check: u64,
    /// Fingerprint of a list the user chose to skip.
    skipped: Option<String>,
    /// Unix seconds when the saved list was accepted.
    updated: Option<u64>,
}

impl State {
    fn load() -> State {
        std::fs::read_to_string(state_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    fn save(&self) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(state_path(), s);
        }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// FNV-1a, to recognise a list the user already skipped.
fn fingerprint(b: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for &x in b {
        h = (h ^ x as u64).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Built-in games with `extra` laid over them.
fn merged(extra: &GameTable) -> GameTable {
    let mut t = builtin_games();
    t.extend(extra.iter().map(|(k, v)| (*k, v.clone())));
    t
}

/// Load a previously accepted list. Call once at start, before game output starts.
pub fn load_saved() {
    let Ok(text) = std::fs::read_to_string(saved_path()) else { return };
    let t = parse_game_csv(&text);
    if t.len() >= MIN_GAMES {
        let t = merged(&t);
        log(format!("game list: {} games (saved opentrack list)", t.len()));
        set_game_table(t);
    } else {
        log("game list: saved opentrack list unreadable, using the built-in games".to_string());
    }
}

/// What the GUI shows about the list in use.
pub struct Summary {
    pub games: usize,
    pub encrypted: usize,
    /// None = built-in list only.
    pub updated: Option<String>,
}

pub fn summary() -> Summary {
    let t = game_table();
    let updated = if saved_path().exists() { State::load().updated.map(date) } else { None };
    Summary { games: t.len(), encrypted: t.values().filter(|g| g.encrypted()).count(), updated }
}

/// Unix seconds to "YYYY-MM-DD" (UTC).
fn date(secs: u64) -> String {
    // days to civil date (Howard Hinnant's algorithm)
    let z = (secs / 86400) as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

/// Whether an automatic check is due (at most once a day).
pub fn check_due() -> bool {
    now().saturating_sub(State::load().last_check) >= CHECK_EVERY.as_secs()
}

/// A newer list than the one in use.
pub struct Available {
    text: String,
    pub fingerprint: String,
    /// Games opentrack lists that we don't know (names).
    pub new_games: Vec<String>,
    /// Known games whose key changed.
    pub changed: usize,
    /// Size of the list once applied.
    pub total: usize,
}

pub enum Outcome {
    UpToDate { games: usize },
    Available(Available),
    /// A newer list exists but the user skipped this one (automatic checks only).
    Skipped,
    Failed(String),
}

/// Fetch opentrack's list in the background. `manual` = the user pressed "Check now".
pub fn spawn_check(manual: bool) -> Receiver<Outcome> {
    let (tx, rx) = channel();
    let _ = std::thread::Builder::new().name("game list".into()).spawn(move || {
        let r = check(manual).unwrap_or_else(|e| {
            log(format!("game list check failed: {e:#}"));
            Outcome::Failed(format!("{e:#}"))
        });
        let _ = tx.send(r);
    });
    rx
}

fn check(manual: bool) -> Result<Outcome> {
    let mut st = State::load();
    st.last_check = now();
    st.save();
    let bytes = fetch()?;
    let text = String::from_utf8(bytes).context("list is not UTF-8 text")?;
    let theirs = parse_game_csv(&text);
    ensure!(theirs.len() >= MIN_GAMES, "downloaded list has only {} games; not using it", theirs.len());
    let fp = fingerprint(text.as_bytes());
    let ours = game_table();
    let new_games: Vec<String> = theirs.iter().filter(|(id, _)| !ours.contains_key(id)).map(|(_, g)| g.name.clone()).collect();
    let changed = theirs.iter().filter(|(id, g)| ours.get(id).is_some_and(|o| o.key != g.key)).count();
    log(format!("game list check: opentrack lists {} games; {} new, {} with changed keys", theirs.len(), new_games.len(), changed));
    if new_games.is_empty() && changed == 0 {
        return Ok(Outcome::UpToDate { games: ours.len() });
    }
    if !manual && st.skipped.as_deref() == Some(fp.as_str()) {
        return Ok(Outcome::Skipped);
    }
    let total = merged(&theirs).len();
    Ok(Outcome::Available(Available { text, fingerprint: fp, new_games, changed, total }))
}

/// Save and start using a list.
pub fn apply(a: &Available) -> Result<()> {
    let path = saved_path();
    let tmp = path.with_extension("csv.tmp");
    std::fs::write(&tmp, &a.text).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, &path).with_context(|| format!("writing {}", path.display()))?;
    let t = merged(&parse_game_csv(&a.text));
    log(format!("game list updated: {} games", t.len()));
    set_game_table(t);
    let mut st = State::load();
    st.skipped = None;
    st.updated = Some(now());
    st.save();
    Ok(())
}

/// Don't offer this list again (until opentrack changes it).
pub fn skip(a: &Available) {
    let mut st = State::load();
    st.skipped = Some(a.fingerprint.clone());
    st.save();
}

/// HTTPS GET through WinHTTP (Windows' own TLS and proxy settings), size-capped.
fn fetch() -> Result<Vec<u8>> {
    use core::ffi::c_void;
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Networking::WinHttp::*;

    struct H(*mut c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }
    let check = |h: *mut c_void, what: &str| -> Result<H> {
        if h.is_null() {
            bail!("{what}: {}", std::io::Error::last_os_error());
        }
        Ok(H(h))
    };
    unsafe {
        let agent = HSTRING::from(format!("StereoHeadTracker/{}", env!("CARGO_PKG_VERSION")));
        let s = check(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0), "WinHttpOpen")?;
        WinHttpSetTimeouts(s.0, 10_000, 10_000, 10_000, 20_000)?;
        let c = check(WinHttpConnect(s.0, &HSTRING::from(HOST), INTERNET_DEFAULT_HTTPS_PORT, 0), "connecting to GitHub")?;
        let flags = WINHTTP_OPEN_REQUEST_FLAGS(WINHTTP_FLAG_SECURE.0 | WINHTTP_FLAG_REFRESH.0);
        let r = check(
            WinHttpOpenRequest(c.0, w!("GET"), &HSTRING::from(PATH), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags),
            "opening the request",
        )?;
        WinHttpSendRequest(r.0, None, None, 0, 0, 0).context("sending the request (no internet?)")?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).context("waiting for GitHub")?;
        let mut status: u32 = 0;
        let mut len = 4u32;
        WinHttpQueryHeaders(
            r.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut len,
            std::ptr::null_mut(),
        )?;
        ensure!(status == 200, "GitHub answered HTTP {status}");
        let mut body = Vec::new();
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(r.0, &mut avail)?;
            if avail == 0 {
                break;
            }
            ensure!(body.len() + avail as usize <= MAX_BYTES, "list is larger than {} MB; not using it", MAX_BYTES >> 20);
            let start = body.len();
            body.resize(start + avail as usize, 0);
            let mut got = 0u32;
            WinHttpReadData(r.0, body[start..].as_mut_ptr().cast(), avail, &mut got)?;
            body.truncate(start + got as usize);
        }
        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(951_782_400), "2000-02-29");
        assert_eq!(date(1_796_774_400), "2026-12-09");
    }
}
