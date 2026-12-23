/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Optional VLC player inside a Luzzu tab, for systems other than Windows. It uses the
//! libVLC that comes with an installed VLC; without it this is simply off.
//!
//! VLC draws each picture into memory and Luzzu paints it, so it works on X11 and Wayland.

use std::ffi::{CString, c_char, c_int, c_uint, c_void};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use libloading::os::unix::{Library, RTLD_GLOBAL, RTLD_NOW, Symbol};

type Inst = c_void;
type Media = c_void;
type Player = c_void;
type LockCb = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> *mut c_void;
type UnlockCb = unsafe extern "C" fn(*mut c_void, *mut c_void, *const *mut c_void);
type DisplayCb = unsafe extern "C" fn(*mut c_void, *mut c_void);
type SetupCb = unsafe extern "C" fn(
    *mut *mut c_void,
    *mut c_char,
    *mut c_uint,
    *mut c_uint,
    *mut c_uint,
    *mut c_uint,
) -> c_uint;
type CleanupCb = unsafe extern "C" fn(*mut c_void);

struct Api {
    _lib: Library,
    media_new_location: Symbol<unsafe extern "C" fn(*mut Inst, *const c_char) -> *mut Media>,
    media_release: Symbol<unsafe extern "C" fn(*mut Media)>,
    media_add_option: Symbol<unsafe extern "C" fn(*mut Media, *const c_char)>,
    player_new_from_media: Symbol<unsafe extern "C" fn(*mut Media) -> *mut Player>,
    player_release: Symbol<unsafe extern "C" fn(*mut Player)>,
    set_callbacks: Symbol<unsafe extern "C" fn(*mut Player, LockCb, UnlockCb, DisplayCb, *mut c_void)>,
    set_format_callbacks: Symbol<unsafe extern "C" fn(*mut Player, SetupCb, CleanupCb)>,
    play: Symbol<unsafe extern "C" fn(*mut Player) -> c_int>,
    set_pause: Symbol<unsafe extern "C" fn(*mut Player, c_int)>,
    stop: Symbol<unsafe extern "C" fn(*mut Player)>,
    is_playing: Symbol<unsafe extern "C" fn(*mut Player) -> c_int>,
    get_state: Symbol<unsafe extern "C" fn(*mut Player) -> c_int>,
    get_time: Symbol<unsafe extern "C" fn(*mut Player) -> i64>,
    set_volume: Symbol<unsafe extern "C" fn(*mut Player, c_int) -> c_int>,
    inst: usize,
}

// SAFETY: only ever used from the UI thread; libVLC itself is thread-safe.
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let names: &[&str] = if cfg!(target_os = "macos") {
            &["/Applications/VLC.app/Contents/MacOS/lib/libvlc.dylib"]
        } else {
            &["libvlc.so.5", "libvlc.so"]
        };
        // SAFETY: loading VLC's own library; the types above follow its public headers.
        // RTLD_GLOBAL: VLC's plugins look up symbols in it.
        let lib = names.iter().find_map(|n| Library::open(Some(*n), RTLD_NOW | RTLD_GLOBAL).ok())?;
        macro_rules! sym {
            ($n:literal) => {
                lib.get(concat!($n, "\0").as_bytes()).ok()?
            };
        }
        let new: Symbol<unsafe extern "C" fn(c_int, *const *const c_char) -> *mut Inst> = sym!("libvlc_new");
        // LUZZU_VLC_LOG=1 prints everything VLC does, to find out why a stream won't play.
        let talk = if std::env::var_os("LUZZU_VLC_LOG").is_some() { c"-vv" } else { c"--quiet" };
        let mut args = vec![
            c"--no-video-title-show".as_ptr(),
            talk.as_ptr(),
            // A little more in store, so a slow moment on the internet is not heard.
            c"--live-caching=3000".as_ptr(),
        ];
        // VLC's PulseAudio output loses its timing on PipeWire with some sound cards: the sound
        // stops and starts. Its ALSA output, which PipeWire also takes, plays smoothly.
        if ["/etc/alsa/conf.d", "/usr/share/alsa/alsa.conf.d"]
            .iter()
            .any(|d| std::path::Path::new(d).join("99-pipewire-default.conf").exists())
        {
            args.push(c"--aout=alsa,any".as_ptr());
        }
        let inst = new(args.len() as c_int, args.as_ptr());
        if inst.is_null() {
            return None;
        }
        Some(Api {
            media_new_location: sym!("libvlc_media_new_location"),
            media_release: sym!("libvlc_media_release"),
            media_add_option: sym!("libvlc_media_add_option"),
            player_new_from_media: sym!("libvlc_media_player_new_from_media"),
            player_release: sym!("libvlc_media_player_release"),
            set_callbacks: sym!("libvlc_video_set_callbacks"),
            set_format_callbacks: sym!("libvlc_video_set_format_callbacks"),
            play: sym!("libvlc_media_player_play"),
            set_pause: sym!("libvlc_media_player_set_pause"),
            stop: sym!("libvlc_media_player_stop"),
            is_playing: sym!("libvlc_media_player_is_playing"),
            get_state: sym!("libvlc_media_player_get_state"),
            get_time: sym!("libvlc_media_player_get_time"),
            set_volume: sym!("libvlc_audio_set_volume"),
            inst: inst as usize,
            _lib: lib,
        })
    })
    .as_ref()
}

/// Is VLC installed so it can play inside Luzzu?
pub fn available() -> bool {
    api().is_some()
}

/// Pictures are kept aligned: VLC's converters are faster (and some need it).
#[repr(align(64))]
#[derive(Clone, Copy)]
struct Block(#[allow(dead_code)] [u8; 64]);

#[derive(Default)]
struct Pictures {
    /// VLC writes here...
    back: Vec<Block>,
    /// ...and Luzzu reads the finished one here.
    front: Vec<Block>,
    width: usize,
    height: usize,
    pitch: usize,
    /// Goes up with every finished picture.
    count: u64,
}

type Shared = Mutex<Pictures>;

fn pictures<'a>(opaque: *mut c_void) -> std::sync::MutexGuard<'a, Pictures> {
    // SAFETY: `opaque` is the Arc's content; VlcView keeps it alive until the player is stopped.
    let shared = unsafe { &*(opaque as *const Shared) };
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

/// VLC tells the size of the video; ask for RGBA, and not more than full HD (VLC scales).
unsafe extern "C" fn setup(
    opaque: *mut *mut c_void,
    chroma: *mut c_char,
    width: *mut c_uint,
    height: *mut c_uint,
    pitches: *mut c_uint,
    lines: *mut c_uint,
) -> c_uint {
    // SAFETY: VLC passes valid pointers; chroma has room for four characters.
    unsafe {
        let (w, h) = (*width as f64, *height as f64);
        if w < 1.0 || h < 1.0 {
            return 0;
        }
        let k = (1920.0 / w).min(1080.0 / h).min(1.0);
        let (w, h) = (((w * k) as usize).max(1), ((h * k) as usize).max(1));
        let pitch = (w * 4).next_multiple_of(64);
        // Some converters write a few lines more than asked.
        let rows = h.next_multiple_of(32);
        std::ptr::copy_nonoverlapping(c"RGBA".as_ptr(), chroma, 4);
        *width = w as c_uint;
        *height = h as c_uint;
        *pitches = pitch as c_uint;
        *lines = rows as c_uint;
        let mut p = pictures(*opaque);
        let blocks = pitch * rows / 64;
        p.back = vec![Block([0; 64]); blocks];
        p.front = vec![Block([0; 64]); blocks];
        (p.width, p.height, p.pitch) = (w, h, pitch);
        1
    }
}

unsafe extern "C" fn cleanup(_opaque: *mut c_void) {}

unsafe extern "C" fn lock(opaque: *mut c_void, planes: *mut *mut c_void) -> *mut c_void {
    // Only `display`, on this same VLC thread, swaps the two pictures, so the pointer stays good.
    let ptr = pictures(opaque).back.as_mut_ptr() as *mut c_void;
    // SAFETY: RGBA has one plane.
    unsafe { *planes = ptr };
    std::ptr::null_mut()
}

unsafe extern "C" fn unlock(_: *mut c_void, _: *mut c_void, _: *const *mut c_void) {}

unsafe extern "C" fn display(opaque: *mut c_void, _: *mut c_void) {
    let mut p = pictures(opaque);
    let p = &mut *p;
    std::mem::swap(&mut p.back, &mut p.front);
    p.count += 1;
}

pub struct VlcView {
    player: *mut Player,
    shared: Arc<Shared>,
    /// The web page this stream came from (to go back to it).
    pub page: String,
    pub stream: String,
    paused: bool,
    paused_at: Instant,
    /// Stopped instead of paused (live TV).
    halted: bool,
    pub volume: i32,
    started: Instant,
    pub tries_left: u8,
    texture: Option<egui::TextureHandle>,
    shown: u64,
}

impl VlcView {
    pub fn new(_parent: isize, stream: &str, page: &str) -> Result<Self, String> {
        let api = api().ok_or("VLC is not installed")?;
        let shared: Arc<Shared> = Default::default();
        // SAFETY: plain libVLC calls with valid pointers; `shared` outlives the player (see Drop).
        unsafe {
            log::info!("VLC inside Luzzu plays {stream}");
            let url = CString::new(stream).map_err(|e| e.to_string())?;
            let media = (api.media_new_location)(api.inst as *mut Inst, url.as_ptr());
            if media.is_null() {
                return Err("VLC could not open the stream".into());
            }
            // Look like the web page asking: some TV servers refuse anything else.
            let origin = url::Url::parse(page).map(|u| u.origin().ascii_serialization()).unwrap_or_default();
            let mut opts = vec![
                format!(":http-referrer={origin}/"),
                ":http-user-agent=Mozilla/5.0 (X11; Linux x86_64; rv:153.0) Gecko/20100101 Firefox/153.0".to_owned(),
                ":network-caching=3000".to_owned(),
            ];
            if let Some(proxy) = crate::desktop::luzzu::Settings::load().active_proxy() {
                opts.push(format!(":http-proxy={proxy}"));
            }
            for opt in opts {
                if let Ok(c) = CString::new(opt) {
                    (api.media_add_option)(media, c.as_ptr());
                }
            }
            let player = (api.player_new_from_media)(media);
            (api.media_release)(media);
            if player.is_null() {
                return Err("VLC could not start".into());
            }
            (api.set_callbacks)(player, lock, unlock, display, Arc::as_ptr(&shared) as *mut c_void);
            (api.set_format_callbacks)(player, setup, cleanup);
            (api.play)(player);
            Ok(Self {
                player,
                shared,
                page: page.to_owned(),
                stream: stream.to_owned(),
                paused: false,
                paused_at: Instant::now(),
                halted: false,
                volume: 100,
                started: Instant::now(),
                tries_left: 0,
                texture: None,
                shown: 0,
            })
        }
    }

    /// Paint the newest picture in the middle of `area`, on black.
    pub fn paint(&mut self, ui: &egui::Ui, area: egui::Rect) {
        let ctx = ui.ctx();
        // Above the web page (which is drawn last on the background layer) and, in full
        // screen, above the tabs and buttons; below menus and the VLC bar.
        let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::new("luzzu_vlc_picture"));
        let painter = ctx.layer_painter(layer).with_clip_rect(area);
        painter.rect_filled(area, 0.0, egui::Color32::BLACK);
        let fresh = {
            let p = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            (p.count != self.shown).then(|| {
                self.shown = p.count;
                // SAFETY: `front` is plain bytes, `pitch * rows` long.
                let bytes = unsafe { std::slice::from_raw_parts(p.front.as_ptr() as *const u8, p.front.len() * 64) };
                let mut pixels = Vec::with_capacity(p.width * p.height);
                for row in bytes.chunks_exact(p.pitch).take(p.height) {
                    pixels.extend(row[..p.width * 4].chunks_exact(4).map(|c| egui::Color32::from_rgb(c[0], c[1], c[2])));
                }
                egui::ColorImage::new([p.width, p.height], pixels)
            })
        };
        if let Some(img) = fresh {
            match &mut self.texture {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => self.texture = Some(ctx.load_texture("vlc-picture", img, egui::TextureOptions::LINEAR)),
            }
        }
        if let Some(t) = &self.texture {
            let size = t.size_vec2();
            let k = (area.width() / size.x).min(area.height() / size.y);
            let rect = egui::Rect::from_center_size(area.center(), size * k);
            let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
            painter.image(t.id(), rect, uv, egui::Color32::WHITE);
        }
        if !self.paused {
            // Look for the next picture: enough for 50 pictures a second.
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn state(&self) -> c_int {
        // SAFETY: the player lives as long as self.
        api().map(|api| unsafe { (api.get_state)(self.player) }).unwrap_or(-1)
    }

    pub fn toggle_pause(&mut self) {
        if let Some(api) = api() {
            self.paused = !self.paused;
            if self.paused {
                self.paused_at = Instant::now();
            }
            // SAFETY: the player lives as long as self.
            unsafe {
                if self.halted && !self.paused {
                    self.halted = false;
                    self.started = Instant::now();
                    (api.play)(self.player);
                } else {
                    (api.set_pause)(self.player, self.paused as c_int);
                }
            }
        }
    }

    /// VLC cannot pause most live TV and just plays on. Then stop it; Play goes back to live.
    /// Call now and then.
    pub fn upkeep(&mut self) {
        if self.paused && !self.halted && self.paused_at.elapsed().as_millis() > 600 && self.is_playing() &&
            let Some(api) = api()
        {
            self.halted = true;
            // SAFETY: the player lives as long as self.
            unsafe { (api.stop)(self.player) };
        }
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn is_playing(&self) -> bool {
        // SAFETY: the player lives as long as self.
        api().is_some_and(|api| unsafe { (api.is_playing)(self.player) } != 0)
    }

    /// VLC's own status, in words.
    pub fn status(&self) -> &'static str {
        match self.state() {
            1 => "Opening…",
            2 => "Loading…",
            3 if self.shown == 0 && self.age() > Duration::from_secs(15) => "Playing, sound only",
            3 => "Playing",
            4 => "Paused",
            5 if self.halted => "Paused",
            5 => "Stopped",
            6 => "Ended",
            7 => "Could not play this stream (are VLC's plugins installed?)",
            _ => "Starting…",
        }
    }

    pub fn failed(&self) -> bool {
        matches!(self.state(), 6 | 7)
    }

    /// Seconds played so far.
    pub fn time(&self) -> f64 {
        // SAFETY: the player lives as long as self.
        api().map(|api| unsafe { (api.get_time)(self.player) }).unwrap_or(0).max(0) as f64 / 1000.0
    }

    pub fn opening(&self) -> bool {
        matches!(self.state(), 0 | 1 | 2)
    }

    pub fn age(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn set_volume(&mut self, v: i32) {
        self.volume = v.clamp(0, 150);
        if let Some(api) = api() {
            // SAFETY: the player lives as long as self.
            unsafe { (api.set_volume)(self.player, self.volume) };
        }
    }
}

impl Drop for VlcView {
    fn drop(&mut self) {
        if let Some(api) = api() {
            // SAFETY: `stop` waits for VLC's threads, so nothing uses `shared` afterwards.
            unsafe {
                (api.stop)(self.player);
                (api.player_release)(self.player);
            }
        }
    }
}
