/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Stand-in for "VLC inside Luzzu" on systems that don't have it (Linux).
//! Streams open in VLC's own window there (see externals.rs).

use std::convert::Infallible;
use std::time::Duration;

pub fn available() -> bool {
    false
}

/// Can never be made: `new` always fails.
pub struct VlcView {
    pub page: String,
    pub stream: String,
    pub volume: i32,
    pub tries_left: u8,
    never: Infallible,
}

impl VlcView {
    pub fn new(_parent: isize, _stream: &str, _page: &str) -> Result<Self, String> {
        Err("VLC inside Luzzu is only on Windows.".into())
    }
    pub fn place(&mut self, _left: i32, _top: i32, _right: i32, _bottom: i32, _visible: bool) {
        match self.never {}
    }
    pub fn toggle_pause(&mut self) {
        match self.never {}
    }
    pub fn paused(&self) -> bool {
        match self.never {}
    }
    pub fn is_playing(&self) -> bool {
        match self.never {}
    }
    pub fn status(&self) -> &'static str {
        match self.never {}
    }
    pub fn failed(&self) -> bool {
        match self.never {}
    }
    pub fn time(&self) -> f64 {
        match self.never {}
    }
    pub fn opening(&self) -> bool {
        match self.never {}
    }
    pub fn age(&self) -> Duration {
        match self.never {}
    }
    pub fn set_volume(&mut self, _v: i32) {
        match self.never {}
    }
}
