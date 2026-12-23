<p align="center">
  <img src="resources/luzzu-logo.png" width="140" alt="Luzzu logo">
</p>

<h1 align="center">Luzzu</h1>

<p align="center">A small, friendly web browser for Windows and Linux, made in Malta and built on <a href="https://servo.org">Servo</a>.</p>

<p align="center"><b>Download:</b> <a href="https://github.com/debattistacliff-commits/luzzu/releases/latest/download/Luzzu-windows.zip"><b>Windows</b></a> &nbsp;|&nbsp; <a href="https://github.com/debattistacliff-commits/luzzu/releases/latest/download/Luzzu-linux-x86_64.tar.gz"><b>Linux</b></a></p>

<p align="center">
  <img src="docs/images/newtab-valletta.png" width="780" alt="Luzzu new tab with the Valletta Lights theme">
</p>

Luzzu is named after the colourful Maltese fishing boat. It is a personal project: one person with
an idea, building a browser that is light, easy to use and nice to look at.

> **Status: early.** Luzzu works well for everyday browsing, but it is young. Some websites do not
> work in Servo yet. On Windows, Luzzu opens those with Microsoft Edge's engine; on Linux, it can
> hand them to another browser you have. The Linux version is new.

<p align="center">
  <img src="docs/images/demo.gif" width="640" alt="Short demo of Luzzu">
  <br>
  <a href="docs/luzzu-demo.mp4">Watch the 70-second demo (no sound)</a>
</p>

## Features

### Themes and new tab

Picture themes with moving lights in the top bar and on the new tab page: Valletta Lights,
Digital Wave, Mediterranean Night, Electric Harbour and more. Anyone can make their own theme
from a picture and share it as a file.

The new tab has a clock (12 or 24 hours), the weather, a greeting, and a ring of favourite sites
with their real logos. Turn the ring with the mouse wheel, or drag sites where you like.
Tabs can sit at the top, left, right or bottom.

| ![Themes in Settings](docs/images/themes-settings.png) | ![Digital Wave](docs/images/newtab-wave.png) | ![Mediterranean Night](docs/images/newtab-medi.png) |
|---|---|---|

<p align="center">
  <img src="docs/images/linux-omarchy.png" width="640" alt="Luzzu running on Omarchy Linux">
  <br>
  Luzzu on Linux (Omarchy, Wayland)
</p>

### Tools wheel

The eye button in the address bar opens a wheel of tools. Right-click any of them to pin it on screen.

- Read the page aloud, pause and stop
- Magnifying lens, bigger or smaller text, reading ruler
- Comfort light
- Screenshot, cut a part of the screen, record the screen
- Speak instead of typing (voice is turned into text on your PC with Whisper, never sent anywhere)

<p align="center"><img src="docs/images/tools-wheel.png" width="600" alt="Luzzu tools wheel"></p>

### Music and video

When a tab plays music or video, a music button appears in the top bar: see what is playing, skip,
pause, change the volume, or jump to that tab.

On Windows, sites Servo cannot play yet, like YouTube and Netflix, open with the Edge engine in the same tab bar.
The engine button lets you switch any tab, or open the page in another program you have
(Firefox, Chrome, VLC), each shown with its own logo.

| ![Music controls](docs/images/now-playing.png) | ![Open this page with](docs/images/open-with.png) |
|---|---|

### Easy on the eyes, easy to type

Comfort light makes colours warmer, adds a soft glow round the edges, changes the text size,
and can switch on by itself in the evening. An on-screen keyboard with emoji and colour themes
helps on touch screens or PCs without a keyboard.

| ![Comfort light](docs/images/comfort-light.png) | ![On-screen keyboard](docs/images/keyboard.png) |
|---|---|

### Safety

- Ads and trackers are blocked (built-in lists in Servo, uBlock Origin Lite in the Edge part).
- Known virus and scam sites are stopped with a warning. The lists (URLhaus, Phishing Army)
  are downloaded and checked on your PC.
- On Windows, bank, login and payment pages open with the Edge engine, for its extra security.
  On Linux, Luzzu suggests opening them with another browser.
- Downloads are checked with Windows Defender, or with ClamAV on Linux if it is installed.

<p align="center"><img src="docs/images/danger.png" width="520" alt="A dangerous site stopped"></p>

## Install

### Windows 10 and 11

1. Download the latest `Luzzu-windows.zip` from the [Releases](../../releases) page.
2. Unzip it.
3. Double-click **`install.bat`**. It copies Luzzu to your user Programs folder and makes
   shortcuts on the Desktop and in the Start menu. No administrator rights are needed.

To remove Luzzu, run `uninstall.bat` from `%LOCALAPPDATA%\Programs\Luzzu`.
The Edge part needs Microsoft's WebView2, which comes with Windows 10 and 11.

### Linux (64-bit Intel or AMD)

Download the latest `Luzzu-linux-x86_64.tar.gz` from the [Releases](../../releases) page, then:

```sh
tar -xzf Luzzu-linux-x86_64.tar.gz
cd Luzzu
./install.sh
```

Luzzu is installed for your user only and appears in the app menu. If GStreamer (for sound and video)
is missing, the installer shows the command that adds it and asks before running it.

It needs glibc 2.35 or newer (Ubuntu 22.04 and later) and a processor with AVX2 (most since 2013).
The installer was tested on clean Arch, Ubuntu 24.04 and Fedora systems, and on Omarchy.

To remove Luzzu, run `~/.local/share/luzzu/uninstall.sh`.

### Both

The first time you use the mic, Luzzu downloads Whisper's speech model (about 150 MB) once.

### What is different on Linux

- There is no Edge engine. YouTube, Netflix and some other sites do not work well yet: click the
  engine button to open them with another browser you have.
- Live TV and radio streams play inside Luzzu when VLC is installed. On Arch and Omarchy, VLC needs two
  add-ons for live TV: `sudo pacman -S vlc-plugin-ffmpeg vlc-plugin-dvb` (the installer offers this).
- Reading aloud needs `espeak-ng`. Saving an AI key needs `secret-tool` (libsecret).

## Build from source

You need [Rust](https://rustup.rs), [LLVM](https://github.com/llvm/llvm-project/releases) (for `libclang`)
and [GStreamer 1.28](https://gstreamer.freedesktop.org/download/) for MSVC 64-bit (runtime and development files). Then:

```bat
set GSTREAMER_DIR=C:\gstreamer\1.0\msvc_x86_64
build.bat
```

On Linux you need Rust, `clang`, `cmake`, `pkg-config` and the development files of GStreamer, ALSA, fontconfig,
udev, X11 and Wayland. Then:

```sh
cargo build --release
tools/make_release.sh
```

## How it is made

- **Servo 0.9** is the main web engine. Luzzu started from Servo's example browser, *servoshell*.
- **egui** draws the browser itself: tabs, bars, menus, settings and themes.
- **WebView2** (the Edge engine, Windows only) shows the sites Servo cannot show yet.
- **whisper.cpp** (through `whisper-rs`) turns speech into text on the PC.
- Most of the code was written with the help of an AI coding assistant (Claude), guided and tested step by step.

## Not working yet

- Some websites do not display correctly in Servo. Use the engine button to switch that tab to Edge, or to open it with another browser.
- Video calls are off in the Servo part for now.
- Emoji show in black and white in Servo.
- Automatic updates are prepared but switched off. Check the Releases page for new versions.

## What's next

More features are on the way, including an Android version and automatic updates.

**Ideas are welcome.** If you would like a feature, find a problem, or just want to say what you think,
please open an [issue](../../issues). Every suggestion is read.

## Privacy

Luzzu has no account and no analytics, and sends nothing about you to its maker.
Apart from the websites you visit, it connects to:

- **ipinfo.io** (rough location) and **Open-Meteo** (forecast) for the weather on the new tab
- each site's own address, to fetch its logo for tabs and favourites
- the public lists of dangerous sites (URLhaus, Phishing Army), once a day
- the Chrome Web Store, to install and update uBlock Origin Lite for the Edge part (Windows)
- Hugging Face, once, to download Whisper's speech model the first time you use the mic
- only if you turn them on: the AI helper's service (Anthropic or OpenAI, with your own key),
  and the family filter lists for the child lock

Your voice stays on your PC. Settings stay in `%APPDATA%\Luzzu`, or `~/.config/Luzzu` on Linux.

## Thanks

Luzzu stands on the work of others: [Servo](https://servo.org), [egui](https://github.com/emilk/egui),
[whisper.cpp](https://github.com/ggml-org/whisper.cpp), [uBlock Origin Lite](https://github.com/uBlockOrigin/uBOL-home),
[EasyList](https://easylist.to), [URLhaus](https://urlhaus.abuse.ch), [Phishing Army](https://phishing.army),
[GStreamer](https://gstreamer.freedesktop.org) and Microsoft WebView2.

## Licence

[Mozilla Public License 2.0](LICENSE), the same as Servo. The ad-block lists in `adblock/` come from
[EasyList](https://easylist.to) and keep their own licence.
