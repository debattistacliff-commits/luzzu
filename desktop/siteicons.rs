/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Website logos for tabs (YouTube's red logo and so on). Luzzu fetches each site's own
//! icon itself (no outside service) and keeps a copy in %APPDATA%\Luzzu\icons.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

enum State {
    Loading(Arc<Mutex<Option<Option<image::RgbaImage>>>>),
    Ready(egui::TextureHandle),
    None,
}

thread_local! {
    static ICONS: RefCell<HashMap<String, State>> = RefCell::new(HashMap::new());
}

fn dir() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|d| d.join("Luzzu").join("icons"))
}

fn clean_host(host: &str) -> Option<String> {
    let h = host.trim_start_matches("www.").to_ascii_lowercase();
    (h.contains('.') && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')).then_some(h)
}

/// The logo of this website, if known. Starts fetching it the first time.
pub fn get(ctx: &egui::Context, host: &str) -> Option<egui::load::SizedTexture> {
    let host = clean_host(host)?;
    ICONS.with(|m| {
        let mut m = m.borrow_mut();
        let state = m.entry(host.clone()).or_insert_with(|| {
            let slot = Arc::new(Mutex::new(None));
            let s = slot.clone();
            let h = host.clone();
            let c = ctx.clone();
            std::thread::spawn(move || {
                *s.lock().unwrap() = Some(fetch(&h));
                c.request_repaint();
            });
            State::Loading(slot)
        });
        if let State::Loading(slot) = state {
            let done = slot.lock().unwrap().take();
            if let Some(result) = done {
                *state = match result {
                    Some(img) => {
                        let size = [img.width() as usize, img.height() as usize];
                        let ci = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                        State::Ready(ctx.load_texture(format!("site-{host}"), ci, egui::TextureOptions::LINEAR))
                    },
                    None => State::None,
                };
            }
        }
        match state {
            State::Ready(t) => Some(egui::load::SizedTexture::new(t.id(), t.size_vec2())),
            _ => None,
        }
    })
}

/// PNG bytes of the saved logo; if not saved yet, starts fetching it (ask again later).
pub fn png(host: &str) -> Option<Vec<u8>> {
    let host = clean_host(host)?;
    let p = dir()?.join(format!("{host}.png"));
    if let Ok(b) = std::fs::read(&p) {
        return (b.len() > 8).then_some(b);
    }
    static BUSY: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut busy = BUSY.lock().unwrap();
    if !busy.contains(&host) {
        busy.push(host.clone());
        std::thread::spawn(move || {
            let _ = fetch(&host);
        });
    }
    None
}

fn curl(url: &str) -> Option<Vec<u8>> {
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-s", "-L", "-f", "-m", "10", "--max-filesize", "2000000", "-A", "Mozilla/5.0 Luzzu", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    (out.status.success() && !out.stdout.is_empty()).then_some(out.stdout)
}

fn decode(bytes: &[u8]) -> Option<image::RgbaImage> {
    let img = image::load_from_memory(bytes).ok()?;
    if img.width() < 8 {
        return None;
    }
    Some(img.resize(64, 64, image::imageops::FilterType::Lanczos3).to_rgba8())
}

/// Find the icon: saved copy, the page's own <link rel="icon">, then /favicon.ico.
fn fetch(host: &str) -> Option<image::RgbaImage> {
    let path = dir().map(|d| d.join(format!("{host}.png")));
    if let Some(p) = &path {
        if let Ok(b) = std::fs::read(p) {
            // A tiny file marks "this site has no logo" (checked again after a week).
            let fresh = std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok())
                .is_some_and(|a| a.as_secs() < 7 * 24 * 3600);
            if b.len() > 8 {
                return decode(&b);
            } else if fresh {
                return None;
            }
        }
    }
    let base = format!("https://{host}/");
    let mut found = None;
    if let Some(page) = curl(&base) {
        let html = String::from_utf8_lossy(&page[..page.len().min(200_000)]).to_string();
        for href in icon_links(&html) {
            let Ok(u) = url::Url::parse(&base).and_then(|b| b.join(&href)) else { continue };
            if u.path().ends_with(".svg") {
                continue; // pictures we cannot draw
            }
            if let Some(img) = curl(u.as_str()).and_then(|b| decode(&b)) {
                found = Some(img);
                break;
            }
        }
    }
    if found.is_none() {
        found = curl(&format!("{base}favicon.ico")).and_then(|b| decode(&b));
    }
    if let Some(p) = &path {
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        match &found {
            Some(img) => {
                let _ = img.save(p);
            },
            None => {
                let _ = std::fs::write(p, b"none");
            },
        }
    }
    found
}

/// href of <link rel="icon" / "apple-touch-icon" / "shortcut icon">, biggest first.
fn icon_links(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut out: Vec<(u32, String)> = Vec::new();
    let mut at = 0;
    while let Some(i) = lower[at..].find("<link") {
        let start = at + i;
        let end = lower[start..].find('>').map(|e| start + e).unwrap_or(lower.len());
        let tag = &lower[start..end];
        let raw = &html[start..end];
        at = end;
        let Some(rel) = attr(tag, raw, "rel") else { continue };
        let rel = rel.to_ascii_lowercase();
        if !(rel.contains("icon")) || rel.contains("mask") {
            continue;
        }
        let Some(href) = attr(tag, raw, "href") else { continue };
        let size = attr(tag, raw, "sizes").and_then(|s| s.split('x').next().and_then(|n| n.parse().ok())).unwrap_or(
            if rel.contains("apple") { 180 } else { 32 },
        );
        out.push((size, href.replace("&amp;", "&")));
    }
    // Prefer about 64-192 px: sharp in tabs, not too big to fetch.
    out.sort_by_key(|(s, _)| if *s >= 48 { (0, *s) } else { (1, u32::MAX - *s) });
    out.into_iter().map(|(_, h)| h).collect()
}

fn attr(tag_lower: &str, tag_raw: &str, name: &str) -> Option<String> {
    let key = format!("{name}=");
    let mut from = 0;
    while let Some(i) = tag_lower[from..].find(&key) {
        let pos = from + i;
        // must be a whole attribute name
        if pos > 0 && !tag_lower.as_bytes()[pos - 1].is_ascii_whitespace() {
            from = pos + key.len();
            continue;
        }
        let rest = &tag_raw[pos + key.len()..];
        let (q, rest) = match rest.chars().next()? {
            '"' => ('"', &rest[1..]),
            '\'' => ('\'', &rest[1..]),
            _ => (' ', rest),
        };
        let end = rest.find(q).unwrap_or(rest.len());
        return Some(rest[..end].trim().to_string());
    }
    None
}
