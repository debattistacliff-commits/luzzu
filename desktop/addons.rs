/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/* Luzzu add-ons: small helpers that change every website (styles and scripts). */

use std::collections::HashMap;
use std::rc::Rc;

use servo::UserContentManager;
use servo::user_contents::{UserScript, UserStyleSheet};

pub struct AddOn {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    css: &'static str,
    js: &'static str,
}

/// The start page marks itself with data-luzzu so add-ons leave it alone.
pub const ADDONS: &[AddOn] = &[
    AddOn {
        id: "hide-ads",
        name: "Hide ad boxes",
        about: "Removes the empty spaces left where ads were blocked",
        css: r#"
html:not([data-luzzu]) ins.adsbygoogle, html:not([data-luzzu]) [id^="google_ads"],
html:not([data-luzzu]) [id^="div-gpt-ad"], html:not([data-luzzu]) [class*="advertisement"],
html:not([data-luzzu]) [class~="ad-container"], html:not([data-luzzu]) [class~="ad-slot"],
html:not([data-luzzu]) [class~="adslot"], html:not([data-luzzu]) [class~="ad-wrapper"],
html:not([data-luzzu]) [aria-label="Advertisement"], html:not([data-luzzu]) [data-ad-slot],
html:not([data-luzzu]) [data-ad], html:not([data-luzzu]) iframe[src*="doubleclick"],
html:not([data-luzzu]) [id*="taboola"], html:not([data-luzzu]) [id*="outbrain"],
html:not([data-luzzu]) div[class*="Advert_"], html:not([data-luzzu]) aside[class*="Advert_"],
html:not([data-luzzu]) div[class*="-advert"], html:not([data-luzzu]) div[class^="advert"],
html:not([data-luzzu]) div[class*=" advert"], html:not([data-luzzu]) div[class*="AdSlot"]
{ display: none !important; }"#,
        js: r#"(function(){
  function sweep(){
    var labels = document.querySelectorAll("div, span, p");
    for (var i = 0; i < labels.length; i++) {
      var el = labels[i];
      if (el.children.length === 0 && /^\s*advertisement\s*$/i.test(el.textContent || "")) {
        var box = el.parentElement;
        if (box && box.offsetHeight < 700) box.style.display = "none";
      }
    }
  }
  if (document.documentElement.hasAttribute("data-luzzu")) return;
  window.addEventListener("load", sweep);
  setTimeout(sweep, 3000);
})();"#,
    },
    AddOn {
        id: "dark-mode",
        name: "Dark mode for every site",
        about: "Makes bright websites dark and easy on the eyes",
        css: r#"
html:not([data-luzzu]), html:not([data-luzzu]) body { background: #17191e !important; color: #dcdee3 !important; }
html:not([data-luzzu]) body *:not(img):not(video):not(svg):not(canvas):not(picture) {
  background-color: transparent !important; color: #dcdee3 !important; border-color: #3a3e47 !important; }
html:not([data-luzzu]) body a[href]:not(img):not(video):not(svg):not(canvas):not(picture),
html:not([data-luzzu]) body a[href] *:not(img):not(video):not(svg):not(canvas):not(picture) { color: #8ab4f8 !important; }
html:not([data-luzzu]) input, html:not([data-luzzu]) textarea, html:not([data-luzzu]) select, html:not([data-luzzu]) button {
  background-color: #262a31 !important; }"#,
        js: "",
    },
    AddOn {
        id: "easy-read",
        name: "Easy-read text",
        about: "Clear font, bigger spaces between letters, words and lines",
        css: r#"
html:not([data-luzzu]) body, html:not([data-luzzu]) p, html:not([data-luzzu]) li,
html:not([data-luzzu]) td, html:not([data-luzzu]) dd, html:not([data-luzzu]) blockquote,
html:not([data-luzzu]) span, html:not([data-luzzu]) a, html:not([data-luzzu]) div
{ font-family: Verdana, "Segoe UI", Tahoma, sans-serif !important; }
html:not([data-luzzu]) p, html:not([data-luzzu]) li, html:not([data-luzzu]) td, html:not([data-luzzu]) dd
{ line-height: 1.85 !important; letter-spacing: 0.035em !important; word-spacing: 0.16em !important; }
html:not([data-luzzu]) p { max-width: 75ch; }
html:not([data-luzzu]) i, html:not([data-luzzu]) em { font-style: normal !important; font-weight: 600; }"#,
        js: "",
    },
    AddOn {
        id: "no-cookie-banners",
        name: "Hide cookie banners",
        about: "Hides the 'accept cookies' pop-ups on most sites",
        css: r#"
#onetrust-banner-sdk, #onetrust-consent-sdk, #CybotCookiebotDialog, #CybotCookiebotDialogBodyUnderlay,
.cc-window, .cc-banner, #cookie-banner, #cookie-notice, #cookieConsent, .cookie-consent,
[id*="cookie-consent"], [class*="cookie-consent"], [id*="cookiebanner"], [class*="cookiebanner"],
.fc-consent-root, #qc-cmp2-container, .qc-cmp2-container, #sp_message_container, [id^="sp_message"],
#didomi-host, .didomi-popup-open, #usercentrics-root, .truste_overlay, #truste-consent-track
{ display: none !important; }
html.didomi-popup-open, body.didomi-popup-open, body.modal-open-cookie { overflow: auto !important; }"#,
        js: "",
    },
    AddOn {
        id: "no-autoplay",
        name: "Stop auto-playing videos",
        about: "Videos wait until you press play (saves energy too)",
        css: "",
        js: r#"(function(){
  if (document.documentElement.hasAttribute("data-luzzu")) return;
  var userPlayed = new WeakSet();
  document.addEventListener("click", function(e){
    var v = e.target && e.target.closest ? e.target.closest("video") : null;
    if (v) userPlayed.add(v);
  }, true);
  function stop(v){ if (!userPlayed.has(v)) { try { v.pause(); v.autoplay = false; } catch(e){} } }
  document.addEventListener("play", function(e){ if (e.target && e.target.tagName === "VIDEO") stop(e.target); }, true);
  window.addEventListener("load", function(){ document.querySelectorAll("video").forEach(stop); });
})();"#,
    },
];

pub fn find(id: &str) -> Option<&'static AddOn> {
    ADDONS.iter().find(|a| a.id == id)
}

/// Keeps Servo's list of styles and scripts in step with the switched-on add-ons.
#[derive(Default)]
pub struct AddOnManager {
    active: HashMap<&'static str, (Option<Rc<UserStyleSheet>>, Option<Rc<UserScript>>)>,
}

impl AddOnManager {
    /// Returns true if anything changed (pages should be reloaded).
    pub fn sync(&mut self, ucm: &UserContentManager, enabled: &[String]) -> bool {
        let mut changed = false;
        for addon in ADDONS {
            let want = enabled.iter().any(|e| e == addon.id);
            let have = self.active.contains_key(addon.id);
            if want && !have {
                let css = (!addon.css.is_empty()).then(|| {
                    let url = url::Url::parse(&format!("luzzu-addon://{}.css", addon.id))
                        .expect("valid add-on url");
                    let sheet = Rc::new(UserStyleSheet::new(addon.css.to_owned(), url));
                    ucm.add_stylesheet(sheet.clone());
                    sheet
                });
                let js = (!addon.js.is_empty()).then(|| {
                    let script = Rc::new(UserScript::new(addon.js.to_owned(), None));
                    ucm.add_script(script.clone());
                    script
                });
                self.active.insert(addon.id, (css, js));
                changed = true;
            } else if !want && have {
                if let Some((css, js)) = self.active.remove(addon.id) {
                    if let Some(css) = css {
                        ucm.remove_stylesheet(css);
                    }
                    if let Some(js) = js {
                        ucm.remove_script(js);
                    }
                }
                changed = true;
            }
        }
        changed
    }
}


thread_local! {
    static MANAGER: std::cell::RefCell<AddOnManager> = std::cell::RefCell::new(AddOnManager::default());
}

/// One shared manager for the whole app, so startup and the add-ons panel agree.
pub fn sync_global(ucm: &UserContentManager, enabled: &[String]) -> bool {
    MANAGER.with(|m| m.borrow_mut().sync(ucm, enabled))
}
