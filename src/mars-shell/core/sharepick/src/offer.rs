use std::env;
use std::ffi::OsStr;

use serde_json::{Value, json};

#[cfg(test)]
mod tests;

const WINDOWS: &str = "XDPH_WINDOW_SHARING_LIST";
const SCREENS: &str = "XDPH_OUTPUT_SHARING_LIST";
const CLASS_MARK: &str = "[HC>]";
const TITLE_MARK: &str = "[HT>]";
const ADDRESS_MARK: &str = "[HE>]";
const WINDOW_END: &str = "[HA>]";
const SCREEN_END: char = ';';
const FIELD: char = ':';

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Window {
    pub handle: u32,
    pub class: String,
    pub address: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Offer {
    pub windows: Vec<Window>,
    pub screens: Vec<String>,
}

impl Offer {
    #[must_use]
    pub(crate) fn from_environment() -> Offer {
        let listed = |name: &str| env::var_os(name).unwrap_or_default();
        Offer::of(&listed(WINDOWS), &listed(SCREENS))
    }

    #[must_use]
    fn of(window_list: &OsStr, screen_list: &OsStr) -> Offer {
        Offer {
            windows: windows(&window_list.to_string_lossy()),
            screens: screens(&screen_list.to_string_lossy()),
        }
    }

    #[must_use]
    pub(crate) fn to_args(&self) -> Value {
        let windows = self.windows.iter().map(|window| {
            json!({
                "handle": window.handle,
                "address": format!("0x{:x}", window.address),
                "class": window.class,
            })
        });
        json!({
            "windows": windows.collect::<Vec<Value>>(),
            "screens": self.screens,
        })
    }
}

#[must_use]
pub(crate) fn windows(list: &str) -> Vec<Window> {
    list.split(WINDOW_END).filter_map(window).collect()
}

fn window(entry: &str) -> Option<Window> {
    let (handle, rest) = entry.split_once(CLASS_MARK)?;
    let (class, rest) = rest.split_once(TITLE_MARK)?;
    let (_title, address) = rest.split_once(ADDRESS_MARK)?;
    Some(Window {
        handle: handle.parse().ok()?,
        class: class.to_string(),
        address: address.parse().ok()?,
    })
}

#[must_use]
pub(crate) fn screens(mut list: &str) -> Vec<String> {
    let mut names = Vec::new();
    while let Some((name, rest)) = next_screen(list) {
        names.push(name);
        list = rest;
    }
    names
}

fn next_screen(list: &str) -> Option<(String, &str)> {
    let (length, rest) = list.split_once(FIELD)?;
    let length: usize = length.parse().ok()?;
    let name = rest.get(..length)?;
    let geometry = rest.get(length..)?.strip_prefix(FIELD)?;
    let (_, rest) = geometry.split_once(SCREEN_END)?;
    (!name.is_empty()).then(|| (name.to_string(), rest))
}
