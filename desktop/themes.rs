/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Luzzu themes: one recipe of colours and a moving top-bar effect that every part
//! of the browser reads (top bar, tabs, Settings, pop-ups, new tab page).

use egui::{Color32, Painter, Pos2, Rect, Stroke, pos2, vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Effect {
    #[default]
    None,
    /// Two soft lights drifting slowly.
    Glow,
    /// Rolling waves along the bottom of the bar.
    Waves,
    /// Twinkling stars and the odd shooting star.
    Stars,
    /// Northern-lights ribbons.
    Aurora,
    /// Fireflies floating.
    Fireflies,
    /// Mediterranean sea: waves with sun glints.
    Sea,
    /// Electric Harbour: the blue holographic city with light running along its lines.
    Harbour,
    /// Light running up and along the picture's lines (for picture themes).
    Lights,
}

impl Effect {
    pub const ALL: [Effect; 9] =
        [Effect::None, Effect::Glow, Effect::Waves, Effect::Stars, Effect::Aurora, Effect::Fireflies, Effect::Sea, Effect::Harbour, Effect::Lights];
    pub fn name(self) -> &'static str {
        match self {
            Effect::None => "Still",
            Effect::Glow => "Glow",
            Effect::Waves => "Waves",
            Effect::Stars => "Stars",
            Effect::Aurora => "Aurora",
            Effect::Fireflies => "Fireflies",
            Effect::Sea => "Sea",
            Effect::Harbour => "Electric city",
            Effect::Lights => "City lights",
        }
    }
    fn css(self) -> &'static str {
        match self {
            Effect::None => "none",
            Effect::Glow => "glow",
            Effect::Waves | Effect::Sea => "waves",
            Effect::Stars => "stars",
            Effect::Aurora => "aurora",
            Effect::Fireflies => "glow",
            Effect::Harbour | Effect::Lights => "harbour",
        }
    }
}

/// A colour as "#rrggbb" in theme files.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Hex(pub Color32);

impl Serialize for Hex {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let [r, g, b, _] = self.0.to_array();
        s.serialize_str(&format!("#{r:02x}{g:02x}{b:02x}"))
    }
}

impl<'de> Deserialize<'de> for Hex {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        parse_hex(&s).map(Hex).ok_or_else(|| serde::de::Error::custom("colour must look like #12ab9f"))
    }
}

pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub dark: bool,
    pub bg: Hex,
    pub panel: Hex,
    pub pill: Hex,
    pub pill_hover: Hex,
    pub text: Hex,
    pub text_dim: Hex,
    pub border: Hex,
    pub accent: Hex,
    pub accent2: Hex,
    #[serde(default)]
    pub effect: Effect,
    /// The person's own picture for the new tab (a file in the Luzzu themes folder).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// Show the picture behind the top bar too (like Electric Harbour's city).
    #[serde(default)]
    pub bar_picture: bool,
}

fn c(hex: &str) -> Hex {
    Hex(parse_hex(hex).unwrap_or(Color32::GRAY))
}

#[allow(clippy::too_many_arguments)]
fn t(id: &str, name: &str, dark: bool, cols: [&str; 9], effect: Effect) -> Theme {
    Theme {
        id: id.into(),
        name: name.into(),
        dark,
        bg: c(cols[0]),
        panel: c(cols[1]),
        pill: c(cols[2]),
        pill_hover: c(cols[3]),
        text: c(cols[4]),
        text_dim: c(cols[5]),
        border: c(cols[6]),
        accent: c(cols[7]),
        accent2: c(cols[8]),
        effect,
        picture: None,
        bar_picture: false,
    }
}

/// A ready-made theme with one of Luzzu's own pictures.
fn pic(mut th: Theme, file: &str, bar: bool) -> Theme {
    th.picture = Some(crate::resources::resource_protocol_dir_path().join(file).to_string_lossy().into_owned());
    th.bar_picture = bar;
    th
}

/// The ready-made themes. The first is Luzzu's own look.
pub fn presets() -> Vec<Theme> {
    vec![
        t("night", "Luzzu Night", true,
          ["#0b142b", "#101c38", "#1a284a", "#24355e", "#f5f7fa", "#b8c4d6", "#2a3a62", "#2ec4c9", "#3a6fe0"], Effect::Glow),
        t("day", "Luzzu Day", false,
          ["#eef1f5", "#f7f9fb", "#ffffff", "#e3e9f0", "#182332", "#465568", "#d3dbe5", "#2ec4c9", "#3a6fe0"], Effect::Glow),
        t("malta", "Malta", false,
          ["#f1e4c8", "#f7ecd6", "#fffaf0", "#ecdcb9", "#2b2216", "#6b5a42", "#d9c39a", "#cf142b", "#1f6fb2"], Effect::Sea),
        t("ocean", "Ocean", true,
          ["#04203a", "#072b4a", "#0c3a60", "#124a78", "#eefaff", "#a9cfe3", "#1b5480", "#19d3c5", "#2a7fff"], Effect::Waves),
        t("sunset", "Sunset", true,
          ["#2a0f2e", "#36143a", "#4a1c4c", "#5e2660", "#fff4ec", "#f0c6b8", "#6b2d63", "#ff7a45", "#ffbf3c"], Effect::Glow),
        t("forest", "Forest", true,
          ["#0d1f16", "#12291d", "#1a3a29", "#224b35", "#f0f7ee", "#b6d1b9", "#2a5a3e", "#7ed957", "#f2d35b"], Effect::Fireflies),
        t("aurora", "Aurora", true,
          ["#070b1a", "#0c1226", "#141c38", "#1d2850", "#eef3ff", "#aab6d8", "#24305a", "#34e3a4", "#a46bff"], Effect::Aurora),
        pic(t("harbour", "Electric Harbour", true,
          ["#030a1c", "#06122b", "#0a1b3d", "#10284f", "#eaf6ff", "#9fc3e0", "#1c4d7a", "#33e1ff", "#f2b632"], Effect::Harbour), "theme_harbour.jpg", false),
        pic(t("wave", "Digital Wave", true,
          ["#020817", "#051026", "#081a38", "#0e2648", "#e8fbff", "#9cd3e3", "#14456a", "#2ff0e0", "#3a8dff"], Effect::Lights), "theme_wave.jpg", true),
        pic(t("medi", "Mediterranean Night", true,
          ["#02061a", "#050c26", "#0a1636", "#112248", "#eef4ff", "#a8bede", "#1a3766", "#3fb6ff", "#ffc24a"], Effect::Lights), "theme_medi.jpg", true),
        pic(t("valletta", "Valletta Lights", true,
          ["#040a1a", "#081228", "#0d1c3a", "#15294e", "#fff8ea", "#d6c7a6", "#2a3d62", "#ffc24a", "#33d0e8"], Effect::Lights), "theme_valletta.jpg", true),
        t("stars", "Starry Night", true,
          ["#05060f", "#0b0d1c", "#14172e", "#1e2240", "#f4f5ff", "#a8acd0", "#262a4c", "#ffd36b", "#7f8cff"], Effect::Stars),
    ]
}

pub fn find(id: &str, custom: &[Theme]) -> Option<Theme> {
    presets().into_iter().chain(custom.iter().cloned()).find(|t| t.id == id)
}

// ---------------------------------------------------------------- animation

fn hash(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

fn a(c: Color32, alpha: f32) -> Color32 {
    let [r, g, b, _] = c.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Soft round light: layered circles fading out.
fn glow(p: &Painter, at: Pos2, radius: f32, col: Color32, strength: f32) {
    // Many thin layers with a smooth fall-off, so no rings show.
    const N: usize = 24;
    for k in 0..N {
        let f = 1.0 - k as f32 / N as f32;
        p.circle_filled(at, radius * f, a(col, strength * 0.022 * (1.0 - f * f).max(0.15)));
    }
}

thread_local! {
    static HARBOUR: std::cell::OnceCell<egui::TextureHandle> = const { std::cell::OnceCell::new() };
}

/// Fill `rect` with the picture (cropped to fit), darker at the bottom so writing stays clear.
fn cover(p: &Painter, rect: Rect, tex: &egui::TextureHandle) {
    let [iw, ih] = tex.size();
    let (iw, ih) = (iw as f32, ih as f32);
    let scale = (rect.width() / iw).max(rect.height() / ih);
    let (uw, uh) = (rect.width() / (iw * scale), rect.height() / (ih * scale));
    let uv = Rect::from_min_max(pos2((1.0 - uw) / 2.0, (1.0 - uh) / 2.0), pos2((1.0 + uw) / 2.0, (1.0 + uh) / 2.0));
    p.image(tex.id(), rect, uv, Color32::WHITE);
    // Darker at the bottom so buttons and text stay easy to read.
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), Color32::from_black_alpha(40));
    mesh.colored_vertex(rect.right_top(), Color32::from_black_alpha(40));
    mesh.colored_vertex(rect.right_bottom(), Color32::from_black_alpha(130));
    mesh.colored_vertex(rect.left_bottom(), Color32::from_black_alpha(130));
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(mesh));
}

thread_local! {
    static BAR_PICS: std::cell::RefCell<std::collections::HashMap<String, Option<egui::TextureHandle>>> = Default::default();
}

/// The person's own theme picture behind the top bar.
pub fn paint_bar_picture(p: &Painter, rect: Rect, path: &str) {
    let tex = BAR_PICS.with(|m| {
        m.borrow_mut()
            .entry(path.to_owned())
            .or_insert_with(|| {
                let img = image::open(path).ok()?.to_rgba8();
                let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                Some(p.ctx().load_texture(format!("bar-{path}"), ci, egui::TextureOptions::LINEAR))
            })
            .clone()
    });
    if let Some(t) = tex {
        cover(&p.with_clip_rect(rect), rect, &t);
    }
}

/// Electric Harbour: city picture, then light pulses running along its lines.
fn harbour(p: &Painter, rect: Rect, accent: Color32, gold: Color32, t: f32) {
    let tex = HARBOUR.with(|c| {
        c.get_or_init(|| {
            let img = image::load_from_memory(include_bytes!("../harbour_bar.jpg"))
                .map(|i| i.to_rgba8())
                .unwrap_or_else(|_| image::RgbaImage::new(1, 1));
            let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            p.ctx().load_texture("harbour-bar", ci, egui::TextureOptions::LINEAR)
        })
        .clone()
    });
    cover(p, rect, &tex);
    lights(p, rect, accent, gold, t);
}

/// Light running up the lines, and a sweep along the bottom edge.
fn lights(p: &Painter, rect: Rect, accent: Color32, gold: Color32, t: f32) {
    let (w, h) = (rect.width(), rect.height());
    // Light running up the towers (thin vertical lines with a bright head).
    for i in 0..14u32 {
        let x = rect.left() + w * hash(i * 7 + 1);
        let speed = 0.25 + 0.35 * hash(i * 7 + 2);
        let ph = (t * speed + hash(i * 7 + 3) * 3.0).fract();
        let y = rect.bottom() - (h + 30.0) * ph;
        let col = if i % 5 == 0 { gold } else { accent };
        let fade = (1.0 - ph) * 0.9;
        for k in 0..10 {
            let kf = k as f32;
            p.line_segment([pos2(x, y + kf * 3.0), pos2(x, y + kf * 3.0 + 3.0)], Stroke::new(1.4, a(col, fade * (1.0 - kf / 10.0))));
        }
        glow(p, pos2(x, y), 6.0, col, fade * 1.6);
    }
    // A slow sweep of light along the bottom edge.
    let sx = rect.left() + w * ((t * 0.08).fract() * 1.4 - 0.2);
    for k in 0..30 {
        let kf = k as f32 / 30.0;
        let x0 = sx - 160.0 * kf;
        p.line_segment([pos2(x0, rect.bottom() - 1.0), pos2(x0 - 6.0, rect.bottom() - 1.0)], Stroke::new(2.0, a(accent, 0.9 * (1.0 - kf))));
    }
}

/// Draw the theme's moving effect inside `rect` at time `t` (seconds).
pub fn paint_effect(p: &Painter, rect: Rect, effect: Effect, accent: Color32, accent2: Color32, dark: bool, t: f32) {
    let p = p.with_clip_rect(rect);
    let (w, h) = (rect.width(), rect.height());
    let s = if dark { 1.0 } else { 0.7 };
    match effect {
        Effect::None => {},
        Effect::Harbour => harbour(&p, rect, accent, accent2, t),
        Effect::Lights => lights(&p, rect, accent, accent2, t),
        Effect::Glow => {
            let x1 = rect.left() + w * (0.5 + 0.42 * (t * 0.11).sin());
            let x2 = rect.left() + w * (0.5 + 0.42 * (t * 0.083 + 2.0).sin());
            glow(&p, pos2(x1, rect.top() + h * 0.35), h * 1.6, accent, 0.9 * s);
            glow(&p, pos2(x2, rect.bottom() - h * 0.1), h * 1.3, accent2, 0.8 * s);
        },
        Effect::Waves | Effect::Sea => {
            let deep = if effect == Effect::Sea { accent2 } else { accent };
            for layer in 0..3 {
                let lf = layer as f32;
                let speed = 0.6 + lf * 0.35;
                let base = rect.bottom() - 3.0 - lf * 5.0;
                let pts: Vec<Pos2> = (0..=((w / 6.0) as i32 + 1))
                    .map(|i| {
                        let x = rect.left() + i as f32 * 6.0;
                        pos2(x, base + ((x * 0.018) + t * speed + lf * 1.7).sin() * (2.5 + lf))
                    })
                    .collect();
                let col = if layer == 1 { accent2 } else { deep };
                p.add(egui::Shape::line(pts, Stroke::new(2.2 - lf * 0.4, a(col, (0.55 - lf * 0.13) * s))));
            }
            if effect == Effect::Sea {
                // Sun glints sparkling on the water.
                for i in 0..18 {
                    let x = rect.left() + hash(i) * w;
                    let y = rect.bottom() - 4.0 - hash(i + 99) * 14.0;
                    let tw = ((t * (1.4 + hash(i + 7) * 2.0) + hash(i + 3) * 6.28).sin()).max(0.0).powi(6);
                    if tw > 0.05 {
                        p.circle_filled(pos2(x, y), 1.0 + tw * 1.6, a(Color32::WHITE, tw * 0.9));
                    }
                }
                glow(&p, pos2(rect.right() - w * 0.12, rect.top() + h * 0.25), h * 0.9, accent, 0.5);
            }
        },
        Effect::Stars => {
            for i in 0..70 {
                let x = rect.left() + hash(i) * w;
                let y = rect.top() + hash(i + 500) * h;
                let tw = 0.25 + 0.75 * ((t * (0.6 + hash(i + 9) * 1.6) + hash(i + 77) * 6.28).sin() * 0.5 + 0.5);
                let size = 0.6 + hash(i + 31) * 1.1;
                let col = if i % 7 == 0 { accent } else { Color32::WHITE };
                p.circle_filled(pos2(x, y), size, a(col, tw * 0.85 * s));
            }
            // A shooting star every 9 seconds.
            let cycle = t % 9.0;
            if cycle < 0.9 {
                let k = cycle / 0.9;
                let n = (t / 9.0) as u32;
                let sx = rect.left() + w * (0.15 + 0.6 * hash(n));
                let head = pos2(sx + k * w * 0.25, rect.top() + k * h * 0.9);
                let tail = head - vec2(w * 0.05, h * 0.2);
                p.line_segment([tail, head], Stroke::new(1.5, a(accent, (1.0 - k) * 0.9)));
                p.circle_filled(head, 1.8, a(Color32::WHITE, 1.0 - k));
            }
        },
        Effect::Aurora => {
            for k in 0..3 {
                let kf = k as f32;
                let col = if k == 1 { accent2 } else { accent };
                let mut x = rect.left();
                while x < rect.right() {
                    let cy = rect.top() + h * (0.45 + 0.28 * ((x * 0.006) + t * (0.25 + kf * 0.07) + kf * 2.1).sin());
                    let thick = h * (0.35 + 0.2 * ((x * 0.013) - t * 0.4 + kf).sin());
                    let al = 0.10 + 0.08 * ((x * 0.02) + t * 0.9 + kf).sin();
                    p.line_segment([pos2(x, cy - thick), pos2(x, cy + thick)], Stroke::new(4.0, a(col, al * s)));
                    x += 4.0;
                }
            }
        },
        Effect::Fireflies => {
            for i in 0..16 {
                let fx = hash(i) * w;
                let fy = hash(i + 40) * h;
                let x = rect.left() + (fx + (t * (0.3 + hash(i + 5) * 0.4) + i as f32).sin() * 40.0).rem_euclid(w);
                let y = rect.top() + (fy + (t * (0.5 + hash(i + 6) * 0.5) + i as f32 * 2.0).cos() * h * 0.3).rem_euclid(h);
                let blink = ((t * (0.8 + hash(i + 8)) + i as f32).sin() * 0.5 + 0.5).powi(2);
                let col = if i % 3 == 0 { accent } else { accent2 };
                glow(&p, pos2(x, y), 9.0, col, blink * 0.9);
                p.circle_filled(pos2(x, y), 1.6, a(col, 0.3 + blink * 0.7));
            }
        },
    }
}

// ---------------------------------------------------------------- new tab page

/// Write theme.css for the new tab page (resource:///theme.css).
pub fn write_newtab_css(theme: &Theme) {
    let hex = |h: Hex| {
        let [r, g, b, _] = h.0.to_array();
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    let rgb = |h: Hex| {
        let [r, g, b, _] = h.0.to_array();
        format!("{r},{g},{b}")
    };
    let css = format!(
        ":root{{--bg:{bg};--bg-rgb:{bgr};--panel-rgb:{pr};--text:{tx};--dim:{dim};--accent:{ac};--accent2:{ac2};--accent-rgb:{acr};--accent2-rgb:{ac2r};}}\n\
         body{{background:var(--bg)!important;color:var(--text)!important}}\n\
         .shade{{background:linear-gradient(to bottom,rgba(var(--bg-rgb),0),var(--bg))!important}}\n\
         .search{{border-color:var(--accent)!important;background:rgba(var(--panel-rgb),.78)!important;box-shadow:0 0 26px rgba(var(--accent-rgb),.25)}}\n\
         .search input{{color:var(--text)!important}}\n\
         .fav:hover span,.turn:hover{{border-color:var(--accent)!important}}\n\
         .turn{{background:rgba(var(--panel-rgb),.75)!important;color:var(--text)!important}}\n\
         .hint,.hint2{{color:var(--dim)!important}}\n\
         .fx{{position:absolute;inset:0;z-index:1;pointer-events:none;mix-blend-mode:screen;opacity:.55}}\n\
         .fx-glow{{background:radial-gradient(40% 50% at 20% 30%,rgba(var(--accent-rgb),.35),transparent 70%),radial-gradient(40% 50% at 80% 70%,rgba(var(--accent2-rgb),.3),transparent 70%);background-size:200% 200%;animation:lzglow 22s ease-in-out infinite alternate}}\n\
         @keyframes lzglow{{from{{background-position:0% 0%}}to{{background-position:100% 100%}}}}\n\
         .fx-waves{{background:repeating-linear-gradient(170deg,transparent 0 40px,rgba(var(--accent-rgb),.10) 40px 44px,transparent 44px 90px,rgba(var(--accent2-rgb),.08) 90px 93px);background-size:400% 400%;animation:lzwave 30s linear infinite}}\n\
         @keyframes lzwave{{from{{background-position:0 0}}to{{background-position:100% 50%}}}}\n\
         .fx-aurora{{background:linear-gradient(115deg,transparent 20%,rgba(var(--accent-rgb),.28) 35%,transparent 50%,rgba(var(--accent2-rgb),.25) 65%,transparent 80%);background-size:300% 100%;animation:lzaur 18s ease-in-out infinite alternate}}\n\
         @keyframes lzaur{{from{{background-position:0% 0}}to{{background-position:100% 0}}}}\n\
         .fx-stars{{background-image:radial-gradient(1px 1px at 10% 20%,#fff,transparent),radial-gradient(1px 1px at 30% 70%,#fff,transparent),radial-gradient(1.5px 1.5px at 55% 35%,rgba(var(--accent-rgb),1),transparent),radial-gradient(1px 1px at 75% 15%,#fff,transparent),radial-gradient(1px 1px at 90% 60%,#fff,transparent),radial-gradient(1px 1px at 45% 85%,#fff,transparent);background-size:400px 300px;animation:lztw 4s ease-in-out infinite alternate}}\n\
         @keyframes lztw{{from{{opacity:.35}}to{{opacity:.8}}}}\n",
        bg = hex(theme.bg),
        bgr = rgb(theme.bg),
        pr = rgb(theme.panel),
        tx = hex(theme.text),
        dim = hex(theme.text_dim),
        ac = hex(theme.accent),
        ac2 = hex(theme.accent2),
        acr = rgb(theme.accent),
        ac2r = rgb(theme.accent2),
    );
    let mut css = css;
    let dir = crate::resources::resource_protocol_dir_path();
    // Old copies of a custom picture are removed; a new name each time so the page never shows a stale one.
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("wallpaper_mine_") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    if let Some(pic) = theme.picture.as_ref().filter(|p| std::path::Path::new(p).is_file()) {
        let name = format!("wallpaper_mine_{}.jpg", std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
        if std::fs::copy(pic, dir.join(&name)).is_ok() {
            css.push_str(&format!(".wall{{background-image:url(\"resource:///{name}\")!important}}\n"));
            // On a photo, the greeting and hints stay white with a shadow so they can be read.
            css.push_str("#greet,.hint,.hint2{color:#fff!important;text-shadow:0 2px 10px rgba(0,0,0,.75)!important}\n");
        }
    }
    let fx = format!("/* effect: {} */\n", theme.effect.css());
    let path = crate::resources::resource_protocol_dir_path().join("theme.css");
    let _ = std::fs::write(path, fx + &css);
    let js = format!("window.LUZZU_FX='{}';", theme.effect.css());
    let _ = std::fs::write(crate::resources::resource_protocol_dir_path().join("theme.js"), js);
}

// ---------------------------------------------------------------- make your own

fn mixc(a: Color32, b: Color32, k: f32) -> Color32 {
    let (a, b) = (a.to_array(), b.to_array());
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
    Color32::from_rgb(l(a[0], b[0]), l(a[1], b[1]), l(a[2], b[2]))
}

fn light(c: Color32) -> f32 {
    let [r, g, b, _] = c.to_array();
    (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.0
}

/// Build a full theme from the four colours a person picks. The in-between
/// shades (panels, buttons, borders) are worked out so they always match.
pub fn derive(id: &str, name: &str, bg: Color32, text: Color32, accent: Color32, accent2: Color32, effect: Effect, picture: Option<String>) -> Theme {
    let dark = light(bg) < 0.5;
    // Text must stay readable: if it is too close to the background, use white or black.
    let text = if (light(text) - light(bg)).abs() < 0.35 {
        if dark { Color32::from_rgb(245, 247, 250) } else { Color32::from_rgb(24, 35, 50) }
    } else {
        text
    };
    Theme {
        id: id.into(),
        name: name.into(),
        dark,
        bg: Hex(bg),
        panel: Hex(mixc(bg, text, 0.04)),
        pill: Hex(if dark { mixc(bg, text, 0.10) } else { mixc(bg, Color32::WHITE, 0.7) }),
        pill_hover: Hex(mixc(bg, text, if dark { 0.17 } else { 0.08 })),
        text: Hex(text),
        text_dim: Hex(mixc(text, bg, 0.3)),
        border: Hex(mixc(bg, text, 0.18)),
        accent: Hex(accent),
        accent2: Hex(accent2),
        effect,
        picture,
        bar_picture: false,
    }
}

/// Folder that keeps custom theme pictures.
pub fn themes_dir() -> std::path::PathBuf {
    let d = dirs::config_dir().unwrap_or_default().join("Luzzu").join("themes");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Turn any picture into the new-tab size (1672 x 941, cropped to fill) and keep it.
pub fn store_picture(bytes: &[u8], id: &str) -> Result<String, String> {
    let img = image::load_from_memory(bytes).map_err(|_| "That file is not a picture Luzzu can read.".to_string())?;
    let img = img.resize_to_fill(1672, 941, image::imageops::FilterType::Triangle).to_rgb8();
    let path = themes_dir().join(format!("{id}.jpg"));
    let mut out = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88)
        .encode_image(&img)
        .map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

pub fn new_id() -> String {
    format!("mine-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0))
}

/// Save a theme as one file (.luzzu-theme = zip of theme.json and picture.jpg).
pub fn export(theme: &Theme, to: &std::path::Path) -> Result<(), String> {
    use std::io::Write;
    let f = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default();
    let mut t = theme.clone();
    let pic = t.picture.take().and_then(|p| std::fs::read(p).ok());
    z.start_file("theme.json", opt).map_err(|e| e.to_string())?;
    z.write_all(serde_json::to_string_pretty(&t).map_err(|e| e.to_string())?.as_bytes()).map_err(|e| e.to_string())?;
    if let Some(b) = pic {
        z.start_file("picture.jpg", opt).map_err(|e| e.to_string())?;
        z.write_all(&b).map_err(|e| e.to_string())?;
    }
    z.finish().map_err(|e| e.to_string())?;
    Ok(())
}

fn rgb_of(v: &serde_json::Value) -> Option<Color32> {
    let a = v.as_array()?;
    let n = |i: usize| a.get(i).and_then(|x| x.as_f64()).map(|x| x.clamp(0.0, 255.0) as u8);
    Some(Color32::from_rgb(n(0)?, n(1)?, n(2)?))
}

fn read_zip(bytes: &[u8]) -> Result<zip::ZipArchive<std::io::Cursor<Vec<u8>>>, String> {
    // Chrome .crx files have a small header in front of the zip.
    let mut data = bytes;
    if bytes.starts_with(b"Cr24") && bytes.len() > 16 {
        let ver = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        let skip = if ver == 2 {
            let k = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
            let s = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
            16 + k + s
        } else {
            12 + u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize
        };
        data = bytes.get(skip..).ok_or("The theme file is broken.")?;
    }
    zip::ZipArchive::new(std::io::Cursor::new(data.to_vec())).map_err(|_| "The theme file is broken.".to_string())
}

fn zip_file(z: &mut zip::ZipArchive<std::io::Cursor<Vec<u8>>>, name: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let name = name.trim_start_matches("./").replace('\\', "/");
    let idx = (0..z.len()).find(|&i| z.by_index(i).map(|f| f.name().replace('\\', "/").trim_start_matches("./").eq_ignore_ascii_case(&name)).unwrap_or(false))?;
    let mut f = z.by_index(idx).ok()?;
    if f.size() > 40_000_000 {
        return None;
    }
    let mut v = Vec::new();
    f.read_to_end(&mut v).ok()?;
    Some(v)
}

/// Open a theme file: Luzzu (.luzzu-theme or .json) or Chrome (.crx or .zip).
pub fn import(path: &std::path::Path) -> Result<Theme, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if bytes.len() > 60_000_000 {
        return Err("That file is too big for a theme.".into());
    }
    let id = new_id();
    let fallback = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or("My theme".into());
    // Plain Luzzu theme JSON.
    if bytes.first().map(|b| *b == b'{').unwrap_or(false) {
        let mut t: Theme = serde_json::from_slice(&bytes).map_err(|_| "This is not a Luzzu theme.".to_string())?;
        t.id = id;
        t.picture = None;
        return Ok(t);
    }
    let mut z = read_zip(&bytes)?;
    if let Some(j) = zip_file(&mut z, "theme.json") {
        let mut t: Theme = serde_json::from_slice(&j).map_err(|_| "This is not a Luzzu theme.".to_string())?;
        t.id = id.clone();
        t.picture = zip_file(&mut z, "picture.jpg").and_then(|b| store_picture(&b, &id).ok());
        return Ok(t);
    }
    let m = zip_file(&mut z, "manifest.json").ok_or("No theme found in that file.")?;
    let m: serde_json::Value =
        serde_json::from_str(&loose_json(&String::from_utf8_lossy(&m))).map_err(|_| "The Chrome theme is broken.".to_string())?;
    let th = m.get("theme").ok_or("That Chrome add-on is not a theme.")?;
    let col = |k: &str| th.get("colors").and_then(|c| c.get(k)).and_then(rgb_of);
    let frame = col("frame").or(col("toolbar")).unwrap_or(Color32::from_rgb(32, 33, 36));
    let toolbar = col("toolbar").unwrap_or(frame);
    let bg = col("ntp_background").unwrap_or(toolbar);
    let text = col("ntp_text").or(col("tab_text")).or(col("bookmark_text")).unwrap_or(Color32::WHITE);
    // Main colours: the most colourful ones the theme has (some themes list white,
    // black or see-through colours for links and buttons).
    let mut pool: Vec<Color32> = ["ntp_link", "frame", "toolbar", "ntp_header", "button_background", "toolbar_button_icon", "frame_inactive", "tab_text", "bookmark_text"]
        .iter()
        .filter(|k| {
            // Skip see-through colours ([r,g,b,0]).
            th.get("colors").and_then(|c| c.get(**k)).and_then(|v| v.as_array()).and_then(|a| a.get(3)).and_then(|x| x.as_f64()) != Some(0.0)
        })
        .filter_map(|k| col(k))
        .collect();
    pool.sort_by(|x, y| sat(*y).partial_cmp(&sat(*x)).unwrap_or(std::cmp::Ordering::Equal));
    let accent = pool.first().copied().filter(|c| sat(*c) > 0.15).unwrap_or(mixc(frame, Color32::WHITE, 0.45));
    let accent2 = pool.iter().copied().find(|c| sat(*c) > 0.15 && *c != accent).unwrap_or(mixc(accent, frame, 0.4));
    let mut name = m.get("name").and_then(|n| n.as_str()).unwrap_or(&fallback).to_string();
    if name.starts_with("__MSG_") {
        name = fallback;
    }
    let img = th.get("images").and_then(|i| i.get("theme_ntp_background").or(i.get("theme_frame"))).and_then(|v| v.as_str());
    let picture = img.and_then(|p| zip_file(&mut z, p)).and_then(|b| store_picture(&b, &id).ok());
    Ok(derive(&id, &name, bg, text, accent, accent2, Effect::Glow, picture))
}

/// How colourful a colour is (0 = grey, 1 = vivid).
fn sat(c: Color32) -> f32 {
    let [r, g, b, _] = c.to_array();
    let (mx, mn) = (r.max(g).max(b) as f32, r.min(g).min(b) as f32);
    if mx == 0.0 { 0.0 } else { (mx - mn) / mx * (mx / 255.0).sqrt() }
}

/// Chrome reads theme files kindly: a BOM, // and /* */ notes, and extra commas are fine.
fn loose_json(s: &str) -> String {
    let s = s.trim_start_matches('\u{feff}');
    let mut out = String::with_capacity(s.len());
    let b: Vec<char> = s.chars().collect();
    let (mut i, mut in_str) = (0, false);
    while i < b.len() {
        let c = b[i];
        if in_str {
            out.push(c);
            if c == '\\' && i + 1 < b.len() {
                out.push(b[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
        } else if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            continue;
        } else if c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            continue;
        } else if c == ',' {
            // Drop a comma that only has } or ] after it.
            let mut j = i + 1;
            while j < b.len() && b[j].is_whitespace() {
                j += 1;
            }
            if matches!(b.get(j), Some('}') | Some(']')) {
                i += 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}
