/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/* Luzzu Vision: read aloud (Windows voice), screenshots, snipping and recording. */

use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};

enum SpeechCmd {
    Speak(String),
    Pause,
    Resume,
    Stop,
}

static SPEECH: OnceLock<Mutex<Sender<SpeechCmd>>> = OnceLock::new();

fn speech() -> Option<std::sync::MutexGuard<'static, Sender<SpeechCmd>>> {
    SPEECH
        .get_or_init(|| {
            let (tx, rx) = channel::<SpeechCmd>();
            std::thread::spawn(move || speech_thread(rx));
            Mutex::new(tx)
        })
        .lock()
        .ok()
}

#[cfg(target_os = "windows")]
fn speech_thread(rx: std::sync::mpsc::Receiver<SpeechCmd>) {
    use windows::Win32::Media::Speech::{
        ISpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SpVoice,
    };
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
    use windows::core::HSTRING;

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(voice) = CoCreateInstance::<_, ISpVoice>(&SpVoice, None, CLSCTX_ALL) else {
            log::warn!("Luzzu: no Windows voice available");
            return;
        };
        let speak_flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0 | SPF_IS_NOT_XML.0) as u32;
        let mut paused = false;
        while let Ok(cmd) = rx.recv() {
            match cmd {
                SpeechCmd::Speak(text) => {
                    if paused {
                        let _ = voice.Resume();
                        paused = false;
                    }
                    let _ = voice.Speak(&HSTRING::from(text), speak_flags, None);
                },
                SpeechCmd::Pause => {
                    if !paused {
                        let _ = voice.Pause();
                        paused = true;
                    }
                },
                SpeechCmd::Resume => {
                    if paused {
                        let _ = voice.Resume();
                        paused = false;
                    }
                },
                SpeechCmd::Stop => {
                    if paused {
                        let _ = voice.Resume();
                        paused = false;
                    }
                    let _ = voice.Speak(&HSTRING::from(""), speak_flags, None);
                },
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn speech_thread(_rx: std::sync::mpsc::Receiver<SpeechCmd>) {}

pub fn speak(text: String) {
    let text: String = text.chars().take(30_000).collect();
    if let Some(s) = speech() {
        let _ = s.send(SpeechCmd::Speak(text));
    }
}
pub fn pause() {
    if let Some(s) = speech() {
        let _ = s.send(SpeechCmd::Pause);
    }
}
pub fn resume() {
    if let Some(s) = speech() {
        let _ = s.send(SpeechCmd::Resume);
    }
}
pub fn stop() {
    if let Some(s) = speech() {
        let _ = s.send(SpeechCmd::Stop);
    }
}

/// JavaScript that returns the selected text, or the readable text of the page.
pub const READ_SCRIPT: &str = r#"(function(){
  var s = window.getSelection ? String(window.getSelection()) : "";
  if (s && s.trim().length > 1) return s;
  var m = document.querySelector("main, article, #content, #mw-content-text") || document.body;
  return m ? m.innerText : "";
})()"#;

/// Folder for saved screenshots: Pictures\Luzzu.
pub fn screenshot_path() -> PathBuf {
    let dir = dirs::picture_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Luzzu");
    let _ = std::fs::create_dir_all(&dir);
    let stamp = chrono::Local::now().format("%Y-%m-%d %H-%M-%S");
    dir.join(format!("Luzzu {stamp}.png"))
}

/// Open the Windows Snipping Tool: picture (Win+Shift+S) or video (Win+Shift+R).
#[cfg(target_os = "windows")]
pub fn snip(video: bool) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
        VIRTUAL_KEY, VK_LWIN, VK_SHIFT,
    };
    let letter = VIRTUAL_KEY(if video { b'R' } else { b'S' } as u16);
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [
        key(VK_LWIN, false),
        key(VK_SHIFT, false),
        key(letter, false),
        key(letter, true),
        key(VK_SHIFT, true),
        key(VK_LWIN, true),
    ];
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

#[cfg(not(target_os = "windows"))]
pub fn snip(_video: bool) {}

/// Open a folder or file with the normal Windows program.
pub fn open_path(path: &std::path::Path) {
    let _ = std::process::Command::new("explorer").arg(path).spawn();
}
