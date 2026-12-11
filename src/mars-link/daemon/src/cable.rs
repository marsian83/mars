use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::pin::pin;
use std::time::Duration;
use std::time::Instant;

use futures_lite::StreamExt;
use mars_link_core::NodeHandle;
use mars_link_proto::PublicKey;
use nusb::DeviceId;
use nusb::DeviceInfo;
use nusb::hotplug::HotplugEvent;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time;

use crate::accessory;
use crate::accessory::Opened;
use crate::devices::Devices;
use crate::state_files::read_json;
use crate::state_files::write_private_json;
use crate::universal::Universal;

const CABLES_FILE: &str = "cables.json";
const PLUGGED_WINDOW: Duration = Duration::from_secs(15);
const SWITCH_TRIES: u32 = 3;
const SWITCH_RETRY: Duration = Duration::from_secs(1);
const LINKS_WITHIN: Duration = Duration::from_secs(20);
const PLUGGED_AGO: &str = "ago";
const PLUGGED_EARLIER: &str = "earlier";
const LINKED_QUEUE: usize = 4;
const REOPEN_PAUSE: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Plug {
    Now,
    Ago(Duration),
    Earlier,
}

impl Plug {
    pub(crate) fn told(body: &Value) -> Self {
        if body.get(PLUGGED_EARLIER).and_then(Value::as_bool) == Some(true) {
            return Self::Earlier;
        }
        body.get(PLUGGED_AGO)
            .and_then(Value::as_u64)
            .map_or(Self::Now, |ago| Self::Ago(Duration::from_millis(ago)))
    }

    fn matching(self, plugged_for: &[Duration]) -> Option<usize> {
        let ago = match self {
            Self::Now => Duration::ZERO,
            Self::Ago(ago) => ago,
            Self::Earlier => return (plugged_for.len() == 1).then_some(0),
        };
        plugged_for
            .iter()
            .enumerate()
            .map(|(index, plugged)| (index, plugged.abs_diff(ago)))
            .filter(|(_, apart)| *apart < PLUGGED_WINDOW)
            .min_by_key(|(_, apart)| *apart)
            .map(|(index, _)| index)
    }

    fn may_come_soon(self) -> bool {
        match self {
            Self::Now => true,
            Self::Ago(ago) => ago < PLUGGED_WINDOW,
            Self::Earlier => false,
        }
    }
}

struct Waiting {
    info: DeviceInfo,
    plugged_at: Instant,
    plugged_before: Duration,
}

impl Waiting {
    fn new(info: DeviceInfo) -> Self {
        Self {
            plugged_before: connected_for(&info),
            plugged_at: Instant::now(),
            info,
        }
    }

    fn plugged_for(&self) -> Duration {
        self.plugged_before + self.plugged_at.elapsed()
    }
}

struct Cables {
    node: NodeHandle,
    path: PathBuf,
    known: HashMap<String, PublicKey>,
    waiting: Vec<Waiting>,
    expecting_until: Option<Instant>,
    switched: Option<String>,
    linked: mpsc::Sender<(String, PublicKey)>,
    universal: Option<Universal>,
}

pub(crate) async fn watch(
    node: NodeHandle,
    state_dir: PathBuf,
    mut plugged: mpsc::Receiver<Plug>,
    universal: Option<Universal>,
    devices: Devices,
) {
    let (forgetting, mut forgotten) = mpsc::unbounded_channel();
    devices.on_forget(move |device| {
        if let Ok(peer) = device.parse::<PublicKey>() {
            forgetting.send(peer).ok();
        }
    });
    let mut hotplug = match nusb::watch_devices() {
        Ok(hotplug) => hotplug,
        Err(error) => {
            log::error!("can't watch USB devices: {error}");
            return;
        }
    };
    let (linked, mut on_linked) = mpsc::channel(LINKED_QUEUE);
    let mut cables = Cables::load(node, state_dir.join(CABLES_FILE), linked);
    cables.universal = universal;
    if let Ok(present) = nusb::list_devices().await {
        for info in present {
            cables.on_connected(info).await;
        }
    }
    loop {
        tokio::select! {
            event = hotplug.next() => match event {
                Some(HotplugEvent::Connected(info)) => cables.on_connected(info).await,
                Some(HotplugEvent::Disconnected(id)) => cables.on_disconnected(id),
                None => return,
            },
            Some(plug) = plugged.recv() => cables.on_plugged(plug),
            Some((serial, peer)) = on_linked.recv() => cables.remember(serial, peer),
            Some(peer) = forgotten.recv() => cables.forget(peer),
        }
    }
}

impl Cables {
    fn load(node: NodeHandle, path: PathBuf, linked: mpsc::Sender<(String, PublicKey)>) -> Self {
        let stored: HashMap<String, String> = read_json(&path)
            .inspect_err(|error| log::warn!("{}: {error}", path.display()))
            .ok()
            .flatten()
            .unwrap_or_default();
        let known = stored
            .into_iter()
            .filter_map(|(serial, key)| Some((serial, key.parse().ok()?)))
            .collect();
        Self {
            node,
            path,
            known,
            waiting: Vec::new(),
            expecting_until: None,
            switched: None,
            linked,
            universal: None,
        }
    }

    async fn on_connected(&mut self, info: DeviceInfo) {
        if accessory::is_accessory(&info) {
            let serial = self
                .switched
                .take()
                .or_else(|| info.serial_number().map(str::to_owned));
            tokio::spawn(link(
                self.node.clone(),
                info,
                serial,
                self.linked.clone(),
                self.universal.clone(),
            ));
            return;
        }
        if !accessory::may_be_android(&info) {
            return;
        }
        let expected = self
            .expecting_until
            .is_some_and(|until| Instant::now() < until);
        if expected || self.is_paired_cable(&info).await {
            self.expecting_until = None;
            self.switch(info);
        } else {
            self.waiting.push(Waiting::new(info));
        }
    }

    fn on_disconnected(&mut self, id: DeviceId) {
        self.waiting.retain(|waiting| waiting.info.id() != id);
    }

    fn on_plugged(&mut self, plug: Plug) {
        let plugged_for: Vec<Duration> = self.waiting.iter().map(Waiting::plugged_for).collect();
        if let Some(index) = plug.matching(&plugged_for) {
            let waiting = self.waiting.swap_remove(index);
            self.switch(waiting.info);
        } else if plug.may_come_soon() {
            self.expecting_until = Some(Instant::now() + PLUGGED_WINDOW);
        }
    }

    async fn is_paired_cable(&self, info: &DeviceInfo) -> bool {
        let Some(peer) = info
            .serial_number()
            .and_then(|serial| self.known.get(serial))
        else {
            return false;
        };
        self.node
            .device(&peer.to_string())
            .await
            .is_ok_and(|device| device.is_some())
    }

    fn switch(&mut self, info: DeviceInfo) {
        self.switched = info.serial_number().map(str::to_owned);
        let laptop = self.node.public_key();
        tokio::spawn(switch_until_taken(info, laptop));
    }

    fn remember(&mut self, serial: String, peer: PublicKey) {
        if self.known.get(&serial) == Some(&peer) {
            return;
        }
        self.known.insert(serial, peer);
        self.save();
    }

    fn forget(&mut self, peer: PublicKey) {
        let before = self.known.len();
        self.known.retain(|_, known| *known != peer);
        if self.known.len() != before {
            self.save();
        }
    }

    fn save(&self) {
        let stored: HashMap<&str, String> = self
            .known
            .iter()
            .map(|(serial, peer)| (serial.as_str(), peer.to_string()))
            .collect();
        if let Err(error) = write_private_json(&self.path, &stored) {
            log::warn!("{}: {error}", self.path.display());
        }
    }
}

async fn switch_until_taken(info: DeviceInfo, laptop: PublicKey) {
    for attempt in 1..=SWITCH_TRIES {
        match accessory::switch(&info, laptop).await {
            Ok(()) => {
                log::info!(
                    "asked {:?} to switch to accessory mode",
                    info.product_string()
                );
                return;
            }
            Err(error) => log::info!(
                "{:?} did not switch (try {attempt}): {error}",
                info.product_string()
            ),
        }
        time::sleep(SWITCH_RETRY).await;
        if !still_plugged(&info).await {
            return;
        }
    }
}

fn connected_for(info: &DeviceInfo) -> Duration {
    fs::read_to_string(info.sysfs_path().join("power/connected_duration"))
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .map_or(Duration::ZERO, Duration::from_millis)
}

async fn link(
    node: NodeHandle,
    info: DeviceInfo,
    serial: Option<String>,
    linked: mpsc::Sender<(String, PublicKey)>,
    universal: Option<Universal>,
) {
    loop {
        let Opened {
            carrier,
            released,
            device,
        } = match accessory::open(&info).await {
            Ok(opened) => opened,
            Err(error) => {
                log::warn!("can't open the USB accessory: {error}");
                return;
            }
        };
        let mut accepting = pin!(node.accept_cable(carrier));
        let accepted = if let Ok(accepted) = time::timeout(LINKS_WITHIN, &mut accepting).await {
            accepted
        } else {
            log::warn!(
                "the device on the cable has not answered; its app may be waiting for a yes to Android's prompt"
            );
            accepting.await
        };
        match accepted {
            Ok(Ok(peer)) => {
                log::info!("{peer} is on the cable");
                if let Some(serial) = &serial {
                    linked.send((serial.clone(), peer)).await.ok();
                }
                let key = peer.to_string();
                if let Some(universal) = &universal {
                    universal.cable_linked(&key, device.clone());
                }
                released.await.ok();
                if let Some(universal) = &universal {
                    universal.cable_unlinked(&key, &device).await;
                }
            }
            Ok(Err(error)) => log::info!("the device on the cable did not link: {error}"),
            Err(_) => return,
        }
        if !still_plugged(&info).await {
            return;
        }
        time::sleep(REOPEN_PAUSE).await;
    }
}

async fn still_plugged(info: &DeviceInfo) -> bool {
    nusb::list_devices()
        .await
        .is_ok_and(|mut present| present.any(|device| device.id() == info.id()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn seconds(seconds: &[u64]) -> Vec<Duration> {
        seconds.iter().copied().map(Duration::from_secs).collect()
    }

    #[test]
    fn a_plug_told_as_it_happens_takes_the_newest_device() {
        assert_eq!(Plug::Now.matching(&seconds(&[90, 2, 8])), Some(1));
        assert_eq!(Plug::Now.matching(&seconds(&[90])), None);
    }

    #[test]
    fn a_plug_told_late_takes_the_device_plugged_in_then() {
        let hour = Plug::Ago(Duration::from_hours(1));
        assert_eq!(hour.matching(&seconds(&[20, 3598])), Some(1));
        assert_eq!(hour.matching(&seconds(&[20, 3000])), None);
        assert!(!hour.may_come_soon());
    }

    #[test]
    fn a_plug_at_an_unknown_time_takes_only_a_lone_device() {
        assert_eq!(Plug::Earlier.matching(&seconds(&[500])), Some(0));
        assert_eq!(Plug::Earlier.matching(&seconds(&[500, 20])), None);
        assert_eq!(Plug::Earlier.matching(&[]), None);
    }

    #[test]
    fn an_older_app_tells_a_plug_with_nothing_more() {
        assert_eq!(Plug::told(&json!({})), Plug::Now);
        assert_eq!(
            Plug::told(&json!({"ago": 1500})),
            Plug::Ago(Duration::from_millis(1500))
        );
        assert_eq!(Plug::told(&json!({"earlier": true})), Plug::Earlier);
    }
}
