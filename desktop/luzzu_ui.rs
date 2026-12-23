/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/* Luzzu user interface: top bar, tab cards, comfort light, settings. */

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, CornerRadius, FontId, Order, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};
use servo::{LoadStatus, WebView, WebViewId};

use crate::desktop::vision;
use crate::desktop::luzzu::{Pin, PinAction, self, Accent, History, HistoryMode, Palette, Settings, Stats, TabPlace, ThemeKind};
use crate::running_app_state::UserInterfaceCommand;
use crate::window::ServoShellWindow;

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Popup {
    None,
    Comfort,
    Settings,
    MoveTabs,
    History,
    AddOns,
    Usage,
    Engines,
    NowPlaying,
    Privacy,
    Ai,
    Family,
}

#[derive(Clone, Copy)]
pub enum Icon {
    Back,
    Forward,
    Reload,
    Stop,
    Plus,
    Close,
    Sun,
    Shield,
    Gear,
    Lock,
    Layout,
    Clock,
    Eye,
    Speaker,
    Pause,
    Play,
    ZoomIn,
    ZoomOut,
    Lens,
    Ruler,
    Snow,
    Camera,
    Scissors,
    Record,
    Mic,
    Puzzle,
    Sparkle,
}

pub struct LuzzuUi {
    pub settings: Settings,
    pub stats: Stats,
    pub popup: Popup,
    popup_anchor: Pos2,
    logo: Option<egui::TextureHandle>,
    thumbs_pending: Rc<RefCell<HashMap<WebViewId, egui::ColorImage>>>,
    thumbs: HashMap<WebViewId, egui::TextureHandle>,
    last_capture: Instant,
    capture_in_flight: Rc<RefCell<bool>>,
    applied_zoom: HashMap<WebViewId, f32>,
    /// Screen areas drawn over the web page (popups); mouse there goes to the interface.
    pub overlay_rects: Vec<Rect>,
    pub history: History,
    last_seen: HashMap<WebViewId, (String, String)>,
    history_query: String,
    last_history_save: Instant,
    last_popup_rect: Option<Rect>,
    // Luzzu tools ring
    pub vision_open: bool,
    vision_center: Pos2,
    pub reading: Reading,
    pub ruler: bool,
    pub lens: bool,
    lens_frozen: bool,
    lens_zoom: f32,
    lens_tex: Option<egui::TextureHandle>,
    lens_pending: Rc<RefCell<Option<egui::ColorImage>>>,
    lens_busy: Rc<RefCell<bool>>,
    lens_last: Instant,
    toast: Rc<RefCell<Option<(String, Instant)>>>,
    pub pointer: Option<Pos2>,
    pub favorites: luzzu::Favorites,
    addon_mgr: crate::desktop::addons::AddOnManager,
    addons_synced_once: bool,
    addons_reload_pending: bool,
    /// Tabs switched to the optional Edge engine.
    edges: HashMap<WebViewId, crate::desktop::edge::EdgeView>,
    /// The Luzzu window (Edge draws inside it).
    pub hwnd: isize,
    /// Tabs the person switched back to Servo by hand (the site list won't override).
    servo_chosen: std::collections::HashSet<WebViewId>,
    /// Pages already handed to another program (so it happens once).
    handed_off: std::collections::HashSet<String>,
    /// Tabs playing a stream with VLC inside Luzzu.
    vlcs: HashMap<WebViewId, crate::desktop::vlc::VlcView>,
    /// Video full screen (the window follows this).
    pub fullscreen: bool,
    pub fullscreen_applied: bool,
    /// VLC waiting to start (tab, stream, page, when, tries left).
    vlc_pending: Option<(WebViewId, String, String, Instant, u8)>,
    /// Best working stream server, found by a helper thread.
    vlc_checked: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    /// Reloading the page to get a fresh stream link for VLC (tab, page, tries left).
    vlc_refetch: Option<(WebViewId, String, u8)>,
    reload_page_for_vlc: Option<String>,
    np: crate::desktop::nowplaying::NowPlaying,
    /// A website's question waiting for an answer (camera, microphone...).
    asking: Option<crate::desktop::permissions::Ask>,
    ask_remember: bool,
    /// Set when the person asks to clear cookies and site data.
    pub clear_site_data: bool,
    proxy_test: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    ai: crate::desktop::ai::Ai,
    ai_key_input: String,
    pin_input: String,
    pin_input2: String,
    pin_guard: crate::desktop::family::PinGuard,
    family_allow_input: String,
    /// Full Settings page: section shown, when it changed / opened (for animations), search.
    set_section: usize,
    set_section_at: Instant,
    set_opened_at: Instant,
    set_search: String,
    /// Drawing inside the Settings page (panels then skip their own small title).
    in_settings_page: bool,
    /// Theme fade: what is on screen, the last target, and where the fade started.
    shown_pal: Option<Palette>,
    pal_last: Option<Palette>,
    pal_fade: Option<(Palette, Instant)>,
    /// Answers from the theme file windows (they run on their own thread).
    /// Picture of the Edge page shown under a panel, so the page area is never blank white.
    edge_shot: Option<(WebViewId, egui::TextureHandle)>,
    edge_hide_since: Option<Instant>,
    /// Last download states seen, to announce changes.
    dl_seen: (usize, Vec<crate::desktop::downloads::Status>),
    /// When each download last changed, and whether its card was closed.
    dl_cards: Vec<(Instant, bool)>,
    theme_files: std::sync::Arc<std::sync::Mutex<Vec<ThemeFile>>>,
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Reading {
    Idle,
    Speaking,
    Paused,
}

impl Drop for LuzzuUi {
    fn drop(&mut self) {
        // "Delete when Luzzu closes" (and "don't save") leave nothing behind.
        if self.settings.history_mode != HistoryMode::Keep && self.settings.history_secs == 0 ||
            self.settings.history_mode == HistoryMode::Off
        {
            self.history.clear();
        }
        self.history.save(&self.settings);
    }
}

impl LuzzuUi {
    pub fn new() -> Self {
        let settings = Settings::load();
        luzzu::start_adblock(settings.adblock);
        // Safety lists (dangerous sites, extension updates) and Luzzu's own updates.
        crate::desktop::safety::start();
        crate::desktop::update::start();
        Self {
            settings,
            stats: Stats::new(),
            popup: Popup::None,
            popup_anchor: Pos2::ZERO,
            logo: None,
            thumbs_pending: Default::default(),
            thumbs: Default::default(),
            last_capture: Instant::now() - Duration::from_secs(60),
            capture_in_flight: Rc::new(RefCell::new(false)),
            applied_zoom: Default::default(),
            overlay_rects: vec![],
            history: History::load(),
            last_seen: Default::default(),
            history_query: String::new(),
            last_history_save: Instant::now(),
            last_popup_rect: None,
            vision_open: false,
            vision_center: Pos2::ZERO,
            reading: Reading::Idle,
            ruler: false,
            lens: false,
            lens_frozen: false,
            lens_zoom: 2.0,
            lens_tex: None,
            lens_pending: Default::default(),
            lens_busy: Rc::new(RefCell::new(false)),
            lens_last: Instant::now(),
            toast: Default::default(),
            pointer: None,
            favorites: luzzu::Favorites::load(),
            addon_mgr: Default::default(),
            addons_synced_once: false,
            addons_reload_pending: false,
            edges: HashMap::new(),
            hwnd: 0,
            servo_chosen: Default::default(),
            handed_off: Default::default(),
            vlcs: HashMap::new(),
            fullscreen: false,
            fullscreen_applied: false,
            vlc_pending: None,
            vlc_checked: Default::default(),
            vlc_refetch: None,
            reload_page_for_vlc: None,
            np: Default::default(),
            asking: None,
            ask_remember: true,
            clear_site_data: false,
            proxy_test: Default::default(),
            ai: Default::default(),
            ai_key_input: String::new(),
            pin_input: String::new(),
            pin_input2: String::new(),
            pin_guard: Default::default(),
            family_allow_input: String::new(),
            set_section: 0,
            set_section_at: Instant::now(),
            set_opened_at: Instant::now(),
            set_search: String::new(),
            in_settings_page: false,
            shown_pal: None,
            pal_last: None,
            pal_fade: None,
            theme_files: Default::default(),
            dl_seen: (0, vec![]),
            dl_cards: vec![],
            edge_shot: None,
            edge_hide_since: None,
        }
    }

    fn logo(&mut self, ctx: &egui::Context) -> egui::load::SizedTexture {
        let handle = self.logo.get_or_insert_with(|| {
            let bytes = include_bytes!("../luzzu_round_128.png");
            let img = image::load_from_memory(bytes)
                .map(|i| i.to_rgba8())
                .unwrap_or_else(|_| image::RgbaImage::new(1, 1));
            let size = [img.width() as usize, img.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            ctx.load_texture("luzzu-logo", color, egui::TextureOptions::LINEAR)
        });
        egui::load::SizedTexture::new(handle.id(), vec2(64.0, 64.0))
    }

    fn save(&self) {
        self.settings.save();
        crate::desktop::family::sync(&self.settings);
        write_theme_files(&self.settings);
    }

    /// The colours to draw with now: during a theme change they fade over 0.45 s.
    pub fn live_palette(&mut self, ctx: &egui::Context) -> Palette {
        let target = luzzu::palette(&self.settings);
        if self.pal_last != Some(target) {
            let from = self.shown_pal.unwrap_or(target);
            self.pal_fade = Some((from, Instant::now()));
            self.pal_last = Some(target);
        }
        let shown = match self.pal_fade {
            Some((from, at)) => {
                let k = (at.elapsed().as_secs_f32() / 0.45).min(1.0);
                if k >= 1.0 {
                    self.pal_fade = None;
                    target
                } else {
                    ctx.request_repaint();
                    from.mix(&target, 1.0 - (1.0 - k).powi(3))
                }
            },
            None => target,
        };
        self.shown_pal = Some(shown);
        shown
    }

    /// Keep Servo's page styles/scripts in step with switched-on add-ons; reload pages on change.
    pub fn sync_addons(&mut self, ucm: &servo::UserContentManager, window: &ServoShellWindow) {
        if crate::desktop::addons::sync_global(ucm, &self.settings.addons) {
            self.addons_reload_pending = true;
        }
        if self.addons_reload_pending {
            let mut done = false;
            for (_, w) in window.webviews() {
                if w.url().is_some_and(|u| u.scheme().starts_with("http")) {
                    w.reload();
                    done = true;
                }
            }
            if done {
                self.addons_reload_pending = false;
            }
        }
        self.addons_synced_once = true;
    }

    fn toggle_addon(&mut self, id: &str) {
        if let Some(i) = self.settings.addons.iter().position(|a| a == id) {
            self.settings.addons.remove(i);
        } else {
            self.settings.addons.push(id.to_owned());
        }
        self.save();
    }

    fn active_edge(&self, window: &ServoShellWindow) -> Option<&crate::desktop::edge::EdgeView> {
        let id = window.active_webview()?.id();
        self.edges.get(&id)
    }

    fn say(&self, text: impl Into<String>) {
        *self.toast.borrow_mut() = Some((text.into(), Instant::now()));
    }

    /// Switch the tab in use between Servo (light) and Edge (for streaming sites).
    fn switch_engine(&mut self, window: &ServoShellWindow) {
        if crate::desktop::family::locked() {
            self.say("Child lock is on: Edge is not allowed");
            return;
        }
        let Some(wv) = window.active_webview() else { return };
        let id = wv.id();
        if let Some(edge) = self.edges.remove(&id) {
            let url = edge.url();
            drop(edge);
            self.servo_chosen.insert(id);
            if url.starts_with("http") {
                window.queue_user_interface_command(UserInterfaceCommand::Go(url));
            }
            self.say("Servo engine (light)");
            return;
        }
        if self.hwnd == 0 {
            return;
        }
        let url = wv
            .url()
            .filter(|u| u.scheme().starts_with("http"))
            .map(|u| u.to_string())
            .unwrap_or_else(|| "https://duckduckgo.com".into());
        match crate::desktop::edge::EdgeView::new(self.hwnd, &url) {
            Ok(edge) => {
                self.edges.insert(id, edge);
                // Servo's copy of the page is no longer needed: free its memory.
                window.queue_user_interface_command(UserInterfaceCommand::Go("about:blank".into()));
                self.say("Edge engine for this tab");
            },
            Err(e) => {
                log::warn!("Edge engine failed: {e}");
                self.say("Edge engine could not start");
            },
        }
    }

    /// Lens and ruler follow the mouse over the page, so they need a redraw on every move.
    pub fn wants_pointer_redraw(&self) -> bool {
        self.ruler || self.lens
    }

    pub fn wants_frequent_repaint(&self) -> bool {
        self.settings.show_stats || self.settings.tab_place != TabPlace::Top
    }

    // ------------------------------------------------------------ per-frame upkeep

    /// Apply text size, pick up finished thumbnails, take a new thumbnail now and then.
    pub fn upkeep(&mut self, ctx: &egui::Context, window: &ServoShellWindow) {
        self.stats.tick();

        let zoom = self.settings.text_size;
        for (id, webview) in window.webviews() {
            if self.applied_zoom.get(&id) != Some(&zoom) {
                webview.set_page_zoom(zoom);
                self.applied_zoom.insert(id, zoom);
            }
        }

        for (id, webview) in window.webviews() {
            if webview.load_status() != LoadStatus::Complete {
                continue;
            }
            let url = webview.url().map(|u| u.to_string()).unwrap_or_default();
            let title = webview.page_title().unwrap_or_default();
            let seen = (url.clone(), title.clone());
            if self.last_seen.get(&id) != Some(&seen) {
                self.history.record(&self.settings, &url, &title);
                self.last_seen.insert(id, seen);
            }
        }
        self.last_seen.retain(|id, _| window.webview_by_id(*id).is_some());
        if self.history.prune(&self.settings) {
            ctx.request_repaint();
        }
        if self.last_history_save.elapsed() > Duration::from_secs(2) {
            self.history.save(&self.settings);
            self.last_history_save = Instant::now();
        }

        for (id, image) in self.thumbs_pending.borrow_mut().drain() {
            let tex = ctx.load_texture(format!("thumb-{id:?}"), image, egui::TextureOptions::LINEAR);
            self.thumbs.insert(id, tex);
        }
        let live: Vec<WebViewId> = window.webviews().into_iter().map(|(id, _)| id).collect();
        self.thumbs.retain(|id, _| live.contains(id));
        self.applied_zoom.retain(|id, _| live.contains(id));
        self.edges.retain(|id, _| live.contains(id));
        self.servo_chosen.retain(|id| live.contains(id));
        self.vlcs.retain(|id, _| live.contains(id));
        self.vlc_upkeep(ctx);
        if let Some(page) = self.reload_page_for_vlc.take() {
            window.queue_user_interface_command(UserInterfaceCommand::Go(page));
        }
        if let Some((id, page, tries)) = self.vlc_refetch.clone() &&
            window.active_webview().is_some_and(|w| w.id() == id)
        {
            if let Some(stream) = crate::desktop::externals::stream_ready(&page) {
                self.vlc_refetch = None;
                self.play_in_vlc(window, &stream, &page);
                if let Some(p) = self.vlc_pending.as_mut() {
                    p.4 = tries;
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
        // Downloads: tell the person when one starts and what the check found.
        {
            use crate::desktop::downloads::{self, Status};
            let n = downloads::CHANGES.load(std::sync::atomic::Ordering::Relaxed);
            if n != self.dl_seen.0 {
                self.dl_seen.0 = n;
                for (i, it) in downloads::list().into_iter().enumerate() {
                    if self.dl_seen.1.get(i) == Some(&it.status) {
                        continue;
                    }
                    while self.dl_cards.len() <= i {
                        self.dl_cards.push((Instant::now(), false));
                    }
                    self.dl_cards[i] = (Instant::now(), false);
                    if i < self.dl_seen.1.len() { self.dl_seen.1[i] = it.status } else { self.dl_seen.1.push(it.status) }
                }
            }
            if downloads::list().iter().any(|d| matches!(d.status, Status::Getting | Status::Checking)) {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
        for e in self.edges.values() {
            e.ensure_loaded();
        }
        EDGE_TITLES.with(|m| {
            let mut m = m.borrow_mut();
            m.clear();
            for (id, e) in &self.edges {
                m.insert(*id, e.title());
            }
            EDGE_HOSTS.with(|h| {
                let mut h = h.borrow_mut();
                h.clear();
                for (id, e) in &self.edges {
                    if let Some(host) = url::Url::parse(&e.url()).ok().and_then(|u| u.host_str().map(str::to_owned)) {
                        h.insert(*id, host);
                    }
                }
            });
            for (id, v) in &self.vlcs {
                let host = url::Url::parse(&v.page)
                    .ok()
                    .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_owned()))
                    .unwrap_or_default();
                m.insert(*id, format!("VLC · {host}"));
            }
        });
        // Child lock: no Edge, VLC or other programs (they would get round the filter).
        let locked = crate::desktop::family::locked();
        if locked && !self.vlcs.is_empty() {
            self.vlcs.clear();
        }
        if (!self.settings.edge_enabled || locked) && !self.edges.is_empty() {
            if let Some(url) = self.active_edge(window).map(|e| e.url()) &&
                url.starts_with("http")
            {
                window.queue_user_interface_command(UserInterfaceCommand::Go(url));
            }
            self.edges.clear();
        }
        self.now_playing_upkeep(window);
        // Sites set to "always VLC": play the stream inside Luzzu once the page reveals it.
        if !locked &&
            let Some(wv) = window.active_webview() &&
            !self.vlcs.contains_key(&wv.id()) &&
            !self.edges.contains_key(&wv.id()) &&
            let Some(url) = wv.url().filter(|u| u.scheme().starts_with("http")) &&
            let Some(host) = url.host_str().map(|h| h.trim_start_matches("www.").to_owned()) &&
            self.settings.external_sites.iter().any(|(h, p)| *h == host && p == "vlc") &&
            !self.handed_off.contains(url.as_str()) &&
            crate::desktop::externals::stream_for(url.as_str()).is_some() &&
            let Some(stream) = crate::desktop::externals::stream_ready(url.as_str()).or_else(|| {
                // Only a radio so far: look again soon.
                ctx.request_repaint_after(Duration::from_secs(1));
                None
            })
        {
            self.handed_off.insert(url.to_string());
            self.play_in_vlc(window, &stream, url.as_str());
        }
        // Sites the person chose to always hand to another program.
        if !locked &&
            let Some(wv) = window.active_webview() &&
            !self.edges.contains_key(&wv.id()) &&
            let Some(url) = wv.url().filter(|u| u.scheme().starts_with("http")) &&
            let Some(host) = url.host_str().map(|h| h.trim_start_matches("www.").to_owned()) &&
            let Some((_, prog)) = self.settings.external_sites.iter().find(|(h, p)| *h == host && p != "vlc").cloned() &&
            self.handed_off.insert(url.to_string())
        {
            if crate::desktop::externals::open(&prog, url.as_str()) {
                self.say(format!("Opened in {}", crate::desktop::externals::name_of(&prog)));
                window.queue_user_interface_command(UserInterfaceCommand::Back);
            }
        }
        // No Edge engine here (Linux): say once that a hard site may need another browser.
        if cfg!(not(windows)) &&
            !locked &&
            let Some(wv) = window.active_webview() &&
            let Some(host) = wv.url().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_owned())) &&
            (needs_edge(&host) || wv.page_title().is_some_and(|t| t.contains("Attention Required! | Cloudflare") || t.starts_with("Just a moment"))) &&
            self.handed_off.insert(format!("hint:{host}"))
        {
            self.say("This site may not work well here yet. Click “Servo” to open it with another program");
        }
        // Banks, payments and sign-in pages get Edge's sandbox on Windows. Here, say it once per site.
        if cfg!(not(windows)) &&
            !locked &&
            let Some(url) = window.active_webview().and_then(|w| w.url()) &&
            let Some(host) = url.host_str().map(|h| h.trim_start_matches("www.").to_owned()) &&
            sensitive_page(&host, url.path()) &&
            self.handed_off.insert(format!("bank:{host}"))
        {
            self.say("For banks and passwords, a bigger browser is safer. Click “Servo” to open this page with it");
        }
        // Sites the person chose to always open with Edge.
        if self.settings.edge_enabled &&
            crate::desktop::edge::available() &&
            !locked &&
            let Some(wv) = window.active_webview() &&
            !self.edges.contains_key(&wv.id()) &&
            !self.servo_chosen.contains(&wv.id()) &&
            let Some(host) = wv.url().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_owned())) &&
            (self.settings.edge_sites.contains(&host) ||
                needs_edge(&host) ||
                // Banks, payments and sign-in pages: Edge's full security (sandbox, SmartScreen).
                wv.url().is_some_and(|u| sensitive_page(&host, u.path())) ||
                // Cloudflare's guard blocks Servo on many sites; Edge gets through.
                wv.page_title().is_some_and(|t| {
                    t.contains("Attention Required! | Cloudflare") || t == "Just a moment..." || t == "Just a moment…"
                }))
        {
            self.switch_engine(window);
        }

        // Pictures for the tab cards: only when cards are shown, only the tab in use,
        // at most every 5 seconds. Other tabs keep their last picture (saves energy).
        if self.settings.tab_place != TabPlace::Top &&
            self.last_capture.elapsed() > Duration::from_secs(5) &&
            !*self.capture_in_flight.borrow()
        {
            if let Some(webview) = window.active_webview() &&
                webview.load_status() == LoadStatus::Complete
            {
                self.last_capture = Instant::now();
                *self.capture_in_flight.borrow_mut() = true;
                let id = webview.id();
                let pending = self.thumbs_pending.clone();
                let flag = self.capture_in_flight.clone();
                let ctx = ctx.clone();
                webview.take_screenshot(None, move |result| {
                    *flag.borrow_mut() = false;
                    if let Ok(img) = result {
                        let w = 360u32;
                        let h = (img.height() as f32 * w as f32 / img.width().max(1) as f32)
                            .round()
                            .max(1.0) as u32;
                        let small = image::imageops::thumbnail(&img, w, h);
                        let color = egui::ColorImage::from_rgba_unmultiplied(
                            [small.width() as usize, small.height() as usize],
                            small.as_raw(),
                        );
                        pending.borrow_mut().insert(id, color);
                        ctx.request_repaint();
                    }
                });
            }
        }
    }

    // ------------------------------------------------------------ top bar

    #[allow(clippy::too_many_arguments)]
    pub fn top_bar(
        &mut self,
        ui: &mut Ui,
        window: &ServoShellWindow,
        location: &mut String,
        location_dirty: &mut bool,
        can_go_back: bool,
        can_go_forward: bool,
        load_status: LoadStatus,
        favicons: &HashMap<WebViewId, (egui::TextureHandle, egui::load::SizedTexture)>,
    ) {
        let pal = self.live_palette(ui.ctx());
        // The person's own picture behind the top bar (if their theme asks for it).
        if let Some(path) = crate::desktop::luzzu::active_theme(&self.settings).filter(|t| t.bar_picture).and_then(|t| t.picture) {
            crate::desktop::themes::paint_bar_picture(ui.painter(), ui.clip_rect(), &path);
        }
        // The theme's moving effect behind the whole top bar.
        if pal.effect != crate::desktop::themes::Effect::None {
            let t = ui.ctx().input(|i| i.time) as f32;
            crate::desktop::themes::paint_effect(ui.painter(), ui.clip_rect(), pal.effect, pal.accent, pal.accent2, pal.dark, t);
            // About 30 frames a second, and only while Luzzu is in front (saves energy).
            if ui.ctx().input(|i| i.focused) {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
            }
        }
        let logo = self.logo(ui.ctx());
        // Beside other windows Luzzu can be narrow: then the buttons get their own line.
        let narrow = ui.available_width() < 880.0;

        // Row 1: logo, name, tabs (when on top), new tab.
        ui.horizontal(|ui| {
            ui.set_height(44.0);
            ui.add_space(6.0);
            ui.add(
                egui::Image::from_texture(logo)
                    .fit_to_exact_size(vec2(34.0, 34.0))
                    .corner_radius(17.0),
            );
            ui.add_space(4.0);
            if ui.available_width() > 600.0 {
                ui.label(
                    egui::RichText::new("Luzzu")
                        .font(FontId::proportional(22.0))
                        .strong()
                        .color(pal.text),
                );
                ui.add_space(10.0);
            }
            let (sep, _) = ui.allocate_exact_size(vec2(1.0, 28.0), Sense::hover());
            ui.painter().rect_filled(sep, 0.0, pal.border);
            ui.add_space(10.0);

            if self.settings.tab_place == TabPlace::Top {
                // Leave room for the four buttons after the tabs.
                let space = (ui.available_width() - 200.0).max(60.0);
                let tab_width = (space / window.webviews().len().max(1) as f32 - 8.0).clamp(130.0, 210.0);
                egui::ScrollArea::horizontal()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .max_width(space)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (id, webview) in window.webviews() {
                                let fav = favicons.get(&id).map(|(_, t)| *t).or_else(|| site_logo(ui.ctx(), &webview));
                                tab_pill(ui, &pal, window, webview, fav, tab_width);
                            }
                        });
                    });
            } else {
                ui.label(
                    egui::RichText::new(match window.webviews().len() {
                        1 => "1 tab".to_owned(),
                        n => format!("{n} tabs"),
                    })
                        .font(FontId::proportional(15.0))
                        .color(pal.text_dim),
                );
            }
            ui.add_space(4.0);
            if small_icon_button(ui, &pal, Icon::Plus)
                .on_hover_text("New tab")
                .clicked()
            {
                window.queue_user_interface_command(UserInterfaceCommand::NewWebView);
            }
            let r = small_icon_button(ui, &pal, Icon::Layout).on_hover_text("Move tabs");
            if r.clicked() {
                self.toggle_popup(Popup::MoveTabs, r.rect);
            }
            let r = small_icon_button(ui, &pal, Icon::Puzzle).on_hover_text("Add-ons");
            if r.clicked() {
                self.toggle_popup(Popup::AddOns, r.rect);
            }
            let r = small_icon_button(ui, &pal, Icon::Sparkle).on_hover_text("AI helper");
            if r.clicked() {
                self.ai.look_once();
                self.toggle_popup(Popup::Ai, r.rect);
            }
        });

        ui.add_space(4.0);

        // Row 2: navigation, address, comfort, shield, stats, settings.
        let (can_go_back, can_go_forward) = match self.active_edge(window) {
            Some(e) => (e.can_go_back(), e.can_go_forward()),
            None => (can_go_back, can_go_forward),
        };
        if !*location_dirty && let Some(e) = self.active_edge(window) {
            *location = e.url();
        }
        if !*location_dirty &&
            let Some(v) = window.active_webview().and_then(|w| self.vlcs.get(&w.id()))
        {
            *location = v.page.clone();
        }
        ui.horizontal(|ui| {
            ui.set_height(48.0);
            ui.add_space(4.0);
            if icon_button(ui, &pal, Icon::Back, can_go_back, false)
                .on_hover_text("Back")
                .clicked()
            {
                *location_dirty = false;
                match self.active_edge(window) {
                    Some(e) => e.back(),
                    None => window.queue_user_interface_command(UserInterfaceCommand::Back),
                }
            }
            if icon_button(ui, &pal, Icon::Forward, can_go_forward, false)
                .on_hover_text("Forward")
                .clicked()
            {
                *location_dirty = false;
                match self.active_edge(window) {
                    Some(e) => e.forward(),
                    None => window.queue_user_interface_command(UserInterfaceCommand::Forward),
                }
            }
            let loading = matches!(load_status, LoadStatus::Started | LoadStatus::HeadParsed);
            let reload_icon = if loading { Icon::Stop } else { Icon::Reload };
            if icon_button(ui, &pal, reload_icon, true, false)
                .on_hover_text("Reload")
                .clicked() &&
                !loading
            {
                *location_dirty = false;
                match self.active_edge(window) {
                    Some(e) => e.reload(),
                    None => window.queue_user_interface_command(UserInterfaceCommand::Reload),
                }
            }
            ui.add_space(6.0);

            // Right-side items are laid out first (right to left), address takes the rest.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                let r = icon_button(ui, &pal, Icon::Gear, true, false).on_hover_text("Settings");
                if r.clicked() {
                    self.toggle_popup(Popup::Settings, r.rect);
                }
                let room = ui.available_width();
                if !narrow {
                    self.bar_buttons(ui, &pal, window, room);
                }
                ui.add_space(6.0);

                let eye_lit = self.vision_open || self.ruler || self.lens || self.reading != Reading::Idle;
                let page = window.active_webview().and_then(|w| w.url()).filter(|u| u.scheme().starts_with("http"));
                let star = page.as_ref().map(|u| self.favorites.contains(u.as_str()));
                let (eye, star_r, submitted) = address_pill(ui, &pal, location, location_dirty, self.settings.show_vision, eye_lit, star);
                if submitted {
                    match self.active_edge(window) {
                        Some(e) => e.navigate(location.trim()),
                        None => window.queue_user_interface_command(UserInterfaceCommand::Go(location.clone())),
                    }
                }
                if let (Some(r), Some(u)) = (star_r.as_ref(), page.as_ref()) && r.secondary_clicked() {
                    let title = window.active_webview().and_then(|w| w.page_title()).unwrap_or_default();
                    let title = if title.is_empty() { u.host_str().unwrap_or("site").to_owned() } else { title };
                    self.add_pin(
                        PinAction::Site { url: u.to_string(), title },
                        r.rect.center() + vec2(0.0, 90.0),
                        ui.ctx().content_rect(),
                    );
                }
                if let (Some(r), Some(u)) = (star_r, page.as_ref()) && r.clicked() {
                    let title = window.active_webview().and_then(|w| w.page_title()).unwrap_or_default();
                    let now = self.favorites.toggle(u.as_str(), &title);
                    *self.toast.borrow_mut() = Some((
                        if now { "Added to favourites ★".into() } else { "Removed from favourites".into() },
                        Instant::now(),
                    ));
                }
                if let Some(r) = eye && r.clicked() {
                    self.vision_open = !self.vision_open;
                    self.vision_center = r.rect.center() + vec2(-150.0, 170.0);
                    self.popup = Popup::None;
                }
            });
        });
        if narrow {
            ui.add_space(2.0);
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 46.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.add_space(4.0);
                    let room = ui.available_width();
                    self.bar_buttons(ui, &pal, window, room);
                },
            );
        }
        ui.add_space(6.0);
    }

    /// Memory, music, engine, shield, history and comfort light, right to left:
    /// beside the address, or on their own line when the window is narrow.
    fn bar_buttons(&mut self, ui: &mut Ui, pal: &Palette, window: &ServoShellWindow, room: f32) {
        if self.settings.show_stats && room > 400.0 {
            if room > 1060.0 {
                stat_chip(ui, pal, "Speed", &self.stats.speed_text(), None);
            }
            let frac = (self.stats.memory_mb / 2048.0).clamp(0.02, 1.0) as f32;
            let r = stat_chip(ui, pal, "Memory", &self.stats.memory_text(), Some(frac))
                .on_hover_text("Click to see what each engine uses");
            if r.clicked() {
                self.toggle_popup(Popup::Usage, r.rect);
            }
        }
        if let Some(t) = self.np.current.clone() {
            let art = self.np.art(ui.ctx());
            let r = now_playing_pill(ui, pal, &t, art.as_ref(), room < 1180.0).on_hover_text(
                format!("{}\n{}\nClick for controls", t.title, t.artist),
            );
            if r.clicked() {
                self.toggle_popup(Popup::NowPlaying, r.rect);
            }
        }
        {
            let on_edge = self.active_edge(window).is_some();
            let chip_logo = if on_edge { crate::desktop::proglogos::edge(ui.ctx()) } else { Some(self.logo(ui.ctx())) };
            let r = engine_chip(ui, pal, if on_edge { "Edge" } else { "Servo" }, on_edge, chip_logo)
                .on_hover_text("Engine for this tab: click to choose");
            if r.clicked() {
                self.toggle_popup(Popup::Engines, r.rect);
            }
        }
        let page = window
            .active_webview()
            .and_then(|w| w.url())
            .map(|u| u.to_string())
            .unwrap_or_default();
        let count = luzzu::blocked_count(&page);
        let r = icon_button(ui, pal, Icon::Shield, true, self.settings.adblock)
            .on_hover_text(if self.settings.adblock {
                format!("Ad blocker on: {count} blocked on this page")
            } else {
                "Ad blocker off".to_owned()
            });
        if self.settings.adblock && count > 0 {
            badge(ui, pal, r.rect, count);
        }
        if r.secondary_clicked() {
            self.add_pin(PinAction::AdBlock, r.rect.center() + vec2(0.0, 90.0), ui.ctx().content_rect());
        }
        if r.clicked() {
            self.settings.adblock = !self.settings.adblock;
            luzzu::set_adblock(self.settings.adblock);
            self.save();
        }
        let r = icon_button(ui, pal, Icon::Clock, true, false).on_hover_text("History (right-click to pin)");
        if r.secondary_clicked() {
            self.add_pin(PinAction::History, r.rect.center() + vec2(0.0, 90.0), ui.ctx().content_rect());
        }
        if r.clicked() {
            self.toggle_popup(Popup::History, r.rect);
        }
        let comfort_on = self.settings.comfort_active();
        let r = icon_button(ui, pal, Icon::Sun, true, comfort_on)
            .on_hover_text("Comfort light (right-click to pin)");
        if r.secondary_clicked() {
            self.add_pin(PinAction::Ring(8), r.rect.center() + vec2(0.0, 90.0), ui.ctx().content_rect());
        }
        if r.clicked() {
            self.toggle_popup(Popup::Comfort, r.rect);
        }
    }

    fn toggle_popup(&mut self, which: Popup, anchor: Rect) {
        if self.popup == which {
            self.popup = Popup::None;
        } else {
            self.popup = which;
            if which == Popup::Settings {
                self.set_opened_at = Instant::now();
            }
            self.popup_anchor = match which {
                Popup::MoveTabs | Popup::AddOns | Popup::Ai => anchor.left_bottom() + vec2(0.0, 8.0),
                _ => anchor.right_bottom() + vec2(0.0, 8.0),
            };
        }
    }

    // ------------------------------------------------------------ tab cards

    pub fn tab_cards(
        &mut self,
        ui: &mut Ui,
        window: &ServoShellWindow,
        favicons: &HashMap<WebViewId, (egui::TextureHandle, egui::load::SizedTexture)>,
    ) {
        let pal = self.live_palette(ui.ctx());
        let place = self.settings.tab_place;
        let frame = egui::Frame::NONE.fill(pal.bg).inner_margin(10);
        let mut show = |ui: &mut Ui| {
            egui::ScrollArea::both()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    let layout = if place == TabPlace::Bottom {
                        egui::Layout::left_to_right(egui::Align::Min)
                    } else {
                        egui::Layout::top_down(egui::Align::Min)
                    };
                    ui.with_layout(layout, |ui| {
                        ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                        for (id, webview) in window.webviews() {
                            let fav = favicons.get(&id).map(|(_, t)| *t).or_else(|| site_logo(ui.ctx(), &webview));
                            let thumb = self.thumbs.get(&id).map(|t| {
                                egui::load::SizedTexture::new(t.id(), t.size_vec2())
                            });
                            tab_card(ui, &pal, window, webview, fav, thumb);
                        }
                    });
                });
        };
        match place {
            TabPlace::Left => {
                egui::Panel::left("luzzu_cards")
                    .exact_size(256.0)
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(frame)
                    .show_inside(ui, |ui| show(ui));
            },
            TabPlace::Right => {
                egui::Panel::right("luzzu_cards")
                    .exact_size(256.0)
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(frame)
                    .show_inside(ui, |ui| show(ui));
            },
            TabPlace::Bottom => {
                egui::Panel::bottom("luzzu_cards")
                    .exact_size(196.0)
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(frame)
                    .show_inside(ui, |ui| show(ui));
            },
            TabPlace::Top => {},
        }
    }

    // ------------------------------------------------------------ overlays + popups

    /// Draw comfort light over the page, then any open popup. Call after the web page.
    pub fn overlays(&mut self, ui: &mut Ui, webview_rect: Rect, window: &ServoShellWindow) {
        self.overlay_rects.clear();
        {
            // Edge sits in its own window above the page: hide it while a Luzzu panel is open.
            let ppp = ui.ctx().pixels_per_point();
            let active = window.active_webview().map(|w| w.id());
            let hide = self.popup != Popup::None || self.vision_open || self.asking.is_some();
            let r = webview_rect;
            let full = ui.ctx().content_rect();
            let fs = self.fullscreen;
            for (id, v) in self.vlcs.iter_mut() {
                let pic = if fs && Some(*id) == active {
                    full
                } else {
                    Rect::from_min_max(r.min, pos2(r.max.x, r.max.y - 56.0))
                };
                #[cfg(not(windows))]
                if Some(*id) == active {
                    // Painted like the rest of Luzzu, so menus simply open on top of it.
                    v.paint(ui, pic);
                    self.overlay_rects.push(pic);
                }
                #[cfg(windows)]
                v.place(
                    (pic.left() * ppp).round() as i32,
                    (pic.top() * ppp).round() as i32,
                    (pic.right() * ppp).round() as i32,
                    (pic.bottom() * ppp).round() as i32,
                    Some(*id) == active && (fs || !hide),
                );
            }
            // Before hiding Edge, take a picture of its page and show that instead,
            // so the page area does not turn white while a panel is open.
            let mut edge_hidden = true;
            if let Some(e) = active.and_then(|a| self.edges.get(&a)) {
                let aid = active.unwrap();
                if !hide {
                    self.edge_hide_since = None;
                    self.edge_shot = None;
                    edge_hidden = false;
                } else if self.edge_shot.as_ref().map(|s| s.0) != Some(aid) {
                    match self.edge_hide_since {
                        None => {
                            e.capture();
                            self.edge_hide_since = Some(Instant::now());
                            edge_hidden = false;
                        },
                        Some(t0) => {
                            if let Some(png) = e.take_picture() {
                                if let Ok(img) = image::load_from_memory(&png) {
                                    let img = img.to_rgba8();
                                    let ci = egui::ColorImage::from_rgba_unmultiplied(
                                        [img.width() as usize, img.height() as usize],
                                        img.as_raw(),
                                    );
                                    let tex = ui.ctx().load_texture("edge-shot", ci, egui::TextureOptions::LINEAR);
                                    self.edge_shot = Some((aid, tex));
                                }
                            } else if t0.elapsed() < Duration::from_millis(400) {
                                // Still waiting for the picture: keep Edge on screen a moment longer.
                                edge_hidden = false;
                            }
                        },
                    }
                    ui.ctx().request_repaint_after(Duration::from_millis(16));
                }
            } else {
                self.edge_shot = None;
                self.edge_hide_since = None;
            }
            for (id, e) in self.edges.iter_mut() {
                e.place(
                    (r.left() * ppp).round() as i32,
                    (r.top() * ppp).round() as i32,
                    (r.right() * ppp).round() as i32,
                    (r.bottom() * ppp).round() as i32,
                    Some(*id) == active && !edge_hidden,
                );
            }
            if let Some((sid, tex)) = &self.edge_shot {
                if Some(*sid) == active && edge_hidden {
                    let painter = ui.ctx().layer_painter(egui::LayerId::new(Order::Background, "edge-shot".into()));
                    painter.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
            }
        }
        let ctx = ui.ctx().clone();
        let pal = self.live_palette(&ctx);
        self.download_cards(&ctx, &pal, webview_rect);

        if self.settings.comfort_active() {
            let painter = ctx.layer_painter(egui::LayerId::new(Order::Middle, "comfort".into()));
            let warm = (self.settings.comfort_warmth * 70.0) as u8;
            if warm > 0 {
                painter.rect_filled(
                    webview_rect,
                    0.0,
                    Color32::from_rgba_unmultiplied(255, 140, 30, warm),
                );
            }
            let glow = self.settings.comfort_glow;
            if glow > 0.0 {
                let screen = ctx.content_rect();
                let width = 10.0 + glow * 50.0;
                let steps = 14;
                for i in 0..steps {
                    let t = i as f32 / steps as f32;
                    let a = ((1.0 - t).powf(1.6) * (90.0 + 140.0 * glow)) as u8;
                    let inset = t * width;
                    painter.rect_stroke(
                        screen.shrink(inset),
                        0.0,
                        Stroke::new(width / steps as f32 + 0.5, Color32::from_rgba_unmultiplied(255, 150, 40, a)),
                        StrokeKind::Inside,
                    );
                }
            }
        }

        self.permission_prompt(&ctx, &pal, webview_rect, window);
        self.vlc_bar(&ctx, &pal, webview_rect, window);
        self.vision(&ctx, &pal, webview_rect, window);

        let popup = self.popup;
        if popup == Popup::None {
            self.last_popup_rect = None;
            return;
        }
        if popup == Popup::Settings {
            if self.settings_page(&ctx, &pal, webview_rect, window) {
                self.save();
            }
            return;
        }
        let width = match popup {
            Popup::MoveTabs => 220.0,
            Popup::History => 460.0,
            Popup::AddOns => 420.0,
            Popup::Usage => 380.0,
            Popup::Engines => 360.0,
            Popup::NowPlaying => 360.0,
            Popup::Privacy => 440.0,
            Popup::Ai => 460.0,
            Popup::Family => 440.0,
            _ => 340.0,
        };
        let pos = match popup {
            Popup::MoveTabs | Popup::AddOns | Popup::Ai => self.popup_anchor,
            _ => self.popup_anchor - vec2(width, 0.0),
        };
        let mut changed = false;
        let area = egui::Area::new(egui::Id::new("luzzu_popup"))
            .order(Order::Foreground)
            .fixed_pos(pos)
            .show(&ctx, |ui| {
                egui::Frame::NONE
                    .fill(pal.panel)
                    .stroke(Stroke::new(1.0, pal.border))
                    .corner_radius(16)
                    .inner_margin(18)
                    .shadow(egui::Shadow {
                        offset: [0, 8],
                        blur: 28,
                        spread: 0,
                        color: Color32::from_black_alpha(90),
                    })
                    .show(ui, |ui| {
                        ui.set_width(width - 36.0);
                        style_widgets(ui, &pal);
                        match popup {
                            Popup::Comfort => changed |= self.comfort_panel(ui, &pal),
                            Popup::Settings | Popup::Privacy | Popup::Engines | Popup::Family
                                if crate::desktop::family::locked() =>
                            {
                                self.unlock_panel(ui, &pal)
                            },
                            Popup::Family => changed |= self.family_panel(ui, &pal),
                            Popup::Settings => changed |= self.settings_panel(ui, &pal),
                            Popup::MoveTabs => changed |= self.move_panel(ui, &pal),
                            Popup::History => changed |= self.history_panel(ui, &pal, window),
                            Popup::AddOns => changed |= self.addons_panel(ui, &pal),
                            Popup::Usage => self.usage_panel(ui, &pal),
                            Popup::Engines => changed |= self.engines_panel(ui, &pal, window),
                            Popup::NowPlaying => self.now_playing_panel(ui, &pal, window),
                            Popup::Privacy => changed |= self.privacy_panel(ui, &pal),
                            Popup::Ai => changed |= self.ai_panel(ui, &pal, window),
                            Popup::None => {},
                        }
                    });
            });
        let rect = area.response.rect;
        self.overlay_rects.push(rect);
        // egui sizes popups one frame late: redraw once more whenever the size changes.
        if self.last_popup_rect != Some(rect) || changed {
            self.last_popup_rect = Some(rect);
            ctx.request_repaint();
        }

        // Click outside closes the popup.
        if ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                if !rect.contains(p) && !self.popup_anchor_hit(p) {
                    self.popup = Popup::None;
                }
            }
        }
        if changed {
            self.save();
        }
    }


    // ------------------------------------------------------------ Luzzu tools ring

    fn vision(&mut self, ctx: &egui::Context, pal: &Palette, webview_rect: Rect, window: &ServoShellWindow) {
        // Keyboard: Ctrl+Alt+Space opens the ring where the mouse is.
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::ALT, egui::Key::Space)) &&
            self.settings.show_vision
        {
            self.vision_open = !self.vision_open;
            self.vision_center = self.pointer.unwrap_or(webview_rect.center());
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.vision_open = false;
            self.lens = false;
            self.ruler = false;
        }

        self.pins(ctx, pal, window);

        let pointer = self.pointer.filter(|p| webview_rect.contains(*p));

        // Reading ruler: a bright band at the mouse, the rest of the page dimmed.
        if self.ruler && let Some(p) = pointer {
            let painter = ctx.layer_painter(egui::LayerId::new(Order::Middle, "ruler".into()));
            let band = 64.0;
            let top = Rect::from_min_max(webview_rect.min, pos2(webview_rect.max.x, (p.y - band / 2.0).max(webview_rect.min.y)));
            let bottom = Rect::from_min_max(pos2(webview_rect.min.x, (p.y + band / 2.0).min(webview_rect.max.y)), webview_rect.max);
            let dim = Color32::from_black_alpha(185);
            painter.rect_filled(top, 0.0, dim);
            painter.rect_filled(bottom, 0.0, dim);
            painter.line_segment([top.left_bottom(), top.right_bottom()], Stroke::new(2.0, pal.accent));
            painter.line_segment([bottom.left_top(), bottom.right_top()], Stroke::new(2.0, pal.accent));
        }

        // Magnifying lens: a round window showing the page bigger around the mouse.
        if self.lens {
            if let Some(img) = self.lens_pending.borrow_mut().take() {
                self.lens_tex = Some(ctx.load_texture("luzzu-lens", img, egui::TextureOptions::LINEAR));
            }
            let stale = self.lens_last.elapsed() > Duration::from_millis(700);
            if !self.lens_frozen && stale && !*self.lens_busy.borrow() &&
                let Some(webview) = window.active_webview()
            {
                self.lens_last = Instant::now();
                *self.lens_busy.borrow_mut() = true;
                let pending = self.lens_pending.clone();
                let busy = self.lens_busy.clone();
                let ctx2 = ctx.clone();
                webview.take_screenshot(None, move |result| {
                    *busy.borrow_mut() = false;
                    if let Ok(img) = result {
                        let color = egui::ColorImage::from_rgba_unmultiplied(
                            [img.width() as usize, img.height() as usize],
                            img.as_raw(),
                        );
                        *pending.borrow_mut() = Some(color);
                        ctx2.request_repaint();
                    }
                });
            }
            if !self.lens_frozen {
                ctx.request_repaint_after(Duration::from_millis(750));
            }
            if let (Some(p), Some(tex)) = (pointer, &self.lens_tex) {
                let d = 260.0;
                let lens_rect = Rect::from_center_size(p, vec2(d, d));
                let size = webview_rect.size();
                let u = (p - webview_rect.min) / size;
                let half = vec2(d / self.lens_zoom / 2.0 / size.x, d / self.lens_zoom / 2.0 / size.y);
                let uv = Rect::from_min_max(pos2(u.x - half.x, u.y - half.y), pos2(u.x + half.x, u.y + half.y));
                let layer = egui::LayerId::new(Order::Middle, "lens".into());
                let painter = ctx.layer_painter(layer);
                painter.circle_filled(p, d / 2.0 + 6.0, Color32::from_black_alpha(80));
                let mut mesh = egui::Mesh::with_texture(tex.id());
                // round lens: a fan of triangles
                let n = 64;
                let centre_idx = mesh.vertices.len() as u32;
                mesh.vertices.push(egui::epaint::Vertex { pos: p, uv: uv.center(), color: Color32::WHITE });
                for i in 0..=n {
                    let a = i as f32 / n as f32 * std::f32::consts::TAU;
                    let dir = vec2(a.cos(), a.sin());
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: p + dir * d / 2.0,
                        uv: uv.center() + vec2(dir.x * half.x, dir.y * half.y),
                        color: Color32::WHITE,
                    });
                    if i > 0 {
                        mesh.indices.extend_from_slice(&[centre_idx, centre_idx + i as u32, centre_idx + i as u32 + 1]);
                    }
                }
                painter.add(Shape::mesh(mesh));
                painter.circle_stroke(p, d / 2.0, Stroke::new(3.0, pal.accent));
                let _ = lens_rect;
                painter.text(
                    p + vec2(0.0, d / 2.0 - 16.0),
                    Align2::CENTER_CENTER,
                    format!("{:.1}×{}", self.lens_zoom, if self.lens_frozen { "  frozen" } else { "" }),
                    FontId::proportional(13.0),
                    Color32::WHITE,
                );
            }
        }

        // While the mic listens, keep a note on screen; show any mic problem once.
        if crate::desktop::listen::is_on() {
            let stage = *crate::desktop::listen::STAGE.lock().unwrap();
            let msg = if stage.is_empty() { "🎤 Starting the mic…" } else { stage };
            *self.toast.borrow_mut() = Some((format!("{msg}   (click the mic again to stop)"), Instant::now()));
            ctx.request_repaint_after(Duration::from_millis(300));
        } else if let Some(problem) = crate::desktop::listen::PROBLEM.lock().unwrap().take() {
            *self.toast.borrow_mut() = Some((format!("Mic: {problem}"), Instant::now()));
        }
        if let Some(news) = crate::desktop::update::NEWS.lock().unwrap().take() {
            *self.toast.borrow_mut() = Some((news, Instant::now()));
        }

        // Little message ("Screenshot saved") for 3 seconds.
        let toast = self.toast.borrow().clone();
        if let Some((msg, at)) = toast {
            if at.elapsed() < Duration::from_secs(3) {
                let painter = ctx.layer_painter(egui::LayerId::new(Order::Foreground, "toast".into()));
                let galley = painter.layout_no_wrap(msg, FontId::proportional(16.0), pal.text);
                let r = Rect::from_center_size(
                    pos2(webview_rect.center().x, webview_rect.max.y - 50.0),
                    galley.size() + vec2(36.0, 20.0),
                );
                painter.rect_filled(r, 20.0, pal.panel);
                painter.rect_stroke(r, 20.0, Stroke::new(1.5, pal.accent), StrokeKind::Inside);
                painter.galley(r.center() - galley.size() / 2.0, galley, pal.text);
                ctx.request_repaint_after(Duration::from_millis(500));
            } else {
                *self.toast.borrow_mut() = None;
            }
        }

        if !self.vision_open {
            return;
        }

        // The ring itself.
        let radius = 118.0;
        let size = 2.0 * radius + 70.0;
        let screen = ctx.content_rect();
        let mut c = self.vision_center;
        c.x = c.x.clamp(screen.min.x + size / 2.0, screen.max.x - size / 2.0);
        c.y = c.y.clamp(screen.min.y + size / 2.0, screen.max.y - size / 2.0);
        self.vision_center = c;
        let ring_rect = Rect::from_center_size(c, vec2(size, size));
        self.overlay_rects.push(ring_rect);

        let items = self.ring_items();
        let mut clicked: Option<usize> = None;
        let mut pin_req: Option<usize> = None;
        let mut hover_label = "Luzzu tools\n(right-click a button to pin it)";
        egui::Area::new(egui::Id::new("luzzu_ring"))
            .order(Order::Foreground)
            .fixed_pos(ring_rect.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
                let p = ui.painter();
                p.circle_filled(rect.center() + vec2(0.0, 6.0), radius + 34.0, Color32::from_black_alpha(70));
                p.circle_filled(rect.center(), radius + 32.0, pal.panel);
                p.circle_stroke(rect.center(), radius + 32.0, Stroke::new(1.5, pal.border));
                p.circle_filled(rect.center(), radius - 34.0, pal.bg);
                for (i, (icon, label, on)) in items.iter().enumerate() {
                    let a = -std::f32::consts::FRAC_PI_2 + i as f32 / items.len() as f32 * std::f32::consts::TAU;
                    let bc = rect.center() + vec2(a.cos(), a.sin()) * radius;
                    let br = Rect::from_center_size(bc, vec2(46.0, 46.0));
                    let r = ui.interact(br, egui::Id::new(("ring", i)), Sense::click());
                    let fill = if *on {
                        pal.accent
                    } else if r.hovered() {
                        pal.pill_hover
                    } else {
                        pal.pill
                    };
                    ui.painter().circle_filled(bc, 23.0, fill);
                    if r.hovered() {
                        ui.painter().circle_stroke(bc, 23.0, Stroke::new(2.0, pal.accent));
                        hover_label = label;
                    }
                    let col = if *on { Color32::WHITE } else { pal.text };
                    draw_icon(ui.painter(), br.shrink(13.0), *icon, col);
                    if r.clicked() {
                        clicked = Some(i);
                    }
                    if r.secondary_clicked() {
                        pin_req = Some(i);
                    }
                }
                // label in the middle, wrapped to fit
                let galley = ui.painter().layout(
                    hover_label.to_owned(),
                    FontId::proportional(16.0),
                    pal.text,
                    (radius - 40.0) * 2.0 - 16.0,
                );
                ui.painter().galley(
                    rect.center() - galley.size() / 2.0,
                    galley,
                    pal.text,
                );
            });

        if let Some(i) = pin_req {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 / items.len() as f32 * std::f32::consts::TAU;
            let at = c + vec2(a.cos(), a.sin()) * (radius + 90.0);
            self.add_pin(PinAction::Ring(i), at, ctx.content_rect());
        }
        if let Some(i) = clicked {
            self.ring_action(i, window, ctx);
        } else if ctx.input(|i| i.pointer.any_pressed()) &&
            let Some(p) = ctx.input(|i| i.pointer.interact_pos()) &&
            p.distance(c) > radius + 34.0
        {
            self.vision_open = false;
        }
    }

    fn ring_items(&self) -> Vec<(Icon, &'static str, bool)> {
        let reading = self.reading;
        vec![
            (Icon::Speaker, "Read aloud", reading == Reading::Speaking),
            (if reading == Reading::Paused { Icon::Play } else { Icon::Pause }, if reading == Reading::Paused { "Resume" } else { "Pause" }, reading == Reading::Paused),
            (Icon::Stop, "Stop reading", false),
            (Icon::ZoomIn, if self.lens { "Lens bigger" } else { "Bigger text" }, false),
            (Icon::ZoomOut, if self.lens { "Lens smaller" } else { "Smaller text" }, false),
            (Icon::Lens, "Magnifying lens", self.lens),
            (Icon::Snow, "Freeze lens", self.lens_frozen),
            (Icon::Ruler, "Reading ruler", self.ruler),
            (Icon::Sun, "Comfort light", self.settings.comfort_on),
            (Icon::Camera, "Screenshot of page", false),
            (Icon::Scissors, "Cut a part of the screen", false),
            (Icon::Record, "Record the screen", false),
            (Icon::Gear, "Settings", false),
            (Icon::Mic, if crate::desktop::listen::is_on() { "Listening… click to stop" } else { "Speak instead of typing" }, crate::desktop::listen::is_on()),
        ]
    }

    fn add_pin(&mut self, action: PinAction, at: Pos2, screen: Rect) {
        if self.settings.pins.iter().any(|p| p.action == action) {
            *self.toast.borrow_mut() = Some(("Already pinned".into(), Instant::now()));
            return;
        }
        let x = ((at.x - screen.min.x) / screen.width()).clamp(0.03, 0.97);
        let y = ((at.y - screen.min.y) / screen.height()).clamp(0.1, 0.95);
        self.settings.pins.push(Pin { action, x, y });
        self.save();
        *self.toast.borrow_mut() = Some(("Pinned! Drag it anywhere · right-click to unpin".into(), Instant::now()));
    }

    fn pin_look(&self, action: &PinAction) -> (Option<Icon>, String, bool) {
        match action {
            PinAction::Ring(i) => {
                let items = self.ring_items();
                items
                    .get(*i)
                    .map(|(icon, label, on)| (Some(*icon), label.to_string(), *on))
                    .unwrap_or((None, "?".into(), false))
            },
            PinAction::History => (Some(Icon::Clock), "History".into(), self.popup == Popup::History),
            PinAction::AdBlock => (Some(Icon::Shield), "Ad blocker".into(), self.settings.adblock),
            PinAction::AddOn(id) => (
                Some(Icon::Puzzle),
                crate::desktop::addons::find(id).map(|a| a.name).unwrap_or("Add-on").to_owned(),
                self.settings.addons.iter().any(|a| a == id),
            ),
            PinAction::Site { title, .. } => (None, title.clone(), false),
        }
    }

    /// Floating pins: click to use, drag to move, right-click to unpin.
    fn pins(&mut self, ctx: &egui::Context, pal: &Palette, window: &ServoShellWindow) {
        let screen = ctx.content_rect();
        let mut run: Option<PinAction> = None;
        let mut remove: Option<usize> = None;
        let mut moved = false;
        let pins = self.settings.pins.clone();
        for (idx, pin) in pins.iter().enumerate() {
            let (icon, label, on) = self.pin_look(&pin.action);
            let centre = pos2(
                screen.min.x + pin.x * screen.width(),
                screen.min.y + pin.y * screen.height(),
            );
            let d = 48.0;
            let area = egui::Area::new(egui::Id::new(("luzzu_pin", idx)))
                .order(Order::Foreground)
                .fixed_pos(centre - vec2(d / 2.0, d / 2.0))
                .show(ctx, |ui| {
                    let (rect, r) = ui.allocate_exact_size(vec2(d, d), Sense::click_and_drag());
                    let p = ui.painter();
                    p.circle_filled(rect.center() + vec2(0.0, 3.0), d / 2.0, Color32::from_black_alpha(80));
                    p.circle_filled(rect.center(), d / 2.0, if on { pal.accent } else { pal.panel });
                    p.circle_stroke(rect.center(), d / 2.0 - 1.0, Stroke::new(2.0, pal.accent));
                    match icon {
                        Some(icon) => draw_icon(p, rect.shrink(14.0), icon, if on { Color32::WHITE } else { pal.text }),
                        None => {
                            let letter = label.chars().next().unwrap_or('•').to_uppercase().to_string();
                            p.circle_filled(rect.center(), d / 2.0 - 5.0, letter_color(&label));
                            p.text(rect.center(), Align2::CENTER_CENTER, letter, FontId::proportional(20.0), Color32::WHITE);
                        },
                    }
                    r
                });
            let r = area.inner.on_hover_text(format!("{label}\nDrag to move · right-click to unpin"));
            self.overlay_rects.push(area.response.rect);
            if r.dragged() {
                let delta = r.drag_delta();
                if let Some(p) = self.settings.pins.get_mut(idx) {
                    p.x = (p.x + delta.x / screen.width()).clamp(0.02, 0.98);
                    p.y = (p.y + delta.y / screen.height()).clamp(0.02, 0.98);
                }
                ctx.request_repaint();
            }
            if r.drag_stopped() {
                moved = true;
            }
            if r.clicked() {
                run = Some(pin.action.clone());
            }
            if r.secondary_clicked() {
                remove = Some(idx);
            }
        }
        if let Some(i) = remove {
            self.settings.pins.remove(i);
            moved = true;
            *self.toast.borrow_mut() = Some(("Unpinned".into(), Instant::now()));
        }
        if moved {
            self.save();
        }
        if let Some(action) = run {
            match action {
                PinAction::Ring(i) => self.ring_action(i, window, ctx),
                PinAction::History => {
                    self.popup = if self.popup == Popup::History { Popup::None } else { Popup::History };
                    self.popup_anchor = pos2(screen.center().x + 230.0, screen.min.y + 130.0);
                },
                PinAction::AdBlock => {
                    self.settings.adblock = !self.settings.adblock;
                    luzzu::set_adblock(self.settings.adblock);
                    self.save();
                    *self.toast.borrow_mut() = Some((
                        if self.settings.adblock { "Ad blocker on".into() } else { "Ad blocker off".into() },
                        Instant::now(),
                    ));
                },
                PinAction::Site { url, .. } => {
                    window.queue_user_interface_command(UserInterfaceCommand::Go(url));
                },
                PinAction::AddOn(id) => {
                    self.toggle_addon(&id);
                    let on = self.settings.addons.contains(&id);
                    let name = crate::desktop::addons::find(&id).map(|a| a.name).unwrap_or("Add-on");
                    *self.toast.borrow_mut() = Some((
                        format!("{name}: {}", if on { "on" } else { "off" }),
                        Instant::now(),
                    ));
                },
            }
        }
    }

    fn ring_action(&mut self, i: usize, window: &ServoShellWindow, ctx: &egui::Context) {
        let webview = window.active_webview();
        match i {
            0 => {
                if let Some(w) = webview {
                    self.reading = Reading::Speaking;
                    let toast = self.toast.clone();
                    w.evaluate_javascript(vision::READ_SCRIPT, move |res| match res {
                        Ok(servo::JSValue::String(text)) if !text.trim().is_empty() => vision::speak(text),
                        _ => *toast.borrow_mut() = Some(("Nothing to read on this page".into(), Instant::now())),
                    });
                }
            },
            1 => {
                if self.reading == Reading::Paused {
                    vision::resume();
                    self.reading = Reading::Speaking;
                } else if self.reading == Reading::Speaking {
                    vision::pause();
                    self.reading = Reading::Paused;
                }
            },
            2 => {
                vision::stop();
                self.reading = Reading::Idle;
            },
            3 | 4 => {
                let up = i == 3;
                if self.lens {
                    self.lens_zoom = (self.lens_zoom + if up { 0.5 } else { -0.5 }).clamp(1.5, 6.0);
                } else {
                    self.settings.text_size = (self.settings.text_size + if up { 0.1 } else { -0.1 }).clamp(0.5, 3.0);
                    self.save();
                }
            },
            5 => {
                self.lens = !self.lens;
                self.lens_frozen = false;
                self.lens_tex = None;
                self.lens_last = Instant::now() - Duration::from_secs(5);
                if self.lens {
                    self.vision_open = false;
                }
            },
            6 => {
                if self.lens {
                    self.lens_frozen = !self.lens_frozen;
                    if !self.lens_frozen {
                        self.lens_last = Instant::now() - Duration::from_secs(5);
                    }
                }
            },
            7 => {
                self.ruler = !self.ruler;
                if self.ruler {
                    self.vision_open = false;
                }
            },
            8 => {
                self.settings.comfort_on = !self.settings.comfort_on;
                self.save();
            },
            9 => {
                if let Some(w) = webview {
                    let toast = self.toast.clone();
                    let ctx2 = ctx.clone();
                    w.take_screenshot(None, move |res| {
                        let msg = match res {
                            Ok(img) => {
                                let path = vision::screenshot_path();
                                match img.save(&path) {
                                    Ok(()) => "Screenshot saved in Pictures \\ Luzzu".to_owned(),
                                    Err(_) => "Could not save the screenshot".to_owned(),
                                }
                            },
                            Err(_) => "Could not take the screenshot".to_owned(),
                        };
                        *toast.borrow_mut() = Some((msg, Instant::now()));
                        ctx2.request_repaint();
                    });
                }
                self.vision_open = false;
            },
            10 | 11 => {
                self.vision_open = false;
                let video = i == 11;
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(250));
                    vision::snip(video);
                });
            },
            12 => {
                self.vision_open = false;
                self.popup = Popup::Settings;
                self.popup_anchor = self.vision_center;
            },
            13 => {
                // Close the wheel so the words go into the page box with the cursor.
                self.vision_open = false;
                crate::desktop::listen::toggle();
            },
            _ => {},
        }
    }

    fn popup_anchor_hit(&self, p: Pos2) -> bool {
        // The button that opened the popup sits just above the anchor point.
        let a = self.popup_anchor;
        let r = match self.popup {
            Popup::MoveTabs => Rect::from_min_size(a - vec2(0.0, 56.0), vec2(48.0, 48.0)),
            _ => Rect::from_min_size(a - vec2(48.0, 56.0), vec2(48.0, 48.0)),
        };
        r.contains(p)
    }

    fn comfort_panel(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        let s = &mut self.settings;
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(title_text("Comfort light", pal));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                changed |= switch(ui, pal, &mut s.comfort_on);
            });
        });
        divider(ui, pal);
        changed |= slider_row(ui, pal, "Edge glow", &mut s.comfort_glow, true);
        changed |= slider_row(ui, pal, "Warmth", &mut s.comfort_warmth, true);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            left_label(ui, pal, "Text size");
            if small_button(ui, pal, "−").clicked() {
                s.text_size = (s.text_size - 0.1).max(0.5);
                changed = true;
            }
            ui.add_sized([62.0, 36.0], egui::Label::new(body_text(&format!("{:.0}%", s.text_size * 100.0), pal)));
            if small_button(ui, pal, "+").clicked() {
                s.text_size = (s.text_size + 0.1).min(3.0);
                changed = true;
            }
        });
        divider(ui, pal);
        ui.horizontal(|ui| {
            ui.label(body_text("Evening schedule", pal));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                changed |= switch(ui, pal, &mut s.evening_schedule);
            });
        });
        ui.label(
            egui::RichText::new("Turns on by itself from 7 pm to 7 am")
                .font(FontId::proportional(13.0))
                .color(pal.text_dim),
        );
        changed
    }

    fn settings_panel(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        let mut changed = false;
        ui.label(title_text("Settings", pal));
        divider(ui, pal);

        ui.label(body_text("Theme", pal));
        ui.horizontal(|ui| {
            for (kind, name) in [(ThemeKind::Dark, "Dark"), (ThemeKind::Light, "Light")] {
                if segment(ui, pal, name, self.settings.theme == kind).clicked() {
                    self.settings.theme = kind;
                    changed = true;
                }
            }
        });
        ui.add_space(8.0);
        ui.label(body_text("Colour", pal));
        ui.horizontal(|ui| {
            for accent in Accent::ALL {
                let (rect, r) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
                ui.painter().circle_filled(rect.center(), 14.0, accent.color());
                if self.settings.accent == accent {
                    ui.painter()
                        .circle_stroke(rect.center(), 17.0, Stroke::new(2.5, pal.text));
                }
                if r.on_hover_text(accent.name()).clicked() {
                    self.settings.accent = accent;
                    changed = true;
                }
            }
        });
        divider(ui, pal);
        ui.horizontal(|ui| {
            ui.label(body_text("Ad blocker", pal));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if switch(ui, pal, &mut self.settings.adblock) {
                    luzzu::set_adblock(self.settings.adblock);
                    changed = true;
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label(body_text("Luzzu tools (eye button)", pal));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if switch(ui, pal, &mut self.settings.show_vision) {
                    if !self.settings.show_vision {
                        self.vision_open = false;
                        self.lens = false;
                        self.ruler = false;
                    }
                    changed = true;
                }
            });
        });
        if cfg!(windows) {
            ui.horizontal(|ui| {
                ui.label(body_text("Edge engine (TV and video)", pal));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    changed |= switch(ui, pal, &mut self.settings.edge_enabled);
                });
            });
        }
        if cfg!(windows) && self.settings.edge_enabled && !crate::desktop::edge::available() {
            ui.label(
                egui::RichText::new("Edge's engine is not installed on this PC.")
                    .font(FontId::proportional(13.0))
                    .color(pal.text_dim),
            );
        }
        ui.horizontal(|ui| {
            ui.label(body_text("Show memory and speed", pal));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                changed |= switch(ui, pal, &mut self.settings.show_stats);
            });
        });
        divider(ui, pal);
        ui.label(body_text("History", pal));
        changed |= self.history_mode_controls(ui, pal);
        divider(ui, pal);
        changed |= self.proxy_controls(ui, pal);
        divider(ui, pal);
        if segment(ui, pal, "Family and safety…", false).clicked() {
            self.popup = Popup::Family;
        }
        divider(ui, pal);
        if segment(ui, pal, "Site permissions and privacy…", false).clicked() {
            self.popup = Popup::Privacy;
        }
        divider(ui, pal);
        ui.label(body_text("Tabs position", pal));
        ui.horizontal(|ui| {
            for (place, name) in [
                (TabPlace::Top, "Top"),
                (TabPlace::Right, "Right"),
                (TabPlace::Bottom, "Bottom"),
                (TabPlace::Left, "Left"),
            ] {
                if segment(ui, pal, name, self.settings.tab_place == place).clicked() {
                    self.settings.tab_place = place;
                    self.last_capture = Instant::now() - Duration::from_secs(60);
                    changed = true;
                }
            }
        });
        changed
    }

    fn history_mode_controls(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        let mut changed = false;
        ui.horizontal(|ui| {
            for (mode, name) in [
                (HistoryMode::Keep, "Keep"),
                (HistoryMode::Off, "Don't save"),
                (HistoryMode::AutoDelete, "Auto-delete"),
            ] {
                if segment(ui, pal, name, self.settings.history_mode == mode).clicked() {
                    self.settings.history_mode = mode;
                    changed = true;
                }
            }
        });
        if self.settings.history_mode == HistoryMode::AutoDelete {
            ui.label(
                egui::RichText::new("Delete after")
                    .font(FontId::proportional(14.0))
                    .color(pal.text_dim),
            );
            ui.horizontal_wrapped(|ui| {
                for (secs, name) in [(60, "1 min"), (600, "10 min"), (3600, "1 hour"), (0, "On close")] {
                    if segment(ui, pal, name, self.settings.history_secs == secs).clicked() {
                        self.settings.history_secs = secs;
                        changed = true;
                    }
                }
            });
        }
        if changed {
            self.history.prune(&self.settings);
            self.history.save(&self.settings);
        }
        changed
    }

    fn history_panel(&mut self, ui: &mut Ui, pal: &Palette, window: &ServoShellWindow) -> bool {
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(title_text("History", pal));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if segment(ui, pal, "Clear all", false).clicked() {
                    self.history.clear();
                    self.history.save(&self.settings);
                }
            });
        });
        changed |= self.history_mode_controls(ui, pal);
        divider(ui, pal);
        ui.add(
            egui::TextEdit::singleline(&mut self.history_query)
                .hint_text("Search history")
                .font(FontId::proportional(16.0))
                .desired_width(f32::INFINITY),
        );
        ui.add_space(4.0);
        if self.settings.history_mode == HistoryMode::Off {
            ui.label(body_text("History is off. Nothing is saved.", pal));
            return changed;
        }
        let q = self.history_query.to_lowercase();
        let mut open: Option<String> = None;
        let mut remove: Option<usize> = None;
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            let mut shown = 0;
            for (i, v) in self.history.visits.iter().enumerate().rev() {
                if !q.is_empty() &&
                    !v.title.to_lowercase().contains(&q) &&
                    !v.url.to_lowercase().contains(&q)
                {
                    continue;
                }
                shown += 1;
                if shown > 200 {
                    break;
                }
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
                if r.hovered() {
                    ui.painter().rect_filled(rect, 10.0, pal.pill_hover);
                }
                let title = if v.title.is_empty() { v.url.clone() } else { v.title.clone() };
                ui.painter().text(
                    rect.left_top() + vec2(10.0, 7.0),
                    Align2::LEFT_TOP,
                    truncate(&title, 40),
                    FontId::proportional(16.0),
                    pal.text,
                );
                ui.painter().text(
                    rect.left_top() + vec2(10.0, 28.0),
                    Align2::LEFT_TOP,
                    format!("{}  ·  {}", truncate(&v.url, 42), luzzu::time_ago(v.when)),
                    FontId::proportional(12.5),
                    pal.text_dim,
                );
                let x = Rect::from_center_size(rect.right_center() - vec2(20.0, 0.0), vec2(26.0, 26.0));
                let xr = ui.interact(x, egui::Id::new(("hist_x", i)), Sense::click());
                if r.hovered() || xr.hovered() {
                    draw_icon(ui.painter(), x.shrink(7.0), Icon::Close, pal.text_dim);
                }
                if xr.clicked() {
                    remove = Some(i);
                } else if r.clicked() {
                    open = Some(v.url.clone());
                }
            }
            if shown == 0 {
                ui.label(body_text("Nothing here yet.", pal));
            }
        });
        if let Some(i) = remove {
            self.history.remove(i);
            self.history.save(&self.settings);
        }
        if let Some(url) = open {
            window.queue_user_interface_command(UserInterfaceCommand::Go(url));
            self.popup = Popup::None;
        }
        changed
    }

    fn addons_panel(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        if !self.in_settings_page {
            ui.label(title_text("Add-ons", pal));
        }
        ui.label(
            egui::RichText::new("Helpers for every website. Right-click a name to pin it.")
                .font(FontId::proportional(13.5))
                .color(pal.text_dim),
        );
        divider(ui, pal);
        let mut toggle: Option<&'static str> = None;
        let mut pin: Option<(&'static str, Pos2)> = None;
        for addon in crate::desktop::addons::ADDONS {
            let mut on = self.settings.addons.iter().any(|a| a == addon.id);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 64.0);
                    let r = ui.add(
                        egui::Label::new(body_text(addon.name, pal)).sense(Sense::click()),
                    );
                    ui.label(
                        egui::RichText::new(addon.about)
                            .font(FontId::proportional(13.0))
                            .color(pal.text_dim),
                    );
                    if r.secondary_clicked() {
                        pin = Some((addon.id, r.rect.center() + vec2(0.0, 60.0)));
                    }
                    if r.clicked() {
                        toggle = Some(addon.id);
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if switch(ui, pal, &mut on) {
                        toggle = Some(addon.id);
                    }
                });
            });
            ui.add_space(6.0);
        }
        if let Some(id) = toggle {
            self.toggle_addon(id);
        }
        if let Some((id, at)) = pin {
            self.add_pin(PinAction::AddOn(id.to_owned()), at, ui.ctx().content_rect());
        }
        false
    }

    /// Play a stream with VLC inside this tab. The web page is stopped first (many TV
    /// sites allow only one viewer per link), then VLC starts a moment later.
    fn play_in_vlc(&mut self, window: &ServoShellWindow, stream: &str, page: &str) {
        if crate::desktop::family::locked() {
            self.say("Child lock is on: VLC is not allowed");
            return;
        }
        let Some(wv) = window.active_webview() else { return };
        if !crate::desktop::vlc::available() || (cfg!(windows) && self.hwnd == 0) {
            if crate::desktop::externals::open("vlc", stream) {
                self.say("Opened in VLC");
            }
            return;
        }
        let id = wv.id();
        self.edges.remove(&id);
        window.queue_user_interface_command(UserInterfaceCommand::Go("about:blank".into()));
        self.vlc_pending = Some((id, stream.to_owned(), page.to_owned(), Instant::now(), 4));
        self.check_stream(stream);
        self.say("Starting VLC inside Luzzu…");
    }

    fn check_stream(&self, stream: &str) {
        *self.vlc_checked.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let slot = self.vlc_checked.clone();
        let stream = stream.to_owned();
        std::thread::spawn(move || {
            let best = crate::desktop::externals::pick_reachable(&stream);
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(best);
        });
    }

    /// Start (or restart) the waiting VLC player; retry once if the stream refuses.
    fn vlc_upkeep(&mut self, ctx: &egui::Context) {
        self.vlcs.values_mut().for_each(|v| v.upkeep());
        // A player that failed, or hangs while opening, gets a fresh link from the page.
        let stuck: Vec<WebViewId> = self
            .vlcs
            .iter()
            .filter(|(_, v)| v.tries_left > 0 && (v.failed() || (v.opening() && v.age() > Duration::from_secs(12))))
            .map(|(id, _)| *id)
            .collect();
        for id in stuck {
            if let Some(v) = self.vlcs.remove(&id) {
                crate::desktop::externals::forget(&v.page);
                self.vlc_refetch = Some((id, v.page.clone(), v.tries_left - 1));
                self.reload_page_for_vlc = Some(v.page.clone());
                self.say("That TV server didn't answer: trying another…");
            }
        }
        if let Some((id, stream, page, when, tries)) = self.vlc_pending.clone() {
            let checked = self.vlc_checked.lock().ok().and_then(|g| g.clone());
            let waited = when.elapsed();
            if waited < Duration::from_millis(2500) || (checked.is_none() && waited < Duration::from_secs(30)) {
                ctx.request_repaint_after(Duration::from_millis(300));
                return;
            }
            let stream = checked.unwrap_or(stream);
            self.vlc_pending = None;
            match crate::desktop::vlc::VlcView::new(self.hwnd, &stream, &page) {
                Ok(mut v) => {
                    v.tries_left = tries;
                    self.vlcs.insert(id, v);
                },
                Err(e) => {
                    log::warn!("VLC inside Luzzu failed: {e}");
                    if crate::desktop::externals::open("vlc", &stream) {
                        self.say("Opened in VLC");
                    }
                },
            }
        }
    }

    fn close_vlc(&mut self, window: &ServoShellWindow) {
        let Some(id) = window.active_webview().map(|w| w.id()) else { return };
        if let Some(v) = self.vlcs.remove(&id) {
            self.handed_off.insert(v.page.clone());
            self.fullscreen = false;
            window.queue_user_interface_command(UserInterfaceCommand::Go(v.page.clone()));
        }
    }

    /// Controls under a VLC picture: pause, volume, full screen, back to the page.
    fn vlc_bar(&mut self, ctx: &egui::Context, pal: &Palette, webview_rect: Rect, window: &ServoShellWindow) {
        let Some(id) = window.active_webview().map(|w| w.id()) else { return };
        if !self.vlcs.contains_key(&id) {
            if self.fullscreen {
                self.fullscreen = false;
            }
            return;
        }
        if self.fullscreen {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.fullscreen = false;
            }
            return;
        }
        let bar = Rect::from_min_max(pos2(webview_rect.left(), webview_rect.bottom() - 56.0), webview_rect.max);
        self.overlay_rects.push(bar);
        let mut action = 0;
        let (paused, volume, status) = self
            .vlcs
            .get(&id)
            .map(|v| (v.paused(), v.volume, v.status()))
            .unwrap_or((false, 100, ""));
        ctx.request_repaint_after(Duration::from_secs(1));
        // Beside other windows Luzzu can be narrow: keep every button in reach.
        let small = bar.width() < 780.0;
        egui::Area::new(egui::Id::new("luzzu_vlc_bar"))
            .order(Order::Foreground)
            .fixed_pos(bar.min)
            .show(ctx, |ui| {
                ui.painter().rect_filled(bar, 0.0, pal.bg);
                ui.set_max_size(bar.size());
                ui.set_min_size(bar.size());
                ui.horizontal_centered(|ui| {
                    ui.add_space(14.0);
                    ui.label(egui::RichText::new("VLC").font(FontId::proportional(15.0)).strong().color(pal.accent));
                    if !small {
                        ui.label(egui::RichText::new(status).font(FontId::proportional(13.0)).color(pal.text_dim));
                    }
                    ui.add_space(10.0);
                    if segment(ui, pal, if paused { "Play" } else { "Pause" }, false).clicked() {
                        action = 1;
                    }
                    ui.add_space(10.0);
                    ui.label(body_text(&if small { format!("{volume}%") } else { format!("Volume {volume}%") }, pal));
                    if segment(ui, pal, "−", false).clicked() {
                        action = 2;
                    }
                    if segment(ui, pal, "+", false).clicked() {
                        action = 3;
                    }
                    ui.add_space(10.0);
                    if segment(ui, pal, "Full screen", false).clicked() {
                        action = 4;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(14.0);
                        if segment(ui, pal, if small { "Back" } else { "Back to the page" }, false).clicked() {
                            action = 5;
                        }
                    });
                });
            });
        match action {
            1 => { if let Some(v) = self.vlcs.get_mut(&id) { v.toggle_pause(); } },
            2 => { if let Some(v) = self.vlcs.get_mut(&id) { let n = v.volume - 10; v.set_volume(n); } },
            3 => { if let Some(v) = self.vlcs.get_mut(&id) { let n = v.volume + 10; v.set_volume(n); } },
            4 => {
                self.fullscreen = true;
                self.say("Press Esc to leave full screen");
            },
            5 => self.close_vlc(window),
            _ => {},
        }
    }

    /// Every 2 seconds: ask each tab whether something is playing.
    fn now_playing_upkeep(&mut self, window: &ServoShellWindow) {
        use crate::desktop::nowplaying::{POLL_SCRIPT, Track, parse};
        if !self.np.due() {
            return;
        }
        let mut found = Vec::new();
        for (id, wv) in window.webviews() {
            if let Some(v) = self.vlcs.get(&id) {
                let host = url::Url::parse(&v.page)
                    .ok()
                    .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_owned()))
                    .unwrap_or_default();
                found.push(Track {
                    tab: id,
                    title: format!("{host} live"),
                    artist: "Playing with VLC".into(),
                    art: String::new(),
                    playing: !v.paused(),
                    vlc: true,
                    pos: v.time(),
                    dur: None,
                    volume: v.volume as f32 / 100.0,
                    has_meta: false,
                    host: host.clone(),
                });
                continue;
            }
            #[cfg(windows)]
            if let Some(e) = self.edges.get(&id) {
                // Edge tabs (YouTube, YouTube Music…): ask the Edge page directly.
                if let Some(r) = e.run_value(POLL_SCRIPT).as_ref().and_then(crate::desktop::nowplaying::parse_json) && r.any {
                    let host = url::Url::parse(&e.url()).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_owned())).unwrap_or_default();
                    found.push(Track {
                        tab: id,
                        title: r.title.clone(),
                        artist: r.artist.clone(),
                        art: r.art.clone(),
                        playing: r.playing,
                        vlc: false,
                        pos: r.pos,
                        dur: (r.dur > 0.0).then_some(r.dur),
                        volume: r.volume,
                        has_meta: r.has_meta,
                        host,
                    });
                }
                continue;
            }
            if !wv.url().is_some_and(|u| u.scheme().starts_with("http")) {
                self.np.reports.borrow_mut().remove(&id);
                continue;
            }
            if let Some(r) = self.np.reports.borrow().get(&id) && r.any {
                found.push(Track {
                    tab: id,
                    title: r.title.clone(),
                    artist: r.artist.clone(),
                    art: r.art.clone(),
                    playing: r.playing,
                    vlc: false,
                    pos: r.pos,
                    dur: (r.dur > 0.0).then_some(r.dur),
                    volume: r.volume,
                    has_meta: r.has_meta,
                    host: wv.url().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_owned())).unwrap_or_default(),
                });
            }
            let reports = self.np.reports.clone();
            wv.evaluate_javascript(POLL_SCRIPT, move |res| {
                if let Ok(v) = res && let Some(r) = parse(&v) {
                    reports.borrow_mut().insert(id, r);
                }
            });
        }
        let live: Vec<WebViewId> = window.webviews().into_iter().map(|(id, _)| id).collect();
        self.np.reports.borrow_mut().retain(|id, _| live.contains(id));
        self.np.choose(found);
        if self.np.current.is_none() && self.popup == Popup::NowPlaying {
            self.popup = Popup::None;
        }
    }

    /// Run a small script in the tab that is playing (Servo or Edge).
    fn np_run(&self, window: &ServoShellWindow, tab: WebViewId, js: &str) {
        #[cfg(windows)]
        if let Some(e) = self.edges.get(&tab) {
            let _ = e.run_value(js);
            return;
        }
        if let Some(wv) = window.webview_by_id(tab) {
            wv.evaluate_javascript(js, |_| {});
        }
    }

    fn np_toggle(&mut self, window: &ServoShellWindow) {
        let Some(t) = self.np.current.clone() else { return };
        if t.vlc {
            if let Some(v) = self.vlcs.get_mut(&t.tab) {
                v.toggle_pause();
            }
        } else {
            self.np_run(window, t.tab, crate::desktop::nowplaying::TOGGLE_SCRIPT);
        }
        if let Some(c) = self.np.current.as_mut() {
            c.playing = !c.playing;
        }
        self.np.last_poll = Instant::now();
    }

    /// ⏪ ⏩: previous/next song on music sites, otherwise jump 15 seconds.
    fn np_skip(&mut self, window: &ServoShellWindow, next: bool) {
        let Some(t) = self.np.current.clone() else { return };
        #[cfg(windows)]
        if self.edges.contains_key(&t.tab) {
            self.np_run(window, t.tab, &crate::desktop::nowplaying::skip_script(next));
            self.np.last_poll = Instant::now() - Duration::from_millis(1500);
            return;
        }
        let Some(wv) = window.webview_by_id(t.tab) else { return };
        if t.has_meta || t.dur.is_none() {
            wv.notify_media_session_action_event(if next {
                servo::MediaSessionActionType::NextTrack
            } else {
                servo::MediaSessionActionType::PreviousTrack
            });
        } else {
            wv.evaluate_javascript(crate::desktop::nowplaying::seek_script(if next { 15.0 } else { -15.0 }), |_| {});
            let now = self.np.position();
            if let Some(c) = self.np.current.as_mut() {
                c.pos = (now + if next { 15.0 } else { -15.0 }).max(0.0);
            }
            self.np.measured = Instant::now();
        }
        self.np.last_poll = Instant::now() - Duration::from_millis(1500);
    }

    fn np_volume(&mut self, window: &ServoShellWindow, v: f32) {
        let Some(t) = self.np.current.clone() else { return };
        if t.vlc {
            if let Some(p) = self.vlcs.get_mut(&t.tab) {
                p.set_volume((v * 100.0).round() as i32);
            }
        } else {
            self.np_run(window, t.tab, &crate::desktop::nowplaying::volume_script(v));
        }
        if let Some(c) = self.np.current.as_mut() {
            c.volume = v;
        }
    }

    /// The Now Playing card, laid out like a phone's music controls.
    fn now_playing_panel(&mut self, ui: &mut Ui, pal: &Palette, window: &ServoShellWindow) {
        let Some(t) = self.np.current.clone() else {
            ui.label(body_text("Nothing playing", pal));
            return;
        };
        let art = self.np.art(ui.ctx());
        if t.playing {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        let w = ui.available_width();

        // Picture + where it's playing + title + artist.
        ui.horizontal(|ui| {
            let (pic, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
            match &art {
                Some(tex) => {
                    egui::Image::from_texture(egui::load::SizedTexture::new(tex.id(), tex.size_vec2()))
                        .corner_radius(12.0)
                        .paint_at(ui, pic);
                },
                None => {
                    ui.painter().rect_filled(pic, 12.0, pal.pill);
                    draw_note(ui.painter(), pic.center() + vec2(0.0, 2.0), 14.0, if t.playing { pal.accent } else { pal.text_dim });
                },
            }
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.add_space(4.0);
                let src = if t.vlc { format!("VLC · {}", t.host) } else { t.host.clone() };
                ui.label(egui::RichText::new(src).font(FontId::proportional(13.0)).color(pal.accent));
                ui.label(egui::RichText::new(truncate(&t.title, 28)).font(FontId::proportional(18.0)).strong().color(pal.text));
                ui.label(egui::RichText::new(truncate(&t.artist, 34)).font(FontId::proportional(14.5)).color(pal.text_dim));
            });
        });
        ui.add_space(16.0);

        // Progress bar with times (or LIVE).
        let pos = self.np.position();
        let (bar, br) = ui.allocate_exact_size(vec2(w, 18.0), Sense::click_and_drag());
        let line = Rect::from_center_size(bar.center(), vec2(w, 4.0));
        ui.painter().rect_filled(line, 2.0, pal.border);
        let mut seek_to = None;
        match t.dur {
            Some(d) if d > 0.0 => {
                let f = (pos / d).clamp(0.0, 1.0) as f32;
                let mut done = line;
                done.set_width(line.width() * f);
                ui.painter().rect_filled(done, 2.0, pal.text);
                ui.painter().circle_filled(pos2(line.left() + line.width() * f, line.center().y), if br.hovered() || br.dragged() { 9.0 } else { 7.0 }, pal.text);
                if (br.clicked() || br.drag_stopped()) && let Some(p) = br.interact_pointer_pos() {
                    seek_to = Some(((p.x - line.left()) / line.width()).clamp(0.0, 1.0) as f64);
                }
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(clock(pos)).font(FontId::proportional(12.5)).color(pal.text_dim));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(format!("−{}", clock((d - pos).max(0.0)))).font(FontId::proportional(12.5)).color(pal.text_dim));
                    });
                });
            },
            _ => {
                ui.painter().rect_filled(line, 2.0, if t.playing { pal.accent } else { pal.border });
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(clock(pos)).font(FontId::proportional(12.5)).color(pal.text_dim));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new("LIVE").font(FontId::proportional(12.5)).strong().color(if t.playing { pal.accent } else { pal.text_dim }));
                    });
                });
            },
        }
        ui.add_space(8.0);

        // ⏪ ⏯ ⏩
        let mut act = 0;
        let can_skip = !t.vlc;
        ui.horizontal(|ui| {
            let gap = (w - 3.0 * 64.0) / 4.0;
            ui.spacing_mut().item_spacing.x = gap.max(0.0);
            ui.add_space(gap.max(0.0));
            let tip = if t.has_meta || t.dur.is_none() { ("Previous", "Next") } else { ("Back 15 seconds", "Forward 15 seconds") };
            if transport(ui, pal, 0, can_skip).on_hover_text(tip.0).clicked() && can_skip {
                act = 1;
            }
            if transport(ui, pal, if t.playing { 1 } else { 2 }, true).on_hover_text(if t.playing { "Pause" } else { "Play" }).clicked() {
                act = 2;
            }
            if transport(ui, pal, 3, can_skip).on_hover_text(tip.1).clicked() && can_skip {
                act = 3;
            }
        });
        ui.add_space(8.0);

        // Volume: 🔈 ——●—— 🔊
        let mut new_vol = None;
        ui.horizontal(|ui| {
            let (lo, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
            speaker(ui.painter(), lo.center(), 0, pal.text_dim);
            let (vb, vr) = ui.allocate_exact_size(vec2(w - 56.0, 22.0), Sense::click_and_drag());
            let vl = Rect::from_center_size(vb.center(), vec2(vb.width() - 16.0, 4.0));
            let f = t.volume.clamp(0.0, 1.0);
            ui.painter().rect_filled(vl, 2.0, pal.border);
            let mut on = vl;
            on.set_width(vl.width() * f);
            ui.painter().rect_filled(on, 2.0, pal.accent);
            ui.painter().circle_filled(pos2(vl.left() + vl.width() * f, vl.center().y), 10.0, Color32::WHITE);
            if (vr.clicked() || vr.dragged()) && let Some(p) = vr.interact_pointer_pos() {
                new_vol = Some(((p.x - vl.left()) / vl.width()).clamp(0.0, 1.0));
            }
            let (hi, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
            speaker(ui.painter(), hi.center(), 2, pal.text_dim);
        });
        ui.add_space(10.0);
        ui.vertical_centered(|ui| {
            if segment(ui, pal, "Go to this tab", false).clicked() {
                act = 4;
            }
        });

        if let Some(f) = seek_to {
            self.np_run(window, t.tab, &crate::desktop::nowplaying::seek_to_script(f));
            if let (Some(c), Some(d)) = (self.np.current.as_mut(), t.dur) {
                c.pos = d * f;
            }
            self.np.measured = Instant::now();
        }
        if let Some(v) = new_vol {
            self.np_volume(window, v);
        }
        match act {
            1 => self.np_skip(window, false),
            2 => self.np_toggle(window),
            3 => self.np_skip(window, true),
            4 => {
                window.activate_webview(t.tab);
                self.popup = Popup::None;
            },
            _ => {},
        }
    }

    /// Chrome-style question under the address bar: "site wants to use your camera".
    fn permission_prompt(&mut self, ctx: &egui::Context, pal: &Palette, webview_rect: Rect, window: &ServoShellWindow) {
        use crate::desktop::permissions;
        let live: Vec<WebViewId> = window.webviews().into_iter().map(|(id, _)| id).collect();
        permissions::drop_closed(&live);
        if self.asking.as_ref().is_some_and(|a| !live.contains(&a.webview)) {
            if let Some(a) = self.asking.take() {
                a.responder.answer(false);
            }
        }
        if self.asking.is_none() {
            self.asking = permissions::take_for(window.active_webview().map(|w| w.id()));
            self.ask_remember = true;
        }
        // Servo opens the camera but cannot show live video yet: hand camera and
        // mic sites to Edge (if the user has it switched on), which asks on its own.
        let wants_av = self
            .asking
            .as_ref()
            .is_some_and(|a| a.features.iter().any(|f| f == "camera" || f == "microphone"));
        #[cfg(windows)]
        if wants_av &&
            self.settings.edge_enabled &&
            crate::desktop::edge::available() &&
            self.hwnd != 0 &&
            window.active_webview().is_some_and(|w| !self.edges.contains_key(&w.id()))
        {
            if let Some(ask) = self.asking.take() {
                ask.responder.answer(false);
                self.switch_engine(window);
                self.say(format!("{} uses the camera or mic: opened in Edge", ask.site));
                ctx.request_repaint();
            }
            return;
        }
        let Some(ask) = &self.asking else { return };
        let site = ask.site.clone();
        let what = permissions::describe(&ask.features);
        let width = 420.0;
        let pos = webview_rect.left_top() + vec2(16.0, 10.0);
        let mut answer: Option<bool> = None;
        let area = egui::Area::new(egui::Id::new("luzzu_permission"))
            .order(Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(pal.panel)
                    .stroke(Stroke::new(1.5, pal.accent))
                    .corner_radius(16)
                    .inner_margin(18)
                    .shadow(egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(90) })
                    .show(ui, |ui| {
                        ui.set_width(width - 36.0);
                        style_widgets(ui, pal);
                        ui.label(egui::RichText::new(&site).font(FontId::proportional(17.0)).strong().color(pal.text));
                        ui.label(body_text(&format!("wants to use your {what}"), pal));
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            switch(ui, pal, &mut self.ask_remember);
                            ui.label(body_text("Remember for this site", pal));
                        });
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if segment(ui, pal, "Block", false).clicked() {
                                answer = Some(false);
                            }
                            ui.add_space(8.0);
                            if segment(ui, pal, "Allow", true).clicked() {
                                answer = Some(true);
                            }
                        });
                    });
            });
        self.overlay_rects.push(area.response.rect);
        if let Some(allow) = answer && let Some(ask) = self.asking.take() {
            if self.ask_remember {
                for f in &ask.features {
                    self.settings.site_perms.retain(|p| !(p.site == ask.site && p.feature == *f));
                    self.settings.site_perms.push(luzzu::SitePerm {
                        site: ask.site.clone(),
                        feature: f.clone(),
                        allow,
                    });
                }
                self.save();
            }
            self.say(format!("{}: {} {}", ask.site, what, if allow { "allowed" } else { "blocked" }));
            ask.responder.answer(allow);
            ctx.request_repaint();
        }
    }

    /// Your own VPN / proxy: address, on/off, and a test that shows where you appear to be.
    fn proxy_controls(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        static AT_START: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        let at_start = AT_START.get_or_init(|| self.settings.active_proxy()).clone();
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(body_text("VPN / proxy (your own)", pal));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                changed |= switch(ui, pal, &mut self.settings.proxy_on);
            });
        });
        let edit = ui.add(
            egui::TextEdit::singleline(&mut self.settings.proxy)
                .hint_text("e.g. socks5://host:1080 or http://host:8080")
                .font(FontId::proportional(15.0))
                .desired_width(f32::INFINITY),
        );
        changed |= edit.lost_focus();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if segment(ui, pal, "Test", false).clicked() {
                let proxy = self.settings.proxy.trim().to_owned();
                let proxy = if proxy.is_empty() || proxy.contains("://") { proxy } else { format!("http://{proxy}") };
                let out = self.proxy_test.clone();
                *out.lock().unwrap() = Some("Testing…".into());
                std::thread::spawn(move || {
                    let mut cmd = std::process::Command::new("curl");
                    cmd.args(["-s", "-m", "12", "https://ipinfo.io/json"]);
                    if !proxy.is_empty() {
                        cmd.args(["-x", &proxy]);
                    }
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        cmd.creation_flags(0x0800_0000);
                    }
                    let text = match cmd.output() {
                        Ok(o) if o.status.success() => {
                            let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap_or_default();
                            let g = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("?").to_owned();
                            format!("✔ Sites see you in {}, {} ({})", g("city"), g("country"), g("ip"))
                        },
                        _ => "✘ Could not connect through this proxy".into(),
                    };
                    *out.lock().unwrap() = Some(text);
                });
            }
            if let Some(t) = self.proxy_test.lock().unwrap().clone() {
                if t.starts_with("Testing") {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
                }
                ui.label(body_text(&t, pal));
            }
        });
        if self.settings.active_proxy() != at_start {
            ui.label(body_text("Restart Luzzu to use the new setting.", pal));
        }
        changed
    }

    /// AI helper: summarise or ask about this page with the user's own Ollama.
    fn ai_panel(&mut self, ui: &mut Ui, pal: &Palette, window: &ServoShellWindow) -> bool {
        use std::sync::atomic::Ordering;
        let mut changed = false;
        if !self.in_settings_page {
            ui.label(title_text("AI helper", pal));
        }
        // Which AI: the user's own Ollama (default), or Claude / ChatGPT with their own key.
        ui.horizontal(|ui| {
            for (id, name) in [("ollama", "On my PC"), ("claude", "Claude"), ("openai", "ChatGPT")] {
                if segment(ui, pal, name, self.settings.ai_provider == id).clicked() && self.settings.ai_provider != id {
                    self.settings.ai_provider = id.to_owned();
                    self.ai_key_input.clear();
                    changed = true;
                }
                ui.add_space(4.0);
            }
        });
        ui.add_space(8.0);
        let provider = self.settings.ai_provider.clone();
        let mut model = String::new();
        if provider == "claude" || provider == "openai" {
            let (company, has_key) = if provider == "claude" {
                ("Anthropic", !self.settings.ai_claude_key.is_empty())
            } else {
                ("OpenAI", !self.settings.ai_openai_key.is_empty())
            };
            ui.label(body_text(&format!("Uses your own {company} key. The page text and your question go to {company}."), pal));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.ai_key_input)
                        .password(true)
                        .hint_text(if has_key { "Key saved ✔  (paste a new one to change)" } else { "Paste your API key" })
                        .font(FontId::proportional(15.0))
                        .desired_width(ui.available_width() - 150.0),
                );
                if segment(ui, pal, "Save", true).clicked() && !self.ai_key_input.trim().is_empty() {
                    let locked = crate::desktop::ai::lock_key(self.ai_key_input.trim());
                    if provider == "claude" { self.settings.ai_claude_key = locked } else { self.settings.ai_openai_key = locked }
                    self.ai_key_input.clear();
                    changed = true;
                    self.say("Key saved and locked on this PC");
                }
                if has_key && segment(ui, pal, "Remove", false).clicked() {
                    if provider == "claude" { self.settings.ai_claude_key.clear() } else { self.settings.ai_openai_key.clear() }
                    changed = true;
                    self.say("Key removed");
                }
            });
            ui.horizontal(|ui| {
                ui.label(body_text("Model", pal));
                let m = if provider == "claude" { &mut self.settings.ai_claude_model } else { &mut self.settings.ai_openai_model };
                changed |= ui
                    .add(egui::TextEdit::singleline(m).font(FontId::proportional(15.0)).desired_width(260.0))
                    .lost_focus();
                model = m.clone();
            });
            if !has_key {
                ui.add_space(6.0);
                ui.label(body_text("Add a key to use this. Or choose On my PC (free, private).", pal));
                return changed;
            }
        } else {
            ui.label(body_text("Runs on your PC with Ollama. Only Search web goes online: your search words go to DuckDuckGo.", pal));
            ui.add_space(8.0);
            if self.ai.url.lock().unwrap().is_none() {
                ui.label(body_text("Looking for Ollama… If it is not running, start it and press Try again.", pal));
                if segment(ui, pal, "Try again", false).clicked() {
                    self.ai.retry();
                }
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
                return changed;
            }
            let models = self.ai.models.lock().unwrap().clone();
            model = self.ai.pick_model(&self.settings.ai_model).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(body_text("Model", pal));
                egui::ComboBox::from_id_salt("luzzu_ai_model")
                    .selected_text(&model)
                    .width(300.0)
                    .height(360.0)
                    .show_ui(ui, |ui| {
                        for m in models.iter().filter(|m| !m.contains("embed")) {
                            if ui.selectable_label(*m == model, m).clicked() {
                                model = m.clone();
                                self.settings.ai_model = m.clone();
                                changed = true;
                            }
                        }
                    });
            });
        }
        ui.add_space(10.0);
        let busy = self.ai.busy.load(Ordering::Relaxed);
        let is_edge = self.active_edge(window).is_some();
        let mut ask: Option<String> = None;
        let mut search: Option<String> = None;
        ui.add_enabled_ui(!busy, |ui| {
            if segment(ui, pal, "Summarize this page", true).clicked() {
                ask = Some("Summarize this page in 5 short bullet points.".into());
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.ai.question)
                        .hint_text("Ask about this page, or search the web…")
                        .font(FontId::proportional(15.0))
                        .desired_width(ui.available_width() - 190.0),
                );
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (segment(ui, pal, "Ask", false).clicked() || enter) && !self.ai.question.trim().is_empty() {
                    ask = Some(self.ai.question.trim().to_owned());
                }
                if segment(ui, pal, "Search web", true)
                    .on_hover_text("Finds websites with DuckDuckGo (no account), then the AI explains the best ones")
                    .clicked() &&
                    !self.ai.question.trim().is_empty()
                {
                    search = Some(self.ai.question.trim().to_owned());
                }
            });
        });
        if let Some(question) = search {
            use crate::desktop::ai::{Target, open_key};
            let target_now = match provider.as_str() {
                "claude" => Target::Claude { model: model.clone(), key: open_key(&self.settings.ai_claude_key) },
                "openai" => Target::OpenAi { model: model.clone(), key: open_key(&self.settings.ai_openai_key) },
                _ => Target::Ollama { model: model.clone() },
            };
            self.ai.search(target_now, question);
        }
        if let Some(question) = ask {
            self.ai.links.lock().unwrap().clear();
            use crate::desktop::ai::{Target, open_key};
            let target_now = match provider.as_str() {
                "claude" => Target::Claude { model: model.clone(), key: open_key(&self.settings.ai_claude_key) },
                "openai" => Target::OpenAi { model: model.clone(), key: open_key(&self.settings.ai_openai_key) },
                _ => Target::Ollama { model: model.clone() },
            };
            #[cfg(windows)]
            let edge_text = if is_edge {
                Some(self.active_edge(window).and_then(|e| e.run_script(crate::desktop::ai::PAGE_SCRIPT)).unwrap_or_default())
            } else {
                None
            };
            #[cfg(not(windows))]
            let edge_text: Option<String> = None;
            if let Some(page) = edge_text {
                if page.trim().is_empty() {
                    *self.ai.answer.lock().unwrap() = "Could not read this page.".into();
                } else {
                    self.ai.ask(target_now, page, question);
                }
            } else if let Some(wv) = window.active_webview() {
                *self.ai.answer.lock().unwrap() = "Reading the page…".into();
                let (answer, busy) = (self.ai.answer.clone(), self.ai.busy.clone());
                busy.store(true, Ordering::Relaxed);
                let ai_url = self.ai.url.clone();
                let ai_models = self.ai.models.clone();
                let ai_stop = self.ai.stop_flag.clone();
                let target = target_now;
                wv.evaluate_javascript(crate::desktop::ai::PAGE_SCRIPT, move |res| {
                    let page = match res {
                        Ok(servo::JSValue::String(t)) => t,
                        _ => String::new(),
                    };
                    busy.store(false, Ordering::Relaxed);
                    let helper = crate::desktop::ai::Ai::from_parts(ai_url, ai_models, answer, busy, ai_stop);
                    helper.ask(target, page, question);
                });
            }
        }
        // Plain text: drop the ** and # marks some models add.
        let answer = self.ai.answer.lock().unwrap().replace("**", "").replace("### ", "").replace("## ", "");
        if !answer.is_empty() {
            ui.add_space(10.0);
            egui::Frame::NONE
                .fill(pal.bg)
                .corner_radius(12)
                .inner_margin(12)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(260.0).stick_to_bottom(true).show(ui, |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(&answer).font(FontId::proportional(16.0)).color(pal.text)).wrap().selectable(true));
                    });
                });
            // Websites found by the search: click to open in a new tab.
            let links = self.ai.links.lock().unwrap().clone();
            if !links.is_empty() {
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Websites found").font(FontId::proportional(15.0)).color(pal.text).strong());
                egui::ScrollArea::vertical().id_salt("ai_links").max_height(150.0).show(ui, |ui| {
                for (i, (title, url)) in links.iter().enumerate() {
                    let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_owned())).unwrap_or_default();
                    let r = ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("[{}]  {}   ·  {}", i + 1, if title.is_empty() { &host } else { title }, host))
                                .font(FontId::proportional(15.0))
                                .color(pal.accent),
                        )
                        .truncate()
                        .sense(Sense::click()),
                    );
                    if r.on_hover_text(url).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        window.queue_user_interface_command(UserInterfaceCommand::NewWebViewWithUrl(url.clone()));
                        self.popup = Popup::None;
                    }
                }
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if busy {
                    if segment(ui, pal, "Stop", false).clicked() {
                        self.ai.stop();
                    }
                } else if segment(ui, pal, "Copy", false).clicked() {
                    ui.ctx().copy_text(answer.clone());
                    self.say("Answer copied");
                }
            });
        }
        if busy {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        changed
    }

    /// The full Settings page: a menu on the left, the chosen section on the right.
    /// Opens with a rise-and-fade, sections slide in, the menu highlight glides.
    fn settings_page(&mut self, ctx: &egui::Context, pal: &Palette, page: Rect, window: &ServoShellWindow) -> bool {
        const SECTIONS: [(&str, Icon, &str); 8] = [
            ("General", Icon::Layout, "tabs position tools eye memory speed history keep delete"),
            ("Themes", Icon::Sun, "theme dark light colour color accent look appearance background"),
            ("Privacy", Icon::Shield, "ad blocker ads cookies permissions camera microphone location vpn proxy clear site data"),
            ("Family", Icon::Lock, "family child lock pin adult safe search social media kids parent"),
            ("AI helper", Icon::Sparkle, "ai ollama claude chatgpt openai key model summarize"),
            ("Add-ons", Icon::Puzzle, "add-ons addons dark mode easy read hide ads cookie banners autoplay"),
            ("Engines", Icon::Gear, "engines edge vlc brave firefox chrome servo open in tv video"),
            ("About", Icon::Eye, "about version luzzu servo"),
        ];
        let mut changed = false;
        let now = Instant::now();
        // Opening: rise 24px and fade in over 0.25s (ease-out).
        let t_open = (now.duration_since(self.set_opened_at).as_secs_f32() / 0.25).min(1.0);
        let ease = |t: f32| 1.0 - (1.0 - t).powi(3);
        let open = ease(t_open);
        // Section change: content slides in 30px from the right over 0.22s.
        let t_sec = ease((now.duration_since(self.set_section_at).as_secs_f32() / 0.22).min(1.0));
        if t_open < 1.0 || t_sec < 1.0 {
            ctx.request_repaint();
        }
        let rect = page.shrink(18.0).translate(vec2(0.0, 24.0 * (1.0 - open)));
        let alpha = open;
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.popup = Popup::None;
        }
        // Dim the page behind.
        ctx.layer_painter(egui::LayerId::new(Order::Middle, egui::Id::new("luzzu_settings_dim")))
            .rect_filled(page, 0.0, Color32::from_black_alpha((110.0 * alpha) as u8));
        let locked = crate::desktop::family::locked();
        let search = self.set_search.to_lowercase();
        let matches: Vec<usize> = (0..SECTIONS.len())
            .filter(|&i| {
                search.trim().is_empty() ||
                    SECTIONS[i].0.to_lowercase().contains(search.trim()) ||
                    SECTIONS[i].2.contains(search.trim())
            })
            .collect();
        egui::Area::new(egui::Id::new("luzzu_settings_page"))
            .order(Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                let frame = Rect::from_min_size(ui.min_rect().min, rect.size());
                ui.painter().rect_filled(frame, 22.0, pal.panel);
                ui.painter().rect_stroke(frame, 22.0, Stroke::new(1.0, pal.border), StrokeKind::Inside);
                style_widgets(ui, pal);
                let side_w = 230.0;
                let side = Rect::from_min_size(frame.min, vec2(side_w, frame.height()));
                let body = Rect::from_min_max(pos2(side.right() + 1.0, frame.top()), frame.max);
                ui.painter().line_segment(
                    [pos2(side.right(), frame.top() + 18.0), pos2(side.right(), frame.bottom() - 18.0)],
                    Stroke::new(1.0, pal.border),
                );
                // ---- menu
                let mut side_ui = ui.new_child(egui::UiBuilder::new().max_rect(side.shrink(16.0)));
                side_ui.horizontal(|ui| {
                    ui.label(title_text("Settings", pal));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if small_icon_button(ui, pal, Icon::Close).on_hover_text("Close (Esc)").clicked() {
                            self.popup = Popup::None;
                        }
                    });
                });
                side_ui.add_space(10.0);
                side_ui.add(
                    egui::TextEdit::singleline(&mut self.set_search)
                        .hint_text("Search settings")
                        .font(FontId::proportional(15.0))
                        .desired_width(f32::INFINITY),
                );
                side_ui.add_space(12.0);
                if !matches.is_empty() && !matches.contains(&self.set_section) {
                    self.set_section = matches[0];
                    self.set_section_at = now;
                }
                let row_h = 44.0;
                // No gap between rows, so the highlight lines up exactly with each row.
                side_ui.spacing_mut().item_spacing.y = 0.0;
                let top = side_ui.cursor().top();
                // The highlight glides to the chosen row.
                let idx = matches.iter().position(|&i| i == self.set_section).unwrap_or(0) as f32;
                let y = ctx.animate_value_with_time(egui::Id::new("luzzu_set_hl"), top + idx * row_h, 0.18);
                if !matches.is_empty() {
                    let hl = Rect::from_min_size(pos2(side.left() + 12.0, y), vec2(side_w - 24.0, row_h - 4.0));
                    side_ui.painter().rect_filled(hl, 14.0, pal.accent.gamma_multiply(0.22));
                    side_ui.painter().rect_filled(
                        Rect::from_min_size(hl.left_top() + vec2(0.0, 10.0), vec2(4.0, hl.height() - 20.0)),
                        2.0,
                        pal.accent,
                    );
                }
                for &i in &matches {
                    let (name, icon, _) = SECTIONS[i];
                    let (r, resp) = side_ui.allocate_exact_size(vec2(side_w - 32.0, row_h), Sense::click());
                    let hover = ctx.animate_bool(resp.id, resp.hovered());
                    let shift = 4.0 * hover;
                    let col = if i == self.set_section { pal.text } else { pal.text_dim.lerp_to_gamma(pal.text, hover) };
                    draw_icon(side_ui.painter(), Rect::from_center_size(pos2(r.left() + 20.0 + shift, r.center().y - 2.0), vec2(18.0, 18.0)), icon, col);
                    side_ui.painter().text(
                        pos2(r.left() + 42.0 + shift, r.center().y - 2.0),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::proportional(16.0),
                        col,
                    );
                    if resp.clicked() && i != self.set_section {
                        self.set_section = i;
                        self.set_section_at = now;
                    }
                }
                if matches.is_empty() {
                    side_ui.label(body_text("Nothing found", pal));
                }
                // ---- section
                let slide = 30.0 * (1.0 - t_sec);
                let inner = body.shrink2(vec2(34.0, 24.0)).translate(vec2(slide, 0.0));
                let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                body_ui.set_opacity(alpha * (0.3 + 0.7 * t_sec));
                egui::ScrollArea::vertical().id_salt("luzzu_set_scroll").show(&mut body_ui, |ui| {
                    ui.set_width(inner.width().min(640.0));
                    let (name, _, _) = SECTIONS[self.set_section];
                    if locked {
                        self.unlock_panel(ui, pal);
                        return;
                    }
                    ui.label(egui::RichText::new(name).font(FontId::proportional(26.0)).strong().color(pal.text));
                    ui.add_space(14.0);
                    if self.set_section == 4 {
                        self.ai.look_once();
                    }
                    self.in_settings_page = true;
                    match self.set_section {
                        0 => changed |= self.set_general(ui, pal),
                        1 => changed |= self.set_themes(ui, pal),
                        2 => {
                            ui.horizontal(|ui| {
                                ui.label(body_text("Ad blocker", pal));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if switch(ui, pal, &mut self.settings.adblock) {
                                        luzzu::set_adblock(self.settings.adblock);
                                        changed = true;
                                    }
                                });
                            });
                            divider(ui, pal);
                            changed |= self.proxy_controls(ui, pal);
                            divider(ui, pal);
                            changed |= self.privacy_panel(ui, pal);
                        },
                        3 => changed |= self.family_panel(ui, pal),
                        4 => changed |= self.ai_panel(ui, pal, window),
                        5 => changed |= self.addons_panel(ui, pal),
                        6 => {
                            if cfg!(windows) {
                                ui.horizontal(|ui| {
                                    ui.label(body_text("Edge engine (TV and video)", pal));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        changed |= switch(ui, pal, &mut self.settings.edge_enabled);
                                    });
                                });
                                if !crate::desktop::edge::available() {
                                    ui.label(body_text("Edge's engine is not installed on this PC.", pal));
                                }
                                ui.label(body_text("Servo is Luzzu's own light engine. Edge is used for TV, video calls and hard sites.", pal));
                            } else {
                                ui.label(body_text("Servo is Luzzu's own light engine. For sites it can't open yet, use another program below.", pal));
                            }
                            divider(ui, pal);
                            ui.label(body_text("Other programs on this PC", pal));
                            ui.add_space(6.0);
                            for (ext, _) in crate::desktop::externals::installed() {
                                ui.label(body_text(&format!("✔  {}", ext.name), pal));
                            }
                            ui.add_space(6.0);
                            ui.label(body_text("Use the engine button next to the address bar to open a page with them.", pal));
                        },
                        _ => {
                            ui.label(body_text("Luzzu: a light browser made in Malta, on the Servo engine.", pal));
                            ui.add_space(8.0);
                            ui.label(body_text(&format!("Luzzu {} · Servo {}", crate::desktop::update::VERSION, env!("CARGO_PKG_VERSION")), pal));
                            ui.label(body_text("Built to use little memory and energy.", pal));
                        },
                    }
                    self.in_settings_page = false;
                });
            });
        self.overlay_rects.push(page);
        changed
    }

    fn set_general(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        let mut changed = false;
        ui.label(body_text("Tabs position", pal));
        ui.horizontal(|ui| {
            for (place, name) in [
                (TabPlace::Top, "Top"),
                (TabPlace::Right, "Right"),
                (TabPlace::Bottom, "Bottom"),
                (TabPlace::Left, "Left"),
            ] {
                if segment(ui, pal, name, self.settings.tab_place == place).clicked() {
                    self.settings.tab_place = place;
                    self.last_capture = Instant::now() - Duration::from_secs(60);
                    changed = true;
                }
            }
        });
        divider(ui, pal);
        ui.horizontal(|ui| {
            ui.label(body_text("Luzzu tools (eye button)", pal));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if switch(ui, pal, &mut self.settings.show_vision) {
                    if !self.settings.show_vision {
                        self.vision_open = false;
                        self.lens = false;
                        self.ruler = false;
                    }
                    changed = true;
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label(body_text("Show memory and speed", pal));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                changed |= switch(ui, pal, &mut self.settings.show_stats);
            });
        });
        divider(ui, pal);
        ui.label(body_text("Microphone (for Luzzu's mic)", pal));
        {
            static MICS: std::sync::Mutex<Option<Vec<String>>> = std::sync::Mutex::new(None);
            let mut cache = MICS.lock().unwrap();
            let names = cache.get_or_insert_with(crate::desktop::listen::mic_names).clone();
            drop(cache);
            let shown = if self.settings.mic.is_empty() { DEFAULT_MIC.to_string() } else { self.settings.mic.clone() };
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("luzzu_mic")
                    .selected_text(shown)
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(self.settings.mic.is_empty(), DEFAULT_MIC).clicked() {
                            self.settings.mic.clear();
                            changed = true;
                        }
                        for n in &names {
                            if ui.selectable_label(self.settings.mic == *n, n).clicked() {
                                self.settings.mic = n.clone();
                                changed = true;
                            }
                        }
                    });
                if ui.button("↻").on_hover_text("Look for microphones again").clicked() {
                    *MICS.lock().unwrap() = None;
                }
            });
        }
        ui.label(
            egui::RichText::new("Speech is turned into text on this PC by Whisper. Your voice never leaves the PC. The first time, Luzzu downloads its speech file (150 MB).")
                .font(FontId::proportional(13.0))
                .color(pal.text_dim),
        );
        divider(ui, pal);
        ui.label(body_text("History", pal));
        changed |= self.history_mode_controls(ui, pal);
        changed
    }

    fn set_themes(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        use crate::desktop::themes;
        let mut changed = false;
        ui.label(body_text("Pick a theme. It changes the whole browser, the new tab page too.", pal));
        ui.add_space(12.0);
        let all: Vec<themes::Theme> = themes::presets().into_iter().chain(self.settings.custom_themes.iter().cloned()).collect();
        let time = ui.ctx().input(|i| i.time) as f32;
        let card = vec2(168.0, 112.0);
        let per_row = ((ui.available_width() + 14.0) / (card.x + 14.0)).floor().max(1.0) as usize;
        for row in all.chunks(per_row) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                for th in row {
                    let (rect, r) = ui.allocate_exact_size(card + vec2(0.0, 26.0), Sense::click());
                    let chosen = self.settings.theme_id == th.id;
                    // Lift on hover, settle back when the mouse leaves.
                    let lift = ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.15);
                    let box_ = Rect::from_min_size(rect.min - vec2(0.0, 4.0 * lift), card);
                    let p = ui.painter();
                    p.rect_filled(box_.translate(vec2(0.0, 6.0 * lift)), 16.0, Color32::from_black_alpha((40.0 * lift) as u8));
                    p.rect_filled(box_, 16.0, th.bg.0);
                    // Mini browser: top bar with the live effect, an address pill, a page.
                    let bar = Rect::from_min_size(box_.min, vec2(card.x, 38.0));
                    let bar_painter = p.with_clip_rect(bar.intersect(box_));
                    if self.settings.animations || chosen {
                        themes::paint_effect(&bar_painter, bar, th.effect, th.accent.0, th.accent2.0, th.dark, time);
                    }
                    p.circle_filled(bar.left_center() + vec2(16.0, 0.0), 7.0, th.accent.0);
                    p.rect_filled(
                        Rect::from_min_size(bar.left_center() + vec2(30.0, -8.0), vec2(card.x - 70.0, 16.0)),
                        8.0,
                        th.pill.0,
                    );
                    p.circle_filled(bar.right_center() - vec2(18.0, 0.0), 6.0, th.pill_hover.0);
                    let page_r = Rect::from_min_max(pos2(box_.left() + 8.0, bar.bottom() + 2.0), box_.max - vec2(8.0, 8.0));
                    p.rect_filled(page_r, 10.0, th.panel.0);
                    for (i, wfrac) in [0.7f32, 0.5, 0.6].iter().enumerate() {
                        p.rect_filled(
                            Rect::from_min_size(page_r.min + vec2(10.0, 12.0 + i as f32 * 14.0), vec2(page_r.width() * wfrac, 6.0)),
                            3.0,
                            if i == 0 { th.text.0.gamma_multiply(0.8) } else { th.text_dim.0.gamma_multiply(0.6) },
                        );
                    }
                    p.rect_filled(
                        Rect::from_min_size(page_r.right_bottom() - vec2(52.0, 22.0), vec2(42.0, 14.0)),
                        7.0,
                        th.accent.0,
                    );
                    let ring = if chosen { pal.accent } else if r.hovered() { pal.text_dim } else { pal.border };
                    p.rect_stroke(box_, 16.0, Stroke::new(if chosen { 3.0 } else { 1.0 }, ring), StrokeKind::Outside);
                    p.text(
                        pos2(rect.center().x, rect.bottom() - 10.0),
                        Align2::CENTER_CENTER,
                        format!("{}{}", th.name, if chosen { "  ✔" } else { "" }),
                        FontId::proportional(15.0),
                        if chosen { pal.text } else { pal.text_dim },
                    );
                    if r.clicked() && !chosen {
                        self.settings.theme_id = th.id.clone();
                        self.settings.theme = if th.dark { ThemeKind::Dark } else { ThemeKind::Light };
                        changed = true;
                        self.say(format!("Theme: {}", th.name));
                    }
                }
            });
            ui.add_space(10.0);
        }
        if self.settings.animations {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
        changed |= self.theme_maker(ui, pal);
        divider(ui, pal);
        ui.horizontal(|ui| {
            ui.label(body_text("Moving effects in the top bar", pal));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                changed |= switch(ui, pal, &mut self.settings.animations);
            });
        });
        ui.label(
            egui::RichText::new("They only move while Luzzu is in front, to save energy.")
                .font(FontId::proportional(13.0))
                .color(pal.text_dim),
        );
        changed
    }

    /// Download cards (bottom right): what is happening and what the virus check found.
    /// Safe files show for 10 seconds; warnings and dangers stay until closed.
    fn download_cards(&mut self, ctx: &egui::Context, pal: &Palette, page: Rect) {
        use crate::desktop::downloads::Status;
        let items = crate::desktop::downloads::list();
        let mut show = vec![];
        for (i, it) in items.iter().enumerate().rev() {
            let Some(&(at, closed)) = self.dl_cards.get(i) else { continue };
            let stays = matches!(it.status, Status::Getting | Status::Checking | Status::Warning(_) | Status::Danger(_));
            if closed || (!stays && at.elapsed() > Duration::from_secs(10)) {
                continue;
            }
            if !stays {
                ctx.request_repaint_after(Duration::from_secs(1));
            }
            show.push((i, it.clone()));
            if show.len() == 4 {
                break;
            }
        }
        if show.is_empty() {
            return;
        }
        let w = 420.0f32.min(page.width() - 32.0);
        let resp = egui::Area::new(egui::Id::new("dl_cards"))
            .order(Order::Foreground)
            .pivot(Align2::RIGHT_BOTTOM)
            .fixed_pos(page.max - vec2(16.0, 16.0))
            .show(ctx, |ui| {
                for (i, it) in show {
                    let (icon, col, text) = match &it.status {
                        Status::Getting => ("↓", pal.accent, format!("Downloading {}…", it.name)),
                        Status::Checking => ("…", pal.accent, format!("Checking {} for viruses…", it.name)),
                        Status::Safe(m) => ("✔", Color32::from_rgb(70, 200, 120), format!("{m} Saved in Downloads.")),
                        Status::Warning(m) => ("!", Color32::from_rgb(240, 180, 60), m.clone()),
                        Status::Danger(m) => ("⚠", Color32::from_rgb(235, 70, 70), format!("DANGER: {m}")),
                        Status::Failed(m) => ("×", pal.text_dim, format!("Download failed: {m}")),
                    };
                    egui::Frame::new()
                        .fill(pal.panel)
                        .stroke(Stroke::new(2.0, col))
                        .corner_radius(14.0)
                        .inner_margin(12.0)
                        .show(ui, |ui| {
                            ui.set_width(w - 24.0);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(icon).font(FontId::proportional(22.0)).color(col));
                                ui.add(egui::Label::new(egui::RichText::new(text).font(FontId::proportional(15.0)).color(pal.text)).wrap());
                            });
                            ui.horizontal(|ui| {
                                if it.path.exists() && !matches!(it.status, Status::Getting) &&
                                    ui.small_button("Show in folder").clicked()
                                {
                                    crate::desktop::vision::show_in_folder(&it.path);
                                }
                                if ui.small_button("Close").clicked() {
                                    if let Some(c) = self.dl_cards.get_mut(i) {
                                        c.1 = true;
                                    }
                                }
                            });
                        });
                    ui.add_space(8.0);
                }
            });
        self.overlay_rects.push(resp.response.rect);
    }

    /// Make your own theme, open theme files, save them to share.
    fn theme_maker(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        use crate::desktop::themes::{self, Effect};
        let mut changed = false;
        // Answers from the file windows (look twice a second).
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        let done: Vec<ThemeFile> = std::mem::take(&mut *self.theme_files.lock().unwrap());
        for f in done {
            match f {
                ThemeFile::Picture(id, Ok(path)) => {
                    if let Some(t) = self.settings.custom_themes.iter_mut().find(|t| t.id == id) {
                        t.picture = Some(path);
                        changed = true;
                        self.say("Picture added");
                    }
                },
                ThemeFile::Imported(Ok(t)) => {
                    self.say(format!("Theme added: {}", t.name));
                    self.settings.theme_id = t.id.clone();
                    self.settings.theme = if t.dark { ThemeKind::Dark } else { ThemeKind::Light };
                    self.settings.custom_themes.push(t);
                    changed = true;
                },
                ThemeFile::Exported(Ok(p)) => self.say(format!("Saved {p}")),
                ThemeFile::Picture(_, Err(e)) | ThemeFile::Imported(Err(e)) | ThemeFile::Exported(Err(e)) => self.say(e),
            }
        }
        divider(ui, pal);
        ui.label(egui::RichText::new("Make your own").font(FontId::proportional(18.0)).color(pal.text).strong());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(egui::RichText::new("＋  New theme").size(15.0)).clicked() {
                let base = luzzu::active_theme(&self.settings).unwrap_or_else(|| themes::presets().remove(0));
                let n = self.settings.custom_themes.len() + 1;
                let id = themes::new_id();
                let t = themes::derive(&id, &format!("My theme {n}"), base.bg.0, base.text.0, base.accent.0, base.accent2.0, base.effect, None);
                self.settings.custom_themes.push(t);
                self.settings.theme_id = id;
                changed = true;
            }
            if ui.button(egui::RichText::new("Open a theme file…").size(15.0))
                .on_hover_text("Luzzu themes (.luzzu-theme) or Chrome themes (.crx or .zip)")
                .clicked()
            {
                let out = self.theme_files.clone();
                std::thread::spawn(move || {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter("Themes", &["luzzu-theme", "json", "crx", "zip"])
                        .pick_file()
                    {
                        out.lock().unwrap().push(ThemeFile::Imported(themes::import(&p)));
                    }
                });
            }
        });
        let Some(idx) = self.settings.custom_themes.iter().position(|t| t.id == self.settings.theme_id) else {
            ui.label(egui::RichText::new("Press New theme to start from the one you have now, then change it.")
                .font(FontId::proportional(13.0)).color(pal.text_dim));
            return changed;
        };
        ui.add_space(8.0);
        let mut t = self.settings.custom_themes[idx].clone();
        let mut edit = false;
        let mut delete = false;
        egui::Frame::new().fill(pal.panel).stroke(Stroke::new(1.0, pal.border)).corner_radius(14.0).inner_margin(16.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(body_text("Name", pal));
                edit |= ui.add(egui::TextEdit::singleline(&mut t.name).desired_width(220.0).char_limit(40)).changed();
            });
            ui.add_space(6.0);
            let mut cols = [t.bg.0, t.text.0, t.accent.0, t.accent2.0];
            ui.horizontal_wrapped(|ui| {
                for (i, label) in ["Background", "Writing", "Main colour", "Second colour"].iter().enumerate() {
                    let [r, g, b, _] = cols[i].to_array();
                    let mut rgb = [r, g, b];
                    if egui::widgets::color_picker::color_edit_button_srgb(ui, &mut rgb).changed() {
                        cols[i] = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                        edit = true;
                    }
                    ui.label(body_text(label, pal));
                    ui.add_space(14.0);
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(body_text("Animation", pal));
                for e in Effect::ALL {
                    if ui.selectable_label(t.effect == e, e.name()).clicked() && t.effect != e {
                        t.effect = e;
                        edit = true;
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(body_text("New tab picture", pal));
                if ui.button(if t.picture.is_some() { "Change…" } else { "Choose…" }).clicked() {
                    let out = self.theme_files.clone();
                    let id = t.id.clone();
                    std::thread::spawn(move || {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Pictures", &["jpg", "jpeg", "png", "webp", "bmp", "gif"])
                            .pick_file()
                        {
                            let r = std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| themes::store_picture(&b, &id));
                            out.lock().unwrap().push(ThemeFile::Picture(id, r));
                        }
                    });
                }
                if t.picture.is_some() && ui.button("Use the Luzzu boat").clicked() {
                    t.picture = None;
                    edit = true;
                }
            });
            if t.picture.is_some() && ui.checkbox(&mut t.bar_picture, body_text("Show this picture in the top bar too", pal)).changed() {
                edit = true;
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Save as a file to share…").clicked() {
                    let out = self.theme_files.clone();
                    let th = t.clone();
                    std::thread::spawn(move || {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Luzzu theme", &["luzzu-theme"])
                            .set_file_name(format!("{}.luzzu-theme", th.name))
                            .save_file()
                        {
                            let r = themes::export(&th, &p).map(|_| p.file_name().unwrap_or_default().to_string_lossy().into_owned());
                            out.lock().unwrap().push(ThemeFile::Exported(r));
                        }
                    });
                }
                if ui.button(egui::RichText::new("Delete this theme").color(Color32::from_rgb(230, 90, 90))).clicked() {
                    delete = true;
                }
            });
            if edit {
                let bar = t.bar_picture;
                t = themes::derive(&t.id, &t.name, cols[0], cols[1], cols[2], cols[3], t.effect, t.picture.clone());
                t.bar_picture = bar;
            }
        });
        if delete {
            let gone = self.settings.custom_themes.remove(idx);
            if let Some(p) = gone.picture {
                let _ = std::fs::remove_file(p);
            }
            self.settings.theme_id = String::new();
            self.say("Theme deleted");
            return true;
        }
        if edit {
            self.settings.theme = if t.dark { ThemeKind::Dark } else { ThemeKind::Light };
            self.settings.custom_themes[idx] = t;
            changed = true;
        }
        changed
    }

    /// Child lock is on: only the parent's PIN opens Settings.
    fn unlock_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        use crate::desktop::family;
        ui.label(title_text("Child lock is on", pal));
        ui.label(body_text("Settings are for the parent. Type the parent PIN.", pal));
        ui.add_space(10.0);
        if let Some(secs) = self.pin_guard.waiting() {
            ui.label(body_text(&format!("Too many wrong tries. Wait {secs} seconds."), pal));
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
            return;
        }
        let mut go = false;
        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.pin_input)
                    .password(true)
                    .hint_text("PIN")
                    .font(FontId::proportional(18.0))
                    .desired_width(160.0),
            );
            go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            go |= segment(ui, pal, "Open", true).clicked();
        });
        if go {
            if self.pin_guard.try_pin(&self.settings.family_pin, self.pin_input.trim()) {
                family::set_parent_open(true);
                self.say("Opened for the parent");
            } else {
                self.say("Wrong PIN");
            }
            self.pin_input.clear();
        }
    }

    /// Family and safety: hide adult content, or a child lock with a parent PIN.
    fn family_panel(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        use crate::desktop::family::{self, Mode};
        let mut changed = false;
        if !self.in_settings_page {
            ui.label(title_text("Family and safety", pal));
        }
        ui.label(body_text("Optional. Blocks adult websites and turns on safe search.", pal));
        ui.add_space(10.0);
        let mode = self.settings.family_mode;
        let mut want = mode;
        ui.horizontal(|ui| {
            for (m, name) in [(Mode::Off, "Off"), (Mode::AdultFilter, "Hide adult content"), (Mode::ChildLock, "Child lock")] {
                if segment(ui, pal, name, mode == m).clicked() {
                    want = m;
                }
                ui.add_space(4.0);
            }
        });
        if want != mode {
            if want == Mode::ChildLock && self.settings.family_pin.is_empty() {
                // A PIN must be made first (below).
                self.pin_input.clear();
                self.pin_input2.clear();
                self.settings.family_mode = Mode::Off;
                self.settings.family_pin = String::from("?");
                changed = true;
            } else {
                self.settings.family_mode = want;
                family::set_parent_open(false);
                changed = true;
                self.say(match want {
                    Mode::Off => "Family safety off",
                    Mode::AdultFilter => "Adult content hidden",
                    Mode::ChildLock => "Child lock on",
                });
            }
        }
        // Making a parent PIN.
        if self.settings.family_pin == "?" {
            ui.add_space(10.0);
            ui.label(body_text("Make a parent PIN (4 numbers or more). Keep it secret.", pal));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.pin_input).password(true).hint_text("New PIN").desired_width(120.0));
                ui.add(egui::TextEdit::singleline(&mut self.pin_input2).password(true).hint_text("PIN again").desired_width(120.0));
            });
            ui.horizontal(|ui| {
                let pin = self.pin_input.trim().to_owned();
                let ok = pin.len() >= 4 && pin.chars().all(|c| c.is_ascii_digit());
                if segment(ui, pal, "Turn on child lock", true).clicked() {
                    if !ok {
                        self.say("Use 4 numbers or more");
                    } else if pin != self.pin_input2.trim() {
                        self.say("The two PINs are not the same");
                    } else {
                        self.settings.family_pin = family::hash_pin(&pin);
                        self.settings.family_mode = Mode::ChildLock;
                        family::set_parent_open(false);
                        self.pin_input.clear();
                        self.pin_input2.clear();
                        self.popup = Popup::None;
                        changed = true;
                        self.say("Child lock on");
                    }
                }
                if segment(ui, pal, "Cancel", false).clicked() {
                    self.settings.family_pin.clear();
                    changed = true;
                }
            });
            return changed;
        }
        if self.settings.family_mode == Mode::Off {
            return changed;
        }
        divider(ui, pal);
        let n = family::adult_count();
        ui.label(body_text(
            &if n > 0 { format!("Blocking {n} adult websites.") } else { "Getting the list of adult websites…".into() },
            pal,
        ));
        if n == 0 {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
        }
        if self.settings.family_mode == Mode::ChildLock {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(body_text("Block social media", pal));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    changed |= switch(ui, pal, &mut self.settings.family_block_social);
                });
            });
            ui.label(body_text("Edge, VLC and other browsers are locked while the child lock is on.", pal));
        }
        divider(ui, pal);
        ui.label(body_text("Allowed sites (always open)", pal));
        let mut remove = None;
        for (i, site) in self.settings.family_allowed.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(body_text(site, pal));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if segment(ui, pal, "Remove", false).clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            self.settings.family_allowed.remove(i);
            changed = true;
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.family_allow_input)
                    .hint_text("example.com")
                    .desired_width(ui.available_width() - 80.0),
            );
            if segment(ui, pal, "Allow", false).clicked() {
                let site = self.family_allow_input.trim().trim_start_matches("https://").trim_start_matches("http://");
                let site = site.split('/').next().unwrap_or("").trim_start_matches("www.").to_ascii_lowercase();
                if site.contains('.') && !self.settings.family_allowed.contains(&site) {
                    self.settings.family_allowed.push(site);
                    changed = true;
                }
                self.family_allow_input.clear();
            }
        });
        if self.settings.family_mode == Mode::ChildLock && family::parent_open() {
            divider(ui, pal);
            ui.label(body_text("Open for the parent: nothing is blocked right now.", pal));
            if segment(ui, pal, "Lock again", true).clicked() {
                family::set_parent_open(false);
                self.popup = Popup::None;
                self.say("Locked again");
            }
        }
        changed
    }

    /// Site permissions and privacy: remembered answers + clear cookies.
    fn privacy_panel(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        let mut changed = false;
        ui.label(title_text("Site permissions", pal));
        ui.label(
            egui::RichText::new("What each website may use. Websites always have to ask first.")
                .font(FontId::proportional(13.0))
                .color(pal.text_dim),
        );
        divider(ui, pal);
        let mut sites: Vec<String> = self.settings.site_perms.iter().map(|p| p.site.clone()).collect();
        sites.sort();
        sites.dedup();
        if sites.is_empty() {
            ui.label(body_text("No website has asked yet.", pal));
        }
        let mut forget: Option<(String, String)> = None;
        let mut set: Option<(String, String, bool)> = None;
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for site in &sites {
                ui.label(egui::RichText::new(site).font(FontId::proportional(15.5)).strong().color(pal.text));
                for p in self.settings.site_perms.iter().filter(|p| p.site == *site) {
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(body_text(&p.feature, pal));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if segment(ui, pal, "Forget", false).on_hover_text("Ask again next time").clicked() {
                                forget = Some((p.site.clone(), p.feature.clone()));
                            }
                            if segment(ui, pal, "Allow", p.allow).clicked() {
                                set = Some((p.site.clone(), p.feature.clone(), true));
                            }
                            if segment(ui, pal, "Block", !p.allow).clicked() {
                                set = Some((p.site.clone(), p.feature.clone(), false));
                            }
                        });
                    });
                }
                ui.add_space(8.0);
            }
        });
        if let Some((s, f)) = forget {
            self.settings.site_perms.retain(|p| !(p.site == s && p.feature == f));
            changed = true;
        }
        if let Some((s, f, a)) = set {
            if let Some(p) = self.settings.site_perms.iter_mut().find(|p| p.site == s && p.feature == f) {
                p.allow = a;
            }
            changed = true;
        }
        divider(ui, pal);
        ui.label(body_text("Privacy", pal));
        ui.label(
            egui::RichText::new("Signs you out of websites and removes what they saved on this PC.")
                .font(FontId::proportional(13.0))
                .color(pal.text_dim),
        );
        ui.add_space(6.0);
        if segment(ui, pal, "Clear cookies and site data", false).clicked() {
            self.clear_site_data = true;
            self.say("Cookies and site data cleared");
        }
        changed
    }

    fn current_page(&self, window: &ServoShellWindow) -> Option<String> {
        if let Some(v) = window.active_webview().and_then(|w| self.vlcs.get(&w.id())) {
            return Some(v.page.clone());
        }
        match self.active_edge(window) {
            Some(e) => Some(e.url()),
            None => window.active_webview()?.url().map(|u| u.to_string()),
        }
        .filter(|u| u.starts_with("http"))
    }

    /// The engine menu: Servo / Edge inside Luzzu, or hand the page to another program.
    fn engines_panel(&mut self, ui: &mut Ui, pal: &Palette, window: &ServoShellWindow) -> bool {
        let mut changed = false;
        let page = self.current_page(window);
        let host = page
            .as_deref()
            .and_then(|p| url::Url::parse(p).ok())
            .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_owned()));
        let on_edge = self.active_edge(window).is_some();
        ui.label(title_text("Open this page with", pal));
        ui.label(
            egui::RichText::new("Right-click a name: always use it for this site")
                .font(FontId::proportional(13.0))
                .color(pal.text_dim),
        );
        divider(ui, pal);

        let luz_logo = self.logo(ui.ctx());
        let edge_logo = crate::desktop::proglogos::edge(ui.ctx());
        let row = |ui: &mut Ui, logo: Option<egui::load::SizedTexture>, name: &str, about: &str, selected: bool, always: bool| -> Response {
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
            if r.hovered() || selected {
                ui.painter().rect_filled(rect, 10.0, pal.pill);
            }
            if selected {
                ui.painter().circle_filled(rect.left_center() + vec2(12.0, 0.0), 4.0, pal.accent);
            }
            let lr = Rect::from_center_size(rect.left_center() + vec2(40.0, 0.0), vec2(28.0, 28.0));
            draw_favicon(ui, lr, logo, name.trim_start_matches("Open in ").trim_start_matches("Play in "));
            ui.painter().text(rect.left_top() + vec2(64.0, 5.0), Align2::LEFT_TOP, name, FontId::proportional(15.5), pal.text);
            ui.painter().text(rect.left_top() + vec2(64.0, 25.0), Align2::LEFT_TOP, about, FontId::proportional(12.5), pal.text_dim);
            if always {
                ui.painter().text(rect.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, "always", FontId::proportional(12.0), pal.accent);
            }
            r
        };

        let edge_always = host.as_ref().is_some_and(|h| self.settings.edge_sites.contains(h));
        let r = row(ui, Some(luz_logo), "Servo", "Light, built in", !on_edge, false);
        if r.clicked() && on_edge {
            self.switch_engine(window);
            self.popup = Popup::None;
        }
        // The Edge engine inside Luzzu is only on Windows.
        let r = cfg!(windows).then(|| row(ui, edge_logo, "Edge", "TV, YouTube, Netflix (uses more memory)", on_edge, edge_always));
        if r.as_ref().is_some_and(|r| r.clicked()) && !on_edge {
            if !self.settings.edge_enabled {
                self.settings.edge_enabled = true;
                changed = true;
            }
            self.switch_engine(window);
            self.popup = Popup::None;
        }
        if r.as_ref().is_some_and(|r| r.secondary_clicked()) && let Some(h) = host.clone() {
            if let Some(i) = self.settings.edge_sites.iter().position(|x| *x == h) {
                self.settings.edge_sites.remove(i);
            } else {
                self.settings.edge_sites.push(h);
                self.settings.edge_enabled = true;
            }
            changed = true;
        }

        let found = crate::desktop::externals::installed();
        if !found.is_empty() {
            divider(ui, pal);
            ui.label(
                egui::RichText::new("Other programs on this PC (open in their own window)")
                    .font(FontId::proportional(13.0))
                    .color(pal.text_dim),
            );
            ui.add_space(4.0);
        }
        for (ext, exe) in found {
            let always = host.as_ref().is_some_and(|h| {
                self.settings.external_sites.iter().any(|(s, p)| s == h && p == ext.id)
            });
            let stream = page.as_deref().and_then(crate::desktop::externals::stream_for);
            let (title, about) = if ext.media_player {
                (
                    format!("Play in {}", ext.name),
                    if stream.is_some() {
                        "Stream found: plays inside Luzzu, very light".to_owned()
                    } else {
                        "No stream found yet: opens the page link in VLC".to_owned()
                    },
                )
            } else {
                (format!("Open in {}", ext.name), "Opens this page there".to_owned())
            };
            let r = row(ui, crate::desktop::proglogos::get(ui.ctx(), exe), &title, &about, false, always);
            if r.clicked() && let Some(p) = page.clone() {
                if ext.id == "vlc" && let Some(st) = stream {
                    self.play_in_vlc(window, &st, &p);
                } else if crate::desktop::externals::open(ext.id, &p) {
                    self.say(format!("Opened in {}", ext.name));
                }
                self.popup = Popup::None;
            }
            if r.secondary_clicked() && let Some(h) = host.clone() {
                if let Some(i) = self.settings.external_sites.iter().position(|(s, p)| *s == h && p == ext.id) {
                    self.settings.external_sites.remove(i);
                } else {
                    self.settings.external_sites.retain(|(s, _)| *s != h);
                    self.settings.external_sites.push((h, ext.id.to_owned()));
                }
                changed = true;
            }
        }
        if page.is_none() {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("Open a website first.")
                    .font(FontId::proportional(13.0))
                    .color(pal.text_dim),
            );
        }
        changed
    }

    fn usage_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        ui.label(title_text("What Luzzu is using", pal));
        ui.label(
            egui::RichText::new(if cfg!(windows) { "Updated every 2 seconds. Same as Windows Task Manager." } else { "Updated every 2 seconds." })
                .font(FontId::proportional(13.0))
                .color(pal.text_dim),
        );
        divider(ui, pal);
        let total = (self.stats.servo.0 + self.stats.edge.0).max(1.0);
        let rows = [
            ("Luzzu + Servo engine", self.stats.servo, pal.accent),
            ("Edge engine", self.stats.edge, Color32::from_rgb(0x4f, 0x9d, 0xff)),
        ];
        for (name, (mb, cpu, n), color) in rows {
            if name == "Edge engine" && cfg!(not(windows)) {
                continue;
            }
            ui.horizontal(|ui| {
                ui.label(body_text(name, pal));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = if n == 0 {
                        "not running".to_owned()
                    } else {
                        format!("{mb:.0} MB  ·  CPU {cpu:.1}%  ·  {n} {}", if n == 1 { "part" } else { "parts" })
                    };
                    ui.label(
                        egui::RichText::new(text)
                            .font(FontId::proportional(13.5))
                            .color(pal.text_dim),
                    );
                });
            });
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
            ui.painter().rect_filled(bar, 4.0, pal.pill);
            let mut fill = bar;
            fill.set_width(bar.width() * (mb / total).clamp(0.0, 1.0) as f32);
            ui.painter().rect_filled(fill, 4.0, color);
            ui.add_space(10.0);
        }
        divider(ui, pal);
        ui.horizontal(|ui| {
            ui.label(body_text("Total", pal));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(body_text(&self.stats.memory_text(), pal));
            });
        });
        if self.stats.edge.2 > 0 {
            ui.label(
                egui::RichText::new("Tip: switch Edge tabs back to Servo to free Edge's memory.")
                    .font(FontId::proportional(13.0))
                    .color(pal.text_dim),
            );
        }
        ui.ctx().request_repaint_after(Duration::from_secs(2));
    }

    fn move_panel(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        let mut changed = false;
        ui.label(title_text("Move tabs to", pal));
        divider(ui, pal);
        for (place, name) in [
            (TabPlace::Top, "Top"),
            (TabPlace::Right, "Right"),
            (TabPlace::Bottom, "Bottom"),
            (TabPlace::Left, "Left"),
        ] {
            let selected = self.settings.tab_place == place;
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
            if selected || r.hovered() {
                ui.painter().rect_filled(rect, 10.0, pal.pill_hover);
            }
            // little layout picture
            let pic = Rect::from_center_size(rect.left_center() + vec2(20.0, 0.0), vec2(24.0, 18.0));
            ui.painter().rect_stroke(pic, 3.0, Stroke::new(1.6, pal.text), StrokeKind::Inside);
            let bar = match place {
                TabPlace::Top => Rect::from_min_size(pic.min, vec2(24.0, 5.0)),
                TabPlace::Bottom => Rect::from_min_size(pic.left_bottom() - vec2(0.0, 5.0), vec2(24.0, 5.0)),
                TabPlace::Left => Rect::from_min_size(pic.min, vec2(7.0, 18.0)),
                TabPlace::Right => Rect::from_min_size(pic.right_top() - vec2(7.0, 0.0), vec2(7.0, 18.0)),
            };
            ui.painter().rect_filled(bar, 2.0, pal.text);
            ui.painter().text(
                rect.left_center() + vec2(46.0, 0.0),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(17.0),
                pal.text,
            );
            if selected {
                let c = rect.right_center() - vec2(20.0, 0.0);
                ui.painter().add(Shape::line(
                    vec![c + vec2(-7.0, 0.0), c + vec2(-2.0, 5.0), c + vec2(7.0, -5.0)],
                    Stroke::new(2.5, pal.accent),
                ));
            }
            if r.clicked() && !selected {
                self.settings.tab_place = place;
                self.last_capture = Instant::now() - Duration::from_secs(60);
                self.popup = Popup::None;
                changed = true;
            }
        }
        changed
    }
}

// ---------------------------------------------------------------- widgets

pub fn apply_visuals(ctx: &egui::Context, pal: &Palette) {
    let mut v = if pal.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = pal.bg;
    v.window_fill = pal.panel;
    v.extreme_bg_color = pal.pill;
    v.override_text_color = Some(pal.text);
    v.selection.bg_fill = pal.accent.gamma_multiply(0.5);
    v.selection.stroke = Stroke::new(1.0, pal.text);
    v.text_cursor.stroke = Stroke::new(2.0, pal.accent);
    ctx.set_visuals(v);
}

/// Keep the new tab page in step with the theme.
pub fn write_theme_files(s: &Settings) {
    let theme = luzzu::active_theme(s).unwrap_or_else(|| {
        let mut t = crate::desktop::themes::presets()
            .into_iter()
            .find(|t| t.id == if s.theme == ThemeKind::Light { "day" } else { "night" })
            .unwrap();
        t.accent = crate::desktop::themes::Hex(s.accent.color());
        t.effect = crate::desktop::themes::Effect::None;
        t
    });
    let mut theme = theme;
    if !s.animations {
        theme.effect = crate::desktop::themes::Effect::None;
    }
    crate::desktop::themes::write_newtab_css(&theme);
}

fn style_widgets(ui: &mut Ui, pal: &Palette) {
    let v = ui.visuals_mut();
    v.selection.bg_fill = pal.accent;
    v.widgets.inactive.bg_fill = pal.pill_hover;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, pal.text);
    v.slider_trailing_fill = true;
    ui.spacing_mut().slider_width = 150.0;
    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
}

fn title_text(t: &str, pal: &Palette) -> egui::RichText {
    egui::RichText::new(t)
        .font(FontId::proportional(22.0))
        .strong()
        .color(pal.text)
}

fn body_text(t: &str, pal: &Palette) -> egui::RichText {
    egui::RichText::new(t).font(FontId::proportional(17.0)).color(pal.text)
}

fn divider(ui: &mut Ui, pal: &Palette) {
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, pal.border);
    ui.add_space(4.0);
}

fn left_label(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.allocate_ui_with_layout(
        vec2(110.0, 34.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(110.0);
            ui.label(body_text(text, pal));
        },
    );
}

fn slider_row(ui: &mut Ui, pal: &Palette, label: &str, value: &mut f32, show_pct: bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        left_label(ui, pal, label);
        ui.spacing_mut().slider_width = 136.0;
        changed |= ui
            .add(egui::Slider::new(value, 0.0..=1.0).show_value(false))
            .changed();
        if show_pct {
            ui.add_sized([48.0, 32.0], egui::Label::new(body_text(&format!("{:.0}%", *value * 100.0), pal)).halign(egui::Align::Max));
        }
    });
    changed
}

/// An on/off switch like a phone toggle. Returns true when flipped.
fn switch(ui: &mut Ui, pal: &Palette, on: &mut bool) -> bool {
    let (rect, mut r) = ui.allocate_exact_size(vec2(52.0, 30.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let t = ui.ctx().animate_bool(r.id, *on);
    let bg = if *on { pal.accent } else { pal.border };
    ui.painter().rect_filled(rect, 15.0, bg);
    if !*on {
        ui.painter()
            .rect_stroke(rect, 15.0, Stroke::new(1.0, pal.text_dim.gamma_multiply(0.6)), StrokeKind::Inside);
    }
    let x = egui::lerp(rect.left() + 15.0..=rect.right() - 15.0, t);
    ui.painter()
        .circle_filled(pos2(x, rect.center().y), 11.0, Color32::WHITE);
    ui.painter().circle_stroke(
        pos2(x, rect.center().y),
        11.0,
        Stroke::new(1.0, Color32::from_black_alpha(40)),
    );
    r.changed()
}

fn small_button(ui: &mut Ui, pal: &Palette, text: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(40.0, 34.0), Sense::click());
    let fill = if r.hovered() { pal.pill_hover } else { pal.pill };
    ui.painter().rect_filled(rect, 10.0, fill);
    ui.painter()
        .rect_stroke(rect, 10.0, Stroke::new(1.0, pal.border), StrokeKind::Inside);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(22.0),
        pal.text,
    );
    r
}

fn segment(ui: &mut Ui, pal: &Palette, text: &str, selected: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        FontId::proportional(15.0),
        if selected { Color32::WHITE } else { pal.text },
    );
    let size = vec2(galley.size().x + 24.0, 34.0);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let fill = if selected {
        pal.accent
    } else if r.hovered() {
        pal.pill_hover
    } else {
        pal.pill
    };
    ui.painter().rect_filled(rect, 17.0, fill);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, pal.text);
    r
}

fn icon_button(ui: &mut Ui, pal: &Palette, icon: Icon, enabled: bool, lit: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(42.0, 42.0), sense);
    let fill = if lit {
        pal.accent.gamma_multiply(0.35)
    } else if enabled && r.hovered() {
        pal.pill_hover
    } else {
        pal.pill
    };
    ui.painter().circle_filled(rect.center(), 20.0, fill);
    if lit {
        ui.painter()
            .circle_stroke(rect.center(), 20.0, Stroke::new(1.5, pal.accent));
    }
    let color = if enabled { pal.text } else { pal.text_dim.gamma_multiply(0.5) };
    draw_icon(ui.painter(), rect.shrink(11.0), icon, color);
    r
}

/// Smaller round button for the tab row, same height as a tab.
fn small_icon_button(ui: &mut Ui, pal: &Palette, icon: Icon) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click());
    let fill = if r.hovered() { pal.pill_hover } else { pal.pill };
    ui.painter().circle_filled(rect.center(), 17.0, fill);
    draw_icon(ui.painter(), rect.shrink(11.5), icon, pal.text);
    r
}

fn badge(ui: &mut Ui, pal: &Palette, anchor: Rect, count: usize) {
    let text = if count > 99 { "99+".to_owned() } else { count.to_string() };
    let galley = ui
        .painter()
        .layout_no_wrap(text, FontId::proportional(11.0), Color32::WHITE);
    let w = (galley.size().x + 10.0).max(18.0);
    let r = Rect::from_center_size(anchor.right_top() + vec2(-6.0, 6.0), vec2(w, 18.0));
    ui.painter().rect_filled(r, 9.0, pal.accent.linear_multiply(1.0));
    ui.painter()
        .galley(r.center() - galley.size() / 2.0, galley, Color32::WHITE);
}

fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Phone-style transport buttons: 0 = ⏪, 1 = pause, 2 = play, 3 = ⏩.
fn transport(ui: &mut Ui, pal: &Palette, kind: u8, enabled: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(64.0, 56.0), Sense::click());
    let c = rect.center();
    if r.hovered() && enabled {
        ui.painter().circle_filled(c, 26.0, pal.pill);
    }
    let col = if enabled { pal.text } else { pal.border };
    let p = ui.painter();
    let tri = |p: &egui::Painter, tip: Pos2, dir: f32, h: f32| {
        let back = tip.x - dir * h * 0.95;
        p.add(Shape::convex_polygon(
            vec![tip, pos2(back, tip.y - h / 2.0), pos2(back, tip.y + h / 2.0)],
            col,
            Stroke::NONE,
        ));
    };
    match kind {
        0 => {
            tri(p, c + vec2(-17.0, 0.0), -1.0, 22.0);
            tri(p, c + vec2(2.0, 0.0), -1.0, 22.0);
        },
        3 => {
            tri(p, c + vec2(17.0, 0.0), 1.0, 22.0);
            tri(p, c + vec2(-2.0, 0.0), 1.0, 22.0);
        },
        1 => {
            p.rect_filled(Rect::from_center_size(c + vec2(-7.0, 0.0), vec2(8.0, 28.0)), 2.0, col);
            p.rect_filled(Rect::from_center_size(c + vec2(7.0, 0.0), vec2(8.0, 28.0)), 2.0, col);
        },
        _ => tri(p, c + vec2(13.0, 0.0), 1.0, 30.0),
    }
    r
}

fn speaker(p: &egui::Painter, c: Pos2, waves: u8, col: Color32) {
    p.add(Shape::convex_polygon(
        vec![
            c + vec2(-8.0, -3.0),
            c + vec2(-4.0, -3.0),
            c + vec2(1.0, -8.0),
            c + vec2(1.0, 8.0),
            c + vec2(-4.0, 3.0),
            c + vec2(-8.0, 3.0),
        ],
        col,
        Stroke::NONE,
    ));
    for i in 0..waves {
        let r = 5.0 + i as f32 * 4.0;
        let pts: Vec<Pos2> = (0..=8)
            .map(|k| {
                let a = -0.8 + 1.6 * k as f32 / 8.0;
                c + vec2(2.0 + r * a.cos(), r * a.sin())
            })
            .collect();
        p.add(Shape::line(pts, Stroke::new(1.6, col)));
    }
}

fn draw_note(p: &egui::Painter, c: Pos2, s: f32, color: Color32) {
    let stroke = Stroke::new((s * 0.12).max(2.0), color);
    let a = c + vec2(-s * 0.55, s * 0.55);
    let b = c + vec2(s * 0.55, s * 0.35);
    p.circle_filled(a, s * 0.28, color);
    p.circle_filled(b, s * 0.28, color);
    let at = a + vec2(s * 0.26, -s * 1.3);
    let bt = b + vec2(s * 0.26, -s * 1.3);
    p.line_segment([a + vec2(s * 0.26, 0.0), at], stroke);
    p.line_segment([b + vec2(s * 0.26, 0.0), bt], stroke);
    p.line_segment([at, bt], Stroke::new((s * 0.2).max(3.0), color));
}

fn big_round(ui: &mut Ui, pal: &Palette, icon: Icon, main: bool) -> Response {
    let size = if main { 56.0 } else { 48.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::click());
    let c = rect.center();
    let fill = if main { pal.accent } else if r.hovered() { pal.pill_hover } else { pal.pill };
    ui.painter().circle_filled(c, size / 2.0, fill);
    let col = if main { Color32::WHITE } else { pal.text };
    draw_icon(ui.painter(), Rect::from_center_size(c, vec2(22.0, 22.0)), icon, col);
    r
}

/// Small pill in the top bar: picture + title, like a phone's Now Playing.
fn now_playing_pill(
    ui: &mut Ui,
    pal: &Palette,
    t: &crate::desktop::nowplaying::Track,
    art: Option<&egui::TextureHandle>,
    compact: bool,
) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(if compact { 42.0 } else { 190.0 }, 42.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, 21.0, if r.hovered() { pal.pill_hover } else { pal.pill });
    if t.playing {
        p.rect_stroke(rect, 21.0, Stroke::new(1.2, pal.accent), StrokeKind::Inside);
    }
    let pic = if compact {
        Rect::from_center_size(rect.center(), vec2(30.0, 30.0))
    } else {
        Rect::from_center_size(rect.left_center() + vec2(22.0, 0.0), vec2(30.0, 30.0))
    };
    match art {
        Some(tex) => {
            egui::Image::from_texture(egui::load::SizedTexture::new(tex.id(), tex.size_vec2()))
                .corner_radius(8.0)
                .paint_at(ui, pic);
        },
        None => {
            p.rect_filled(pic, 8.0, pal.border);
            draw_note(p, pic.center() + vec2(0.0, 1.0), 7.0, if t.playing { pal.accent } else { pal.text_dim });
        },
    }
    if compact {
        return r;
    }
    let p = ui.painter();
    p.text(
        rect.left_top() + vec2(44.0, 5.0),
        Align2::LEFT_TOP,
        truncate(&t.title, 20),
        FontId::proportional(13.5),
        pal.text,
    );
    p.text(
        rect.left_top() + vec2(44.0, 22.0),
        Align2::LEFT_TOP,
        truncate(&if t.playing { t.artist.clone() } else { format!("Paused · {}", t.artist) }, 24),
        FontId::proportional(12.0),
        pal.text_dim,
    );
    r
}

fn engine_chip(ui: &mut Ui, pal: &Palette, label: &str, lit: bool, logo: Option<egui::load::SizedTexture>) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(96.0, 42.0), Sense::click());
    let p = ui.painter().clone();
    p.rect_filled(rect, 21.0, pal.pill);
    if lit {
        p.rect_stroke(rect, 21.0, Stroke::new(1.5, pal.accent), StrokeKind::Inside);
    }
    let mut text_at = rect.center();
    if let Some(l) = logo {
        let lr = Rect::from_center_size(rect.left_center() + vec2(24.0, 0.0), vec2(22.0, 22.0));
        egui::Image::from_texture(l).fit_to_exact_size(lr.size()).paint_at(ui, lr);
        text_at.x += 14.0;
    }
    p.text(
        text_at,
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(14.5),
        if lit { pal.accent } else { pal.text },
    );
    r
}

fn stat_chip(ui: &mut Ui, pal: &Palette, label: &str, value: &str, meter: Option<f32>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(112.0, 42.0), Sense::click());
    ui.painter().rect_filled(rect, 21.0, pal.pill);
    let p = ui.painter();
    p.text(
        rect.left_top() + vec2(16.0, 6.0),
        Align2::LEFT_TOP,
        label,
        FontId::proportional(11.5),
        pal.text_dim,
    );
    p.text(
        rect.left_top() + vec2(16.0, 19.0),
        Align2::LEFT_TOP,
        value,
        FontId::proportional(15.0),
        pal.text,
    );
    if let Some(f) = meter {
        let track = Rect::from_min_size(rect.left_bottom() + vec2(16.0, -6.0), vec2(80.0, 3.0));
        p.rect_filled(track, 2.0, pal.border);
        p.rect_filled(
            Rect::from_min_size(track.min, vec2(80.0 * f, 3.0)),
            2.0,
            pal.accent,
        );
    }
    resp
}

fn address_pill(
    ui: &mut Ui,
    pal: &Palette,
    location: &mut String,
    location_dirty: &mut bool,
    show_eye: bool,
    eye_lit: bool,
    star: Option<bool>,
) -> (Option<Response>, Option<Response>, bool) {
    let size = vec2(ui.available_width(), 42.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 21.0, pal.pill);
    ui.painter()
        .rect_stroke(rect, 21.0, Stroke::new(1.0, pal.border), StrokeKind::Inside);
    let lock = Rect::from_center_size(rect.left_center() + vec2(24.0, 0.0), vec2(18.0, 18.0));
    draw_icon(ui.painter(), lock, Icon::Lock, pal.text_dim);

    let right_pad = if show_eye { 52.0 } else { 16.0 } + if star.is_some() { 40.0 } else { 0.0 };
    let edit_rect = Rect::from_min_max(
        rect.min + vec2(44.0, 6.0),
        rect.max - vec2(right_pad, 6.0),
    );
    let eye = show_eye.then(|| {
        let er = Rect::from_center_size(rect.right_center() - vec2(24.0, 0.0), vec2(34.0, 34.0));
        let r = ui
            .interact(er, egui::Id::new("luzzu_eye"), Sense::click())
            .on_hover_text("Luzzu tools (Ctrl+Alt+Space)");
        let fill = if eye_lit {
            pal.accent.gamma_multiply(0.45)
        } else if r.hovered() {
            pal.pill_hover
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().circle_filled(er.center(), 17.0, fill);
        draw_icon(ui.painter(), er.shrink(8.0), Icon::Eye, if eye_lit { pal.text } else { pal.accent });
        r
    });
    let star_resp = star.map(|on| {
        let x = if show_eye { 64.0 } else { 24.0 };
        let sr = Rect::from_center_size(rect.right_center() - vec2(x, 0.0), vec2(34.0, 34.0));
        let r = ui
            .interact(sr, egui::Id::new("luzzu_star"), Sense::click())
            .on_hover_text(if on { "Remove from favourites (right-click to pin)" } else { "Add to favourites (right-click to pin)" });
        if r.hovered() {
            ui.painter().circle_filled(sr.center(), 17.0, pal.pill_hover);
        }
        draw_star(ui.painter(), sr.center(), 10.0, on, if on { Color32::from_rgb(0xf2, 0xb6, 0x32) } else { pal.text_dim });
        r
    });
    let id = egui::Id::new("location_input");
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(edit_rect));
    let field = child.add_sized(
        edit_rect.size(),
        egui::TextEdit::singleline(location)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(17.0))
            .text_color(pal.text)
            .vertical_align(egui::Align::Center)
            .hint_text(
                egui::RichText::new("Search or enter address")
                    .font(FontId::proportional(17.0))
                    .color(pal.text_dim),
            ),
    );
    if field.changed() {
        *location_dirty = true;
    }
    if child.input(|i| {
        i.clone().consume_key(egui::Modifiers::COMMAND, egui::Key::L) ||
            i.clone().consume_key(egui::Modifiers::ALT, egui::Key::D)
    }) {
        field.request_focus();
    }
    if field.gained_focus() &&
        let Some(mut state) = egui::text_edit::TextEditState::load(child.ctx(), id)
    {
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(location.chars().count()),
        )));
        state.store(child.ctx(), id);
    }
    let submitted = field.lost_focus() && child.input(|i| i.key_pressed(egui::Key::Enter));
    (eye, star_resp, submitted)
}

fn draw_star(p: &egui::Painter, c: Pos2, r: f32, filled: bool, color: Color32) {
    let pts: Vec<Pos2> = (0..10)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let rr = if i % 2 == 0 { r } else { r * 0.45 };
            c + vec2(a.cos(), a.sin()) * rr
        })
        .collect();
    if filled {
        // fill as triangles from the centre (star is not convex)
        for i in 0..10 {
            p.add(Shape::convex_polygon(vec![c, pts[i], pts[(i + 1) % 10]], color, Stroke::NONE));
        }
    } else {
        let mut closed = pts.clone();
        closed.push(pts[0]);
        p.add(Shape::line(closed, Stroke::new(1.8, color)));
    }
}

thread_local! {
    /// Page titles of tabs shown by the Edge engine.
    static EDGE_TITLES: RefCell<HashMap<WebViewId, String>> = RefCell::new(HashMap::new());
    /// Website of each Edge tab (for its logo).
    static EDGE_HOSTS: RefCell<HashMap<WebViewId, String>> = RefCell::new(HashMap::new());
}

/// The website's own logo, fetched by Luzzu, when the engine gave none (Edge tabs too).
fn site_logo(ctx: &egui::Context, webview: &WebView) -> Option<egui::load::SizedTexture> {
    let host = EDGE_HOSTS.with(|m| m.borrow().get(&webview.id()).cloned()).or_else(|| {
        webview.url().filter(|u| u.scheme() == "https" || u.scheme() == "http").and_then(|u| u.host_str().map(str::to_owned))
    })?;
    crate::desktop::siteicons::get(ctx, &host)
}

/// Sites Servo cannot play yet: they open in Edge by themselves (no sign-in needed).
/// The person can still pick Servo for one tab from the engine button.
const DEFAULT_MIC: &str = if cfg!(windows) { "Windows' default mic" } else { "Default mic" };

fn needs_edge(host: &str) -> bool {
    let h = host.trim_start_matches("m.").trim_start_matches("music.");
    h == "youtube.com" || h == "youtu.be" || h == "youtube-nocookie.com"
}

/// Pages where passwords or money are typed. Servo has no full sandbox yet, so these
/// open in Edge, which has Microsoft's security (sandbox, SmartScreen, updates).
fn sensitive_page(host: &str, path: &str) -> bool {
    const SITES: &[&str] = &[
        // Payments and sign-in services
        "paypal.com", "stripe.com", "checkout.stripe.com", "accounts.google.com", "login.microsoftonline.com",
        "login.live.com", "account.microsoft.com", "appleid.apple.com", "id.apple.com", "login.yahoo.com",
        "revolut.com", "wise.com", "klarna.com", "pay.google.com",
        // Banks (Malta, UK and big international ones)
        "bov.com", "hsbc.com.mt", "apsbank.com.mt", "bnf.bank", "mediterraneanbank.net", "lombardmalta.com",
        "hsbc.co.uk", "barclays.co.uk", "lloydsbank.com", "natwest.com", "santander.co.uk", "halifax.co.uk",
        "nationwide.co.uk", "monzo.com", "starlingbank.com", "tsb.co.uk", "rbs.co.uk", "metrobankonline.co.uk",
    ];
    let h = host.to_ascii_lowercase();
    if SITES.iter().any(|s| h == *s || h.ends_with(&format!(".{s}"))) {
        return true;
    }
    // Any bank's site, and sign-in / payment pages anywhere.
    if h.split('.').any(|part| part == "bank" || part.ends_with("bank") || part.starts_with("bank")) {
        return true;
    }
    let p = path.to_ascii_lowercase();
    ["/login", "/signin", "/sign-in", "/sign_in", "/logon", "/log-in", "/checkout", "/payment", "/pay/", "/oauth", "/auth/", "/2fa", "/password"]
        .iter()
        .any(|k| p.contains(k))
}

/// Title of a tab shown by Edge or VLC (for the window title bar).
pub(crate) fn engine_title(id: WebViewId) -> Option<String> {
    EDGE_TITLES.with(|m| m.borrow().get(&id).cloned()).filter(|t| !t.is_empty())
}

fn tab_label(webview: &WebView) -> String {
    if let Some(t) = EDGE_TITLES.with(|m| m.borrow().get(&webview.id()).cloned()) {
        return if t.is_empty() { "Edge tab".into() } else { t };
    }
    match (webview.page_title(), webview.url()) {
        (Some(title), _) if !title.is_empty() => title,
        (_, Some(url)) if url.scheme() == "servo" => "New tab".into(),
        (_, Some(url)) => url.host_str().map(str::to_owned).unwrap_or_else(|| url.to_string()),
        _ => "New tab".into(),
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        let mut t: String = s.chars().take(n.saturating_sub(1)).collect();
        t.push('…');
        t
    } else {
        s.to_owned()
    }
}

fn letter_color(s: &str) -> Color32 {
    let colors = [
        Color32::from_rgb(0x3a, 0x6f, 0xe0),
        Color32::from_rgb(0xe0, 0x4a, 0x3c),
        Color32::from_rgb(0xf2, 0xb6, 0x32),
        Color32::from_rgb(0x2e, 0xc4, 0xc9),
        Color32::from_rgb(0x7a, 0x5c, 0xc4),
    ];
    let h: usize = s.bytes().map(|b| b as usize).sum();
    colors[h % colors.len()]
}

fn draw_favicon(ui: &mut Ui, rect: Rect, fav: Option<egui::load::SizedTexture>, label: &str) {
    if let Some(fav) = fav {
        egui::Image::from_texture(fav)
            .fit_to_exact_size(rect.size())
            .paint_at(ui, rect);
    } else {
        ui.painter()
            .circle_filled(rect.center(), rect.width() / 2.0, letter_color(label));
        let letter = label.chars().next().unwrap_or('•').to_uppercase().to_string();
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            letter,
            FontId::proportional(rect.height() * 0.62),
            Color32::WHITE,
        );
    }
}

fn tab_pill(
    ui: &mut Ui,
    pal: &Palette,
    window: &ServoShellWindow,
    webview: WebView,
    fav: Option<egui::load::SizedTexture>,
    width: f32,
) {
    let label = tab_label(&webview);
    let active = window.active_webview().map(|w| w.id()) == Some(webview.id());
    let (rect, r) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
    let fill = if active {
        pal.pill_hover
    } else if r.hovered() {
        pal.pill
    } else {
        pal.bg
    };
    ui.painter().rect_filled(rect, 12.0, fill);
    ui.painter()
        .rect_stroke(rect, 12.0, Stroke::new(1.0, pal.border), StrokeKind::Inside);
    if active {
        let line = Rect::from_min_size(rect.left_bottom() + vec2(14.0, -4.0), vec2(rect.width() - 28.0, 3.0));
        ui.painter().rect_filled(line, 2.0, pal.accent);
    }
    let fr = Rect::from_center_size(rect.left_center() + vec2(20.0, 0.0), vec2(18.0, 18.0));
    draw_favicon(ui, fr, fav, &label);
    ui.painter().text(
        rect.left_center() + vec2(38.0, 0.0),
        Align2::LEFT_CENTER,
        truncate(&label, ((width - 74.0) / 7.6) as usize),
        FontId::proportional(15.0),
        pal.text,
    );
    let close = Rect::from_center_size(rect.right_center() - vec2(18.0, 0.0), vec2(24.0, 24.0));
    let cr = ui.interact(close, egui::Id::new(("tabclose", webview.id())), Sense::click());
    if cr.hovered() {
        ui.painter().circle_filled(close.center(), 12.0, pal.pill_hover);
    }
    draw_icon(ui.painter(), close.shrink(6.0), Icon::Close, pal.text);
    let r = r.on_hover_text(&label);
    if cr.clicked() || r.middle_clicked() {
        window.queue_user_interface_command(UserInterfaceCommand::CloseWebView(webview.id()));
    } else if r.clicked() && !active {
        window.activate_webview(webview.id());
    }
}

fn tab_card(
    ui: &mut Ui,
    pal: &Palette,
    window: &ServoShellWindow,
    webview: WebView,
    fav: Option<egui::load::SizedTexture>,
    thumb: Option<egui::load::SizedTexture>,
) {
    let label = tab_label(&webview);
    let active = window.active_webview().map(|w| w.id()) == Some(webview.id());
    let (rect, r) = ui.allocate_exact_size(vec2(232.0, 170.0), Sense::click());
    ui.painter().rect_filled(rect, 14.0, pal.panel);
    let stroke = if active {
        Stroke::new(3.0, pal.accent)
    } else if r.hovered() {
        Stroke::new(1.5, pal.text_dim)
    } else {
        Stroke::new(1.0, pal.border)
    };

    // picture area
    let pic = Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(rect.width() - 12.0, 118.0));
    if let Some(thumb) = thumb {
        // show the top part of the page, filling the width
        let uv_h = (pic.height() / pic.width()) * (thumb.size.x / thumb.size.y);
        egui::Image::from_texture(thumb)
            .uv(Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, uv_h.min(1.0))))
            .corner_radius(10.0)
            .paint_at(ui, pic);
    } else {
        ui.painter().rect_filled(pic, 10.0, pal.pill);
        let c = Rect::from_center_size(pic.center(), vec2(46.0, 46.0));
        draw_favicon(ui, c, fav, &label);
    }

    // name row
    let fr = Rect::from_center_size(pos2(rect.left() + 22.0, rect.bottom() - 22.0), vec2(20.0, 20.0));
    draw_favicon(ui, fr, fav, &label);
    ui.painter().text(
        pos2(rect.left() + 42.0, rect.bottom() - 22.0),
        Align2::LEFT_CENTER,
        truncate(&label, 20),
        FontId::proportional(16.0),
        pal.text,
    );
    let close = Rect::from_center_size(pos2(rect.right() - 22.0, rect.bottom() - 22.0), vec2(26.0, 26.0));
    let cr = ui.interact(close, egui::Id::new(("cardclose", webview.id())), Sense::click());
    if cr.hovered() {
        ui.painter().circle_filled(close.center(), 13.0, pal.pill_hover);
    }
    draw_icon(ui.painter(), close.shrink(7.0), Icon::Close, pal.text);
    ui.painter().rect_stroke(rect, 14.0, stroke, StrokeKind::Inside);

    let r = r.on_hover_text(&label);
    if cr.clicked() || r.middle_clicked() {
        window.queue_user_interface_command(UserInterfaceCommand::CloseWebView(webview.id()));
    } else if r.clicked() && !active {
        window.activate_webview(webview.id());
    }
}

// ---------------------------------------------------------------- icons

pub fn draw_icon(p: &egui::Painter, r: Rect, icon: Icon, color: Color32) {
    let s = Stroke::new(2.0, color);
    let c = r.center();
    let w = r.width();
    let h = r.height();
    match icon {
        Icon::Back => {
            p.line_segment([pos2(r.left() + 2.0, c.y), pos2(r.right() - 2.0, c.y)], s);
            p.add(Shape::line(
                vec![pos2(c.x - 1.0, r.top() + 3.0), pos2(r.left() + 2.0, c.y), pos2(c.x - 1.0, r.bottom() - 3.0)],
                s,
            ));
        },
        Icon::Forward => {
            p.line_segment([pos2(r.left() + 2.0, c.y), pos2(r.right() - 2.0, c.y)], s);
            p.add(Shape::line(
                vec![pos2(c.x + 1.0, r.top() + 3.0), pos2(r.right() - 2.0, c.y), pos2(c.x + 1.0, r.bottom() - 3.0)],
                s,
            ));
        },
        Icon::Reload => {
            let rad = w * 0.42;
            let pts: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let a = -0.6 + i as f32 / 24.0 * 5.0;
                    c + vec2(a.cos(), a.sin()) * rad
                })
                .collect();
            let end = *pts.last().unwrap();
            p.add(Shape::line(pts, s));
            // arrow head at the start of the arc
            let a0 = -0.6f32;
            let tip = c + vec2(a0.cos(), a0.sin()) * rad;
            p.add(Shape::line(
                vec![tip + vec2(-5.0, -1.0), tip, tip + vec2(1.0, -5.5)],
                s,
            ));
            let _ = end;
        },
        Icon::Stop | Icon::Close => {
            let k = w * 0.32;
            p.line_segment([c + vec2(-k, -k), c + vec2(k, k)], s);
            p.line_segment([c + vec2(-k, k), c + vec2(k, -k)], s);
        },
        Icon::Plus => {
            let k = w * 0.4;
            p.line_segment([c + vec2(-k, 0.0), c + vec2(k, 0.0)], s);
            p.line_segment([c + vec2(0.0, -k), c + vec2(0.0, k)], s);
        },
        Icon::Sun => {
            p.circle_stroke(c, w * 0.2, s);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * w * 0.34, c + d * w * 0.48], s);
            }
        },
        Icon::Shield => {
            let pts = vec![
                pos2(c.x, r.top()),
                pos2(r.right() - 1.0, r.top() + h * 0.2),
                pos2(r.right() - 1.0, c.y),
                pos2(c.x, r.bottom()),
                pos2(r.left() + 1.0, c.y),
                pos2(r.left() + 1.0, r.top() + h * 0.2),
                pos2(c.x, r.top()),
            ];
            p.add(Shape::line(pts, s));
        },
        Icon::Gear => {
            p.circle_stroke(c, w * 0.18, s);
            p.circle_stroke(c, w * 0.36, s);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * w * 0.36, c + d * w * 0.5], Stroke::new(3.0, color));
            }
        },
        Icon::Lock => {
            let body = Rect::from_min_max(pos2(r.left() + 2.0, c.y - 1.0), pos2(r.right() - 2.0, r.bottom()));
            p.rect_stroke(body, 2.0, s, StrokeKind::Inside);
            let rad = w * 0.26;
            let pts: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let a = std::f32::consts::PI + i as f32 / 12.0 * std::f32::consts::PI;
                    pos2(c.x, c.y - 1.0) + vec2(a.cos() * rad, a.sin() * rad * 1.3)
                })
                .collect();
            p.add(Shape::line(pts, s));
        },
        Icon::Eye => {
            let pts_top: Vec<Pos2> = (0..=16).map(|i| { let t = i as f32 / 16.0; pos2(r.left() + t * w, c.y - (t * std::f32::consts::PI).sin() * h * 0.42) }).collect();
            let pts_bot: Vec<Pos2> = (0..=16).map(|i| { let t = i as f32 / 16.0; pos2(r.left() + t * w, c.y + (t * std::f32::consts::PI).sin() * h * 0.42) }).collect();
            p.add(Shape::line(pts_top, s));
            p.add(Shape::line(pts_bot, s));
            p.circle_stroke(c, w * 0.2, s);
            p.circle_filled(c, w * 0.08, color);
        },
        Icon::Speaker => {
            let body = vec![pos2(r.left(), c.y - h * 0.18), pos2(r.left() + w * 0.25, c.y - h * 0.18), pos2(r.left() + w * 0.5, r.top() + 1.0), pos2(r.left() + w * 0.5, r.bottom() - 1.0), pos2(r.left() + w * 0.25, c.y + h * 0.18), pos2(r.left(), c.y + h * 0.18), pos2(r.left(), c.y - h * 0.18)];
            p.add(Shape::line(body, s));
            for k in [0.22f32, 0.4] {
                let pts: Vec<Pos2> = (0..=10).map(|i| { let a = -0.9 + 1.8 * i as f32 / 10.0; pos2(r.left() + w * 0.55, c.y) + vec2(a.cos(), a.sin()) * w * k }).collect();
                p.add(Shape::line(pts, s));
            }
        },
        Icon::Pause => {
            p.line_segment([pos2(c.x - w * 0.18, r.top() + 2.0), pos2(c.x - w * 0.18, r.bottom() - 2.0)], Stroke::new(3.0, color));
            p.line_segment([pos2(c.x + w * 0.18, r.top() + 2.0), pos2(c.x + w * 0.18, r.bottom() - 2.0)], Stroke::new(3.0, color));
        },
        Icon::Play => {
            p.add(Shape::convex_polygon(vec![pos2(c.x - w * 0.25, r.top() + 1.0), pos2(c.x + w * 0.35, c.y), pos2(c.x - w * 0.25, r.bottom() - 1.0)], color, Stroke::NONE));
        },
        Icon::ZoomIn | Icon::ZoomOut | Icon::Lens => {
            let gc = c + vec2(-w * 0.1, -h * 0.1);
            p.circle_stroke(gc, w * 0.32, s);
            p.line_segment([gc + vec2(w * 0.23, h * 0.23), pos2(r.right(), r.bottom())], Stroke::new(3.0, color));
            match icon {
                Icon::ZoomIn => {
                    p.line_segment([gc + vec2(-w * 0.15, 0.0), gc + vec2(w * 0.15, 0.0)], s);
                    p.line_segment([gc + vec2(0.0, -h * 0.15), gc + vec2(0.0, h * 0.15)], s);
                },
                Icon::ZoomOut => {
                    p.line_segment([gc + vec2(-w * 0.15, 0.0), gc + vec2(w * 0.15, 0.0)], s);
                },
                _ => {},
            }
        },
        Icon::Ruler => {
            let band = Rect::from_center_size(c, vec2(w, h * 0.42));
            p.rect_stroke(band, 2.0, s, StrokeKind::Inside);
            for k in 1..5 {
                let x = band.left() + band.width() * k as f32 / 5.0;
                p.line_segment([pos2(x, band.top()), pos2(x, band.top() + band.height() * 0.45)], Stroke::new(1.5, color));
            }
        },
        Icon::Snow => {
            for k in 0..3 {
                let a = k as f32 * std::f32::consts::PI / 3.0;
                let d = vec2(a.cos(), a.sin()) * w * 0.48;
                p.line_segment([c - d, c + d], s);
            }
        },
        Icon::Camera => {
            let body = Rect::from_min_max(pos2(r.left(), r.top() + h * 0.25), r.max);
            p.rect_stroke(body, 3.0, s, StrokeKind::Inside);
            p.rect_filled(Rect::from_min_size(pos2(c.x - w * 0.18, r.top() + h * 0.08), vec2(w * 0.36, h * 0.18)), 1.0, color);
            p.circle_stroke(body.center(), w * 0.2, s);
        },
        Icon::Scissors => {
            p.circle_stroke(pos2(r.left() + w * 0.22, r.bottom() - h * 0.22), w * 0.18, s);
            p.circle_stroke(pos2(r.right() - w * 0.22, r.bottom() - h * 0.22), w * 0.18, s);
            p.line_segment([pos2(r.left() + w * 0.32, r.bottom() - h * 0.36), pos2(r.right() - w * 0.1, r.top())], s);
            p.line_segment([pos2(r.right() - w * 0.32, r.bottom() - h * 0.36), pos2(r.left() + w * 0.1, r.top())], s);
        },
        Icon::Mic => {
            // Upright microphone: rounded head, cup, stand.
            let head = Rect::from_center_size(pos2(c.x, r.top() + h * 0.3), vec2(w * 0.34, h * 0.56));
            p.rect_filled(head, w * 0.17, color);
            let pts: Vec<Pos2> = (0..=12).map(|i| { let a = std::f32::consts::PI * i as f32 / 12.0; pos2(c.x, r.top() + h * 0.42) + vec2(a.cos() * w * 0.32, a.sin() * h * 0.3) }).collect();
            p.add(Shape::line(pts, s));
            p.line_segment([pos2(c.x, r.top() + h * 0.72), pos2(c.x, r.bottom())], s);
        },
        Icon::Record => {
            p.circle_stroke(c, w * 0.46, s);
            p.circle_filled(c, w * 0.26, Color32::from_rgb(0xe0, 0x4a, 0x3c));
        },
        Icon::Sparkle => {
            let star = |c: Pos2, r: f32| {
                p.line_segment([c - vec2(0.0, r), c + vec2(0.0, r)], s);
                p.line_segment([c - vec2(r, 0.0), c + vec2(r, 0.0)], s);
                p.line_segment([c - vec2(r, r) * 0.45, c + vec2(r, r) * 0.45], s);
                p.line_segment([c + vec2(-r, r) * 0.45, c + vec2(r, -r) * 0.45], s);
            };
            star(pos2(r.left() + w * 0.4, r.top() + h * 0.58), w * 0.38);
            star(pos2(r.right() - w * 0.16, r.top() + h * 0.18), w * 0.16);
        },
        Icon::Puzzle => {
            let b = Rect::from_min_max(pos2(r.left() + 1.0, r.top() + h * 0.25), pos2(r.right() - w * 0.25, r.bottom() - 1.0));
            p.rect_stroke(b, 2.0, s, StrokeKind::Inside);
            p.circle_stroke(pos2(b.center().x, b.top() - h * 0.06), w * 0.13, s);
            p.circle_stroke(pos2(b.right() + w * 0.06, b.center().y), w * 0.13, s);
        },
        Icon::Clock => {
            p.circle_stroke(c, w * 0.45, s);
            p.line_segment([c, c + vec2(0.0, -h * 0.28)], s);
            p.line_segment([c, c + vec2(w * 0.2, h * 0.1)], s);
        },
        Icon::Layout => {
            p.rect_stroke(r.shrink(1.0), 3.0, s, StrokeKind::Inside);
            p.line_segment([pos2(r.right() - w * 0.35, r.top() + 1.0), pos2(r.right() - w * 0.35, r.bottom() - 1.0)], s);
        },
    }
    let _ = CornerRadius::ZERO;
}

/// What came back from a theme file window.
pub(crate) enum ThemeFile {
    Picture(String, Result<String, String>),
    Imported(Result<crate::desktop::themes::Theme, String>),
    Exported(Result<String, String>),
}
