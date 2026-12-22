/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Dangerous-website warning. Free public lists of virus and scam sites are downloaded
//! once a day and checked on this PC (nobody is told which sites you visit).

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

const LISTS: &[(&str, &str)] = &[
    ("virus", "https://malware-filter.gitlab.io/malware-filter/urlhaus-filter-hosts.txt"),
    ("scam", "https://malware-filter.gitlab.io/malware-filter/phishing-filter-hosts.txt"),
    ("scam2", "https://phishing.army/download/phishing_army_blocklist.txt"),
];

const SHARED: &[&str] = &[
    "google.com", "docs.google.com", "drive.google.com", "sites.google.com", "forms.gle", "goo.gl",
    "storage.googleapis.com", "firebasestorage.googleapis.com", "googleusercontent.com",
    "microsoft.com", "live.com", "onedrive.live.com", "1drv.ms", "sharepoint.com", "office.com", "forms.office.com",
    "github.com", "raw.githubusercontent.com", "gitlab.com", "dropbox.com", "dl.dropboxusercontent.com",
    "facebook.com", "instagram.com", "linkedin.com", "t.co", "x.com", "twitter.com", "youtube.com",
    "amazon.com", "amazonaws.com", "s3.amazonaws.com", "apple.com", "icloud.com", "wikipedia.org",
    "bit.ly", "tinyurl.com", "canva.com", "notion.so", "wix.com", "weebly.com", "webflow.io",
];

/// Short codes of bad sites (a code per site keeps memory small: about 8 bytes each).
fn bad() -> &'static RwLock<HashSet<u64>> {
    static BAD: OnceLock<RwLock<HashSet<u64>>> = OnceLock::new();
    BAD.get_or_init(|| RwLock::new(HashSet::new()))
}

fn code(host: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    host.hash(&mut h);
    h.finish()
}

fn dir() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|d| d.join("Luzzu").join("safety"))
}

/// Start once: load saved lists now, refresh them from the internet once a day.
pub fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    if STARTED.set(()).is_err() {
        return;
    }
    std::thread::spawn(|| loop {
        load_saved();
        refresh_if_old();
        load_saved();
        #[cfg(windows)]
        update_extensions();
        std::thread::sleep(Duration::from_secs(6 * 3600));
    });
}

fn load_saved() {
    let Some(dir) = dir() else { return };
    let mut set = HashSet::new();
    for (name, _) in LISTS {
        let Ok(text) = std::fs::read_to_string(dir.join(format!("{name}.txt"))) else { continue };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
                continue;
            }
            // "0.0.0.0 host" or just "host"
            let host = line.split_whitespace().last().unwrap_or("").trim_start_matches("www.").to_ascii_lowercase();
            if host.contains('.') && host != "0.0.0.0" && host != "localhost" {
                set.insert(code(&host));
            }
        }
    }
    if !set.is_empty() {
        log::info!("Luzzu safety: {} dangerous sites known", set.len());
        *bad().write().unwrap() = set;
    }
}

fn refresh_if_old() {
    let Some(dir) = dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    for (name, url) in LISTS {
        let path = dir.join(format!("{name}.txt"));
        let fresh = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < Duration::from_secs(24 * 3600));
        if fresh {
            continue;
        }
        let part = path.with_extension("part");
        let mut cmd = std::process::Command::new("curl");
        cmd.args(["-s", "-L", "-f", "-m", "60", "-o"]).arg(&part).arg(url);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let ok = cmd.status().map(|s| s.success()).unwrap_or(false);
        // A real list is big; a tiny file means an error page.
        if ok && std::fs::metadata(&part).map(|m| m.len() > 10_000).unwrap_or(false) {
            let _ = std::fs::rename(&part, &path);
        } else {
            let _ = std::fs::remove_file(&part);
        }
    }
}

/// Is this address on a list of virus or scam sites? Checks the site and its parents.
pub fn is_dangerous(url: &str) -> bool {
    start();
    let Ok(u) = url::Url::parse(url) else { return false };
    if !matches!(u.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = u.host_str() else { return false };
    let host = host.trim_start_matches("www.").to_ascii_lowercase();
    let set = bad().read().unwrap();
    if set.is_empty() {
        return false;
    }
    let mut h: &str = &host;
    loop {
        // Big shared sites (Google Docs, OneDrive…) appear on lists because one page was bad;
        // never block the whole site for that.
        if set.contains(&code(h)) && !SHARED.contains(&h) {
            return true;
        }
        match h.split_once('.') {
            Some((_, rest)) if rest.contains('.') => h = rest,
            _ => return false,
        }
    }
}

// ---------------------------------------------------------------------------
// Extensions (Edge tabs) update themselves once a week from the Chrome Web Store,
// after a Windows Defender scan. The new version is used from the next start.

#[cfg(windows)]
fn version_of(dir: &std::path::Path) -> Vec<u64> {
    std::fs::read_to_string(dir.join("manifest.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(t.trim_start_matches('\u{feff}')).ok())
        .and_then(|v| v["version"].as_str().map(|s| s.split('.').map(|p| p.parse().unwrap_or(0)).collect()))
        .unwrap_or_default()
}

#[cfg(windows)]
fn update_extensions() {
    let root = crate::desktop::edge::extensions_dir();
    let stamp = root.join(".last-update-check");
    let recent = std::fs::metadata(&stamp)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < Duration::from_secs(7 * 24 * 3600));
    // New installs: get uBlock Origin Lite (ad blocker for the Edge part) from the
    // Chrome Web Store, checked by Windows Defender like every update.
    let ubol = root.join("ubol");
    let fresh = !ubol.join("manifest.json").exists();
    if fresh {
        let _ = std::fs::create_dir_all(&ubol);
        let _ = std::fs::write(ubol.join("luzzu-store-id.txt"), "ddkjiahejlhfcafbddmgiahcphecmpfh");
    }
    if recent && !fresh {
        return;
    }
    let Ok(list) = std::fs::read_dir(&root) else { return };
    for e in list.flatten() {
        let dir = e.path();
        let Ok(id) = std::fs::read_to_string(dir.join("luzzu-store-id.txt")) else { continue };
        let id = id.trim().to_string();
        if id.len() != 32 || !id.chars().all(|c| c.is_ascii_lowercase()) {
            continue;
        }
        if let Err(why) = update_one(&dir, &id) {
            log::warn!("Luzzu: extension {id} update: {why}");
        }
    }
    let _ = std::fs::write(&stamp, b"");
}

#[cfg(windows)]
fn update_one(dir: &std::path::Path, id: &str) -> Result<(), String> {
    let url = format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=131.0&acceptformat=crx2,crx3&x=id%3D{id}%26uc"
    );
    let tmp = dir.with_extension("new");
    let crx = dir.with_extension("crx");
    let _ = std::fs::remove_dir_all(&tmp);
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-s", "-L", "-f", "-m", "120", "-o"]).arg(&crx).arg(&url);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    if !cmd.status().map(|s| s.success()).unwrap_or(false) {
        return Err("download failed".into());
    }
    let bytes = std::fs::read(&crx).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&crx);
    // CRX: "Cr24", version, then header; the rest is a zip.
    if bytes.len() < 16 || &bytes[..4] != b"Cr24" {
        return Err("not an extension file".into());
    }
    let ver = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
    let off = if ver == 3 { 12 + at(8) } else { 16 + at(8) + at(12) };
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes[off.min(bytes.len())..])).map_err(|e| e.to_string())?;
    zip.extract(&tmp).map_err(|e| e.to_string())?;
    if version_of(&tmp) <= version_of(dir) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Ok(()); // already up to date
    }
    // Virus check before it is used.
    if crate::desktop::downloads::defender_scan(&tmp) != Some(false) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err("Windows Defender did not pass it".into());
    }
    let _ = std::fs::write(tmp.join("luzzu-store-id.txt"), id);
    let old = dir.with_extension("old");
    let _ = std::fs::remove_dir_all(&old);
    std::fs::rename(dir, &old).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(&tmp, dir) {
        let _ = std::fs::rename(&old, dir);
        return Err(e.to_string());
    }
    let _ = std::fs::remove_dir_all(&old);
    log::info!("Luzzu: extension {id} updated");
    Ok(())
}
