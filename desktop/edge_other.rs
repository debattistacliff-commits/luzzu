/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Stand-in for the Edge engine on systems that don't have it (Linux).
//! `available()` is false, so no tab ever switches to it.

use std::convert::Infallible;

pub fn available() -> bool {
    false
}

/// Can never be made: `new` always fails.
pub struct EdgeView(Infallible);

impl EdgeView {
    pub fn new(_parent: isize, _url: &str) -> Result<Self, String> {
        Err("The Edge engine is only on Windows.".into())
    }
    pub fn ensure_loaded(&self) {
        match self.0 {}
    }
    pub fn navigate(&self, _url: &str) {
        match self.0 {}
    }
    pub fn place(&mut self, _left: i32, _top: i32, _right: i32, _bottom: i32, _visible: bool) {
        match self.0 {}
    }
    pub fn capture(&self) {
        match self.0 {}
    }
    pub fn take_picture(&self) -> Option<Vec<u8>> {
        match self.0 {}
    }
    pub fn run_value(&self, _js: &str) -> Option<serde_json::Value> {
        match self.0 {}
    }
    pub fn run_script(&self, _js: &str) -> Option<String> {
        match self.0 {}
    }
    pub fn url(&self) -> String {
        match self.0 {}
    }
    pub fn title(&self) -> String {
        match self.0 {}
    }
    pub fn can_go_back(&self) -> bool {
        match self.0 {}
    }
    pub fn can_go_forward(&self) -> bool {
        match self.0 {}
    }
    pub fn back(&self) {
        match self.0 {}
    }
    pub fn forward(&self) {
        match self.0 {}
    }
    pub fn reload(&self) {
        match self.0 {}
    }
}
