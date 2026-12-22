/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Optional Edge engine (Microsoft WebView2). Only used when the person switches a
//! tab to Edge. Edge draws into a child window placed exactly over the page area.

#![cfg(windows)]

use std::cell::RefCell;
use std::sync::mpsc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2Controller,
    ICoreWebView2Environment,
};
use webview2_com::{
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
};
use windows::Win32::Foundation::{E_POINTER, HWND, RECT};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR};

/// Is Edge's engine (WebView2 runtime) installed on this PC?
pub fn available() -> bool {
    let mut v = PWSTR::null();
    let ok = unsafe {
        webview2_com::Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString(
            PCWSTR::null(),
            &mut v,
        )
    }
    .is_ok();
    let s = webview2_com::take_pwstr(v);
    ok && !s.is_empty()
}

thread_local! {
    static ENV: RefCell<Option<ICoreWebView2Environment>> = const { RefCell::new(None) };
}

fn environment() -> Result<ICoreWebView2Environment, String> {
    if let Some(env) = ENV.with(|e| e.borrow().clone()) {
        return Ok(env);
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let dir = std::env::var("APPDATA")
        .map(|a| format!("{a}\\Luzzu\\EdgeData"))
        .unwrap_or_else(|_| "LuzzuEdgeData".into());
    let options = webview2_com::CoreWebView2EnvironmentOptions::default();
    // Extensions (ad blocker and others) run only in Edge tabs.
    unsafe { options.set_are_browser_extensions_enabled(true) };
    if let Some(proxy) = crate::desktop::luzzu::Settings::load().active_proxy() {
        unsafe { options.set_additional_browser_arguments(format!("--proxy-server={proxy}")) };
    }
    let options: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2EnvironmentOptions =
        options.into();
    let (tx, rx) = mpsc::channel();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                &HSTRING::from(dir),
                &options,
                &handler,
            )
            .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |error_code, environment| {
            error_code?;
            tx.send(environment.ok_or_else(|| windows::core::Error::from(E_POINTER)))
                .ok();
            Ok(())
        }),
    )
    .map_err(|e| format!("{e:?}"))?;
    let env = rx
        .recv()
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    ENV.with(|e| *e.borrow_mut() = Some(env.clone()));
    Ok(env)
}

thread_local! {
    static EXT_DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Folder holding unpacked extensions: %APPDATA%\Luzzu\extensions\<name>.
pub fn extensions_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("APPDATA").unwrap_or_default())
        .join("Luzzu")
        .join("extensions")
}

/// Add every extension folder to Edge's profile, once per run.
fn load_extensions(webview: &ICoreWebView2) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_13, ICoreWebView2Profile7};
    use windows::core::Interface;
    if EXT_DONE.with(|d| d.replace(true)) {
        return;
    }
    let Ok(w13) = webview.cast::<ICoreWebView2_13>() else { return };
    let Ok(profile) = (unsafe { w13.Profile() }) else { return };
    let Ok(p7) = profile.cast::<ICoreWebView2Profile7>() else { return };
    let Ok(rd) = std::fs::read_dir(extensions_dir()) else { return };
    for e in rd.flatten() {
        let path = e.path();
        // Skip half-finished updates (name.new / name.old).
        if path.extension().is_some() || !path.join("manifest.json").exists() {
            continue;
        }
        let shown = path.display().to_string();
        let handler = webview2_com::ProfileAddBrowserExtensionCompletedHandler::create(Box::new(
            move |r, _ext| {
                log::info!("Edge extension {shown}: {r:?}");
                Ok(())
            },
        ));
        let _ = unsafe { p7.AddBrowserExtension(&HSTRING::from(path.as_os_str()), &handler) };
    }
}

pub struct EdgeView {
    controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
    last_bounds: RECT,
    visible: bool,
    /// Picture of the page, shown while Edge is hidden behind a Luzzu panel.
    snap: std::rc::Rc<RefCell<Option<Vec<u8>>>>,
    /// The page this tab was opened for, and when it was last asked for (see `ensure_loaded`).
    want: String,
    asked: std::cell::Cell<(std::time::Instant, u8)>,
}

impl EdgeView {
    pub fn new(parent: isize, url: &str) -> Result<Self, String> {
        let env = environment()?;
        let hwnd = HWND(parent as _);
        let (tx, rx) = mpsc::channel();
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| unsafe {
                env.CreateCoreWebView2Controller(hwnd, &handler)
                    .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |error_code, controller| {
                error_code?;
                tx.send(controller.ok_or_else(|| windows::core::Error::from(E_POINTER)))
                    .ok();
                Ok(())
            }),
        )
        .map_err(|e| format!("{e:?}"))?;
        let controller = rx
            .recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let webview = unsafe { controller.CoreWebView2() }.map_err(|e| e.to_string())?;
        load_extensions(&webview);
        // Family safety also applies inside Edge: stop blocked pages, add safe search.
        let handler = webview2_com::NavigationStartingEventHandler::create(Box::new(|sender, args| {
            let (Some(sender), Some(args)) = (sender, args) else { return Ok(()) };
            let mut p = PWSTR::null();
            unsafe { args.Uri(&mut p)? };
            let uri = webview2_com::take_pwstr(p);
            use crate::desktop::family::{self, Verdict};
            match family::verdict(&uri) {
                Verdict::Allow => {},
                Verdict::Block(why) => unsafe {
                    args.SetCancel(true)?;
                    let html = family::blocked_page(&uri, why);
                    let _ = sender.NavigateToString(&HSTRING::from(html));
                },
                Verdict::Redirect(to) => unsafe {
                    args.SetCancel(true)?;
                    let _ = sender.Navigate(&HSTRING::from(to));
                },
            }
            Ok(())
        }));
        let mut token = 0i64;
        unsafe {
            let _ = webview.add_NavigationStarting(&handler, &mut token);
        }
        let view = Self {
            controller,
            webview,
            last_bounds: RECT::default(),
            visible: true,
            snap: Default::default(),
            want: url.to_owned(),
            asked: std::cell::Cell::new((std::time::Instant::now(), 0)),
        };
        view.navigate(url);
        Ok(view)
    }

    /// The first Edge tab after start-up sometimes drops its first page (while Edge is
    /// still loading its extensions) and stays on about:blank. Ask again, up to 3 times.
    pub fn ensure_loaded(&self) {
        let (at, tries) = self.asked.get();
        if tries >= 3 || at.elapsed() < std::time::Duration::from_secs(3) {
            return;
        }
        let now = self.url();
        if now.is_empty() || now == "about:blank" {
            log::warn!("Edge tab still empty, loading {} again", self.want);
            self.navigate(&self.want.clone());
            self.asked.set((std::time::Instant::now(), tries + 1));
        } else {
            self.asked.set((at, 3)); // loaded: stop checking
        }
    }

    pub fn navigate(&self, url: &str) {
        let url = if url.contains("://") { url.to_owned() } else { format!("https://{url}") };
        unsafe {
            let _ = self.webview.Navigate(&HSTRING::from(url));
        }
    }

    /// Place Edge over the page area (physical pixels, relative to the window).
    pub fn place(&mut self, left: i32, top: i32, right: i32, bottom: i32, visible: bool) {
        let r = RECT { left, top, right, bottom };
        if r != self.last_bounds {
            unsafe {
                let _ = self.controller.SetBounds(r);
            }
            self.last_bounds = r;
        }
        if visible != self.visible {
            unsafe {
                let _ = self.controller.SetIsVisible(visible);
            }
            self.visible = visible;
        }
    }

    /// Take a picture of the page (PNG). It arrives a moment later: see `take_picture`.
    pub fn capture(&self) {
        use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
        use windows::Win32::System::Com::{STATFLAG_NONAME, STREAM_SEEK_SET};
        use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
        unsafe {
            let Ok(stream) = CreateStreamOnHGlobal(Default::default(), true) else { return };
            let (s2, out) = (stream.clone(), self.snap.clone());
            let handler = webview2_com::CapturePreviewCompletedHandler::create(Box::new(move |r| {
                r?;
                let mut stat = Default::default();
                s2.Stat(&mut stat, STATFLAG_NONAME)?;
                s2.Seek(0, STREAM_SEEK_SET, None)?;
                let n = (stat.cbSize as usize).min(80_000_000);
                let mut buf = vec![0u8; n];
                let mut read = 0u32;
                let _ = s2.Read(buf.as_mut_ptr() as *mut _, n as u32, Some(&mut read));
                buf.truncate(read as usize);
                *out.borrow_mut() = Some(buf);
                Ok(())
            }));
            let _ = self.webview.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &handler);
        }
    }

    /// The picture from `capture`, once it is ready.
    pub fn take_picture(&self) -> Option<Vec<u8>> {
        self.snap.borrow_mut().take()
    }

    /// Run JavaScript in the Edge page and get its result as JSON (any kind of value).
    pub fn run_value(&self, js: &str) -> Option<serde_json::Value> {
        let webview = self.webview.clone();
        let js = js.to_owned();
        let (tx, rx) = mpsc::channel();
        webview2_com::ExecuteScriptCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| unsafe {
                webview
                    .ExecuteScript(&HSTRING::from(js), &handler)
                    .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |error_code, result| {
                error_code?;
                tx.send(result).ok();
                Ok(())
            }),
        )
        .ok()?;
        serde_json::from_str(&rx.try_recv().ok()?).ok()
    }

    /// Run JavaScript in the Edge page and wait for its result (as text).
    pub fn run_script(&self, js: &str) -> Option<String> {
        let webview = self.webview.clone();
        let js = js.to_owned();
        let (tx, rx) = mpsc::channel();
        webview2_com::ExecuteScriptCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| unsafe {
                webview
                    .ExecuteScript(&HSTRING::from(js), &handler)
                    .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |error_code, result| {
                error_code?;
                tx.send(result).ok();
                Ok(())
            }),
        )
        .ok()?;
        let json = rx.try_recv().ok()?;
        // The result comes back as JSON: a page text arrives as a JSON string.
        serde_json::from_str::<String>(&json).ok()
    }

    pub fn url(&self) -> String {
        let mut p = PWSTR::null();
        unsafe {
            let _ = self.webview.Source(&mut p);
        }
        webview2_com::take_pwstr(p)
    }

    pub fn title(&self) -> String {
        let mut p = PWSTR::null();
        unsafe {
            let _ = self.webview.DocumentTitle(&mut p);
        }
        webview2_com::take_pwstr(p)
    }

    pub fn can_go_back(&self) -> bool {
        let mut b = BOOL(0);
        unsafe {
            let _ = self.webview.CanGoBack(&mut b);
        }
        b.as_bool()
    }

    pub fn can_go_forward(&self) -> bool {
        let mut b = BOOL(0);
        unsafe {
            let _ = self.webview.CanGoForward(&mut b);
        }
        b.as_bool()
    }

    pub fn back(&self) {
        unsafe {
            let _ = self.webview.GoBack();
        }
    }

    pub fn forward(&self) {
        unsafe {
            let _ = self.webview.GoForward();
        }
    }

    pub fn reload(&self) {
        unsafe {
            let _ = self.webview.Reload();
        }
    }
}

impl Drop for EdgeView {
    fn drop(&mut self) {
        unsafe {
            let _ = self.controller.Close();
        }
    }
}
