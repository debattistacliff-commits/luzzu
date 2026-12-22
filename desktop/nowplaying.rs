/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! "Now Playing": finds music or video playing in any tab, with its title,
//! artist and picture, so the top bar can show a small pill like a phone.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use servo::{JSValue, WebViewId};

/// Asks a page: is anything playing? Returns [any, playing, title, artist, picture].
pub const POLL_SCRIPT: &str = r#"(function(){
  try {
    var m = [].slice.call(document.querySelectorAll('audio,video'));
    var any = m.some(function(e){ return e.currentTime > 0 || !e.paused; });
    var playing = m.some(function(e){ return !e.paused && !e.ended; });
    var md = null; try { md = navigator.mediaSession && navigator.mediaSession.metadata; } catch(x) {}
    var t = (md && md.title) || document.title || '';
    var a = (md && md.artist) || location.hostname.replace(/^www\./, '');
    var art = '';
    if (md && md.artwork && md.artwork.length) art = md.artwork[md.artwork.length - 1].src;
    if (!art) {
      var sel = ['meta[property="og:image"]', 'meta[name="twitter:image"]'];
      for (var i = 0; i < sel.length && !art; i++) { var o = document.querySelector(sel[i]); if (o) art = o.content; }
    }
    if (!art) { var l = document.querySelector('link[rel="apple-touch-icon"], link[rel~="icon"]'); if (l) art = l.href; }
    if (art) { try { art = new URL(art, location.href).href; } catch(x) { art = ''; } }
    var cur = m.filter(function(e){ return !e.paused; })[0] || m.filter(function(e){ return e.currentTime > 0; })[0] || m[0];
    var pos = cur ? cur.currentTime : 0;
    var dur = cur && isFinite(cur.duration) ? cur.duration : -1;
    var vol = cur ? (cur.muted ? 0 : cur.volume) : 1;
    return [any, playing, t, a, art, pos, dur, vol, !!md];
  } catch (e) { return [false, false, '', '', '', 0, -1, 1, false]; }
})()"#;

/// JavaScript that moves the playing media by `secs` seconds.
pub fn seek_script(secs: f64) -> String {
    format!("(function(){{var m=[].slice.call(document.querySelectorAll('audio,video'));var c=m.filter(function(e){{return !e.paused}})[0]||m[0];if(c&&isFinite(c.duration))c.currentTime=Math.max(0,Math.min(c.duration,c.currentTime+({secs})));}})()")
}

/// JavaScript that jumps to a point (0..1) of the playing media.
pub fn seek_to_script(frac: f64) -> String {
    format!("(function(){{var m=[].slice.call(document.querySelectorAll('audio,video'));var c=m.filter(function(e){{return !e.paused}})[0]||m[0];if(c&&isFinite(c.duration))c.currentTime=c.duration*{frac};}})()")
}

/// JavaScript that sets the volume (0..1) of all media on the page.
pub fn volume_script(v: f32) -> String {
    format!("(function(){{[].slice.call(document.querySelectorAll('audio,video')).forEach(function(e){{e.muted=false;e.volume={v};}});}})()")
}

/// Pause if playing, otherwise play the first audio/video on the page.
pub const TOGGLE_SCRIPT: &str = r#"(function(){
  var m = [].slice.call(document.querySelectorAll('audio,video'));
  var on = m.filter(function(e){ return !e.paused; });
  if (on.length) { on.forEach(function(e){ e.pause(); }); }
  else { var last = m.filter(function(e){ return e.currentTime > 0; })[0] || m[0]; if (last) last.play(); }
})()"#;

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub tab: WebViewId,
    pub title: String,
    pub artist: String,
    pub art: String,
    pub playing: bool,
    /// true when VLC inside Luzzu is playing it
    pub vlc: bool,
    /// Where it is (seconds) and how long it is (None = live).
    pub pos: f64,
    pub dur: Option<f64>,
    pub volume: f32,
    /// The site says what's playing (so ⏪ ⏩ mean previous/next song).
    pub has_meta: bool,
    pub host: String,
}

#[derive(Clone, Default)]
pub struct Report {
    pub any: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub art: String,
    pub pos: f64,
    pub dur: f64,
    pub volume: f32,
    pub has_meta: bool,
}

pub struct NowPlaying {
    pub current: Option<Track>,
    pub reports: Rc<RefCell<HashMap<WebViewId, Report>>>,
    pub last_poll: Instant,
    /// When `current.pos` was measured (to move the bar smoothly between checks).
    pub measured: Instant,
    /// The tab that played most recently (kept while paused).
    last_tab: Option<WebViewId>,
    art: Option<(String, egui::TextureHandle)>,
    art_loading: Arc<Mutex<Option<(String, Option<egui::ColorImage>)>>>,
    art_requested: String,
}

impl Default for NowPlaying {
    fn default() -> Self {
        Self {
            current: None,
            reports: Default::default(),
            last_poll: Instant::now() - Duration::from_secs(10),
            measured: Instant::now(),
            last_tab: None,
            art: None,
            art_loading: Default::default(),
            art_requested: String::new(),
        }
    }
}

/// Same as `parse`, for answers from Edge tabs (JSON).
pub fn parse_json(v: &serde_json::Value) -> Option<Report> {
    let a = v.as_array()?;
    let b = |i: usize| a.get(i).and_then(|x| x.as_bool()).unwrap_or(false);
    let s = |i: usize| a.get(i).and_then(|x| x.as_str()).unwrap_or("").to_owned();
    let n = |i: usize, d: f64| a.get(i).and_then(|x| x.as_f64()).unwrap_or(d);
    Some(Report {
        any: b(0),
        playing: b(1),
        title: s(2),
        artist: s(3),
        art: s(4),
        pos: n(5, 0.0),
        dur: n(6, -1.0),
        volume: n(7, 1.0) as f32,
        has_meta: b(8),
    })
}

/// Next / previous song: press the site's own button (YouTube, YouTube Music, Spotify…),
/// otherwise jump 15 seconds.
pub fn skip_script(next: bool) -> String {
    format!(r#"(function(n){{
  var s = n ? ['.ytp-next-button','ytmusic-player-bar .next-button','[data-testid="control-button-skip-forward"]','[aria-label="Next"]','[aria-label="Next track"]']
            : ['ytmusic-player-bar .previous-button','[data-testid="control-button-skip-back"]','[aria-label="Previous"]','[aria-label="Previous track"]'];
  for (var i = 0; i < s.length; i++) {{ var b = document.querySelector(s[i]); if (b && b.offsetParent !== null) {{ b.click(); return true; }} }}
  var m = [].slice.call(document.querySelectorAll('audio,video'));
  var c = m.filter(function(e){{ return !e.paused; }})[0] || m[0];
  if (c && isFinite(c.duration)) c.currentTime = Math.max(0, c.currentTime + (n ? 15 : -15));
  return false;
}})({next})"#)
}

pub fn parse(v: &JSValue) -> Option<Report> {
    let JSValue::Array(items) = v else { return None };
    let b = |i: usize| matches!(items.get(i), Some(JSValue::Boolean(true)));
    let s = |i: usize| match items.get(i) {
        Some(JSValue::String(s)) => s.clone(),
        _ => String::new(),
    };
    let n = |i: usize, d: f64| match items.get(i) {
        Some(JSValue::Number(x)) => *x,
        _ => d,
    };
    Some(Report {
        any: b(0),
        playing: b(1),
        title: s(2),
        artist: s(3),
        art: s(4),
        pos: n(5, 0.0),
        dur: n(6, -1.0),
        volume: n(7, 1.0) as f32,
        has_meta: b(8),
    })
}

impl NowPlaying {
    pub fn due(&mut self) -> bool {
        if self.last_poll.elapsed() >= Duration::from_secs(2) {
            self.last_poll = Instant::now();
            true
        } else {
            false
        }
    }

    /// Choose what the pill shows: something playing first, else the last thing paused.
    pub fn choose(&mut self, mut candidates: Vec<Track>) {
        candidates.sort_by_key(|t| !t.playing);
        let pick = candidates
            .iter()
            .find(|t| t.playing)
            .or_else(|| candidates.iter().find(|t| Some(t.tab) == self.last_tab))
            .cloned();
        if let Some(t) = &pick {
            self.last_tab = Some(t.tab);
        } else {
            self.last_tab = None;
        }
        self.current = pick;
        self.measured = Instant::now();
    }

    /// Position now, counting the time since the last check while playing.
    pub fn position(&self) -> f64 {
        let Some(t) = &self.current else { return 0.0 };
        let extra = if t.playing { self.measured.elapsed().as_secs_f64() } else { 0.0 };
        match t.dur {
            Some(d) => (t.pos + extra).min(d),
            None => t.pos + extra,
        }
    }

    /// The picture for the current track, downloaded once in the background.
    pub fn art(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        let url = self.current.as_ref()?.art.clone();
        if url.is_empty() {
            return None;
        }
        if let Some((u, tex)) = &self.art && *u == url {
            return Some(tex.clone());
        }
        if let Some((u, img)) = self.art_loading.lock().ok()?.take() {
            if let Some(img) = img {
                let tex = ctx.load_texture(format!("np-art-{u}"), img, egui::TextureOptions::LINEAR);
                self.art = Some((u.clone(), tex.clone()));
                if u == url {
                    return Some(tex);
                }
            }
        }
        if self.art_requested != url {
            self.art_requested = url.clone();
            let slot = self.art_loading.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let img = download_image(&url);
                if let Ok(mut s) = slot.lock() {
                    *s = Some((url, img));
                }
                ctx.request_repaint();
            });
        }
        None
    }
}

fn download_image(url: &str) -> Option<egui::ColorImage> {
    if !url.starts_with("http") {
        return None;
    }
    let tmp = std::env::temp_dir().join(format!("luzzu-art-{}.img", std::process::id()));
    let mut cmd = std::process::Command::new("curl.exe");
    cmd.args(["-s", "-L", "--max-time", "8", "-o"]).arg(&tmp).arg(url);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.status().ok()?;
    let bytes = std::fs::read(&tmp).ok()?;
    let _ = std::fs::remove_file(&tmp);
    let img = image::load_from_memory(&bytes).ok()?;
    let img = img.thumbnail(320, 320).to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    ))
}
