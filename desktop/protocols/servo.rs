/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Loads resources using a mapping from well-known shortcuts to resource: urls.
//! Recognized shortcuts:
//! - servo:default-user-agent
//! - servo:experimental-preferences
//! - servo:config
//! - servo:newtab
//! - servo:preferences

use std::future::Future;
use std::pin::Pin;

use headers::{ContentType, HeaderMapExt};
use servo::UserAgentPlatform;
use servo::protocol_handler::{
    DoneChannel, FetchContext, NetworkError, ProtocolHandler, Request, ResourceFetchTiming,
    Response, ResponseBody,
};

use crate::desktop::protocols::resource::ResourceProtocolHandler;
use crate::prefs::EXPERIMENTAL_PREFS;

#[derive(Default)]
pub struct ServoProtocolHandler {}

impl ProtocolHandler for ServoProtocolHandler {
    fn privileged_paths(&self) -> &'static [&'static str] {
        &["config", "preferences"]
    }

    fn is_fetchable(&self) -> bool {
        true
    }

    fn load(
        &self,
        request: &mut Request,
        done_chan: &mut DoneChannel,
        context: &FetchContext,
    ) -> Pin<Box<dyn Future<Output = Response> + Send>> {
        let url = request.current_url();

        match url.path() {
            "config" => ResourceProtocolHandler::response_for_path(
                request,
                done_chan,
                context,
                "/config.html",
            ),
            "newtab" => ResourceProtocolHandler::response_for_path(
                request,
                done_chan,
                context,
                "/newtab.html",
            ),

            "preferences" => ResourceProtocolHandler::response_for_path(
                request,
                done_chan,
                context,
                "/preferences.html",
            ),

            "license" => ResourceProtocolHandler::response_for_path(
                request,
                done_chan,
                context,
                "/license.html",
            ),

            "experimental-preferences" => {
                let pref_list = EXPERIMENTAL_PREFS
                    .iter()
                    .map(|pref| format!("\"{pref}\""))
                    .collect::<Vec<String>>()
                    .join(",");
                json_response(request, format!("[{pref_list}]"))
            },

            "favorites" => json_response(
                request,
                serde_json::to_string(&crate::desktop::luzzu::Favorites::load().items)
                    .unwrap_or_else(|_| "[]".to_owned()),
            ),

            // New tab layout: where the person put the search bar and each favourite.
            // Only numbers between 0 and 1 (size 0.5-2) and short web addresses are kept.
            "newtab-layout" => {
                let path = dirs::config_dir().map(|d| d.join("Luzzu").join("newtab.json"));
                let q: std::collections::HashMap<String, String> =
                    url.as_url().query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
                let num = |k: &str, lo: f64, hi: f64| q.get(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| (lo..=hi).contains(v));
                let mut doc: serde_json::Value = path
                    .as_ref()
                    .and_then(|p| std::fs::read_to_string(p).ok())
                    .and_then(|t| serde_json::from_str(&t).ok())
                    .filter(|v: &serde_json::Value| v.get("favs").is_some() || v.get("search").is_some())
                    .unwrap_or_else(|| serde_json::json!({"search": null, "favs": {}}));
                let mut changed = true;
                match q.get("reset").map(String::as_str) {
                    Some("favs") => doc["favs"] = serde_json::json!({}),
                    Some("search") => doc["search"] = serde_json::Value::Null,
                    Some(_) => doc = serde_json::json!({"search": null, "favs": {}}),
                    None => {
                        if let (Some(x), Some(y)) = (num("x", 0.0, 1.0), num("y", 0.0, 1.0)) {
                            doc["search"] = serde_json::json!({"x": x, "y": y, "s": num("s", 0.5, 2.0).unwrap_or(1.0)});
                        } else if let (Some(f), Some(x), Some(y)) =
                            (q.get("fav").filter(|f| f.len() <= 400 && f.starts_with("http")), num("fx", 0.0, 1.0), num("fy", 0.0, 1.0))
                        {
                            doc["favs"][f.as_str()] = serde_json::json!([x, y]);
                        } else {
                            changed = false;
                        }
                    },
                }
                if changed && let Some(p) = &path {
                    let _ = std::fs::write(p, doc.to_string());
                }
                json_response(request, doc.to_string())
            },

            // Weather for the new tab clock. Luzzu asks (not the page), every 30 minutes.
            "weather" => json_response(request, weather_json()),

            // A website's logo for the new tab favourites (fetched by Luzzu, kept on this PC).
            "site-icon" => {
                let host = request.current_url().query().unwrap_or("").trim_start_matches("host=").split('&').next().unwrap_or("").to_string();
                match crate::desktop::siteicons::png(&host) {
                    Some(bytes) => {
                        let mut response = Response::new(request.current_url(), ResourceFetchTiming::new(request.timing_type()));
                        response.headers.typed_insert(ContentType::png());
                        *response.body.lock() = ResponseBody::Done(bytes);
                        Box::pin(std::future::ready(response))
                    },
                    None => Box::pin(std::future::ready(Response::network_error(NetworkError::ResourceLoadError("no icon yet".into())))),
                }
            },

            // 12 or 24 hour clock, remembered on this PC.
            "clock-format" => {
                let path = dirs::config_dir().map(|d| d.join("Luzzu").join("clock.txt"));
                let q: std::collections::HashMap<String, String> =
                    url.as_url().query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
                if let (Some(v), Some(p)) = (q.get("set").filter(|v| *v == "12" || *v == "24"), &path) {
                    let _ = std::fs::write(p, v);
                }
                let v = path.and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
                json_response(request, format!("\"{}\"", if v.trim() == "24" { "24" } else { "12" }))
            },

            // Keyboard colour theme for the Luzzu on-screen keyboard (a short id).
            "kb-theme" => {
                let path = dirs::config_dir().map(|d| d.join("Luzzu").join("keyboard.txt"));
                let q: std::collections::HashMap<String, String> =
                    url.as_url().query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
                if let (Some(v), Some(p)) = (
                    q.get("set").filter(|v| v.len() <= 20 && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')),
                    &path,
                ) {
                    let _ = std::fs::write(p, v);
                }
                let v = path.and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_else(|| "luzzu".into());
                json_response(request, serde_json::Value::String(v.trim().to_string()).to_string())
            },

            // Mic: Luzzu's own listener (on this PC, no pop-up). Click again to stop.
            "voice-typing" => {
                let q = url.as_url().query().unwrap_or("");
                if q.contains("search") {
                    crate::desktop::listen::toggle_search();
                } else {
                    crate::desktop::listen::toggle();
                }
                json_response(request, crate::desktop::listen::is_on().to_string())
            },

            // New tab polls this after the mic: {"on":bool,"text":"..."}.
            "voice-result" => {
                let text = crate::desktop::listen::FOR_PAGE.lock().unwrap().take();
                let stage = *crate::desktop::listen::STAGE.lock().unwrap();
                json_response(request, serde_json::json!({"on": crate::desktop::listen::is_on(), "text": text, "stage": stage}).to_string())
            },

            "default-user-agent" => {
                let user_agent = UserAgentPlatform::default().to_user_agent_string();
                json_response(request, format!("\"{user_agent}\""))
            },

            _ => Box::pin(std::future::ready(Response::network_error(
                NetworkError::ResourceLoadError("Invalid shortcut".to_owned()),
            ))),
        }
    }
}

static WEATHER: std::sync::Mutex<(Option<std::time::Instant>, String)> =
    std::sync::Mutex::new((None, String::new()));

fn curl_json(url: &str) -> Option<serde_json::Value> {
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-s", "-f", "-m", "10", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

/// Cached weather as JSON {temp, code, city}; refreshed in the background.
fn weather_json() -> String {
    let mut w = WEATHER.lock().unwrap();
    let stale = w.0.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(30 * 60));
    if stale {
        w.0 = Some(std::time::Instant::now());
        std::thread::spawn(|| {
            // Place from the internet address: ipinfo.io first, ipapi.co as a backup.
            let place = curl_json("https://ipinfo.io/json")
                .and_then(|l| {
                    let (a, b) = l["loc"].as_str()?.split_once(',')?;
                    Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?, l["city"].as_str().unwrap_or("").to_string()))
                })
                .or_else(|| {
                    let l = curl_json("https://ipapi.co/json/")?;
                    Some((l["latitude"].as_f64()?, l["longitude"].as_f64()?, l["city"].as_str().unwrap_or("").to_string()))
                });
            // For demo videos and screenshots: show this place name instead of the real one.
            let place = place.map(|(a, b, c)| (a, b, std::env::var("LUZZU_DEMO_PLACE").unwrap_or(c)));
            let Some((lat, lon, city)) = place else {
                WEATHER.lock().unwrap().0 = None; // try again next time
                return;
            };
            let Some(f) = curl_json(&format!(
                "https://api.open-meteo.com/v1/forecast?latitude={lat:.2}&longitude={lon:.2}&current=temperature_2m,weather_code"
            )) else { return };
            let doc = serde_json::json!({
                "temp": f["current"]["temperature_2m"],
                "code": f["current"]["weather_code"],
                "city": city,
            });
            WEATHER.lock().unwrap().1 = doc.to_string();
        });
    }
    if w.1.is_empty() { "null".into() } else { w.1.clone() }
}

fn json_response(
    request: &Request,
    body: String,
) -> Pin<Box<dyn Future<Output = Response> + Send>> {
    let mut response = Response::new(
        request.current_url(),
        ResourceFetchTiming::new(request.timing_type()),
    );
    response.headers.typed_insert(ContentType::json());
    *response.body.lock() = ResponseBody::Done(body.into_bytes());
    Box::pin(std::future::ready(response))
}
