mod actions;
mod agent;
mod doorbell;
#[cfg(test)]
mod goldens;
mod host_addresses;
mod hotspot;
mod join_code;
mod link_watch;
mod panel;
mod portal;
mod publishing;
mod root_half;
mod settings;
mod signal;
pub(super) mod uplink;
pub(super) mod view;
mod watcher;

use std::env;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mars_core_proto::Kind;
use tokio::fs;

use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use crate::util::inotify::{self, Inotify};
use crate::util::xdg;
use panel::Panel;
use watcher::Watcher;

const HOTSPOT_INTERFACE: &str = "ap0";
const ANSWERED_WHEN_DONE: [&str; 5] = [
    "wifi.join",
    "wifi.private",
    "wifi.configure_ip",
    "wifi.configure_dns",
    "wifi.password",
];

pub(super) struct Wifi;

impl Module for Wifi {
    fn id(&self) -> &'static str {
        "wifi"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("wifi".into(), Kind::State),
            ("wifi.networks".into(), Kind::List),
            ("wifi.saved".into(), Kind::List),
            ("wifi.link".into(), Kind::State),
            ("wifi.bar".into(), Kind::State),
            ("wifi.hotspot".into(), Kind::State),
            ("hotspot".into(), Kind::State),
            (settings::FAMILY.into(), Kind::State),
        ]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        (!ANSWERED_WHEN_DONE.contains(&verb)).then_some(DEFAULT_COMMAND_TIMEOUT)
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Watcher::new(ctx).await?.run().await })
    }
}

fn hotspot_state_path() -> PathBuf {
    env::var_os("MARS_HOTSPOT_STATE")
        .filter(|v| !v.is_empty())
        .map_or_else(
            || PathBuf::from("/run/mars-hotspot/state.json"),
            PathBuf::from,
        )
}

fn hotspot_settings_path() -> PathBuf {
    xdg::config().join("mars/hotspot.json")
}

async fn hotspot_state(path: &Path) -> hotspot::HotspotState {
    match fs::read_to_string(path).await {
        Ok(text) => hotspot::HotspotState::read(&text),
        Err(_) => hotspot::HotspotState::off(),
    }
}

fn watch_hotspot_settings(inotify: &Inotify) {
    let Some(settings_dir) = hotspot_settings_path().parent().map(Path::to_path_buf) else {
        return;
    };
    if let Err(e) = inotify.add(&settings_dir, inotify::dir_changes()) {
        log::debug!("wifi: hotspot settings not watched: {e}");
    }
}
