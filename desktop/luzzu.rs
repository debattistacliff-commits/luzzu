/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/* Luzzu additions: settings, live stats, ad blocker, theme colours. */

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use egui::Color32;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------- settings

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum TabPlace {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum ThemeKind {
    Dark,
    Light,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Accent {
    Turquoise,
    SeaBlue,
    Sun,
    Coral,
}

impl Accent {
    pub fn color(self) -> Color32 {
        match self {
            Accent::Turquoise => Color32::from_rgb(0x2e, 0xc4, 0xc9),
            Accent::SeaBlue => Color32::from_rgb(0x3a, 0x6f, 0xe0),
            Accent::Sun => Color32::from_rgb(0xf2, 0xb6, 0x32),
            Accent::Coral => Color32::from_rgb(0xe0, 0x4a, 0x3c),
        }
    }
    pub const ALL: [Accent; 4] = [Accent::Turquoise, Accent::SeaBlue, Accent::Sun, Accent::Coral];
    pub fn name(self) -> &'static str {
        match self {
            Accent::Turquoise => "Turquoise",
            Accent::SeaBlue => "Sea blue",
            Accent::Sun => "Sun",
            Accent::Coral => "Coral",
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Settings {
    pub tab_place: TabPlace,
    pub theme: ThemeKind,
    pub accent: Accent,
    pub adblock: bool,
    pub show_stats: bool,
    pub comfort_on: bool,
    pub comfort_glow: f32,   // 0..1
    pub comfort_warmth: f32, // 0..1
    pub text_size: f32,      // 0.5..3.0
    pub evening_schedule: bool,
    pub history_mode: HistoryMode,
    /// Auto-delete after this many seconds (0 = when Luzzu closes).
    pub history_secs: u64,
    pub show_vision: bool,
    pub pins: Vec<Pin>,
    pub addons: Vec<String>,
    pub edge_enabled: bool,
    pub edge_sites: Vec<String>,
    /// Sites always handed to another program: (site, program id).
    pub external_sites: Vec<(String, String)>,
    /// Remembered answers: camera, microphone, location... per site.
    pub site_perms: Vec<SitePerm>,
    /// Your own proxy / VPN address, e.g. "http://1.2.3.4:8080" or "socks5://host:1080".
    pub proxy: String,
    pub proxy_on: bool,
    /// Microphone for Luzzu's mic ("" = Windows' default).
    pub mic: String,
    /// Better speech for the mic: Windows' online service (Microsoft), like Edge's mic.
    pub mic_online: bool,
    /// Ollama model for the AI helper ("" = pick a small one).
    pub ai_model: String,
    /// "ollama" (default), "claude" or "openai".
    pub ai_provider: String,
    pub ai_claude_model: String,
    pub ai_openai_model: String,
    /// API keys, locked with Windows (DPAPI) so only this Windows user can read them.
    pub ai_claude_key: String,
    pub ai_openai_key: String,
    /// Family safety: off, hide adult content, or child lock (PIN).
    pub family_mode: crate::desktop::family::Mode,
    /// Parent PIN, stored only as "salt$hash".
    pub family_pin: String,
    pub family_block_social: bool,
    /// Sites the parent allowed even though the filter blocks them.
    pub family_allowed: Vec<String>,
    /// Chosen theme ("" = the original Dark/Light + colour choice).
    pub theme_id: String,
    /// Themes the person made or loaded from a file.
    pub custom_themes: Vec<crate::desktop::themes::Theme>,
    /// Moving theme effects in the top bar (off saves a little energy).
    pub animations: bool,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct SitePerm {
    pub site: String,
    pub feature: String,
    pub allow: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub enum PinAction {
    /// One of the eye-ring tools, by its number.
    Ring(usize),
    History,
    AdBlock,
    AddOn(String),
    Site { url: String, title: String },
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Pin {
    pub action: PinAction,
    /// Position as a fraction of the window (0..1), so it survives resizing.
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum HistoryMode {
    Keep,
    Off,
    AutoDelete,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            tab_place: TabPlace::Top,
            theme: ThemeKind::Dark,
            accent: Accent::Turquoise,
            adblock: true,
            show_stats: true,
            comfort_on: false,
            comfort_glow: 0.2,
            comfort_warmth: 0.6,
            text_size: 1.0,
            evening_schedule: false,
            history_mode: HistoryMode::Keep,
            history_secs: 600,
            show_vision: true,
            pins: vec![],
            addons: vec!["hide-ads".to_owned()],
            edge_enabled: false,
            edge_sites: vec![],
            external_sites: vec![],
            site_perms: vec![],
            proxy: String::new(),
            proxy_on: false,
            mic: String::new(),
            mic_online: true,
            ai_model: String::new(),
            ai_provider: "ollama".into(),
            ai_claude_model: "claude-opus-5-5".into(),
            ai_openai_model: "gpt-4.1-mini".into(),
            ai_claude_key: String::new(),
            ai_openai_key: String::new(),
            family_mode: Default::default(),
            family_pin: String::new(),
            family_block_social: true,
            family_allowed: vec![],
            theme_id: String::new(),
            custom_themes: vec![],
            animations: true,
        }
    }
}

impl Settings {
    /// The proxy to use right now, if switched on and filled in.
    pub fn active_proxy(&self) -> Option<String> {
        let p = self.proxy.trim();
        if !self.proxy_on || p.is_empty() {
            return None;
        }
        Some(if p.contains("://") { p.to_owned() } else { format!("http://{p}") })
    }
}

fn settings_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("Luzzu").join("settings.json"))
}

impl Settings {
    pub fn load() -> Self {
        // Some editors add a BOM at the start; ignore it so settings are never lost.
        settings_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        if let Some(p) = settings_path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(s) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(p, s);
            }
        }
    }

    /// Comfort light is active if switched on, or the evening schedule says it is evening.
    pub fn comfort_active(&self) -> bool {
        if self.comfort_on {
            return true;
        }
        if self.evening_schedule {
            let hour = local_hour();
            return hour >= 19 || hour < 7;
        }
        false
    }
}

fn local_hour() -> u32 {
    use chrono::Timelike;
    chrono::Local::now().hour()
}

pub fn greeting() -> &'static str {
    match local_hour() {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        _ => "Good evening",
    }
}

// ---------------------------------------------------------------- theme

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub pill: Color32,
    pub pill_hover: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub border: Color32,
    pub accent: Color32,
    /// Second colour of the theme (gradients, animation).
    pub accent2: Color32,
    pub effect: crate::desktop::themes::Effect,
    pub dark: bool,
}

impl Palette {
    /// Blend towards `to` (0 = self, 1 = to), for the smooth change between themes.
    pub fn mix(&self, to: &Palette, k: f32) -> Palette {
        let m = |a: Color32, b: Color32| {
            let (a, b) = (a.to_array(), b.to_array());
            let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
            Color32::from_rgba_premultiplied(l(a[0], b[0]), l(a[1], b[1]), l(a[2], b[2]), l(a[3], b[3]))
        };
        Palette {
            bg: m(self.bg, to.bg),
            panel: m(self.panel, to.panel),
            pill: m(self.pill, to.pill),
            pill_hover: m(self.pill_hover, to.pill_hover),
            text: m(self.text, to.text),
            text_dim: m(self.text_dim, to.text_dim),
            border: m(self.border, to.border),
            accent: m(self.accent, to.accent),
            accent2: m(self.accent2, to.accent2),
            effect: if k < 0.5 { self.effect } else { to.effect },
            dark: if k < 0.5 { self.dark } else { to.dark },
        }
    }
}

/// The theme in use (ready-made or the person's own), if one is chosen.
pub fn active_theme(s: &Settings) -> Option<crate::desktop::themes::Theme> {
    if s.theme_id.is_empty() {
        return None;
    }
    crate::desktop::themes::find(&s.theme_id, &s.custom_themes)
}

pub fn palette(s: &Settings) -> Palette {
    if let Some(t) = active_theme(s) {
        return Palette {
            bg: t.bg.0,
            panel: t.panel.0,
            pill: t.pill.0,
            pill_hover: t.pill_hover.0,
            text: t.text.0,
            text_dim: t.text_dim.0,
            border: t.border.0,
            accent: t.accent.0,
            accent2: t.accent2.0,
            effect: if s.animations { t.effect } else { crate::desktop::themes::Effect::None },
            dark: t.dark,
        };
    }
    let accent = s.accent.color();
    let accent2 = Color32::from_rgb(0x3a, 0x6f, 0xe0);
    let effect = crate::desktop::themes::Effect::None;
    match s.theme {
        ThemeKind::Dark => Palette {
            bg: Color32::from_rgb(0x0b, 0x14, 0x2b),
            panel: Color32::from_rgb(0x10, 0x1c, 0x38),
            pill: Color32::from_rgb(0x1a, 0x28, 0x4a),
            pill_hover: Color32::from_rgb(0x24, 0x35, 0x5e),
            text: Color32::from_rgb(0xf5, 0xf7, 0xfa),
            text_dim: Color32::from_rgb(0xb8, 0xc4, 0xd6),
            border: Color32::from_rgb(0x2a, 0x3a, 0x62),
            accent,
            accent2,
            effect,
            dark: true,
        },
        ThemeKind::Light => Palette {
            bg: Color32::from_rgb(0xee, 0xf1, 0xf5),
            panel: Color32::from_rgb(0xf7, 0xf9, 0xfb),
            pill: Color32::from_rgb(0xff, 0xff, 0xff),
            pill_hover: Color32::from_rgb(0xe3, 0xe9, 0xf0),
            text: Color32::from_rgb(0x18, 0x23, 0x32),
            text_dim: Color32::from_rgb(0x46, 0x55, 0x68),
            border: Color32::from_rgb(0xd3, 0xdb, 0xe5),
            accent,
            accent2,
            effect,
            dark: false,
        },
    }
}

// ---------------------------------------------------------------- live stats

pub struct Stats {
    sys: sysinfo::System,
    nets: sysinfo::Networks,
    last: Instant,
    pub memory_mb: f64,
    pub down_bytes_per_sec: f64,
    /// Luzzu + Servo (memory MB, CPU %, processes)
    pub servo: (f64, f32, usize),
    /// Edge engine helpers, if any tab uses Edge
    pub edge: (f64, f32, usize),
    cpus: usize,
}

impl Stats {
    pub fn new() -> Self {
        let mut s = Self {
            sys: sysinfo::System::new(),
            nets: sysinfo::Networks::new_with_refreshed_list(),
            last: Instant::now() - Duration::from_secs(5),
            memory_mb: 0.0,
            down_bytes_per_sec: 0.0,
            servo: (0.0, 0.0, 0),
            edge: (0.0, 0.0, 0),
            cpus: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        };
        s.tick();
        s
    }

    /// Refresh at most once per second. Returns true if values changed.
    pub fn tick(&mut self) -> bool {
        let elapsed = self.last.elapsed();
        if elapsed < Duration::from_secs(2) {
            return false;
        }
        self.last = Instant::now();

        // Memory: this process plus its child processes (Servo runs content in helpers).
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate};
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            // Linux lists every thread too, each with the whole memory: leave those out.
            ProcessRefreshKind::nothing().with_memory().with_cpu().without_tasks(),
        );
        // Everything Luzzu started: this process and all its children's children.
        let mut family: std::collections::HashSet<sysinfo::Pid> = Default::default();
        if let Ok(me) = sysinfo::get_current_pid() {
            family.insert(me);
            loop {
                let before = family.len();
                for (pid, p) in self.sys.processes() {
                    if p.thread_kind().is_none() && p.parent().is_some_and(|pp| family.contains(&pp)) {
                        family.insert(*pid);
                    }
                }
                if family.len() == before {
                    break;
                }
            }
        }
        let cpus = self.cpus.max(1) as f32;
        let (mut s, mut e) = ((0u64, 0f32, 0usize), (0u64, 0f32, 0usize));
        for pid in &family {
            if let Some(p) = self.sys.process(*pid) {
                let edge = p.name().to_string_lossy().to_lowercase().contains("msedgewebview2");
                let slot = if edge { &mut e } else { &mut s };
                slot.0 += p.memory();
                slot.1 += p.cpu_usage() / cpus;
                slot.2 += 1;
            }
        }
        let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
        self.servo = (mb(s.0), s.1, s.2);
        self.edge = (mb(e.0), e.1, e.2);
        self.memory_mb = mb(s.0 + e.0);

        // Speed: bytes received on all network adapters since last tick.
        self.nets.refresh(true);
        let received: u64 = self.nets.values().map(|n| n.received()).sum();
        self.down_bytes_per_sec = received as f64 / elapsed.as_secs_f64();
        true
    }

    pub fn memory_text(&self) -> String {
        if self.memory_mb >= 1024.0 {
            format!("{:.1} GB", self.memory_mb / 1024.0)
        } else {
            format!("{:.0} MB", self.memory_mb)
        }
    }

    pub fn speed_text(&self) -> String {
        let b = self.down_bytes_per_sec;
        if b >= 1024.0 * 1024.0 {
            format!("{:.1} MB/s", b / (1024.0 * 1024.0))
        } else {
            format!("{:.0} KB/s", b / 1024.0)
        }
    }
}

// ---------------------------------------------------------------- ad blocker

static ADBLOCK_ON: AtomicBool = AtomicBool::new(true);
static PARSED: Mutex<Option<adblock::lists::FilterSet>> = Mutex::new(None);
static BLOCKED: OnceLock<Mutex<HashMap<String, usize>>> = OnceLock::new();

thread_local! {
    static ENGINE: std::cell::RefCell<Option<adblock::Engine>> = const { std::cell::RefCell::new(None) };
}

/// Read the filter lists on a background thread so start-up stays fast.
pub fn start_adblock(enabled: bool) {
    ADBLOCK_ON.store(enabled, Ordering::Relaxed);
    std::thread::spawn(|| {
        let mut set = adblock::lists::FilterSet::new(false);
        let opts = adblock::lists::ParseOptions::default();
        set.add_filter_list(include_str!("../adblock/easylist.txt").to_owned(), opts.clone());
        set.add_filter_list(include_str!("../adblock/easyprivacy.txt").to_owned(), opts);
        if let Ok(mut p) = PARSED.lock() {
            *p = Some(set);
        }
    });
}

pub fn set_adblock(enabled: bool) {
    ADBLOCK_ON.store(enabled, Ordering::Relaxed);
}

/// Should this sub-resource be blocked? `page` is the main page URL (the tab key).
pub fn should_block(url: &str, page: &str, kind: &str) -> bool {
    if !ADBLOCK_ON.load(Ordering::Relaxed) {
        return false;
    }
    let Ok(req) = adblock::request::Request::new(url, page, kind, "GET") else {
        return false;
    };
    let blocked = ENGINE.with(|cell| {
        let mut engine = cell.borrow_mut();
        if engine.is_none() {
            let set = PARSED.lock().ok().and_then(|mut p| p.take());
            if let Some(set) = set {
                *engine = Some(adblock::Engine::new_with_filter_set(set));
            }
        }
        engine
            .as_ref()
            .map(|e| {
                let r = e.check_network_request(&req);
                r.important || (r.filter.is_some() && r.exception.is_none())
            })
            .unwrap_or(false)
    });
    if blocked {
        let map = BLOCKED.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(mut m) = map.lock() {
            *m.entry(page_key(page)).or_insert(0) += 1;
        }
    }
    blocked
}

fn page_key(page: &str) -> String {
    url::Url::parse(page)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default()
}

pub fn blocked_count(page: &str) -> usize {
    BLOCKED
        .get()
        .and_then(|m| m.lock().ok().map(|m| m.get(&page_key(page)).copied().unwrap_or(0)))
        .unwrap_or(0)
}

pub fn reset_blocked(page: &str) {
    if let Some(m) = BLOCKED.get() {
        if let Ok(mut m) = m.lock() {
            m.remove(&page_key(page));
        }
    }
}

// ---------------------------------------------------------------- history

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Visit {
    pub url: String,
    pub title: String,
    /// Seconds since 1970.
    pub when: u64,
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn history_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("Luzzu").join("history.json"))
}

pub struct History {
    pub visits: Vec<Visit>,
    dirty: bool,
}

impl History {
    pub fn load() -> Self {
        let visits = history_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self { visits, dirty: false }
    }

    /// Write to disk. In auto-delete "on close" mode nothing is written at all.
    pub fn save(&mut self, s: &Settings) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let Some(p) = history_path() else { return };
        let keep_on_disk = match s.history_mode {
            HistoryMode::Keep => true,
            HistoryMode::Off => false,
            HistoryMode::AutoDelete => s.history_secs > 0,
        };
        if !keep_on_disk || self.visits.is_empty() {
            let _ = std::fs::remove_file(p);
            return;
        }
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string(&self.visits) {
            let _ = std::fs::write(p, text);
        }
    }

    pub fn record(&mut self, s: &Settings, url: &str, title: &str) {
        if s.history_mode == HistoryMode::Off || url.starts_with("servo:") || url.is_empty() {
            return;
        }
        // Same page again right away: just update the title.
        if let Some(last) = self.visits.last_mut() &&
            last.url == url
        {
            if !title.is_empty() && last.title != title {
                last.title = title.to_owned();
                self.dirty = true;
            }
            return;
        }
        self.visits.push(Visit {
            url: url.to_owned(),
            title: title.to_owned(),
            when: now_secs(),
        });
        if self.visits.len() > 5000 {
            self.visits.drain(0..500);
        }
        self.dirty = true;
    }

    /// Remove what the settings say must go. Returns true if anything was removed.
    pub fn prune(&mut self, s: &Settings) -> bool {
        let before = self.visits.len();
        match s.history_mode {
            HistoryMode::Off => self.visits.clear(),
            HistoryMode::AutoDelete if s.history_secs > 0 => {
                let cutoff = now_secs().saturating_sub(s.history_secs);
                self.visits.retain(|v| v.when >= cutoff);
            },
            _ => {},
        }
        let removed = self.visits.len() != before;
        if removed {
            self.dirty = true;
        }
        removed
    }

    pub fn clear(&mut self) {
        self.visits.clear();
        self.dirty = true;
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.visits.len() {
            self.visits.remove(index);
            self.dirty = true;
        }
    }
}

pub fn time_ago(when: u64) -> String {
    let d = now_secs().saturating_sub(when);
    match d {
        0..=59 => "just now".to_owned(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86399 => format!("{} h ago", d / 3600),
        _ => format!("{} days ago", d / 86400),
    }
}

// ---------------------------------------------------------------- favourites

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Favorite {
    pub url: String,
    pub title: String,
}

fn favorites_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("Luzzu").join("favorites.json"))
}

pub struct Favorites {
    pub items: Vec<Favorite>,
}

impl Favorites {
    pub fn load() -> Self {
        let items = favorites_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| {
                [
                    ("https://www.google.com/", "Google"),
                    ("https://www.youtube.com/", "YouTube"),
                    ("https://timesofmalta.com/", "Times of Malta"),
                    ("https://en.wikipedia.org/", "Wikipedia"),
                    ("https://github.com/", "GitHub"),
                    ("https://claude.ai/", "Claude"),
                ]
                .iter()
                .map(|(u, t)| Favorite { url: u.to_string(), title: t.to_string() })
                .collect()
            });
        Self { items }
    }

    pub fn save(&self) {
        if let Some(p) = favorites_path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(s) = serde_json::to_string_pretty(&self.items) {
                let _ = std::fs::write(p, s);
            }
        }
    }

    fn key(url: &str) -> String {
        url.trim_end_matches('/').replace("://www.", "://")
    }

    pub fn contains(&self, url: &str) -> bool {
        let k = Self::key(url);
        self.items.iter().any(|f| Self::key(&f.url) == k)
    }

    /// Add the page if it is not a favourite, remove it if it is. Returns true if now a favourite.
    pub fn toggle(&mut self, url: &str, title: &str) -> bool {
        let k = Self::key(url);
        if let Some(i) = self.items.iter().position(|f| Self::key(&f.url) == k) {
            self.items.remove(i);
            self.save();
            false
        } else {
            let title = if title.is_empty() {
                url::Url::parse(url)
                    .ok()
                    .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_owned()))
                    .unwrap_or_else(|| url.to_owned())
            } else {
                title.chars().take(40).collect()
            };
            self.items.push(Favorite { url: url.to_owned(), title });
            self.save();
            true
        }
    }
}


/// GStreamer's video-call plugins are there (needed before pages may use WebRTC).
pub fn has_webrtc() -> bool {
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("GST_PLUGIN_PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if cfg!(windows) {
        return dirs.iter().any(|d| d.join("gstwebrtc.dll").exists());
    }
    for d in ["/usr/lib/gstreamer-1.0", "/usr/lib64/gstreamer-1.0", "/usr/lib/x86_64-linux-gnu/gstreamer-1.0", "/usr/lib/aarch64-linux-gnu/gstreamer-1.0"] {
        dirs.push(d.into());
    }
    // webrtcbin also needs libnice's plugin to start.
    ["libgstwebrtc.so", "libgstnice.so"].iter().all(|f| dirs.iter().any(|d| d.join(f).exists()))
}

/// Find Luzzu's GStreamer (media\gst\Library next to or above the exe) and tell
/// Windows and GStreamer where it is, so sound and video work without setup.
pub fn setup_media_env() {
    let Ok(exe) = std::env::current_exe() else { return };
    // Release package: GStreamer's DLLs sit next to Luzzu.exe, its plugins in gst-plugins\.
    if let Some(dir) = exe.parent() {
        let plugins = dir.join("gst-plugins");
        if plugins.is_dir() {
            // SAFETY: called first thing in main, before any other threads start.
            unsafe {
                std::env::set_var("GST_PLUGIN_PATH", &plugins);
                std::env::set_var("GST_PLUGIN_SYSTEM_PATH", &plugins);
            }
            return;
        }
    }
    // Linux uses the system's GStreamer.
    if cfg!(not(windows)) {
        return;
    }
    for dir in exe.ancestors().skip(1) {
        for lib in [dir.join("media").join("gst").join("Library"), dir.join("gstreamer")] {
            let bin = lib.join("bin");
            if bin.join("gstreamer-1.0-0.dll").exists() {
                let path = std::env::var_os("PATH").unwrap_or_default();
                let mut parts = vec![bin.clone()];
                parts.extend(std::env::split_paths(&path));
                // SAFETY: called first thing in main, before any other threads start.
                unsafe {
                    if let Ok(joined) = std::env::join_paths(parts) {
                        std::env::set_var("PATH", joined);
                    }
                    std::env::set_var("GST_PLUGIN_PATH", lib.join("lib").join("gstreamer-1.0"));
                    std::env::set_var("GST_PLUGIN_SYSTEM_PATH", lib.join("lib").join("gstreamer-1.0"));
                }
                return;
            }
        }
    }
}
