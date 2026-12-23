/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Hand-off to other programs the person has installed (Brave, Firefox, Chrome,
//! Opera, VLC...). They open in their own window; Luzzu only passes the link.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub struct External {
    pub id: &'static str,
    pub name: &'static str,
    pub media_player: bool,
    #[cfg_attr(not(windows), allow(dead_code))]
    exe: &'static str,
    /// Command names on Linux.
    #[cfg_attr(windows, allow(dead_code))]
    linux: &'static [&'static str],
    #[cfg_attr(not(windows), allow(dead_code))]
    paths: &'static [&'static str],
}

const KNOWN: &[External] = &[
    External {
        id: "brave",
        name: "Brave",
        media_player: false,
        exe: "brave.exe",
        linux: &["brave", "brave-browser"],
        paths: &[
            "%ProgramFiles%\\BraveSoftware\\Brave-Browser\\Application\\brave.exe",
            "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\Application\\brave.exe",
        ],
    },
    External {
        id: "firefox",
        name: "Firefox",
        media_player: false,
        exe: "firefox.exe",
        linux: &["firefox"],
        paths: &["%ProgramFiles%\\Mozilla Firefox\\firefox.exe"],
    },
    External {
        id: "chrome",
        name: "Chrome",
        media_player: false,
        exe: "chrome.exe",
        linux: &["google-chrome-stable", "google-chrome"],
        paths: &[
            "%ProgramFiles%\\Google\\Chrome\\Application\\chrome.exe",
            "%LOCALAPPDATA%\\Google\\Chrome\\Application\\chrome.exe",
        ],
    },
    External {
        id: "opera",
        name: "Opera",
        media_player: false,
        exe: "opera.exe",
        linux: &["opera"],
        paths: &["%LOCALAPPDATA%\\Programs\\Opera\\opera.exe"],
    },
    #[cfg(not(windows))]
    External {
        id: "chromium",
        name: "Chromium",
        media_player: false,
        exe: "",
        linux: &["chromium", "chromium-browser"],
        paths: &[],
    },
    #[cfg(not(windows))]
    External {
        id: "edge",
        name: "Edge",
        media_player: false,
        exe: "",
        linux: &["microsoft-edge-stable", "microsoft-edge"],
        paths: &[],
    },
    External {
        id: "vlc",
        name: "VLC",
        media_player: true,
        exe: "vlc.exe",
        linux: &["vlc"],
        paths: &[
            "%ProgramFiles%\\VideoLAN\\VLC\\vlc.exe",
            "%ProgramFiles(x86)%\\VideoLAN\\VLC\\vlc.exe",
        ],
    },
];

#[cfg(windows)]
fn expand(p: &str) -> PathBuf {
    let mut out = p.to_owned();
    for var in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
        let key = format!("%{var}%");
        if out.contains(&key) {
            out = out.replace(&key, &std::env::var(var).unwrap_or_default());
        }
    }
    PathBuf::from(out)
}

/// The program `name` in the folders of PATH.
#[cfg(not(windows))]
pub(crate) fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.is_file())
}

/// Windows' own list of installed programs ("App Paths").
#[cfg(windows)]
pub(crate) fn app_path(exe: &str) -> Option<PathBuf> {
    for root in ["HKLM", "HKCU"] {
        let key = format!("{root}\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{exe}");
        let mut cmd = std::process::Command::new("reg");
        cmd.args(["query", &key, "/ve"]);
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no console window
        let Ok(out) = cmd.output() else { continue };
        let text = String::from_utf8_lossy(&out.stdout);
        if let Some(line) = text.lines().find(|l| l.contains("REG_SZ")) {
            let path = line.split("REG_SZ").nth(1).unwrap_or("").trim().trim_matches('"');
            let path = PathBuf::from(path);
            if path.exists() {
                return Some(path);
            }
        }
    }
    None
}

/// Programs found on this PC (looked up once).
pub fn installed() -> &'static [(&'static External, PathBuf)] {
    static FOUND: OnceLock<Vec<(&'static External, PathBuf)>> = OnceLock::new();
    FOUND.get_or_init(|| {
        KNOWN
            .iter()
            .filter_map(|e| {
                #[cfg(windows)]
                let found = e.paths.iter().map(|p| expand(p)).find(|p| p.exists()).or_else(|| app_path(e.exe));
                #[cfg(not(windows))]
                let found = e.linux.iter().find_map(|n| on_path(n));
                found.map(|p| (e, p))
            })
            .collect()
    })
}

pub fn name_of(id: &str) -> &'static str {
    KNOWN.iter().find(|e| e.id == id).map(|e| e.name).unwrap_or("app")
}

/// Open the link in the chosen program. Returns false if it isn't installed.
pub fn open(id: &str, url: &str) -> bool {
    let Some((_, path)) = installed().iter().find(|(e, _)| e.id == id) else {
        return false;
    };
    let Ok(mut child) = std::process::Command::new(path).arg(url).spawn() else { return false };
    // Linux keeps a closed program in its list until somebody asks how it ended.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    true
}

// ---------------------------------------------------------------- stream finder

/// What kind of stream it is; the better one wins when a page has several.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
enum Kind {
    /// A radio or a song.
    Sound,
    Video,
    /// A live TV playlist.
    Playlist,
}

struct Found {
    url: String,
    kind: Kind,
    since: Instant,
}

fn streams() -> &'static Mutex<HashMap<String, Found>> {
    static S: OnceLock<Mutex<HashMap<String, Found>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

/// `destination` is what the page wants the file for: "Audio", "Video", "None"...
fn stream_kind(url: &str, destination: &str) -> Option<Kind> {
    let path = url.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
    let is = |exts: &[&str]| exts.iter().any(|e| path.ends_with(e));
    if is(&[".m3u8", ".mpd"]) {
        Some(Kind::Playlist)
    } else if is(&[".mp3", ".aac", ".m4a", ".ogg", ".opus", ".pls", ".m3u"]) || destination == "Audio" {
        Some(Kind::Sound)
    } else if is(&[".mp4", ".webm"]) || destination == "Video" {
        Some(Kind::Video)
    } else {
        None
    }
}

/// Called for every file a page loads: remember audio/video streams so
/// "Open in VLC" can get the real stream, not just the web page.
pub fn note_request(page: &str, url: &str, destination: &str) {
    let Some(kind) = stream_kind(url, destination) else { return };
    let mut map = streams().lock().unwrap_or_else(|e| e.into_inner());
    // A TV page can also have a radio player on it. Keep the best kind, and
    // the first playlist found (it beats its little pieces).
    let old = map.get(page);
    if old.is_none_or(|o| kind > o.kind || (kind == o.kind && kind != Kind::Playlist)) {
        let since = old.map_or_else(Instant::now, |o| o.since);
        map.insert(page.to_owned(), Found { url: url.to_owned(), kind, since });
    }
}

/// The best stream found on a page so far.
pub fn stream_for(page: &str) -> Option<String> {
    streams().lock().ok()?.get(page).map(|f| f.url.clone())
}

/// The stream to start by itself: only sound waits a little, in case a picture follows.
pub fn stream_ready(page: &str) -> Option<String> {
    let map = streams().lock().ok()?;
    let f = map.get(page)?;
    (f.kind == Kind::Playlist || f.since.elapsed() > Duration::from_secs(6)).then(|| f.url.clone())
}

/// Forget the stream found on a page (to catch a fresh one on reload).
pub fn forget(page: &str) {
    if let Ok(mut m) = streams().lock() {
        m.remove(page);
    }
}

fn reachable(host: &str) -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    let Ok(addrs) = (host, 443).to_socket_addrs() else { return false };
    addrs
        .take(2)
        .any(|a| TcpStream::connect_timeout(&a, std::time::Duration::from_millis(1500)).is_ok())
}

/// Many TV sites spread viewers over numbered servers (dist1, dist2...). If the
/// one we were given doesn't answer, use a sister server that does. Blocking:
/// call it from a helper thread.
pub fn pick_reachable(stream: &str) -> String {
    let Ok(mut url) = url::Url::parse(stream) else { return stream.to_owned() };
    let Some(host) = url.host_str().map(str::to_owned) else { return stream.to_owned() };
    if reachable(&host) {
        return stream.to_owned();
    }
    let first = host.split('.').next().unwrap_or("");
    let digits = first.trim_start_matches(|c: char| !c.is_ascii_digit());
    let stem = &first[..first.len() - digits.len()];
    if digits.is_empty() || stem.is_empty() {
        return stream.to_owned();
    }
    let rest = &host[first.len()..];
    for n in 1..=16 {
        let candidate = format!("{stem}{n}{rest}");
        if candidate != host && reachable(&candidate) && url.set_host(Some(&candidate)).is_ok() {
            return url.to_string();
        }
    }
    stream.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tv_beats_the_radio_on_the_same_page() {
        let page = "https://tv.example/live";
        note_request(page, "https://radio.example:8203/stream", "Audio");
        assert_eq!(stream_for(page).as_deref(), Some("https://radio.example:8203/stream"));
        assert_eq!(stream_ready(page), None, "waits for a picture first");
        note_request(page, "https://tv.example/a/playlist.m3u8?x=1", "None");
        note_request(page, "https://tv.example/a/chunklist.m3u8", "None");
        note_request(page, "https://radio.example:8203/stream", "Audio");
        note_request(page, "https://tv.example/logo.png", "Image");
        assert_eq!(stream_ready(page).as_deref(), Some("https://tv.example/a/playlist.m3u8?x=1"));
    }
}
