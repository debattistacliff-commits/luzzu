/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Logos of programs on this PC (Edge, Chrome, Firefox, VLC...), taken from their own
//! .exe files (on Linux: from the icon folders), for the engine button and the "Open this page with" list.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

thread_local! {
    static LOGOS: RefCell<HashMap<String, Option<egui::TextureHandle>>> = RefCell::new(HashMap::new());
}

/// Logo of the program at `exe` (cached).
pub fn get(ctx: &egui::Context, exe: &Path) -> Option<egui::load::SizedTexture> {
    let key = exe.to_string_lossy().to_lowercase();
    LOGOS.with(|m| {
        let mut m = m.borrow_mut();
        let t = m.entry(key.clone()).or_insert_with(|| {
            let img = icon_rgba(exe, 48)?;
            let ci = egui::ColorImage::from_rgba_unmultiplied([img.0 as usize, img.1 as usize], &img.2);
            Some(ctx.load_texture(format!("prog-{key}"), ci, egui::TextureOptions::LINEAR))
        });
        t.as_ref().map(|t| egui::load::SizedTexture::new(t.id(), t.size_vec2()))
    })
}

/// Edge's own logo.
#[cfg(not(windows))]
pub fn edge(_ctx: &egui::Context) -> Option<egui::load::SizedTexture> {
    None
}

/// Edge's own logo.
#[cfg(windows)]
pub fn edge(ctx: &egui::Context) -> Option<egui::load::SizedTexture> {
    let p = crate::desktop::externals::app_path("msedge.exe").or_else(|| {
        let p = std::path::PathBuf::from(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe");
        p.exists().then_some(p)
    })?;
    get(ctx, &p)
}

#[cfg(windows)]
fn icon_rgba(exe: &Path, size: i32) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    let mut name: Vec<u16> = exe.as_os_str().encode_wide_vec();
    name.resize(260, 0);
    let mut icons = [HICON::default()];
    let mut ids = [0u32];
    unsafe {
        let n = PrivateExtractIconsW(
            name[..260].try_into().ok()?,
            0,
            size,
            size,
            Some(&mut icons),
            Some(ids.as_mut_ptr()),
            0,
        );
        if n == 0 || icons[0].is_invalid() {
            return None;
        }
        let icon = icons[0];
        let mut info = ICONINFO::default();
        let ok = GetIconInfo(icon, &mut info).is_ok();
        let mut out = None;
        if ok && !info.hbmColor.is_invalid() {
            let dc = GetDC(None);
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = size;
            bmi.bmiHeader.biHeight = -size; // top-down
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;
            let mut px = vec![0u8; (size * size * 4) as usize];
            let lines = GetDIBits(dc, info.hbmColor, 0, size as u32, Some(px.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
            ReleaseDC(None, dc);
            if lines > 0 {
                let has_alpha = px.chunks(4).any(|c| c[3] != 0);
                for c in px.chunks_mut(4) {
                    c.swap(0, 2); // BGRA -> RGBA
                    if !has_alpha {
                        c[3] = 255;
                    }
                }
                out = Some((size as u32, size as u32, px));
            }
        }
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(info.hbmColor.into());
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(info.hbmMask.into());
        }
        let _ = DestroyIcon(icon);
        out
    }
}

#[cfg(not(windows))]
fn icon_rgba(exe: &Path, _size: i32) -> Option<(u32, u32, Vec<u8>)> {
    let name = exe.file_name()?.to_string_lossy().into_owned();
    // Some icons have a shorter name than the command.
    let mut names = vec![name.clone()];
    for (cmd, icon) in [
        ("google-chrome-stable", "google-chrome"),
        ("microsoft-edge-stable", "microsoft-edge"),
        ("brave", "brave-desktop"),
        ("brave", "brave-browser"),
        ("chromium-browser", "chromium"),
    ] {
        if name == cmd {
            names.push(icon.into());
        }
    }
    let mut roots = vec![std::path::PathBuf::from("/usr/share"), "/usr/local/share".into(), "/var/lib/flatpak/exports/share".into()];
    roots.extend(dirs::data_dir());
    for root in &roots {
        for n in &names {
            for size in ["64x64", "48x48", "128x128", "256x256", "32x32"] {
                let p = root.join("icons/hicolor").join(size).join("apps").join(format!("{n}.png"));
                if let Ok(img) = image::open(&p) {
                    let img = img.thumbnail(64, 64).to_rgba8();
                    return Some((img.width(), img.height(), img.into_raw()));
                }
            }
            if let Ok(img) = image::open(root.join("pixmaps").join(format!("{n}.png"))) {
                let img = img.thumbnail(64, 64).to_rgba8();
                return Some((img.width(), img.height(), img.into_raw()));
            }
        }
    }
    None
}

#[cfg(windows)]
trait WideVec {
    fn encode_wide_vec(&self) -> Vec<u16>;
}
#[cfg(windows)]
impl WideVec for std::ffi::OsStr {
    fn encode_wide_vec(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().collect()
    }
}
