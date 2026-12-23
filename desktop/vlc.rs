/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Optional VLC player inside a Luzzu tab, using the libVLC that comes with an
//! installed VLC. Nothing is bundled: if VLC isn't installed this is simply off.

#![cfg(windows)]

use std::ffi::{CString, c_char, c_int, c_void};
use std::path::PathBuf;
use std::sync::OnceLock;

use libloading::os::windows::{LOAD_WITH_ALTERED_SEARCH_PATH, Library, Symbol};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_TOP, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SetWindowPos, WINDOW_EX_STYLE, WS_CHILD, WS_CLIPSIBLINGS,
};
use windows::core::w;

type Inst = c_void;
type Media = c_void;
type Player = c_void;

struct Api {
    _lib: Library,
    new: Symbol<unsafe extern "C" fn(c_int, *const *const c_char) -> *mut Inst>,
    media_new_location: Symbol<unsafe extern "C" fn(*mut Inst, *const c_char) -> *mut Media>,
    media_release: Symbol<unsafe extern "C" fn(*mut Media)>,
    media_add_option: Symbol<unsafe extern "C" fn(*mut Media, *const c_char)>,
    player_new_from_media: Symbol<unsafe extern "C" fn(*mut Media) -> *mut Player>,
    player_release: Symbol<unsafe extern "C" fn(*mut Player)>,
    set_hwnd: Symbol<unsafe extern "C" fn(*mut Player, *mut c_void)>,
    play: Symbol<unsafe extern "C" fn(*mut Player) -> c_int>,
    set_pause: Symbol<unsafe extern "C" fn(*mut Player, c_int)>,
    stop: Symbol<unsafe extern "C" fn(*mut Player)>,
    is_playing: Symbol<unsafe extern "C" fn(*mut Player) -> c_int>,
    get_state: Symbol<unsafe extern "C" fn(*mut Player) -> c_int>,
    get_time: Symbol<unsafe extern "C" fn(*mut Player) -> i64>,
    set_volume: Symbol<unsafe extern "C" fn(*mut Player, c_int) -> c_int>,
    mouse_input: Symbol<unsafe extern "C" fn(*mut Player, u32)>,
    key_input: Symbol<unsafe extern "C" fn(*mut Player, u32)>,
    inst: usize,
}

// SAFETY: only ever used from the UI thread; libVLC itself is thread-safe.
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

fn vlc_dir() -> Option<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .map(|p| PathBuf::from(p).join("VideoLAN").join("VLC"))
        .find(|d| d.join("libvlc.dll").exists())
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let dir = vlc_dir()?;
        // SAFETY: set once on the UI thread before libVLC starts.
        std::env::set_var("VLC_PLUGIN_PATH", dir.join("plugins"));
        let lib = Library::load_with_flags(dir.join("libvlc.dll"), LOAD_WITH_ALTERED_SEARCH_PATH).ok()?;
        macro_rules! sym {
            ($n:literal) => {
                lib.get(concat!($n, "\0").as_bytes()).ok()?
            };
        }
        let new: Symbol<unsafe extern "C" fn(c_int, *const *const c_char) -> *mut Inst> = sym!("libvlc_new");
        let args = [c"--no-video-title-show".as_ptr(), c"--quiet".as_ptr()];
        let inst = new(args.len() as c_int, args.as_ptr());
        if inst.is_null() {
            return None;
        }
        if std::env::var_os("LUZZU_VLC_LOG").is_some() {
            type LogCb = unsafe extern "C" fn(*mut c_void, c_int, *const c_void, *const c_char, *mut c_void);
            let set: Symbol<unsafe extern "C" fn(*mut Inst, LogCb, *mut c_void)> = sym!("libvlc_log_set");
            set(inst, log_cb, std::ptr::null_mut());
        }
        Some(Api {
            media_new_location: sym!("libvlc_media_new_location"),
            media_release: sym!("libvlc_media_release"),
            media_add_option: sym!("libvlc_media_add_option"),
            player_new_from_media: sym!("libvlc_media_player_new_from_media"),
            player_release: sym!("libvlc_media_player_release"),
            set_hwnd: sym!("libvlc_media_player_set_hwnd"),
            play: sym!("libvlc_media_player_play"),
            set_pause: sym!("libvlc_media_player_set_pause"),
            stop: sym!("libvlc_media_player_stop"),
            is_playing: sym!("libvlc_media_player_is_playing"),
            get_state: sym!("libvlc_media_player_get_state"),
            get_time: sym!("libvlc_media_player_get_time"),
            set_volume: sym!("libvlc_audio_set_volume"),
            mouse_input: sym!("libvlc_video_set_mouse_input"),
            key_input: sym!("libvlc_video_set_key_input"),
            new,
            inst: inst as usize,
            _lib: lib,
        })
    })
    .as_ref()
}

unsafe extern "C" {
    fn vsnprintf(buf: *mut c_char, n: usize, fmt: *const c_char, args: *mut c_void) -> c_int;
}

unsafe extern "C" fn log_cb(_: *mut c_void, level: c_int, _: *const c_void, fmt: *const c_char, args: *mut c_void) {
    let mut buf = [0 as c_char; 1024];
    unsafe { vsnprintf(buf.as_mut_ptr(), buf.len(), fmt, args) };
    let line = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned();
    if let Ok(path) = std::env::var("LUZZU_VLC_LOG") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{level} {line}");
        }
    }
}

/// Is VLC installed so it can play inside Luzzu?
pub fn available() -> bool {
    vlc_dir().is_some()
}

pub struct VlcView {
    player: *mut Player,
    hwnd: HWND,
    /// The web page this stream came from (to go back to it).
    pub page: String,
    pub stream: String,
    paused: bool,
    paused_at: std::time::Instant,
    /// Stopped instead of paused (live TV).
    halted: bool,
    pub volume: i32,
    started: std::time::Instant,
    pub tries_left: u8,
    last: (i32, i32, i32, i32, bool),
}

impl VlcView {
    pub fn new(parent: isize, stream: &str, page: &str) -> Result<Self, String> {
        let api = api().ok_or("VLC is not installed")?;
        let _ = &api.new;
        unsafe {
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("Luzzu VLC"),
                WS_CHILD | WS_CLIPSIBLINGS,
                0,
                0,
                10,
                10,
                Some(HWND(parent as _)),
                None,
                None,
                None,
            )
            .map_err(|e| e.to_string())?;
            let url = CString::new(stream).map_err(|e| e.to_string())?;
            let media = (api.media_new_location)(api.inst as *mut Inst, url.as_ptr());
            if media.is_null() {
                let _ = DestroyWindow(hwnd);
                return Err("VLC could not open the stream".into());
            }
            // Look like the web page asking: some TV servers refuse anything else.
            let origin = url::Url::parse(page)
                .map(|u| u.origin().ascii_serialization())
                .unwrap_or_default();
            let mut opts = vec![
                format!(":http-referrer={origin}/"),
                ":http-user-agent=Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:153.0) Gecko/20100101 Firefox/153.0".to_owned(),
                ":network-caching=1500".to_owned(),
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
                let _ = DestroyWindow(hwnd);
                return Err("VLC could not start".into());
            }
            (api.mouse_input)(player, 0);
            (api.key_input)(player, 0);
            (api.set_hwnd)(player, hwnd.0);
            (api.play)(player);
            Ok(Self {
                player,
                hwnd,
                page: page.to_owned(),
                stream: stream.to_owned(),
                paused: false,
                paused_at: std::time::Instant::now(),
                halted: false,
                volume: 100,
                started: std::time::Instant::now(),
                tries_left: 0,
                last: (0, 0, 0, 0, false),
            })
        }
    }

    /// Place the picture (physical pixels, relative to the Luzzu window).
    pub fn place(&mut self, left: i32, top: i32, right: i32, bottom: i32, visible: bool) {
        let now = (left, top, right, bottom, visible);
        if now == self.last {
            return;
        }
        self.last = now;
        unsafe {
            let flags = SWP_NOACTIVATE | if visible { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOP),
                left,
                top,
                (right - left).max(1),
                (bottom - top).max(1),
                flags,
            );
        }
    }

    pub fn toggle_pause(&mut self) {
        if let Some(api) = api() {
            self.paused = !self.paused;
            if self.paused {
                self.paused_at = std::time::Instant::now();
            }
            unsafe {
                if self.halted && !self.paused {
                    self.halted = false;
                    self.started = std::time::Instant::now();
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
            unsafe { (api.stop)(self.player) };
        }
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn is_playing(&self) -> bool {
        api().is_some_and(|api| unsafe { (api.is_playing)(self.player) } != 0)
    }

    /// VLC's own status, in words.
    pub fn status(&self) -> &'static str {
        let n = api().map(|api| unsafe { (api.get_state)(self.player) }).unwrap_or(-1);
        match n {
            1 => "Opening…",
            2 => "Loading…",
            3 => "Playing",
            4 => "Paused",
            5 if self.halted => "Paused",
            5 => "Stopped",
            6 => "Ended",
            7 => "Could not play this stream",
            _ => "Starting…",
        }
    }

    pub fn failed(&self) -> bool {
        let n = api().map(|api| unsafe { (api.get_state)(self.player) }).unwrap_or(-1);
        n == 7 || n == 6
    }

    /// Seconds played so far.
    pub fn time(&self) -> f64 {
        api().map(|api| unsafe { (api.get_time)(self.player) }).unwrap_or(0).max(0) as f64 / 1000.0
    }

    pub fn opening(&self) -> bool {
        let n = api().map(|api| unsafe { (api.get_state)(self.player) }).unwrap_or(-1);
        matches!(n, 0 | 1 | 2)
    }

    pub fn age(&self) -> std::time::Duration {
        self.started.elapsed()
    }

    pub fn set_volume(&mut self, v: i32) {
        self.volume = v.clamp(0, 150);
        if let Some(api) = api() {
            unsafe { (api.set_volume)(self.player, self.volume) };
        }
    }
}

impl Drop for VlcView {
    fn drop(&mut self) {
        if let Some(api) = api() {
            unsafe {
                (api.stop)(self.player);
                (api.player_release)(self.player);
            }
        }
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
