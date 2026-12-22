/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Family safety: optional "hide adult content" for grown-ups, and a child lock
//! that only a parent's PIN can change. Off unless the person turns it on.

use std::collections::HashSet;
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[default]
    Off,
    /// Hide adult sites and force safe search. No PIN.
    AdultFilter,
    /// Adult filter + parent PIN + optional social media block; Edge/VLC/other browsers locked.
    ChildLock,
}

#[derive(Default)]
struct State {
    mode: Mode,
    block_social: bool,
    allowed: Vec<String>,
    adult: HashSet<String>,
    /// The parent typed the PIN: everything is open until locked again.
    parent_open: bool,
}

fn state() -> &'static RwLock<State> {
    static S: OnceLock<RwLock<State>> = OnceLock::new();
    S.get_or_init(Default::default)
}

/// Most-known adult sites, used even before the big list has downloaded.
const ADULT_BUILTIN: &[&str] = &[
    "pornhub.com", "xvideos.com", "xnxx.com", "xhamster.com", "redtube.com", "youporn.com",
    "onlyfans.com", "chaturbate.com", "brazzers.com", "spankbang.com", "eporner.com", "tube8.com",
    "beeg.com", "stripchat.com", "bongacams.com", "livejasmin.com", "cam4.com", "porn.com",
    "rule34.xxx", "e-hentai.org", "nhentai.net", "hentaihaven.xxx", "fapello.com", "motherless.com",
];
/// Words that only appear in adult site names (not "sex": Essex, Sussex…).
const ADULT_WORDS: &[&str] = &["porn", "xxx", "hentai", "nsfw", "xvideo", "xhamster", "camgirl", "milf"];

const SOCIAL: &[&str] = &[
    "tiktok.com", "instagram.com", "snapchat.com", "facebook.com", "fb.com", "messenger.com",
    "x.com", "twitter.com", "threads.net", "reddit.com", "discord.com", "discord.gg", "tumblr.com",
    "pinterest.com", "omegle.com", "kick.com", "twitch.tv", "telegram.org", "web.whatsapp.com",
    "bsky.app", "likee.video", "bereal.com",
];

const LIST_URL: &str = "https://raw.githubusercontent.com/StevenBlack/hosts/master/alternates/porn-only/hosts";

fn list_path() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|d| d.join("Luzzu").join("adult-sites.txt"))
}

/// Bring the rules in line with the settings (call at start and after changes).
pub fn sync(settings: &crate::desktop::luzzu::Settings) {
    let mut s = state().write().unwrap();
    let was_off = s.mode == Mode::Off;
    s.mode = settings.family_mode;
    s.block_social = settings.family_block_social;
    s.allowed = settings.family_allowed.clone();
    if s.mode == Mode::Off {
        s.parent_open = false;
    }
    if s.mode != Mode::Off && (was_off || s.adult.is_empty()) {
        drop(s);
        load_list();
    }
}

/// Read the big adult-site list from disk, and fetch a fresh copy weekly in the background.
fn load_list() {
    let Some(path) = list_path() else { return };
    if let Ok(text) = std::fs::read_to_string(&path) {
        let set: HashSet<String> = text.lines().filter(|l| !l.is_empty()).map(str::to_owned).collect();
        state().write().unwrap().adult = set;
    }
    let old = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .map(|t| SystemTime::now().duration_since(t).unwrap_or_default() > Duration::from_secs(7 * 86400))
        .unwrap_or(true);
    if !old {
        return;
    }
    std::thread::spawn(move || {
        let mut cmd = std::process::Command::new("curl.exe");
        cmd.args(["-s", "-L", "-m", "120", LIST_URL]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let Ok(out) = cmd.output() else { return };
        let text = String::from_utf8_lossy(&out.stdout);
        let set: HashSet<String> = text
            .lines()
            .filter_map(|l| l.strip_prefix("0.0.0.0 "))
            .map(|h| h.trim().trim_start_matches("www.").to_ascii_lowercase())
            .filter(|h| h.contains('.') && h != "0.0.0.0")
            .collect();
        if set.len() < 1000 {
            return; // a bad download: keep what we have
        }
        let mut lines: Vec<&String> = set.iter().collect();
        lines.sort();
        let joined = lines.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n");
        let _ = std::fs::write(&path, joined);
        state().write().unwrap().adult = set;
    });
}

pub fn mode() -> Mode {
    state().read().unwrap().mode
}

/// Child lock is on and the parent has not opened it with the PIN.
pub fn locked() -> bool {
    let s = state().read().unwrap();
    s.mode == Mode::ChildLock && !s.parent_open
}

pub fn parent_open() -> bool {
    state().read().unwrap().parent_open
}

pub fn set_parent_open(open: bool) {
    state().write().unwrap().parent_open = open;
}

pub fn adult_count() -> usize {
    state().read().unwrap().adult.len()
}

pub enum Verdict {
    Allow,
    Block(&'static str),
    Redirect(String),
}

fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url).ok()?.host_str().map(|h| h.trim_start_matches("www.").to_ascii_lowercase())
}

/// The host and each parent domain: a.b.example.com → [a.b.example.com, b.example.com, example.com].
fn with_parents(host: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(host);
    std::iter::from_fn(move || {
        let h = rest?;
        rest = h.split_once('.').map(|(_, r)| r).filter(|r| r.contains('.'));
        Some(h)
    })
}

/// What to do with a page or file at this address.
pub fn verdict(url: &str) -> Verdict {
    // Known virus and scam sites are stopped for everyone, family safety on or off.
    if crate::desktop::safety::is_dangerous(url) {
        return Verdict::Block("danger");
    }
    let s = state().read().unwrap();
    if s.mode == Mode::Off || s.parent_open {
        return Verdict::Allow;
    }
    let Some(host) = host_of(url) else { return Verdict::Allow };
    if with_parents(&host).any(|h| s.allowed.iter().any(|a| a == h)) {
        return Verdict::Allow;
    }
    let adult = with_parents(&host)
        .any(|h| s.adult.contains(h) || ADULT_BUILTIN.contains(&h)) ||
        ADULT_WORDS.iter().any(|w| host.contains(w));
    if adult {
        return Verdict::Block("adult");
    }
    if s.mode == Mode::ChildLock && s.block_social && with_parents(&host).any(|h| SOCIAL.contains(&h)) {
        return Verdict::Block("social");
    }
    safe_search(url).map(Verdict::Redirect).unwrap_or(Verdict::Allow)
}

/// Add the "safe search" switch to search pages that don't have it.
fn safe_search(url: &str) -> Option<String> {
    let mut u = url::Url::parse(url).ok()?;
    let host = u.host_str()?.to_ascii_lowercase();
    let path = u.path().to_owned();
    let (key, value) = if host.contains("google.") && path.starts_with("/search") {
        ("safe", "active")
    } else if host.ends_with("bing.com") && (path.starts_with("/search") || path.starts_with("/images")) {
        ("adlt", "strict")
    } else if host.ends_with("duckduckgo.com") && u.query_pairs().any(|(k, _)| k == "q") {
        ("kp", "1")
    } else if host.ends_with("search.yahoo.com") {
        ("vm", "r")
    } else {
        return None;
    };
    if u.query_pairs().any(|(k, v)| k == key && v == value) {
        return None;
    }
    let pairs: Vec<(String, String)> =
        u.query_pairs().filter(|(k, _)| k != key).map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    {
        let mut q = u.query_pairs_mut();
        q.clear();
        for (k, v) in &pairs {
            q.append_pair(k, v);
        }
        q.append_pair(key, value);
    }
    Some(u.to_string())
}

/// The page shown instead of a blocked one.
pub fn blocked_page(url: &str, why: &str) -> String {
    let host = host_of(url).unwrap_or_default();
    if why == "danger" {
        return format!(
            r#"<!DOCTYPE html><html data-luzzu><head><meta charset="utf-8"><title>Dangerous website</title>
<style>body{{margin:0;height:100vh;display:flex;align-items:center;justify-content:center;background:#3a0d0d;
color:#fff;font:18px/1.5 system-ui,sans-serif;text-align:center}}.c{{max-width:560px;padding:40px}}
.i{{font-size:64px}}h1{{font-size:30px;margin:10px 0}}.h{{color:#f3c4c4;font-size:15px;margin-top:18px}}
button{{margin-top:22px;padding:12px 28px;border:0;border-radius:999px;background:#fff;color:#3a0d0d;font:600 17px system-ui;cursor:pointer}}</style></head>
<body><div class="c"><div class="i">⚠️</div><h1>Dangerous website — Luzzu stopped it</h1>
<p>This website is on public lists of sites that spread viruses or steal passwords and money.</p>
<p class="h">{host}</p><button onclick="history.length>1?history.back():location.replace('servo:newtab')">Take me back to safety</button>
<p class="h">Lists from URLhaus and Phishing Army, checked on this PC.</p></div></body></html>"#
        );
    }
    let (title, text) = match why {
        "social" => ("Social media is off", "Social media is switched off on this computer."),
        _ => ("This page is blocked", "This website is not suitable, so Luzzu has blocked it."),
    };
    let ask = if mode() == Mode::ChildLock {
        "If you think this is a mistake, ask your parent. They can allow it in Luzzu Settings with their PIN."
    } else {
        "You can change this in Luzzu Settings → Family and safety."
    };
    format!(
        r#"<!DOCTYPE html><html data-luzzu><head><meta charset="utf-8"><title>{title}</title>
<style>body{{margin:0;height:100vh;display:flex;align-items:center;justify-content:center;background:#10131c;
color:#e8ecf4;font:18px/1.5 system-ui,sans-serif;text-align:center}}.c{{max-width:520px;padding:40px}}
.i{{font-size:64px}}h1{{font-size:28px;margin:10px 0}}.h{{color:#8fa0b8;font-size:15px;margin-top:18px}}</style></head>
<body><div class="c"><div class="i">🛡️</div><h1>{title}</h1><p>{text}</p><p class="h">{host}</p><p class="h">{ask}</p></div></body></html>"#
    )
}

// ---------------------------------------------------------------- PIN

/// "salt$sha256(salt+pin)" so the PIN itself is never stored.
pub fn hash_pin(pin: &str) -> String {
    let salt = format!(
        "{:x}",
        SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos()
    );
    format!("{salt}${}", digest(&salt, pin))
}

fn digest(salt: &str, pin: &str) -> String {
    let mut h = Sha256::new();
    h.update(salt.as_bytes());
    h.update(pin.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

pub fn check_pin(stored: &str, pin: &str) -> bool {
    match stored.split_once('$') {
        Some((salt, hash)) => digest(salt, pin) == hash,
        None => false,
    }
}

/// Wrong guesses: after 5, wait a minute.
pub struct PinGuard {
    wrong: u32,
    wait_until: Option<std::time::Instant>,
}

impl Default for PinGuard {
    fn default() -> Self {
        Self { wrong: 0, wait_until: None }
    }
}

impl PinGuard {
    pub fn waiting(&self) -> Option<u64> {
        self.wait_until
            .and_then(|t| t.checked_duration_since(std::time::Instant::now()))
            .map(|d| d.as_secs() + 1)
    }

    pub fn try_pin(&mut self, stored: &str, pin: &str) -> bool {
        if self.waiting().is_some() {
            return false;
        }
        if check_pin(stored, pin) {
            self.wrong = 0;
            return true;
        }
        self.wrong += 1;
        if self.wrong >= 5 {
            self.wrong = 0;
            self.wait_until = Some(std::time::Instant::now() + Duration::from_secs(60));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parents_and_pin() {
        assert_eq!(with_parents("a.b.example.com").collect::<Vec<_>>(), ["a.b.example.com", "b.example.com", "example.com"]);
        let h = hash_pin("1234");
        assert!(check_pin(&h, "1234"));
        assert!(!check_pin(&h, "1235"));
        assert!(safe_search("https://www.google.com/search?q=cats").unwrap().contains("safe=active"));
        assert!(safe_search("https://www.google.com/search?q=cats&safe=active").is_none());
    }
}
