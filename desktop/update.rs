/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Luzzu updates itself. Once a day it reads a small "latest.json" from the update
//! address. A newer version is downloaded, its digital stamp (Ed25519 signature made
//! with the Luzzu key that only the maker holds) is checked, Windows Defender scans it,
//! and it is put in place for the next start. Anything unsigned or changed is refused.

use std::sync::Mutex;
use std::time::Duration;

/// This Luzzu's version. Raise it for every release.
pub const VERSION: &str = "0.1.1";

/// Where releases are published ("" = not set up yet: no checks).
pub const UPDATE_URL: &str = "";

/// Public half of the Luzzu stamping key (the secret half never leaves the maker's PC).
const PUBLIC_KEY: &str = "79a5eed67bdc02cadddb743db0fd5a1bd81efbcadf13e30c2b118cb3b6a79858";

/// Message for the person ("Luzzu 1.0.1 is ready: restart to use it").
pub static NEWS: Mutex<Option<String>> = Mutex::new(None);

fn newer(a: &str, b: &str) -> bool {
    let p = |v: &str| v.split('.').map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    p(a) > p(b)
}

fn hex(s: &str) -> Option<Vec<u8>> {
    (0..s.len()).step_by(2).map(|i| s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect()
}

/// Is this file really from the Luzzu maker? Checks the Ed25519 stamp.
pub fn stamp_ok(data: &[u8], sig_hex: &str) -> bool {
    use ed25519_dalek::{Signature, VerifyingKey};
    let (Some(key), Some(sig)) = (hex(PUBLIC_KEY), hex(sig_hex.trim())) else { return false };
    let (Ok(key), Ok(sig)) = (<[u8; 32]>::try_from(key), <[u8; 64]>::try_from(sig)) else { return false };
    let Ok(key) = VerifyingKey::from_bytes(&key) else { return false };
    key.verify_strict(data, &Signature::from_bytes(&sig)).is_ok()
}

fn curl(args: &[&str]) -> Option<Vec<u8>> {
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-s", "-L", "-f", "-m", "600"]).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    out.status.success().then_some(out.stdout)
}

/// Start the daily check (does nothing until UPDATE_URL is set).
pub fn start() {
    if UPDATE_URL.is_empty() {
        return;
    }
    std::thread::spawn(|| loop {
        if let Err(e) = check_once() {
            log::warn!("Luzzu update: {e}");
        }
        std::thread::sleep(Duration::from_secs(24 * 3600));
    });
}

fn check_once() -> Result<(), String> {
    let info = curl(&[UPDATE_URL]).ok_or("no answer from the update address")?;
    let info: serde_json::Value = serde_json::from_slice(&info).map_err(|e| e.to_string())?;
    let version = info["version"].as_str().ok_or("no version")?;
    if !newer(version, VERSION) {
        return Ok(());
    }
    let url = info["url"].as_str().ok_or("no download address")?;
    let sig = info["sig"].as_str().ok_or("no stamp")?;
    if !url.starts_with("https://") {
        return Err("update address must be https".into());
    }
    let data = curl(&[url]).ok_or("download failed")?;
    // 1. The stamp: refuse anything not made by the Luzzu maker.
    if !stamp_ok(&data, sig) {
        return Err("the update's stamp is wrong: refused".into());
    }
    let base = dirs::config_dir().ok_or("no folder")?.join("Luzzu").join("update");
    let stage = base.join(version);
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    zip::ZipArchive::new(std::io::Cursor::new(&data))
        .and_then(|mut z| z.extract(&stage))
        .map_err(|e| format!("could not unpack: {e}"))?;
    // 2. Windows Defender scan.
    #[cfg(windows)]
    if crate::desktop::downloads::defender_scan(&stage) != Some(false) {
        let _ = std::fs::remove_dir_all(&stage);
        return Err("Windows Defender did not pass the update".into());
    }
    // 3. Put it in place. Windows lets a running program be renamed, so the old
    //    files move aside and the new ones are used from the next start.
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let home = exe.parent().ok_or("no program folder")?.to_path_buf();
    install(&stage, &home)?;
    *NEWS.lock().unwrap() = Some(format!("Luzzu {version} is ready (safety update): restart Luzzu to use it."));
    Ok(())
}

fn install(from: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    for e in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let src = e.path();
        let dst = to.join(e.file_name());
        if src.is_dir() {
            std::fs::create_dir_all(&dst).map_err(|e| e.to_string())?;
            install(&src, &dst)?;
        } else {
            if dst.exists() {
                let old = dst.with_extension("old-luzzu");
                let _ = std::fs::remove_file(&old);
                std::fs::rename(&dst, &old).map_err(|e| format!("{}: {e}", dst.display()))?;
            }
            std::fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", dst.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions() {
        assert!(super::newer("1.0.1", "1.0.0"));
        assert!(!super::newer("1.0.0", "1.0.0"));
        assert!(super::newer("1.10.0", "1.9.9"));
    }

    #[test]
    fn stamp() {
        let good = "5668d3c371ef8e8ebeb4052930c98a2ae26fbb335a6cea665e8c1050cb87c04ffc02106f4fe317a7c3677d3f3d3e2d348c97b0f06a44bf89ce2557a0780feb00";
        assert!(super::stamp_ok(b"luzzu test release", good));
        // A changed file or a changed stamp is refused.
        assert!(!super::stamp_ok(b"luzzu test release!", good));
        let mut bad = good.to_string();
        bad.replace_range(0..2, if &good[0..2] == "00" { "11" } else { "00" });
        assert!(!super::stamp_ok(b"luzzu test release", &bad));
    }
}
