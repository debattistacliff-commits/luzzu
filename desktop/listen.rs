/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Luzzu's own mic: Windows speech recognition on this PC (no pop-up, nothing goes
//! online). What it hears is typed into the box that has the cursor.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
/// Search mode: after the first thing said, press Enter and stop (like Google's mic).
static SEARCH: AtomicBool = AtomicBool::new(false);
/// Last problem, in plain words (e.g. no microphone).
pub static PROBLEM: Mutex<Option<String>> = Mutex::new(None);

/// Words for the new tab search box (handed over directly, not typed).
pub static FOR_PAGE: Mutex<Option<String>> = Mutex::new(None);

/// What the mic is doing now, for the little note on screen.
pub static STAGE: Mutex<&'static str> = Mutex::new("");

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Voice search: say it, it is typed, Enter is pressed, then the mic stops.
pub fn toggle_search() {
    if !is_on() {
        SEARCH.store(true, Ordering::Relaxed);
    }
    start_or_stop();
}

/// Click the mic: start listening (typing mode), or stop if already listening.
pub fn toggle() {
    if !is_on() {
        SEARCH.store(false, Ordering::Relaxed);
    }
    start_or_stop();
}

fn start_or_stop() {
    if is_on() {
        STOP.store(true, Ordering::Relaxed);
        return;
    }
    STOP.store(false, Ordering::Relaxed);
    ON.store(true, Ordering::Relaxed);
    *PROBLEM.lock().unwrap() = None;
    std::thread::spawn(|| {
        #[cfg(windows)]
        {
            // Whisper inside Luzzu (on this PC, accurate); the basic Windows engine if that fails.
            let result = match run_whisper() {
                Err(e) => {
                    note(&format!("whisper not available: {e}"));
                    *PROBLEM.lock().unwrap() = Some(format!("{e} Using the basic speech instead."));
                    run()
                },
                ok => ok,
            };
            if let Err(e) = result {
                log::warn!("Luzzu mic: {e}");
                note(&format!("problem: {e}"));
                *PROBLEM.lock().unwrap() = Some(e);
            }
        }
        #[cfg(not(windows))]
        if let Err(e) = run_whisper() {
            log::warn!("Luzzu mic: {e}");
            note(&format!("problem: {e}"));
            *PROBLEM.lock().unwrap() = Some(e);
        }
        ON.store(false, Ordering::Relaxed);
        *STAGE.lock().unwrap() = "";
    });
}

#[cfg(windows)]
fn run() -> Result<(), String> {
    use windows::Win32::Media::Speech::*;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    };
    use windows::core::{Interface, PWSTR};

    fn msg(what: &'static str) -> impl Fn(windows::core::Error) -> String { move |e| format!("{what} ({e})") }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let reco: ISpRecognizer = CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_ALL)
            .map_err(msg("Windows speech recognition is not installed"))?;
        // Speech engine in this PC's language (e.g. UK English on a UK PC).
        let lang = format!("Language={:x}", windows::Win32::Globalization::GetUserDefaultUILanguage());
        if let Ok(cat) = CoCreateInstance::<_, ISpObjectTokenCategory>(&SpObjectTokenCategory, None, CLSCTX_ALL) &&
            cat.SetId(SPCAT_RECOGNIZERS, false).is_ok() &&
            let Ok(list) = cat.EnumTokens(&windows::core::HSTRING::from(lang.as_str()), windows::core::PCWSTR::null()) &&
            let Ok(token) = list.Item(0)
        {
            let name = token.GetStringValue(windows::core::PCWSTR::null()).ok()
                .map(|p| { let n = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); n }).unwrap_or_default();
            if reco.SetRecognizer(&token).is_ok() {
                note(&format!("speech engine: {name}"));
            }
        } else {
            note(&format!("no speech engine for {lang}, using Windows' default"));
        }
        // The mic chosen in Settings, or Windows' default mic.
        let wanted = crate::desktop::luzzu::Settings::load().mic;
        let chosen = audio_tokens().into_iter().find(|(name, _)| !wanted.is_empty() && *name == wanted);
        if let Some((name, token)) = chosen {
            note(&format!("using mic: {name}"));
            reco.SetInput(&token, true).map_err(msg("That microphone could not be used"))?;
        } else {
            note("using Windows' default mic");
            let audio: windows::core::IUnknown = CoCreateInstance(&SpMMAudioIn, None, CLSCTX_ALL)
                .map_err(msg("No microphone found"))?;
            reco.SetInput(&audio, true).map_err(msg("No microphone found"))?;
        }
        let ctx = reco.CreateRecoContext().map_err(msg("Speech recognition could not start"))?;
        ctx.SetNotifyWin32Event().map_err(msg("Speech recognition could not start"))?;
        let flag = |e: SPEVENTENUM| 1u64 << e.0;
        let interest = flag(SPEI_RECOGNITION) | flag(SPEI_SOUND_START) | flag(SPEI_PHRASE_START)
            | flag(SPEI_FALSE_RECOGNITION) | flag(SPEI_INTERFERENCE) | flag(SPEI_RESERVED1) | flag(SPEI_RESERVED2);
        ctx.SetInterest(interest, interest).map_err(msg("Speech recognition could not start"))?;
        let grammar = ctx.CreateGrammar(0).map_err(msg("Speech recognition could not start"))?;
        grammar
            .LoadDictation(windows::core::PCWSTR::null(), SPLO_STATIC)
            .map_err(msg("No speech language installed in Windows"))?;
        grammar.SetDictationState(SPRS_ACTIVE).map_err(msg("Speech recognition could not start"))?;
        reco.SetRecoState(SPRST_ACTIVE).ok();
        note("listening started");

        // Stop when clicked again, or after 20 seconds of nothing heard.
        let mut quiet = std::time::Instant::now();
        while !STOP.load(Ordering::Relaxed) && quiet.elapsed() < std::time::Duration::from_secs(20) {
            let _ = ctx.WaitForNotifyEvent(200);
            loop {
                let mut ev = SPEVENT::default();
                let mut got = 0u32;
                if ctx.GetEvents(1, &mut ev, &mut got).is_err() || got == 0 {
                    break;
                }
                let id = ev._bitfield & 0xffff;
                match id {
                    35 => note("heard a sound"),
                    37 => note("words starting"),
                    43 => note("heard speech but could not make out words"),
                    44 => note("noise / too quiet / too loud"),
                    _ => {},
                }
                // What lParam holds depends on the event: 2 = object, 3/4 = memory, else a plain value.
                let kind = (ev._bitfield >> 16) & 0xffff;
                if ev.lParam.0 == 0 {
                    continue;
                }
                if kind == 3 || kind == 4 {
                    CoTaskMemFree(Some(ev.lParam.0 as _));
                    continue;
                }
                if kind != 2 {
                    continue;
                }
                // SAPI hands us the result object; take ownership so it is released.
                let obj = windows::core::IUnknown::from_raw(ev.lParam.0 as *mut _);
                if id != SPEI_RECOGNITION.0 {
                    continue;
                }
                let Ok(result) = obj.cast::<ISpRecoResult>() else { continue };
                let mut text = PWSTR::null();
                if result.GetText(u32::MAX, u32::MAX, true, &mut text, None).is_ok() && !text.is_null() {
                    let words = text.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(text.0 as _));
                    if deliver(&words) {
                        quiet = std::time::Instant::now();
                    }
                }
            }
        }
        note("listening stopped");
        let _ = reco.SetRecoState(SPRST_INACTIVE);
    }
    Ok(())
}

/// Put what was heard where the cursor is. True if there were words.
fn deliver(words: &str) -> bool {
    note(&format!("heard: {words}"));
    let w = words.trim();
    if w.is_empty() {
        return false;
    }
    if SEARCH.load(Ordering::Relaxed) {
        // The new tab page collects these and searches.
        *FOR_PAGE.lock().unwrap() = Some(w.to_string());
        STOP.store(true, Ordering::Relaxed);
    } else {
        type_text(&format!("{w} "));
    }
    true
}

/// Better speech: Windows' modern speech service (Microsoft, the same as Edge's mic).
/// Needs "Online speech recognition" switched on in Windows privacy settings.
#[cfg(windows)]
fn run_online() -> Result<(), String> {
    use windows::Foundation::TypedEventHandler;
    use windows::Media::SpeechRecognition::*;
    use windows::core::{HSTRING, Interface};
    let plain = |e: windows::core::Error| {
        if e.code().0 as u32 == 0x8004_5509 {
            "Windows' online speech is switched off (Settings > Privacy > Speech).".to_string()
        } else {
            format!("Speech could not start ({e}).")
        }
    };
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let rec = SpeechRecognizer::new().map_err(plain)?;
    let topic = SpeechRecognitionTopicConstraint::Create(SpeechRecognitionScenario::Dictation, &HSTRING::from("dictation"))
        .map_err(plain)?;
    rec.Constraints()
        .and_then(|c| c.Append(&topic.cast::<ISpeechRecognitionConstraint>()?))
        .map_err(plain)?;
    let compiled = rec.CompileConstraintsAsync().and_then(|a| a.join()).map_err(plain)?;
    let status = compiled.Status().map_err(plain)?;
    if status != SpeechRecognitionResultStatus::Success {
        return Err(if status == SpeechRecognitionResultStatus::NetworkFailure {
            "No internet for better speech.".into()
        } else {
            "Windows' online speech is switched off (Settings > Privacy > Speech).".into()
        });
    }
    // One sentence at a time (continuous mode cancels itself in desktop apps).
    let _ = rec.StateChanged(&TypedEventHandler::new(|_, args: windows::core::Ref<SpeechRecognizerStateChangedEventArgs>| {
        if let Some(a) = args.as_ref() {
            note(&format!("state: {:?}", a.State()?.0));
        }
        Ok(())
    }));
    note("listening started (better speech)");
    let started = std::time::Instant::now();
    while !STOP.load(Ordering::Relaxed) && started.elapsed() < std::time::Duration::from_secs(30) {
        let op = rec.RecognizeAsync().map_err(plain)?;
        // Let a second click on the mic stop it.
        let op2 = op.clone();
        let watcher = std::thread::spawn(move || {
            while op2.Status().map(|s| s.0 == 0).unwrap_or(false) {
                if STOP.load(Ordering::Relaxed) {
                    let _ = op2.Cancel();
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
        let result = op.join();
        let _ = watcher.join();
        let Ok(r) = result else { break };
        let st = r.Status().map_err(plain)?;
        if st != SpeechRecognitionResultStatus::Success {
            note(&format!("result not ok: {:?}", st.0));
            if st == SpeechRecognitionResultStatus::NetworkFailure {
                return Err("No internet for better speech.".into());
            }
            break;
        }
        let words = r.Text().map(|t| t.to_string()).unwrap_or_default();
        if words.trim().is_empty() {
            note("heard nothing");
            continue;
        }
        deliver(&words);
        if SEARCH.load(Ordering::Relaxed) {
            break;
        }
    }
    note("listening stopped");
    Ok(())
}

// ---------------------------------------------------------------------------
// Whisper (whisper.cpp) inside Luzzu. The "speech brain" file is downloaded once.

const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin";
const MODEL_MIN_BYTES: u64 = 100_000_000;

fn model_path() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|d| d.join("Luzzu").join("speech").join("ggml-base.bin"))
}

/// Download the speech brain once (about 150 MB).
fn ensure_model() -> Result<std::path::PathBuf, String> {
    let path = model_path().ok_or("No folder for the speech file.")?;
    if std::fs::metadata(&path).map(|m| m.len() >= MODEL_MIN_BYTES).unwrap_or(false) {
        return Ok(path);
    }
    *STAGE.lock().unwrap() = "Getting the speech brain (150 MB, only once)…";
    note("downloading speech model");
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let part = path.with_extension("part");
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-s", "-L", "-f", "-o"]).arg(&part).arg(MODEL_URL);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let ok = cmd.status().map(|s| s.success()).unwrap_or(false);
    let size = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if !ok || size < MODEL_MIN_BYTES {
        let _ = std::fs::remove_file(&part);
        return Err("Could not download the speech file (check the internet).".into());
    }
    std::fs::rename(&part, &path).map_err(|e| format!("Could not save the speech file ({e})."))?;
    note("speech model ready");
    Ok(path)
}

static WHISPER: std::sync::OnceLock<whisper_rs::WhisperContext> = std::sync::OnceLock::new();

fn whisper() -> Result<&'static whisper_rs::WhisperContext, String> {
    if let Some(c) = WHISPER.get() {
        return Ok(c);
    }
    let path = ensure_model()?;
    let ctx = whisper_rs::WhisperContext::new_with_params(
        &path,
        whisper_rs::WhisperContextParameters::default(),
    )
    .map_err(|e| format!("The speech file could not be loaded ({e})."))?;
    Ok(WHISPER.get_or_init(|| ctx))
}

/// Language of this PC for Whisper ("en", "it", "mt"...), or auto.
fn pc_language() -> &'static str {
    #[cfg(windows)]
    {
        let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff;
        return match id {
            0x09 => "en", 0x10 => "it", 0x3a => "mt", 0x0c => "fr", 0x07 => "de", 0x0a => "es",
            0x16 => "pt", 0x13 => "nl", 0x15 => "pl", 0x08 => "el", 0x1f => "tr", 0x01 => "ar",
            _ => "auto",
        };
    }
    // Linux: LANG is like "mt_MT.UTF-8".
    #[cfg(not(windows))]
    {
        let set = |v: &str| std::env::var(v).ok().filter(|l| !l.is_empty() && !l.starts_with('C') && l != "POSIX");
        let lang = set("LC_ALL").or_else(|| set("LANG")).or_else(|| {
            // Started without a language: ask the system's own setting.
            let conf = std::fs::read_to_string("/etc/locale.conf").or_else(|_| std::fs::read_to_string("/etc/default/locale")).ok()?;
            conf.lines().find_map(|l| l.strip_prefix("LANG=")).map(|l| l.trim_matches('"').to_owned())
        }).unwrap_or_default();
        ["en", "it", "mt", "fr", "de", "es", "pt", "nl", "pl", "el", "tr", "ar"]
            .into_iter()
            .find(|l| lang.starts_with(l))
            .unwrap_or("auto")
    }
}

/// Where real sound begins (a sleeping microphone sends exact zeros).
fn first_sound(samples: &[f32]) -> Option<usize> {
    samples.iter().position(|x| x.abs() > 1e-6)
}

/// Record one thing said: starts when you talk, ends after a short pause.
/// Returns 16 kHz mono samples, or None if nothing was said.
fn record_once() -> Result<Option<Vec<f32>>, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let wanted = crate::desktop::luzzu::Settings::load().mic;
    let device = host
        .input_devices()
        .ok()
        .and_then(|mut it| it.find(|d| !wanted.is_empty() && d.description().map(|n| n.name() == wanted).unwrap_or(false)))
        .or_else(|| host.default_input_device())
        .ok_or("No microphone found.")?;
    let name = device.description().map(|d| d.name().to_string()).unwrap_or_default();
    let sup = device.default_input_config().map_err(|e| format!("The microphone could not be used ({e})."))?;
    let rate = sup.sample_rate() as usize;
    let ch = sup.channels().max(1) as usize;
    let fmt = sup.sample_format();
    let config: cpal::StreamConfig = sup.config();
    let buf = std::sync::Arc::new(Mutex::new(Vec::<f32>::new()));
    let err = |e| log::warn!("Luzzu mic stream: {e}");
    let stream = {
        let b = buf.clone();
        match fmt {
            cpal::SampleFormat::F32 => device.build_input_stream::<f32, _, _>(config, move |d: &[f32], _| {
                let mut v = b.lock().unwrap();
                v.extend(d.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32));
            }, err, None),
            cpal::SampleFormat::I16 => device.build_input_stream::<i16, _, _>(config, move |d: &[i16], _| {
                let mut v = b.lock().unwrap();
                v.extend(d.chunks(ch).map(|f| f.iter().map(|x| *x as f32 / 32768.0).sum::<f32>() / ch as f32));
            }, err, None),
            cpal::SampleFormat::I32 => device.build_input_stream::<i32, _, _>(config, move |d: &[i32], _| {
                let mut v = b.lock().unwrap();
                v.extend(d.chunks(ch).map(|f| f.iter().map(|x| *x as f32 / 2147483648.0).sum::<f32>() / ch as f32));
            }, err, None),
            other => return Err(format!("This microphone's sound format is not supported ({other:?}).")),
        }
        .map_err(|e| format!("The microphone could not be opened ({e})."))?
    };
    stream.play().map_err(|e| format!("The microphone could not start ({e})."))?;
    note(&format!("recording from: {name} ({rate} Hz)"));

    // Some microphones send pure silence for a second or two while they wake up. Speaking then
    // is lost, and it spoils the noise level below: only say "speak now" once sound arrives.
    let step = (rate / 10).max(1);
    *STAGE.lock().unwrap() = "Waking up the microphone…";
    let opened = std::time::Instant::now();
    let mut awake = None;
    while awake.is_none() && opened.elapsed().as_millis() < 4000 && !STOP.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(30));
        awake = first_sound(&buf.lock().unwrap());
    }
    let start = awake.unwrap_or_else(|| buf.lock().unwrap().len());
    let slept = start > step;
    note(&format!("mic awake after {} ms", opened.elapsed().as_millis()));
    *STAGE.lock().unwrap() = "🎤 Listening… speak now";

    // Simple voice detection on 100 ms pieces.
    let started = std::time::Instant::now();
    let (mut pos, mut floor, mut talking, mut silent, mut first_voice) = (start, 0.0f32, false, 0u32, None::<usize>);
    loop {
        std::thread::sleep(std::time::Duration::from_millis(50));
        if STOP.load(Ordering::Relaxed) {
            break;
        }
        let v = buf.lock().unwrap();
        while pos + step <= v.len() {
            let piece = &v[pos..pos + step];
            let rms = (piece.iter().map(|x| x * x).sum::<f32>() / step as f32).sqrt();
            pos += step;
            if pos <= start + step * 3 {
                floor = floor.max(rms);
                if slept {
                    // The first sound may already be the voice, not the room.
                    floor = floor.min(0.008);
                }
                continue;
            }
            let loud = rms > (floor * 2.5).max(0.006);
            if loud {
                if !talking {
                    talking = true;
                    first_voice = Some(pos.saturating_sub(step * 4).max(start));
                }
                silent = 0;
            } else if talking {
                silent += 1;
            } else {
                floor = floor * 0.95 + rms * 0.05;
            }
        }
        drop(v);
        let secs = started.elapsed().as_secs();
        if talking && silent >= 8 {
            break; // a 0.8 second pause after talking
        }
        if (!talking && secs >= 8) || secs >= 20 {
            break;
        }
    }
    drop(stream);
    if awake.is_none() && !STOP.load(Ordering::Relaxed) && first_sound(&buf.lock().unwrap()).is_none() {
        note("no sound at all from this mic");
        return Err("This microphone gives no sound. Choose another one in Settings, General.".into());
    }
    let Some(from) = first_voice else {
        note("heard nothing");
        return Ok(None);
    };
    let v = buf.lock().unwrap();
    let raw = &v[from.min(v.len())..];
    // Resample to 16 kHz.
    let out_len = raw.len() * 16000 / rate;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let x = i as f64 * rate as f64 / 16000.0;
        let j = x as usize;
        let f = (x - j as f64) as f32;
        let a = raw.get(j).copied().unwrap_or(0.0);
        let b = raw.get(j + 1).copied().unwrap_or(a);
        out.push(a + (b - a) * f);
    }
    // Whisper needs at least one second.
    if out.len() < 16000 {
        out.resize(16000, 0.0);
    }
    Ok(Some(out))
}

fn run_whisper() -> Result<(), String> {
    let ctx = whisper()?;
    let quiet_since = std::time::Instant::now();
    while !STOP.load(Ordering::Relaxed) {
        let Some(audio) = record_once()? else {
            if SEARCH.load(Ordering::Relaxed) || quiet_since.elapsed().as_secs() > 20 {
                break;
            }
            continue;
        };
        *STAGE.lock().unwrap() = "✍ Writing what you said…";
        let mut state = ctx.create_state().map_err(|e| format!("Speech could not start ({e})."))?;
        let mut params = whisper_rs::FullParams::new(whisper_rs::SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some(pc_language()));
        params.set_n_threads(std::thread::available_parallelism().map(|n| n.get().min(8) as i32).unwrap_or(4));
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_special(false);
        params.set_print_timestamps(false);
        params.set_no_context(true);
        params.set_single_segment(true);
        // Only look at as much sound as was said (Whisper's default is always 30 s): much faster.
        let secs = audio.len() as f32 / 16000.0;
        params.set_audio_ctx(((secs * 50.0) as i32 + 300).min(1500));
        let t = std::time::Instant::now();
        state.full(params, &audio).map_err(|e| format!("Speech could not be read ({e})."))?;
        let mut text = String::new();
        for seg in state.as_iter() {
            if let Ok(t) = seg.to_str_lossy() {
                text.push_str(&t);
            }
        }
        // Whisper writes things like "[BLANK_AUDIO]" or "(music)" for no speech.
        let text = text.trim().trim_matches(|c| c == '"').to_string();
        let junk = text.is_empty() || (text.starts_with('[') && text.ends_with(']')) || (text.starts_with('(') && text.ends_with(')'));
        note(&format!("whisper took {} ms", t.elapsed().as_millis()));
        if !junk {
            deliver(&text);
            if SEARCH.load(Ordering::Relaxed) {
                break;
            }
        } else {
            note(&format!("ignored: {text}"));
        }
        *STAGE.lock().unwrap() = "🎤 Listening… speak now";
    }
    note("listening stopped");
    Ok(())
}

/// Microphones Windows speech can use: (name, token).
#[cfg(windows)]
fn audio_tokens() -> Vec<(String, windows::Win32::Media::Speech::ISpObjectToken)> {
    use windows::Win32::Media::Speech::*;
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
    let mut out = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(cat) = CoCreateInstance::<_, ISpObjectTokenCategory>(&SpObjectTokenCategory, None, CLSCTX_ALL) else { return out };
        if cat.SetId(SPCAT_AUDIOIN, false).is_err() {
            return out;
        }
        let Ok(list) = cat.EnumTokens(windows::core::PCWSTR::null(), windows::core::PCWSTR::null()) else { return out };
        let mut n = 0u32;
        let _ = list.GetCount(&mut n);
        for i in 0..n {
            let Ok(token) = list.Item(i) else { continue };
            if let Ok(p) = token.GetStringValue(windows::core::PCWSTR::null()) {
                let name = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                if !name.is_empty() {
                    out.push((name, token));
                }
            }
        }
    }
    out
}

/// Names of the microphones, for Settings.
pub fn mic_names() -> Vec<String> {
    {
        use cpal::traits::{DeviceTrait, HostTrait};
        let mut names: Vec<String> = cpal::default_host()
            .input_devices()
            .map(|it| it.filter_map(|d| d.description().ok().map(|n| n.name().to_string())).collect())
            .unwrap_or_default();
        // Linux also lists the speakers' own sound; that is not a microphone.
        names.retain(|n| !n.starts_with("Monitor of "));
        names.sort();
        names.dedup();
        names
    }
}

/// Type text into whatever has the keyboard focus (works in pages and Luzzu boxes).
#[cfg(windows)]
fn type_text(text: &str) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput,
    };
    let mut keys = Vec::new();
    for unit in text.encode_utf16() {
        for up in [false, true] {
            keys.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wScan: unit,
                        dwFlags: if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE },
                        ..Default::default()
                    },
                },
            });
        }
    }
    unsafe { SendInput(&keys, std::mem::size_of::<INPUT>() as i32) };
}

/// Linux: words waiting to be typed; the window puts them where the cursor is.
#[cfg(not(windows))]
static TYPED: Mutex<String> = Mutex::new(String::new());

#[cfg(not(windows))]
fn type_text(text: &str) {
    TYPED.lock().unwrap().push_str(text);
}

/// Words said since the last call (Linux; Windows types them itself).
#[cfg(not(windows))]
pub fn take_typed() -> Option<String> {
    let mut t = TYPED.lock().unwrap();
    (!t.is_empty()).then(|| std::mem::take(&mut *t))
}

#[cfg(windows)]
fn press_enter() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_RETURN,
    };
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VK_RETURN, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() },
        },
    };
    unsafe { SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32) };
}

/// Small mic diary, mic.log in Luzzu's settings folder (no recordings, just what happened).
fn note(what: &str) {
    use std::io::Write;
    let Some(dir) = dirs::config_dir() else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("Luzzu").join("mic.log")) {
        let _ = writeln!(f, "{} {what}", chrono::Local::now().format("%H:%M:%S"));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_where_the_mic_wakes_up() {
        assert_eq!(super::first_sound(&[0.0; 50]), None);
        assert_eq!(super::first_sound(&[0.0, 0.0, 0.01, 0.0]), Some(2));
        assert_eq!(super::first_sound(&[-0.02]), Some(0));
    }
}
