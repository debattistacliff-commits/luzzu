/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Luzzu downloads (Servo tabs; Edge tabs use Edge's own downloads).
//! Every file is checked before it is called safe:
//! 1. Windows marks it as "from the internet" (Windows then warns before running it).
//! 2. A file that pretends to be something else (a "photo" that is really a program) is caught.
//! 3. Inside a zip: programs and scripts are listed.
//! 4. Windows Defender scans it. If it finds a virus, Defender removes the file.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Getting,
    Checking,
    Safe(String),
    Warning(String),
    Danger(String),
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub path: PathBuf,
    pub status: Status,
}

static LIST: Mutex<Vec<Item>> = Mutex::new(Vec::new());
/// Goes up every time something changes, so the screen knows to look.
pub static CHANGES: AtomicUsize = AtomicUsize::new(0);

pub fn list() -> Vec<Item> {
    LIST.lock().unwrap().clone()
}

fn set(i: usize, f: impl FnOnce(&mut Item)) {
    if let Some(it) = LIST.lock().unwrap().get_mut(i) {
        f(it);
    }
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

/// Files a browser downloads instead of showing.
const FILE_TYPES: &[&str] = &[
    "zip", "rar", "7z", "gz", "tgz", "tar", "bz2", "xz", "exe", "msi", "msix", "appx", "bat", "cmd", "ps1",
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "rtf", "csv", "iso", "img", "apk",
    "dmg", "torrent", "epub", "psd", "ttf", "otf", "jar", "deb", "rpm", "luzzu-theme", "crx",
];

fn ext_of(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// Is this address a file to download (not a page)?
pub fn is_file_link(url: &url::Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let last = url.path_segments().and_then(|mut s| s.next_back()).unwrap_or("");
    FILE_TYPES.contains(&ext_of(last).as_str())
}

fn clean_name(s: &str) -> String {
    let s: String = s
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    let s = s.trim().trim_matches('.').to_owned();
    if s.is_empty() { "download".into() } else { s.chars().take(150).collect() }
}

fn name_from_url(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.path_segments().and_then(|mut s| s.next_back()).map(|s| s.to_owned()))
        .map(|s| percent_decode(&s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "download".into())
}

fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_else(|| s.to_owned())
}

fn unique(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let stem = Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = Path::new(name).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..1000).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap_or(p)
}

/// Start downloading in the background. `from` is the page it came from.
pub fn start(url: String, from: Option<String>) {
    let dir = dirs::download_dir().unwrap_or_else(std::env::temp_dir);
    let name = clean_name(&name_from_url(&url));
    let i = {
        let mut l = LIST.lock().unwrap();
        l.push(Item { name: name.clone(), path: dir.join(&name), status: Status::Getting });
        l.len() - 1
    };
    CHANGES.fetch_add(1, Ordering::Relaxed);
    std::thread::spawn(move || {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let part = dir.join(format!(".luzzu-{stamp}.part"));
        let head = std::env::temp_dir().join(format!("luzzu-dl-{stamp}.txt"));
        let mut cmd = Command::new("curl");
        cmd.args(["-s", "-L", "-f", "--max-time", "7200", "-A", USER_AGENT]);
        if let Some(r) = &from {
            cmd.args(["-e", r]);
        }
        if let Some(p) = crate::desktop::luzzu::Settings::load().active_proxy() {
            cmd.args(["-x", &p]);
        }
        cmd.arg("-D").arg(&head).arg("-o").arg(&part).arg(&url);
        let ok = cmd.stdin(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
        let headers = std::fs::read_to_string(&head).unwrap_or_default().to_ascii_lowercase();
        let raw_headers = std::fs::read_to_string(&head).unwrap_or_default();
        let _ = std::fs::remove_file(&head);
        if !ok {
            let _ = std::fs::remove_file(&part);
            set(i, |it| it.status = Status::Failed("Could not download it.".into()));
            return;
        }
        // The real name, if the website gives one.
        let mut final_name = name.clone();
        for line in raw_headers.lines() {
            let l = line.to_ascii_lowercase();
            if l.starts_with("content-disposition:") {
                if let Some(pos) = l.find("filename=") {
                    let v = line[pos + 9..].trim().trim_matches(';').trim_matches('"');
                    if !v.is_empty() {
                        final_name = clean_name(&percent_decode(v));
                    }
                }
            }
        }
        // A web page instead of a file: usually the site wants you signed in.
        let last_type = headers.lines().filter(|l| l.starts_with("content-type:")).last().unwrap_or("").to_owned();
        if last_type.contains("text/html") && ext_of(&final_name) != "html" {
            let _ = std::fs::remove_file(&part);
            set(i, |it| {
                it.status = Status::Failed("The website sent a page, not the file. It may want you signed in: try it in Edge.".into())
            });
            return;
        }
        let path = unique(&dir, &final_name);
        // Windows Defender may already have removed the file while it arrived.
        let removed = |p: &Path| {
            std::thread::sleep(std::time::Duration::from_millis(300));
            !p.exists()
        };
        let mut saved = false;
        let mut why = String::new();
        let mut virus = false;
        if !removed(&part) {
            // Defender can hold the file while it checks it: try for a few seconds.
            for _ in 0..20 {
                match std::fs::rename(&part, &path) {
                    Ok(()) => {
                        saved = true;
                        break;
                    },
                    Err(e) => {
                        // 225 / 226: Windows says the file has a virus (and Defender removes it).
                        if matches!(e.raw_os_error(), Some(225) | Some(226)) {
                            virus = true;
                            break;
                        }
                        why = e.to_string();
                    },
                }
                if !part.exists() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
        }
        if !saved {
            let gone = virus || !part.exists();
            let _ = std::fs::remove_file(&part);
            let n = final_name.clone();
            set(i, |it| {
                it.status = if gone {
                    Status::Danger(format!("{SCANNER} found a virus in {n} and removed it."))
                } else {
                    Status::Failed(format!("Could not save it in Downloads ({why}).", why = why.clone()))
                }
            });
            return;
        }
        mark_from_internet(&path, &url, from.as_deref());
        let shown = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(final_name);
        set(i, |it| {
            it.name = shown;
            it.path = path.clone();
            it.status = Status::Checking;
        });
        let verdict = check(&path);
        set(i, |it| it.status = verdict);
    });
}

/// The virus scanner used on this system.
const SCANNER: &str = if cfg!(windows) { "Windows Defender" } else { "ClamAV" };

const USER_AGENT: &str = if cfg!(windows) {
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Luzzu"
} else {
    "Mozilla/5.0 (X11; Linux x86_64) Luzzu"
};

#[cfg(not(windows))]
fn mark_from_internet(_path: &Path, _url: &str, _from: Option<&str>) {}

/// Windows' "this came from the internet" mark (Mark of the Web).
#[cfg(windows)]
fn mark_from_internet(path: &Path, url: &str, from: Option<&str>) {
    let mut s = String::from("[ZoneTransfer]\r\nZoneId=3\r\n");
    if let Some(r) = from {
        s.push_str(&format!("ReferrerUrl={r}\r\n"));
    }
    s.push_str(&format!("HostUrl={url}\r\n"));
    let ads = format!("{}:Zone.Identifier", path.display());
    let _ = std::fs::write(ads, s);
}

/// What the first bytes say the file really is.
fn real_kind(head: &[u8]) -> Option<&'static str> {
    let k = |sig: &[u8]| head.starts_with(sig);
    if k(b"MZ") {
        Some("program")
    } else if k(b"%PDF") {
        Some("pdf")
    } else if k(b"PK\x03\x04") {
        Some("zip")
    } else if k(b"\x89PNG") || k(b"\xFF\xD8\xFF") || k(b"GIF8") || (k(b"RIFF") && head.get(8..12) == Some(b"WEBP")) {
        Some("picture")
    } else if k(b"Rar!") {
        Some("rar")
    } else if k(b"7z\xBC\xAF") {
        Some("7z")
    } else {
        None
    }
}

const PROGRAM_TYPES: &[&str] = &["exe", "msi", "scr", "bat", "cmd", "com", "ps1", "vbs", "js", "jse", "wsf", "lnk", "hta", "jar", "dll", "pif", "reg"];

pub fn check(path: &Path) -> Status {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = ext_of(&name);
    let mut head = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open(path) {
        use std::io::Read;
        let _ = f.read(&mut head);
    }
    let kind = real_kind(&head);
    let mut notes: Vec<String> = vec![];
    // 1. Pretending to be something else.
    let looks_like = match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" => Some("picture"),
        "pdf" => Some("pdf"),
        "zip" | "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "epub" | "apk" | "jar" | "luzzu-theme" => Some("zip"),
        "doc" | "xls" | "ppt" | "txt" | "csv" | "mp3" | "mp4" => Some("not-a-program"),
        _ => None,
    };
    if kind == Some("program") && looks_like.is_some() {
        return Status::Danger(format!("{name} pretends to be a {ext} file but it is really a program. Do not open it."));
    }
    // 2. Programs inside a zip.
    if kind == Some("zip") && matches!(ext.as_str(), "zip") {
        if let Ok(f) = std::fs::File::open(path) {
            if let Ok(mut z) = zip::ZipArchive::new(f) {
                let mut progs = vec![];
                for n in 0..z.len().min(5000) {
                    if let Ok(e) = z.by_index(n) {
                        let inner = e.name().to_owned();
                        let ie = ext_of(&inner);
                        if PROGRAM_TYPES.contains(&ie.as_str()) {
                            progs.push(inner.rsplit('/').next().unwrap_or(&inner).to_owned());
                        }
                        // A "photo.jpg.exe" style trick.
                        if ie == "exe" && inner.to_ascii_lowercase().contains(".jpg.") {
                            return Status::Danger(format!("{name} hides a program dressed up as a photo ({inner}). Do not open it."));
                        }
                    }
                }
                if !progs.is_empty() {
                    let shown: Vec<_> = progs.iter().take(3).cloned().collect();
                    notes.push(format!("It has programs inside: {}{}", shown.join(", "), if progs.len() > 3 { "…" } else { "" }));
                }
            }
        }
    }
    if kind == Some("program") || PROGRAM_TYPES.contains(&ext.as_str()) {
        notes.push("It is a program: only run it if you trust the website.".into());
    }
    // 3. Windows Defender.
    match defender_scan(path) {
        Some(true) => {
            let gone = !path.exists();
            return Status::Danger(format!(
                "{SCANNER} found a virus in {name}.{}",
                if gone { " It was removed." } else { " Delete it, do not open it." }
            ));
        },
        Some(false) => {
            if notes.is_empty() {
                Status::Safe(format!("{name}: no virus found."))
            } else {
                Status::Warning(format!("{name}: no virus found. {}", notes.join(" ")))
            }
        },
        // Many Linux systems have no virus scanner: say so, without an alarm when nothing looks odd.
        None if cfg!(not(windows)) && notes.is_empty() => {
            Status::Safe(format!("{name}: saved. Not virus checked (install ClamAV for that)."))
        },
        None => Status::Warning(format!("{name}: saved, but {SCANNER} could not check it. {}", notes.join(" "))),
    }
}

#[cfg(windows)]
fn find_defender() -> Option<PathBuf> {
    let base = Path::new(r"C:\ProgramData\Microsoft\Windows Defender\Platform");
    let newest = std::fs::read_dir(base)
        .ok()?
        .flatten()
        .map(|e| e.path().join("MpCmdRun.exe"))
        .filter(|p| p.is_file())
        .max();
    newest.or_else(|| Some(PathBuf::from(r"C:\Program Files\Windows Defender\MpCmdRun.exe")).filter(|p| p.is_file()))
}

/// Some(true) = virus found, Some(false) = clean, None = could not check.
#[cfg(windows)]
pub(crate) fn defender_scan(path: &Path) -> Option<bool> {
    let exe = find_defender()?;
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new(exe);
    cmd.args(["-Scan", "-ScanType", "3", "-File"]).arg(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.creation_flags(0x0800_0000); // no black window
    let code = cmd.status().ok()?.code()?;
    match code {
        0 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// Linux: ClamAV, if it is installed. Same answers as above.
#[cfg(not(windows))]
pub(crate) fn defender_scan(path: &Path) -> Option<bool> {
    let quiet = |name: &str, args: &[&str]| {
        let exe = crate::desktop::externals::on_path(name)?;
        Command::new(exe).args(args).arg(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().ok()?.code()
    };
    // clamdscan is fast but needs its service running; clamscan always works.
    let code = quiet("clamdscan", &["--fdpass", "--no-summary"])
        .filter(|c| *c < 2)
        .or_else(|| quiet("clamscan", &["--no-summary"]))?;
    match code {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// The page shown in the tab while the file downloads.
pub fn page(url: &str) -> String {
    let name = clean_name(&name_from_url(url));
    let safe = name.replace('&', "&amp;").replace('<', "&lt;");
    format!(
        "<!DOCTYPE html><html data-luzzu><head><meta charset=utf-8><title>Downloading {safe}</title>\
         <style>body{{font:18px system-ui,sans-serif;background:#0b142b;color:#f5f7fa;display:grid;place-items:center;height:100vh;margin:0}}\
         div{{text-align:center}}b{{color:#2ec4c9}}</style></head><body><div><h2>Downloading <b>{safe}</b></h2>\
         <p>Luzzu checks it for viruses, then tells you.<br>It goes in your Downloads folder.</p></div>\
         <script>setTimeout(function(){{if(history.length>1)history.back()}},1500)</script></body></html>"
    )
}
