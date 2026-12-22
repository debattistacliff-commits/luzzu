<p align="center">
  <img src="resources/luzzu-logo.png" width="140" alt="Luzzu logo">
</p>

<h1 align="center">Luzzu</h1>

<p align="center">A small, friendly web browser for Windows, made in Malta and built on <a href="https://servo.org">Servo</a>.</p>

<p align="center">
  <img src="docs/images/newtab-valletta.png" width="780" alt="Luzzu new tab with the Valletta Lights theme">
</p>

Luzzu is named after the colourful Maltese fishing boat. It is a personal project: one person with
an idea, building a browser that is light, easy to use and nice to look at.

> **Status: early.** Luzzu works well for everyday browsing, but it is young. Some websites do not
> work in Servo yet; for those, Luzzu can open the page with Microsoft Edge's engine instead (see below).

## See it working

<p align="center">
  <img src="docs/images/demo.gif" width="640" alt="Short demo of Luzzu">
</p>

A 70-second silent demo (search, the on-screen keyboard, site logos, choosing the engine,
Comfort light, moving the tabs to any side, and themes): [docs/luzzu-demo.mp4](docs/luzzu-demo.mp4)

## What it does

- **Two engines in one window.** Most pages run in Servo, which is light on memory. Sites Servo
  cannot handle yet (YouTube, Netflix) open with the Edge engine (WebView2), in the same tab bar.
  Bank, login and payment pages also open with Edge, for its extra security.
- **Picture themes with moving lights.** Valletta Lights, Digital Wave, Mediterranean Night,
  Electric Harbour and more. People can make their own theme from any picture and share it as a file.
- **A new tab page** with a clock (12 or 24 hours), the local weather, a greeting, and your
  favourite sites shown with their real logos.
- **Voice search.** Click the mic and speak. Speech is turned into text **on your PC** with Whisper;
  your voice is never sent anywhere.
- **Comfort light** to rest your eyes: warmer colours, a soft glow round the edges, bigger text,
  and it can switch on by itself in the evening.
- **Tabs on any side**: top, left, right or bottom.
- **An on-screen keyboard** with emoji and colour themes, for touch screens or PCs without a keyboard.
- **Blocks ads and trackers.** Built-in lists in Servo, and uBlock Origin Lite in the Edge part.
- **Warns about dangerous sites.** Lists of known virus and scam sites (URLhaus, Phishing Army)
  are downloaded and checked on your PC.
- **"Open this page with…"** any other browser or player you have installed (Firefox, Chrome, VLC),
  shown with their own logos.

## Pictures

| | |
|---|---|
| ![Digital Wave theme](docs/images/newtab-wave.png) | ![Mediterranean Night theme](docs/images/newtab-medi.png) |
| Digital Wave theme | Mediterranean Night theme |
| ![On-screen keyboard](docs/images/keyboard.png) | ![Open this page with](docs/images/open-with.png) |
| On-screen keyboard | Choose the engine, or another program |
| ![YouTube in the Edge engine](docs/images/youtube-edge.png) | ![Dangerous site stopped](docs/images/danger.png) |
| YouTube opens with the Edge engine | A known scam site, stopped |

## Install (Windows 10 and 11)

1. Download the latest `Luzzu-windows.zip` from the [Releases](../../releases) page.
2. Unzip it.
3. Double-click **`install.bat`**. It copies Luzzu to your user Programs folder and makes
   shortcuts on the Desktop and in the Start menu. No administrator rights are needed.

To remove Luzzu, run `uninstall.bat` from `%LOCALAPPDATA%\Programs\Luzzu`.

The Edge part needs Microsoft's WebView2, which comes with Windows 10 and 11.
The first time you use the mic, Luzzu downloads Whisper's speech model (about 150 MB) once.

## Build from source

You need:

- [Rust](https://rustup.rs) (stable)
- [LLVM](https://github.com/llvm/llvm-project/releases) (for `libclang`)
- [GStreamer 1.28](https://gstreamer.freedesktop.org/download/) for MSVC 64-bit, runtime **and** development files

Then:

```bat
set GSTREAMER_DIR=C:\gstreamer\1.0\msvc_x86_64
build.bat
```

The program is built at `target\release\servoshell.exe`.

## How it is made

- **Servo 0.9** (from crates.io) is the main web engine. Luzzu started from Servo's own
  example browser, *servoshell*, and grew from there.
- **egui** draws the whole browser interface: tabs, bars, menus, settings and themes.
- **WebView2** (the Edge engine) is used for sites Servo cannot show yet, and for bank and login pages.
- **whisper.cpp** (through `whisper-rs`) does speech-to-text on the PC, and **cpal** records the mic.
- The new tab page is plain HTML, CSS and JavaScript in `resources/resource_protocol/`.
- Most of the code was written with the help of an AI coding assistant (Claude), guided and tested step by step.

## What does not work yet

- Some websites do not display correctly in Servo. Use the engine button to switch that tab to Edge.
- Video calls (WebRTC) are off in the Servo part until the needed GStreamer plugin is bundled.
- Emoji show in black and white in Servo.
- Automatic updates are prepared but switched off for now. Check the Releases page for new versions.
- Windows only for now. Linux and Android may come later.

## What's next

Luzzu is still growing. More features are planned, such as music and video controls from the top bar,
Linux and Android versions, and an installer with automatic updates.

**Ideas are welcome.** If you would like a feature, find a problem, or just want to say what you think,
please open an [issue](../../issues). Every suggestion is read.

## Privacy

Luzzu has no account and no analytics, and sends nothing about you to its maker. The weather
asks ipinfo.io for your rough location and Open-Meteo for the forecast. The blocklists are
downloaded from their public sources. Settings stay on your PC in `%APPDATA%\Luzzu`.

## Licence

Luzzu is released under the [Mozilla Public License 2.0](LICENSE), the same as Servo.
The ad-block lists in `adblock/` come from [EasyList](https://easylist.to) and keep their own licence.
