/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Contains files specific to the servoshell app for Desktop systems.

mod accelerated_gl_media;
pub(crate) mod app;
pub(crate) mod cli;
pub(crate) mod dialog;
pub(crate) mod event_loop;
#[cfg(feature = "gamepad")]
pub(crate) mod gamepad;
pub mod geometry;
mod gui;
pub(crate) mod luzzu;
pub(crate) mod luzzu_ui;
pub(crate) mod vision;
pub(crate) mod addons;
mod ai;
pub(crate) mod family;
pub(crate) mod downloads;
pub(crate) mod listen;
pub(crate) mod safety;
pub(crate) mod siteicons;
pub(crate) mod proglogos;
pub(crate) mod update;
pub(crate) mod themes;
pub(crate) mod externals;
pub(crate) mod nowplaying;
pub(crate) mod permissions;
#[cfg(windows)]
pub(crate) mod edge;
#[cfg(not(windows))]
#[path = "edge_other.rs"]
pub(crate) mod edge;
#[cfg(windows)]
pub(crate) mod vlc;
#[cfg(not(windows))]
#[path = "vlc_linux.rs"]
pub(crate) mod vlc;
pub(crate) mod headed_window;
mod headless_window;
mod keyutils;
mod protocols;
mod tracing;
mod webview_widget;
#[cfg(feature = "webxr")]
mod webxr;
