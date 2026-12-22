/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Site permissions: camera, microphone, location, notifications...
//! Websites must ask Luzzu first; the person answers Allow or Block, and can
//! have Luzzu remember the answer per site.

use std::cell::RefCell;
use std::collections::VecDeque;

use servo::{ConfirmDialog, PermissionFeature, PermissionRequest, WebView, WebViewId};

use crate::desktop::luzzu::Settings;

/// Marker the guard script puts in front of its question to Luzzu.
pub const MARK: &str = "\u{1}luzzu-permission:";

/// Runs before each page's own code: camera and microphone must go through Luzzu.
/// (Servo itself would open them without asking.)
pub const GUARD_SCRIPT: &str = r#"(function(){
  try {
    var md = navigator.mediaDevices;
    if (!md || !md.getUserMedia || md.__luzzu) return;
    var real = md.getUserMedia.bind(md);
    var ask = function(c) {
      var want = [];
      if (c && c.audio) want.push('microphone');
      if (c && c.video) want.push('camera');
      if (!want.length) return real(c);
      var ok = window.confirm('\u0001luzzu-permission:' + want.join(','));
      if (!ok) return Promise.reject(new DOMException('Permission denied by Luzzu', 'NotAllowedError'));
      return real(c);
    };
    Object.defineProperty(md, 'getUserMedia', { value: ask, writable: false, configurable: false });
    Object.defineProperty(md, '__luzzu', { value: true });
  } catch (e) {}
})();"#;

pub enum Responder {
    Confirm(ConfirmDialog),
    Request(PermissionRequest),
}

impl Responder {
    pub fn answer(self, allow: bool) {
        match (self, allow) {
            (Responder::Confirm(d), true) => d.confirm(),
            (Responder::Confirm(d), false) => d.dismiss(),
            (Responder::Request(r), true) => r.allow(),
            (Responder::Request(r), false) => r.deny(),
        }
    }
}

pub struct Ask {
    pub webview: WebViewId,
    pub site: String,
    pub features: Vec<String>,
    pub responder: Responder,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Ask>> = const { RefCell::new(VecDeque::new()) };
}

pub fn site_of(webview: &WebView) -> String {
    webview
        .url()
        .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_owned()))
        .unwrap_or_else(|| "this page".into())
}

/// Saved answer for these features on this site: Some(true) all allowed,
/// Some(false) any blocked, None = ask.
pub fn decided(settings: &Settings, site: &str, features: &[String]) -> Option<bool> {
    let mut all_allowed = true;
    for f in features {
        match settings
            .site_perms
            .iter()
            .find(|p| p.site == site && p.feature == *f)
        {
            Some(p) if !p.allow => return Some(false),
            Some(_) => {},
            None => all_allowed = false,
        }
    }
    all_allowed.then_some(true)
}

fn handle(webview: &WebView, features: Vec<String>, responder: Responder) {
    let site = site_of(webview);
    match decided(&Settings::load(), &site, &features) {
        Some(allow) => responder.answer(allow),
        None => QUEUE.with(|q| {
            q.borrow_mut().push_back(Ask {
                webview: webview.id(),
                site,
                features,
                responder,
            })
        }),
    }
}

/// A question from the guard script (camera / microphone).
pub fn handle_confirm(webview: &WebView, dialog: ConfirmDialog) {
    let features = dialog
        .message()
        .trim_start_matches(MARK)
        .split(',')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    handle(webview, features, Responder::Confirm(dialog));
}

/// A permission request from Servo itself (location, notifications...).
pub fn handle_request(webview: &WebView, request: PermissionRequest) {
    let name = match request.feature() {
        PermissionFeature::Camera => "camera",
        PermissionFeature::Microphone => "microphone",
        PermissionFeature::Geolocation => "location",
        PermissionFeature::Notifications | PermissionFeature::Push => "notifications",
        PermissionFeature::Midi => "music devices (MIDI)",
        PermissionFeature::Bluetooth => "Bluetooth",
        PermissionFeature::DeviceInfo => "device list",
        // Harmless ones: allow quietly.
        _ => {
            request.allow();
            return;
        },
    };
    handle(webview, vec![name.to_owned()], Responder::Request(request));
}

/// The first question waiting for the person (for the tab in use, if any).
pub fn take_for(active: Option<WebViewId>) -> Option<Ask> {
    QUEUE.with(|q| {
        let mut q = q.borrow_mut();
        let i = q
            .iter()
            .position(|a| Some(a.webview) == active)
            .or(if q.is_empty() { None } else { Some(0) })?;
        q.remove(i)
    })
}

/// Deny questions from tabs that were closed.
pub fn drop_closed(live: &[WebViewId]) {
    QUEUE.with(|q| {
        let mut q = q.borrow_mut();
        let (keep, gone): (VecDeque<Ask>, VecDeque<Ask>) =
            q.drain(..).partition(|a| live.contains(&a.webview));
        *q = keep;
        for a in gone {
            a.responder.answer(false);
        }
    });
}

/// "camera and microphone", "location"...
pub fn describe(features: &[String]) -> String {
    match features.len() {
        0 => "something".into(),
        1 => features[0].clone(),
        _ => format!(
            "{} and {}",
            features[..features.len() - 1].join(", "),
            features[features.len() - 1]
        ),
    }
}
