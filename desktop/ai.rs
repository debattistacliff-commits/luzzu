/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Luzzu AI helper: summarise or ask about the page, using the user's own
//! Ollama on this PC. Nothing leaves the computer.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Reads the page as plain text (title first), cut to a size small models can take.
pub const PAGE_SCRIPT: &str = r#"(function(){
  var t=(document.title||'')+'\n\n'+((document.body&&document.body.innerText)||'');
  return t.replace(/\n{3,}/g,'\n\n').slice(0,12000);
})()"#;

/// Small, quick models first: the one used when the user has not chosen.
const PREFERRED: &[&str] = &["qwen3.5:4b", "gemma3:4b", "llama3.1:8b", "qwen2.5:7b", "mistral:latest"];

#[derive(Default)]
pub struct Ai {
    pub url: Arc<Mutex<Option<String>>>,
    pub models: Arc<Mutex<Vec<String>>>,
    pub answer: Arc<Mutex<String>>,
    pub busy: Arc<AtomicBool>,
    pub stop_flag: Arc<AtomicBool>,
    /// Websites found by the last web search: (title, address).
    pub links: Arc<Mutex<Vec<(String, String)>>>,
    pub question: String,
    looked: bool,
}

impl Ai {
    /// Find Ollama and its models once, in the background.
    pub fn look_once(&mut self) {
        if self.looked {
            return;
        }
        self.looked = true;
        let (url, models) = (self.url.clone(), self.models.clone());
        std::thread::spawn(move || {
            let Some(u) = find_ollama() else { return };
            if let Some(list) = list_models(&u) {
                *models.lock().unwrap() = list;
            }
            *url.lock().unwrap() = Some(u);
        });
    }

    /// Look again (after the user starts Ollama).
    pub fn retry(&mut self) {
        self.looked = false;
        self.look_once();
    }

    pub fn pick_model(&self, chosen: &str) -> Option<String> {
        let models = self.models.lock().unwrap();
        if models.iter().any(|m| m == chosen) {
            return Some(chosen.to_owned());
        }
        PREFERRED
            .iter()
            .find(|p| models.iter().any(|m| m == *p))
            .map(|p| p.to_string())
            .or_else(|| models.iter().find(|m| !m.contains("embed") && !m.ends_with(":cloud")).cloned())
    }

    /// A handle sharing the same answer, for use inside a page callback.
    pub fn from_parts(
        url: Arc<Mutex<Option<String>>>,
        models: Arc<Mutex<Vec<String>>>,
        answer: Arc<Mutex<String>>,
        busy: Arc<AtomicBool>,
        stop_flag: Arc<AtomicBool>,
    ) -> Self {
        Self { url, models, answer, busy, stop_flag, looked: true, ..Default::default() }
    }

    /// Search the web (DuckDuckGo, no account), then let the AI pick and explain the best sites.
    pub fn search(&self, target: Target, question: String) {
        let (links, answer, busy) = (self.links.clone(), self.answer.clone(), self.busy.clone());
        let helper = Ai::from_parts(self.url.clone(), self.models.clone(), answer.clone(), busy.clone(), self.stop_flag.clone());
        links.lock().unwrap().clear();
        *answer.lock().unwrap() = "Searching the web…".into();
        busy.store(true, Ordering::Relaxed);
        std::thread::spawn(move || {
            let hits = match web_search(&question) {
                Ok(h) if !h.is_empty() => h,
                Ok(_) => {
                    *answer.lock().unwrap() = "Nothing found. Try other words.".into();
                    busy.store(false, Ordering::Relaxed);
                    return;
                },
                Err(e) => {
                    *answer.lock().unwrap() = e;
                    busy.store(false, Ordering::Relaxed);
                    return;
                },
            };
            let mut page = format!("WEB SEARCH RESULTS for \"{question}\":\n");
            for (i, h) in hits.iter().enumerate() {
                page.push_str(&format!("{}. {} — {}\n   {}\n", i + 1, h.0, h.1, h.2));
            }
            *links.lock().unwrap() = hits.iter().map(|h| (h.0.clone(), h.1.clone())).collect();
            helper.ask(
                target,
                page,
                format!("{question}\n\nUsing only these search results, answer in a few short lines and say which 3 websites are best and why. Use the result numbers like [1]. Talk about the search results, not about \"the page\"."),
            );
        });
    }

    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }

    /// Send the page and the question; the answer streams into `self.answer`.
    pub fn ask(&self, target: Target, page: String, question: String) {
        let ollama_url = self.url.lock().unwrap().clone();
        let (answer, busy, stop) = (self.answer.clone(), self.busy.clone(), self.stop_flag.clone());
        busy.store(true, Ordering::Relaxed);
        stop.store(false, Ordering::Relaxed);
        answer.lock().unwrap().clear();
        std::thread::spawn(move || {
            let user = format!("WEB PAGE:\n{page}\n\nQUESTION: {question}");
            // (url, secret header lines, body, who)
            let (url, headers, body, who) = match &target {
                Target::Ollama { model } => {
                    let Some(u) = ollama_url else {
                        *answer.lock().unwrap() = "Ollama is not running.".into();
                        busy.store(false, Ordering::Relaxed);
                        return;
                    };
                    (
                        format!("{u}/api/chat"),
                        vec![],
                        serde_json::json!({
                            "model": model, "stream": true, "think": false,
                            "messages": [{"role": "system", "content": SYSTEM}, {"role": "user", "content": user}]
                        }),
                        "Ollama",
                    )
                },
                Target::Claude { model, key } => (
                    "https://api.anthropic.com/v1/messages".to_owned(),
                    vec![
                        format!("x-api-key: {key}"),
                        "anthropic-version: 2023-06-01".to_owned(),
                        "anthropic-beta: server-side-fallback-2026-07-01".to_owned(),
                    ],
                    serde_json::json!({
                        "model": model, "max_tokens": 16000, "stream": true,
                        "output_config": {"effort": "low"},
                        "fallbacks": "default",
                        "system": SYSTEM,
                        "messages": [{"role": "user", "content": user}]
                    }),
                    "Claude",
                ),
                Target::OpenAi { model, key } => (
                    "https://api.openai.com/v1/chat/completions".to_owned(),
                    vec![format!("Authorization: Bearer {key}")],
                    serde_json::json!({
                        "model": model, "stream": true,
                        "messages": [{"role": "system", "content": SYSTEM}, {"role": "user", "content": user}]
                    }),
                    "ChatGPT",
                ),
            };
            // The body goes in a temp file, the key through curl's stdin config:
            // neither shows on the command line.
            let body_path = std::env::temp_dir().join(format!("luzzu-ai-{}.json", std::process::id()));
            if std::fs::write(&body_path, body.to_string()).is_err() {
                *answer.lock().unwrap() = "Could not prepare the question.".into();
                busy.store(false, Ordering::Relaxed);
                return;
            }
            let mut config = String::new();
            for h in headers.iter().chain(std::iter::once(&"content-type: application/json".to_owned())) {
                config.push_str(&format!("header = \"{}\"\n", h.replace('\\', "\\\\").replace('"', "\\\"")));
            }
            let mut cmd = Command::new("curl");
            cmd.args(["-s", "-N", "-m", "300", "-X", "POST", &url, "-K", "-", "--data-binary"])
                .arg(format!("@{}", body_path.display()))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            let Ok(mut child) = cmd.spawn() else {
                *answer.lock().unwrap() = format!("Could not reach {who}.");
                busy.store(false, Ordering::Relaxed);
                let _ = std::fs::remove_file(&body_path);
                return;
            };
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(config.as_bytes());
            }
            let mut refused = false;
            if let Some(out) = child.stdout.take() {
                let mut raw = String::new();
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if stop.load(Ordering::Relaxed) {
                        let _ = child.kill();
                        break;
                    }
                    let data = line.strip_prefix("data:").map(str::trim).unwrap_or(line.trim());
                    let Ok(v) = serde_json::from_str::<serde_json::Value>(data) else {
                        raw.push_str(&line);
                        continue;
                    };
                    if let Some(e) = v.get("error") {
                        let msg = e.get("message").and_then(|m| m.as_str()).or(e.as_str()).unwrap_or("error");
                        *answer.lock().unwrap() = format!("{who}: {}", friendly(msg));
                        break;
                    }
                    let piece = match target {
                        Target::Ollama { .. } => v.pointer("/message/content"),
                        Target::Claude { .. } => {
                            if v.pointer("/delta/stop_reason").and_then(|r| r.as_str()) == Some("refusal") {
                                refused = true;
                            }
                            v.pointer("/delta/text")
                        },
                        Target::OpenAi { .. } => v.pointer("/choices/0/delta/content"),
                    };
                    if let Some(t) = piece.and_then(|t| t.as_str()) {
                        answer.lock().unwrap().push_str(t);
                    }
                }
                if answer.lock().unwrap().trim().is_empty() && !raw.trim().is_empty() {
                    // Some services send the error as one JSON spread over many lines.
                    let msg = serde_json::from_str::<serde_json::Value>(&raw)
                        .ok()
                        .and_then(|v| v.pointer("/error/message").and_then(|m| m.as_str()).map(friendly))
                        .unwrap_or_else(|| raw.chars().take(200).collect());
                    *answer.lock().unwrap() = format!("{who}: {msg}");
                }
            }
            let _ = child.wait();
            let _ = std::fs::remove_file(&body_path);
            if refused {
                answer.lock().unwrap().push_str("\n\n(The AI declined to answer this.)");
            }
            if answer.lock().unwrap().trim().is_empty() {
                *answer.lock().unwrap() = format!("No answer came back from {who}. Check the internet or the key.");
            }
            busy.store(false, Ordering::Relaxed);
        });
    }
}

const SYSTEM: &str = "You are the helper inside the Luzzu web browser. Answer using the web page below. \
    Use short, plain sentences; the reader is dyslexic. If the page does not say, say so.";

/// Where a question goes.
pub enum Target {
    Ollama { model: String },
    Claude { model: String, key: String },
    OpenAi { model: String, key: String },
}

/// Turn API error text into words a person understands.
fn friendly(msg: &str) -> String {
    let m = msg.to_lowercase();
    if m.contains("api key") || m.contains("incorrect") || m.contains("api-key") || m.contains("authentication") || m.contains("x-api-key") {
        "the key is not right. Check it in the AI helper.".into()
    } else if m.contains("credit") || m.contains("quota") || m.contains("billing") {
        "no credit left on this account.".into()
    } else {
        msg.to_owned()
    }
}

/// Lock a key with Windows so only this Windows user can open it (hex text for settings.json).
#[cfg(windows)]
pub fn lock_key(plain: &str) -> String {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptProtectData};
    if plain.is_empty() {
        return String::new();
    }
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: plain.len() as u32, pbData: plain.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        if CryptProtectData(&input, windows::core::PCWSTR::null(), None, None, None, 0, &mut out).is_err() {
            return String::new();
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize);
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        hex
    }
}

#[cfg(windows)]
pub fn open_key(hex: &str) -> String {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptUnprotectData};
    let Some(mut bytes) = (0..hex.len())
        .step_by(2)
        .map(|i| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
        .collect::<Option<Vec<u8>>>()
    else {
        return String::new();
    };
    if bytes.is_empty() {
        return String::new();
    }
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_mut_ptr() };
        let mut out = CRYPT_INTEGER_BLOB::default();
        if CryptUnprotectData(&input, None, None, None, None, 0, &mut out).is_err() {
            return String::new();
        }
        let plain = String::from_utf8_lossy(std::slice::from_raw_parts(out.pbData, out.cbData as usize)).into_owned();
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        plain
    }
}

/// Linux: keep the key in the system keyring (secret-tool). settings.json only gets its label.
/// Empty if there is no keyring: a key is never saved in the open.
#[cfg(not(windows))]
pub fn lock_key(plain: &str) -> String {
    use std::io::Write;
    if plain.is_empty() {
        return String::new();
    }
    let id = format!("key-{}", chrono::Local::now().timestamp_millis());
    let child = Command::new("secret-tool")
        .args(["store", "--label=Luzzu AI key", "app", "luzzu", "id", &id])
        .stdin(Stdio::piped())
        .spawn();
    let Ok(mut child) = child else { return String::new() };
    if let Some(mut pipe) = child.stdin.take() {
        let _ = pipe.write_all(plain.as_bytes());
    }
    if child.wait().map(|s| s.success()).unwrap_or(false) { id } else { String::new() }
}
#[cfg(not(windows))]
pub fn open_key(id: &str) -> String {
    if id.is_empty() {
        return String::new();
    }
    Command::new("secret-tool")
        .args(["lookup", "app", "luzzu", "id", id])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// OLLAMA_HOST if set, else the usual ports on this PC.
fn find_ollama() -> Option<String> {
    let mut ports = vec![];
    for v in [std::env::var("OLLAMA_HOST").ok(), user_env("OLLAMA_HOST")].into_iter().flatten() {
        if let Some(p) = v.rsplit(':').next().and_then(|p| p.trim_end_matches('/').parse::<u16>().ok()) {
            ports.push(p);
        }
    }
    ports.extend([11434, 11834]);
    ports.into_iter().find_map(|p| {
        let addr: SocketAddr = ([127, 0, 0, 1], p).into();
        TcpStream::connect_timeout(&addr, Duration::from_millis(300))
            .ok()
            .and_then(|_| {
                let u = format!("http://127.0.0.1:{p}");
                list_models(&u).map(|_| u)
            })
    })
}

#[cfg(windows)]
fn user_env(name: &str) -> Option<String> {
    let out = Command::new("reg")
        .args(["query", r"HKCU\Environment", "/v", name])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .find(|l| l.contains("REG_"))
        .and_then(|l| l.split("REG_SZ").nth(1).or_else(|| l.split("REG_EXPAND_SZ").nth(1)))
        .map(|v| v.trim().to_owned())
}

#[cfg(not(windows))]
fn user_env(_: &str) -> Option<String> {
    None
}

fn list_models(url: &str) -> Option<Vec<String>> {
    let mut cmd = Command::new("curl");
    cmd.args(["-s", "-m", "4", &format!("{url}/api/tags")]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let mut names: Vec<String> = v
        .get("models")?
        .as_array()?
        .iter()
        .filter_map(|m| m.get("name")?.as_str().map(str::to_owned))
        .collect();
    names.sort();
    Some(names)
}

/// One search result: title, address, short text.
type Hit = (String, String, String);

fn html_text(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            _ if !tag => out.push(c),
            _ => {},
        }
    }
    out.replace("&amp;", "&").replace("&quot;", "\"").replace("&#x27;", "'").replace("&#39;", "'")
        .replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ")
        .split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Ask DuckDuckGo (its plain HTML page; no account, no key). Up to 8 results.
/// With family safety on, blocked websites are left out.
pub fn web_search(q: &str) -> Result<Vec<Hit>, String> {
    let url = format!("https://html.duckduckgo.com/html/?q={}", urlencode(q));
    let out = Command::new("curl")
        .args(["-s", "-L", "--max-time", "15", "-A", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Luzzu", &url])
        .stdin(Stdio::null())
        .output()
        .map_err(|_| "Could not search: curl is missing.".to_string())?;
    let html = String::from_utf8_lossy(&out.stdout);
    if html.is_empty() {
        return Err("Could not reach the search. Is the internet on?".into());
    }
    let mut hits: Vec<Hit> = vec![];
    for block in html.split("class=\"result__a\"").skip(1) {
        let Some(h) = block.find("href=\"") else { continue };
        let rest = &block[h + 6..];
        let Some(end) = rest.find('"') else { continue };
        let mut link = rest[..end].replace("&amp;", "&");
        if link.starts_with("//") {
            link = format!("https:{link}");
        }
        // DuckDuckGo wraps links: the real address is in uddg=.
        if let Ok(u) = url::Url::parse(&link) {
            if let Some((_, real)) = u.query_pairs().find(|(k, _)| k == "uddg") {
                link = real.into_owned();
            }
        }
        if !link.starts_with("http") || link.contains("duckduckgo.com/y.js") {
            continue; // adverts
        }
        let title = rest[end..].find('>').map(|i| {
            let t = &rest[end + i + 1..];
            html_text(&t[..t.find("</a>").unwrap_or(t.len())])
        }).unwrap_or_default();
        let snippet = block.find("result__snippet").map(|i| {
            let t = &block[i..];
            let t = &t[t.find('>').map(|j| j + 1).unwrap_or(0)..];
            html_text(&t[..t.find("</a>").or(t.find("</td>")).unwrap_or(t.len().min(600))])
        }).unwrap_or_default();
        if matches!(crate::desktop::family::verdict(&link), crate::desktop::family::Verdict::Block(_)) {
            continue;
        }
        if hits.iter().any(|x| x.1 == link) {
            continue;
        }
        hits.push((title, link, snippet));
        if hits.len() >= 8 {
            break;
        }
    }
    if hits.is_empty() && (html.contains("anomaly") || html.contains("captcha")) {
        return Err("The search is busy. Try again in a minute.".into());
    }
    Ok(hits)
}

fn urlencode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}
