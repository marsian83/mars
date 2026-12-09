mod device;
mod monitor;

use std::collections::BTreeSet;
use std::collections::HashMap;
use std::collections::HashSet;
use std::env;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use mars_link_camera::feed;
use mars_link_camera::feed::FromMonitor;
use mars_link_camera::feed::ToMonitor;
use mars_link_camera::packets;
use mars_link_camera::record;
use mars_link_camera::record::CameraFrame;
use mars_link_core::DeviceView;
use mars_link_core::NodeHandle;
use mars_link_core::lock;
use mars_link_proto::PublicKey;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::sync::watch;
use zbus::Connection;
use zbus::object_server::SignalEmitter;

use self::device::CameraDevice;
pub(crate) use self::device::CameraRow;
use self::device::Feed;
use self::monitor::MonitorLink;
use crate::Radios;
use crate::bus::LinkService;
use crate::bus::OBJECT_PATH;
use crate::devices::Devices;
use crate::packet::Packet;
use crate::state_files;

const FEED_FOR_TESTS: &str = "MARS_LINK_CAMERA_FEED";
const CHOICES_FILE: &str = "camera.json";
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(30);
const HEALTHY_AFTER: Duration = Duration::from_secs(5);
const RECORDS_QUEUED: usize = 30;
const KNOWN_LENSES: [&str; 2] = ["back", "front"];
const OFF_IN_THIS_MODE: &str = "the camera is off in this mode";
const NOT_RUNNING: &str = "the camera service isn't running";
const STOPPING: &str = "mars-link is stopping";

enum Event {
    DevicesChanged,
    DeviceState {
        device: PublicKey,
        body: Value,
    },
    RecordsDropped,
    Monitor {
        generation: u64,
        heard: Option<FromMonitor>,
    },
    SetLens {
        key: String,
        lens: String,
        reply: oneshot::Sender<Result<(), String>>,
    },
    SetOffered {
        key: String,
        on: bool,
        reply: oneshot::Sender<()>,
    },
    Forget {
        device: PublicKey,
    },
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Choices {
    #[serde(default)]
    lenses: HashMap<String, String>,
    #[serde(default)]
    withheld: BTreeSet<String>,
}

#[derive(Clone)]
pub(crate) struct Cameras {
    events: mpsc::UnboundedSender<Event>,
    records: mpsc::Sender<(PublicKey, Vec<u8>)>,
    dropped: Arc<Mutex<HashSet<PublicKey>>>,
    shown: Arc<Mutex<Vec<CameraRow>>>,
}

impl Cameras {
    pub(crate) fn start(
        node: NodeHandle,
        radios: Radios,
        state_dir: &Path,
        devices: &Devices,
    ) -> (Self, Pending) {
        let (events, heard) = mpsc::unbounded_channel();
        let (records, recorded) = mpsc::channel(RECORDS_QUEUED);
        let dropped = Arc::new(Mutex::new(HashSet::new()));
        let shown = Arc::new(Mutex::new(Vec::new()));
        let choices_file = state_dir.join(CHOICES_FILE);
        let choices = state_files::read_json::<Choices>(&choices_file)
            .inspect_err(|error| log::warn!("the camera choices weren't read: {error}"))
            .ok()
            .flatten()
            .unwrap_or_default();
        let (saving, saved) = watch::channel(choices.clone());
        let cameras = Self {
            events: events.clone(),
            records,
            dropped: Arc::clone(&dropped),
            shown: Arc::clone(&shown),
        };
        let actor = Actor {
            node,
            feed: feed_path(radios),
            events,
            devices: HashMap::new(),
            names: HashMap::new(),
            wanted: HashSet::new(),
            choices,
            saving,
            dropped,
            monitor: None,
            generation: 0,
            opened_at: None,
            healthy: false,
            quiet: false,
            retry_at: None,
            backoff: FIRST_RETRY,
            shown,
            bus: None,
        };
        let forgetting = cameras.clone();
        devices.on_forget(move |device| {
            if let Ok(key) = device.parse() {
                forgetting.forget(key);
            }
        });
        let pending = Pending {
            actor,
            heard,
            recorded,
            saved,
            choices_file,
        };
        (cameras, pending)
    }

    fn tell(&self, event: Event) {
        self.events.send(event).ok();
    }

    pub(crate) fn rows(&self) -> Vec<CameraRow> {
        lock(&self.shown).clone()
    }

    pub(crate) async fn set_lens(&self, key: String, lens: String) -> Result<(), String> {
        let (reply, answer) = oneshot::channel();
        self.tell(Event::SetLens { key, lens, reply });
        answer.await.unwrap_or_else(|_| Err(STOPPING.to_owned()))
    }

    pub(crate) async fn set_offered(&self, key: String, on: bool) -> Result<(), String> {
        let (reply, answer) = oneshot::channel();
        self.tell(Event::SetOffered { key, on, reply });
        answer.await.map_err(|_| STOPPING.to_owned())
    }

    pub(crate) fn devices_changed(&self) {
        self.tell(Event::DevicesChanged);
    }

    pub(crate) fn on_packet(&self, peer: PublicKey, kind: &str, body: &Value) -> bool {
        if kind != packets::STATE {
            return false;
        }
        self.tell(Event::DeviceState {
            device: peer,
            body: body.clone(),
        });
        true
    }

    pub(crate) fn on_record(&self, peer: PublicKey, message: &[u8]) -> bool {
        if !record::is_camera(message) {
            return false;
        }
        let queued = self.records.try_send((peer, message.to_vec())).is_ok();
        if !queued && lock(&self.dropped).insert(peer) {
            self.tell(Event::RecordsDropped);
        }
        true
    }

    pub(crate) fn forget(&self, device: PublicKey) {
        self.tell(Event::Forget { device });
    }
}

fn feed_path(radios: Radios) -> Option<PathBuf> {
    if !radios.on() {
        return env::var_os(FEED_FOR_TESTS).map(PathBuf::from);
    }
    Some(PathBuf::from(feed::SOCKET))
}

pub(crate) struct Pending {
    actor: Actor,
    heard: mpsc::UnboundedReceiver<Event>,
    recorded: mpsc::Receiver<(PublicKey, Vec<u8>)>,
    saved: watch::Receiver<Choices>,
    choices_file: PathBuf,
}

impl Pending {
    pub(crate) fn run(mut self, bus: Connection) -> tokio::task::JoinHandle<()> {
        self.actor.bus = Some(bus);
        tokio::spawn(save_in_turn(self.choices_file, self.saved));
        tokio::spawn(self.actor.run(self.heard, self.recorded))
    }
}

async fn save_in_turn(path: PathBuf, mut choices: watch::Receiver<Choices>) {
    while choices.changed().await.is_ok() {
        let latest = choices.borrow_and_update().clone();
        let path = path.clone();
        let saved =
            tokio::task::spawn_blocking(move || state_files::write_private_json(&path, &latest))
                .await;
        if let Ok(Err(error)) = saved {
            log::warn!("the camera choices weren't saved: {error}");
        }
    }
}

struct Actor {
    node: NodeHandle,
    feed: Option<PathBuf>,
    events: mpsc::UnboundedSender<Event>,
    devices: HashMap<String, CameraDevice>,
    names: HashMap<String, String>,
    wanted: HashSet<String>,
    choices: Choices,
    saving: watch::Sender<Choices>,
    dropped: Arc<Mutex<HashSet<PublicKey>>>,
    monitor: Option<MonitorLink>,
    generation: u64,
    opened_at: Option<Instant>,
    healthy: bool,
    quiet: bool,
    retry_at: Option<Instant>,
    backoff: Duration,
    shown: Arc<Mutex<Vec<CameraRow>>>,
    bus: Option<Connection>,
}

impl Actor {
    async fn run(
        mut self,
        mut heard: mpsc::UnboundedReceiver<Event>,
        mut recorded: mpsc::Receiver<(PublicKey, Vec<u8>)>,
    ) {
        if self.feed.is_some() {
            self.connect().await;
        }
        self.follow().await;
        self.publish().await;
        loop {
            let retry_at = self.retry_at;
            let woke = tokio::select! {
                event = heard.recv() => Woke::from(event),
                Some((device, message)) = recorded.recv() => Woke::Record(device, message),
                () = sleep_until(retry_at) => Woke::Timer,
            };
            let changed = match woke {
                Woke::Closed => return,
                Woke::Event(event) => self.handle(event).await,
                Woke::Record(device, message) => self.record(&device.to_string(), &message).await,
                Woke::Timer => {
                    self.retry_at = None;
                    self.follow().await;
                    true
                }
            };
            if changed {
                self.publish().await;
            }
        }
    }

    async fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::DevicesChanged => {
                self.follow_devices().await;
                self.follow().await;
                true
            }
            Event::DeviceState { device, body } => {
                let key = device.to_string();
                if !self.devices.contains_key(&key) {
                    self.follow_devices().await;
                    let Some(name) = self.names.get(&key).cloned() else {
                        log::debug!("a camera state from a device that isn't linked was dropped");
                        return false;
                    };
                    self.devices
                        .insert(key.clone(), CameraDevice::new(device, name));
                }
                if let Some(camera) = self.devices.get_mut(&key) {
                    camera.told(&body);
                }
                self.follow().await;
                true
            }
            Event::RecordsDropped => {
                self.records_dropped().await;
                false
            }
            Event::Monitor { generation, heard } => {
                if generation != self.generation || self.monitor.is_none() {
                    return false;
                }
                self.heard(heard).await;
                true
            }
            Event::SetLens { key, lens, reply } => {
                let answer = self.set_lens(key, lens).await;
                self.publish().await;
                reply.send(answer).ok();
                false
            }
            Event::SetOffered { key, on, reply } => {
                self.set_offered(key, on).await;
                self.publish().await;
                reply.send(()).ok();
                false
            }
            Event::Forget { device } => {
                self.forget(&device.to_string());
                true
            }
        }
    }

    async fn set_offered(&mut self, key: String, on: bool) {
        let changed = if on {
            self.choices.withheld.remove(&key)
        } else {
            self.choices.withheld.insert(key)
        };
        if changed {
            self.save_choices();
            self.follow().await;
        }
    }

    async fn records_dropped(&mut self) {
        let dropped: Vec<PublicKey> = lock(&self.dropped).drain().collect();
        let now = Instant::now();
        let mut asked = Vec::new();
        for peer in dropped {
            if let Some(camera) = self.devices.get_mut(&peer.to_string())
                && camera.started.is_some()
            {
                camera.waits_for_keyframe = true;
                if camera.keyframe_due(now) {
                    asked.push(peer);
                }
            }
        }
        for peer in asked {
            self.send(peer, packets::KEYFRAME, json!({})).await;
        }
    }

    fn forget(&mut self, key: &str) {
        self.unlinked(key);
        let lens = self.choices.lenses.remove(key).is_some();
        let withheld = self.choices.withheld.remove(key);
        if lens || withheld {
            self.save_choices();
        }
    }

    async fn heard(&mut self, heard: Option<FromMonitor>) {
        match heard {
            None => {
                self.closed();
                self.follow().await;
            }
            Some(heard) => {
                self.healthy = true;
                self.heard_from_monitor(heard).await;
            }
        }
    }

    fn closed(&mut self) {
        let lasted = self
            .opened_at
            .is_some_and(|opened| opened.elapsed() >= HEALTHY_AFTER);
        if self.healthy || lasted {
            log::info!("the camera feed closed");
            self.backoff = FIRST_RETRY;
            self.quiet = false;
        } else {
            log::debug!("the camera feed closed as it opened");
        }
        self.monitor = None;
        self.opened_at = None;
        self.healthy = false;
        self.wanted.clear();
        for camera in self.devices.values_mut() {
            camera.offered = None;
        }
        self.retry_at = Some(Instant::now() + self.backoff);
        self.backoff = (self.backoff * 2).min(LAST_RETRY);
    }

    async fn heard_from_monitor(&mut self, heard: FromMonitor) {
        match heard {
            FromMonitor::Want { on, key } => {
                if on {
                    self.wanted.insert(key);
                } else {
                    self.wanted.remove(&key);
                }
                self.follow().await;
            }
            FromMonitor::Keyframe { key } => {
                if let Some(camera) = self.devices.get(&key)
                    && camera.started.is_some()
                {
                    let peer = camera.peer;
                    self.send(peer, packets::KEYFRAME, json!({})).await;
                }
            }
        }
    }

    async fn follow_devices(&mut self) {
        let Ok(views) = self.node.devices().await else {
            return;
        };
        self.names = views
            .into_iter()
            .filter(DeviceView::is_linked)
            .map(|view| (view.key, view.name))
            .collect();
        let gone: Vec<String> = self
            .devices
            .keys()
            .filter(|key| !self.names.contains_key(*key))
            .cloned()
            .collect();
        for key in gone {
            self.unlinked(&key);
        }
        for (key, camera) in &mut self.devices {
            if let Some(name) = self.names.get(key) {
                camera.name.clone_from(name);
            }
        }
    }

    fn unlinked(&mut self, key: &str) {
        self.wanted.remove(key);
        let Some(camera) = self.devices.remove(key) else {
            return;
        };
        if camera.offered.is_some()
            && let Some(monitor) = &self.monitor
        {
            let key = key.to_owned();
            monitor.tell(&ToMonitor::Gone { key });
        }
    }

    async fn follow(&mut self) {
        self.connect_if_wanted().await;
        let Some(monitor) = &self.monitor else {
            self.stop_all().await;
            return;
        };
        let mut packets = Vec::new();
        for (key, camera) in &mut self.devices {
            let offerable = camera.offerable() && !self.choices.withheld.contains(key);
            let offer = offerable.then(|| (camera.name.clone(), camera.lenses.clone()));
            if offer != camera.offered {
                let key = key.clone();
                match &offer {
                    Some((name, lenses)) => monitor.tell(&ToMonitor::Offer {
                        key,
                        name: name.clone(),
                        lenses: lenses.clone(),
                    }),
                    None => monitor.tell(&ToMonitor::Gone { key }),
                }
                camera.offered = offer;
            }
            if camera.offered.is_none() {
                self.wanted.remove(key);
            }
            let lens = (offerable && self.wanted.contains(key))
                .then(|| camera.lens_for(self.choices.lenses.get(key)));
            if lens != camera.started {
                packets.push((camera.peer, start_or_stop(lens.as_deref())));
                camera.start(lens);
            }
        }
        for (peer, (kind, body)) in packets {
            self.send(peer, kind, body).await;
        }
    }

    async fn stop_all(&mut self) {
        let mut stopped = Vec::new();
        for camera in self.devices.values_mut() {
            if camera.started.is_some() {
                camera.start(None);
                stopped.push(camera.peer);
            }
        }
        for peer in stopped {
            self.send(peer, packets::STOP, json!({})).await;
        }
    }

    async fn connect_if_wanted(&mut self) {
        if self.feed.is_none() || self.monitor.is_some() {
            return;
        }
        let wanted = self
            .devices
            .iter()
            .any(|(key, camera)| camera.offerable() && !self.choices.withheld.contains(key));
        if !wanted {
            self.retry_at = None;
            self.backoff = FIRST_RETRY;
            return;
        }
        if self.retry_at.is_none() {
            self.connect().await;
        }
    }

    async fn connect(&mut self) {
        let Some(path) = &self.feed else {
            return;
        };
        self.generation += 1;
        match MonitorLink::connect(path, self.generation, &self.events).await {
            Ok(monitor) => {
                if self.quiet {
                    log::debug!("the camera feed is open again");
                } else {
                    log::info!("the camera feed is open");
                }
                self.quiet = true;
                self.monitor = Some(monitor);
                self.opened_at = Some(Instant::now());
                self.healthy = false;
                self.retry_at = None;
            }
            Err(error) => {
                log::debug!("the camera feed didn't open: {error}");
                self.retry_at = Some(Instant::now() + self.backoff);
                self.backoff = (self.backoff * 2).min(LAST_RETRY);
            }
        }
    }

    async fn set_lens(&mut self, key: String, lens: String) -> Result<(), String> {
        if !lens.is_empty() && !KNOWN_LENSES.contains(&lens.as_str()) {
            return Err(format!("there is no {lens} camera"));
        }
        if let Some(camera) = self.devices.get(&key)
            && !lens.is_empty()
            && !camera.lenses.contains(&lens)
        {
            return Err(format!("{} has no {lens} camera", camera.name));
        }
        let chosen = (!lens.is_empty()).then_some(lens);
        let before = match &chosen {
            Some(lens) => self.choices.lenses.insert(key, lens.clone()),
            None => self.choices.lenses.remove(&key),
        };
        if before != chosen {
            self.save_choices();
        }
        self.follow().await;
        Ok(())
    }

    fn save_choices(&self) {
        self.saving.send_replace(self.choices.clone());
    }

    async fn record(&mut self, key: &str, message: &[u8]) -> bool {
        let Some((frame, access_unit)) = CameraFrame::read(message) else {
            return false;
        };
        let Some(camera) = self.devices.get_mut(key) else {
            return false;
        };
        if camera.started.is_none() {
            return false;
        }
        let peer = camera.peer;
        let arrived = camera.frame_arrived();
        let mut ask_keyframe = false;
        if let Some(monitor) = &self.monitor {
            let forwarded = if !feed::frame_fits(key, access_unit.len()) {
                log::debug!("a camera frame too large for the feed was dropped");
                false
            } else if frame.keyframe || !camera.waits_for_keyframe {
                monitor.frame(feed::frame_message(
                    key,
                    frame.keyframe,
                    frame.rotation,
                    frame.captured_us,
                    access_unit,
                ))
            } else {
                false
            };
            if forwarded && frame.keyframe {
                camera.keyframe_came();
            } else if !forwarded {
                camera.waits_for_keyframe = true;
                ask_keyframe = camera.keyframe_due(Instant::now());
            }
        }
        if arrived.ack {
            self.send(peer, packets::ACK, json!({ "frame": frame.frame }))
                .await;
        }
        if ask_keyframe {
            self.send(peer, packets::KEYFRAME, json!({})).await;
        }
        arrived.first
    }

    async fn send(&self, peer: PublicKey, kind: &str, body: Value) {
        let packet = Packet::new(kind, body);
        if self.node.send(peer, packet.to_bytes()).await.is_err() {
            log::debug!("{kind} was not sent: {STOPPING}");
        }
    }

    fn feed_state(&self) -> Feed {
        match (&self.feed, &self.monitor) {
            (None, _) => Feed::OffInThisMode,
            (Some(_), None) => Feed::NotRunning,
            (Some(_), Some(_)) => Feed::Running,
        }
    }

    async fn publish(&mut self) {
        let feed = self.feed_state();
        let mut rows: Vec<CameraRow> = self
            .devices
            .iter()
            .filter(|(_, camera)| camera.offerable())
            .map(|(key, camera)| {
                let lens = camera.lens_for(self.choices.lenses.get(key));
                let withheld = self.choices.withheld.contains(key);
                camera.row(key, feed, lens, withheld)
            })
            .collect();
        let withheld_only: Vec<CameraRow> = self
            .choices
            .withheld
            .iter()
            .filter(|key| !rows.iter().any(|row| row.key == **key))
            .map(|key| CameraRow::withheld(key))
            .collect();
        rows.extend(withheld_only);
        rows.sort();
        {
            let mut shown = lock(&self.shown);
            if *shown == rows {
                return;
            }
            *shown = rows;
        }
        let Some(bus) = &self.bus else {
            return;
        };
        let emitter = SignalEmitter::new(bus, OBJECT_PATH).expect("the object path is valid");
        if let Err(error) = LinkService::cameras_changed(&emitter).await {
            log::debug!("a D-Bus signal was not sent: {error}");
        }
    }
}

enum Woke {
    Event(Event),
    Record(PublicKey, Vec<u8>),
    Timer,
    Closed,
}

impl From<Option<Event>> for Woke {
    fn from(event: Option<Event>) -> Self {
        event.map_or(Woke::Closed, Woke::Event)
    }
}

fn start_or_stop(lens: Option<&str>) -> (&'static str, Value) {
    match lens {
        Some(lens) => (
            packets::START,
            json!({
                "lens": lens,
                "width": packets::WIDTH,
                "height": packets::HEIGHT,
                "fps": packets::FPS,
            }),
        ),
        None => (packets::STOP, json!({})),
    }
}

async fn sleep_until(wake: Option<Instant>) {
    match wake {
        Some(at) => tokio::time::sleep_until(at.into()).await,
        None => std::future::pending().await,
    }
}
