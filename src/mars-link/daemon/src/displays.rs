use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use mars_link_core::DeviceView;
use mars_link_core::Lane;
use mars_link_core::LaneBusy;
use mars_link_core::NodeHandle;
use mars_link_core::lock;
use mars_link_display::hyprland::Hyprctl;
use mars_link_display::hyprland::Hyprland;
use mars_link_display::packets;
use mars_link_display::session::Kit;
use mars_link_display::session::Running;
use mars_link_display::session::Session;
use mars_link_display::session::State;
use mars_link_display::session::Streams;
use mars_link_display::session::Tell;
use mars_link_display::stream::Ended;
use mars_link_display::stream::FrameSink;
use mars_link_display::stream::Stream;
use mars_link_display::stream::StreamConfig;
use mars_link_display::stream::StreamError;
use mars_link_display::touch::Input;
use mars_link_proto::PublicKey;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use zbus::Connection;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::Type;

use crate::Radios;
use crate::bus::LinkService;
use crate::bus::OBJECT_PATH;
use crate::devices::Devices;
use crate::packet::Packet;
use crate::pointers::Pointers;

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub(crate) struct DisplayRow {
    pub(crate) device: String,
    pub(crate) able: bool,
    pub(crate) state: String,
    pub(crate) detail: String,
}

const TICK: Duration = Duration::from_secs(1);
const WORKSPACES: std::ops::RangeInclusive<u32> = 91..=99;
const RADIOS_OFF: &str = "displays are off in this mode";
const NOT_LINKED: &str = "isn't linked";
const NO_SCREEN: &str = "hasn't told its screen yet";
const TOO_OLD: &str = "has an app that can't be a display yet";
const NO_WORKSPACE: &str = "no workspace is free for another screen";

type SharedLane = Arc<Mutex<Option<Lane>>>;

enum Event {
    Set {
        device: String,
        on: bool,
        reply: oneshot::Sender<Result<(), String>>,
    },
    CapabilitiesTold,
    ScreenTold {
        device: String,
    },
    Placed,
    Packet {
        device: String,
        kind: String,
        body: Value,
    },
    DevicesChanged,
    StreamEnded {
        device: String,
        stream: u32,
        ended: Ended,
    },
    Reloaded,
    Forget {
        device: String,
    },
    ShutDown {
        done: oneshot::Sender<()>,
    },
}

#[derive(Clone)]
pub(crate) struct Displays {
    events: mpsc::UnboundedSender<Event>,
    rows: Arc<Mutex<Vec<DisplayRow>>>,
}

#[derive(Deserialize)]
struct Ack {
    stream: u32,
    frame: u32,
}

impl Displays {
    pub(crate) fn start(
        node: NodeHandle,
        pointers: Pointers,
        radios: Radios,
        devices: &Devices,
    ) -> (Self, Pending) {
        let enabled = radios.on();
        let (events, heard) = mpsc::unbounded_channel();
        let rows = Arc::new(Mutex::new(Vec::new()));
        let displays = Displays {
            events: events.clone(),
            rows: Arc::clone(&rows),
        };
        let pending = Pending {
            actor: Actor {
                node,
                pointers,
                enabled,
                hyprland: Hyprland::new(Hyprctl),
                streams: LaneStreams {
                    lanes: Arc::default(),
                    events,
                },
                sessions: HashMap::new(),
                devices: devices.clone(),
                rows,
                bus: None,
            },
            heard,
        };
        let forgetting = displays.clone();
        devices.on_forget(move |device| forgetting.forget(device));
        (displays, pending)
    }

    fn tell(&self, event: Event) {
        self.events.send(event).ok();
    }

    pub(crate) async fn set(&self, device: &str, on: bool) -> Result<(), String> {
        let (reply, answer) = oneshot::channel();
        self.tell(Event::Set {
            device: device.to_owned(),
            on,
            reply,
        });
        answer
            .await
            .unwrap_or_else(|_| Err("mars-link is stopping".to_owned()))
    }

    pub(crate) fn rows(&self) -> Vec<DisplayRow> {
        lock(&self.rows).clone()
    }

    pub(crate) fn capabilities_told(&self) {
        self.tell(Event::CapabilitiesTold);
    }

    pub(crate) fn screen_told(&self, peer: PublicKey) {
        self.tell(Event::ScreenTold {
            device: peer.to_string(),
        });
    }

    pub(crate) fn placed(&self) {
        self.tell(Event::Placed);
    }

    pub(crate) fn devices_changed(&self) {
        self.tell(Event::DevicesChanged);
    }

    pub(crate) fn forget(&self, device: &str) {
        self.tell(Event::Forget {
            device: device.to_owned(),
        });
    }

    pub(crate) fn on_packet(&self, peer: PublicKey, kind: &str, body: &Value) -> bool {
        if !packets::FROM_THE_DEVICE.contains(&kind) {
            return false;
        }
        self.tell(Event::Packet {
            device: peer.to_string(),
            kind: kind.to_owned(),
            body: body.clone(),
        });
        true
    }

    pub(crate) async fn shut_down(&self) {
        let (done, finished) = oneshot::channel();
        self.tell(Event::ShutDown { done });
        finished.await.ok();
    }
}

pub(crate) struct Pending {
    actor: Actor,
    heard: mpsc::UnboundedReceiver<Event>,
}

impl Pending {
    pub(crate) fn run(mut self, bus: Connection) -> tokio::task::JoinHandle<()> {
        self.actor.bus = Some(bus);
        let reloads = self.actor.streams.events.clone();
        if self.actor.enabled {
            tokio::spawn(mars_link_display::hyprland::watch_reloads(move || {
                reloads.send(Event::Reloaded).ok();
            }));
        }
        tokio::spawn(self.actor.run(self.heard))
    }
}

struct LaneSink {
    lane: SharedLane,
}

impl FrameSink for LaneSink {
    fn send(&self, message: Vec<u8>) -> bool {
        let mut lane = lock(&self.lane);
        let Some(current) = lane.as_ref() else {
            return false;
        };
        match current.try_send(message) {
            Ok(()) => true,
            Err(LaneBusy::Full) => false,
            Err(LaneBusy::Closed) => {
                *lane = None;
                false
            }
        }
    }
}

struct LaneStreams {
    lanes: Arc<Mutex<HashMap<String, SharedLane>>>,
    events: mpsc::UnboundedSender<Event>,
}

impl LaneStreams {
    fn lane(&self, device: &str) -> SharedLane {
        let mut lanes = lock(&self.lanes);
        Arc::clone(lanes.entry(device.to_owned()).or_default())
    }
}

impl Streams for LaneStreams {
    fn open(&self, device: &str, config: StreamConfig) -> Result<Box<dyn Running>, StreamError> {
        let events = self.events.clone();
        let stream = config.stream;
        let owner = device.to_owned();
        let sink = LaneSink {
            lane: self.lane(device),
        };
        let running = Stream::start(config, sink, move |ended| {
            events
                .send(Event::StreamEnded {
                    device: owner,
                    stream,
                    ended,
                })
                .ok();
        })?;
        Ok(Box::new(running))
    }
}

struct Actor {
    node: NodeHandle,
    pointers: Pointers,
    enabled: bool,
    hyprland: Hyprland<Hyprctl>,
    streams: LaneStreams,
    sessions: HashMap<String, Session>,
    devices: Devices,
    rows: Arc<Mutex<Vec<DisplayRow>>>,
    bus: Option<Connection>,
}

impl Actor {
    async fn run(mut self, mut heard: mpsc::UnboundedReceiver<Event>) {
        if self.enabled {
            self.hyprland.sweep().await;
        }
        let mut ticks = tokio::time::interval(TICK);
        loop {
            tokio::select! {
                event = heard.recv() => {
                    let Some(event) = event else { return };
                    if let Event::ShutDown { done } = event {
                        self.shut_down().await;
                        done.send(()).ok();
                        return;
                    }
                    let quiet = matches!(
                        &event,
                        Event::Packet { kind, .. } if kind == packets::ACK || kind == packets::INPUT
                    );
                    self.handle(event).await;
                    if quiet {
                        continue;
                    }
                }
                _ = ticks.tick() => self.tick().await,
            }
            self.publish().await;
        }
    }

    fn kit(&self) -> Kit<'_, Hyprland<Hyprctl>, LaneStreams> {
        Kit {
            screens: &self.hyprland,
            streams: &self.streams,
        }
    }

    async fn handle(&mut self, event: Event) {
        let now = Instant::now();
        match event {
            Event::Set { device, on, reply } => {
                let answer = self.set(&device, on, now).await;
                reply.send(answer).ok();
            }
            Event::CapabilitiesTold | Event::ShutDown { .. } => {}
            Event::ScreenTold { device } => self.screen_told(&device, now).await,
            Event::Placed => self.placed(now).await,
            Event::Packet { device, kind, body } => self.packet(&device, &kind, body, now).await,
            Event::DevicesChanged => self.devices_changed(now).await,
            Event::StreamEnded {
                device,
                stream,
                ended,
            } => {
                let Some(mut session) = self.sessions.remove(&device) else {
                    return;
                };
                let told = session.stream_ended(&self.kit(), stream, ended, now).await;
                self.sessions.insert(device.clone(), session);
                self.after(&device, told).await;
            }
            Event::Reloaded => {
                let mut sessions = std::mem::take(&mut self.sessions);
                for session in sessions.values_mut() {
                    session.hyprland_reloaded(&self.kit()).await;
                }
                self.sessions = sessions;
            }
            Event::Forget { device } => {
                if let Some(mut session) = self.sessions.remove(&device) {
                    session.stop(&self.kit(), now).await;
                }
            }
        }
    }

    async fn set(&mut self, device: &str, on: bool, now: Instant) -> Result<(), String> {
        if !self.enabled {
            return Err(RADIOS_OFF.to_owned());
        }
        if !on {
            if let Some(mut session) = self.sessions.remove(device) {
                let told = session.stop(&self.kit(), now).await;
                self.sessions.insert(device.to_owned(), session);
                self.after(device, told).await;
            }
            return Ok(());
        }
        let view = self
            .node
            .device(device)
            .await
            .map_err(|_| "mars-link is stopping".to_owned())?;
        let name = view.as_ref().map_or(device, |view| view.name.as_str());
        if !view.as_ref().is_some_and(DeviceView::is_linked) {
            return Err(format!("{name} {NOT_LINKED}"));
        }
        if !self.devices.supports(device, packets::START) {
            return Err(format!("{name} {TOO_OLD}"));
        }
        let (Some(display), place) = self.pointers.display_and_place(device) else {
            return Err(format!("{name} {NO_SCREEN}"));
        };
        let workspace = self.free_workspace(device).ok_or(NO_WORKSPACE)?;
        let mut session = self
            .sessions
            .remove(device)
            .unwrap_or_else(|| Session::new(device, display, place, now));
        session.set_devices(self.pointers.other_places(device));
        let started = session.start(&self.kit(), workspace, now).await;
        self.sessions.insert(device.to_owned(), session);
        let told = started.map_err(|refused| refused.0)?;
        self.after(device, told).await;
        Ok(())
    }

    fn free_workspace(&self, device: &str) -> Option<u32> {
        let taken: Vec<u32> = self
            .sessions
            .iter()
            .filter(|(owner, _)| owner.as_str() != device)
            .filter_map(|(_, session)| session.workspace())
            .collect();
        WORKSPACES
            .into_iter()
            .find(|workspace| !taken.contains(workspace))
    }

    async fn screen_told(&mut self, device: &str, now: Instant) {
        let (Some(display), _) = self.pointers.display_and_place(device) else {
            return;
        };
        let Some(mut session) = self.sessions.remove(device) else {
            return;
        };
        let told = session.display_changed(&self.kit(), display, now).await;
        self.sessions.insert(device.to_owned(), session);
        self.after(device, told).await;
    }

    async fn placed(&mut self, now: Instant) {
        let devices: Vec<String> = self.sessions.keys().cloned().collect();
        for device in devices {
            let (_, place) = self.pointers.display_and_place(&device);
            let devices = self.pointers.other_places(&device);
            let Some(mut session) = self.sessions.remove(&device) else {
                continue;
            };
            let told = session.placed(&self.kit(), place, devices, now).await;
            self.sessions.insert(device.clone(), session);
            self.after(&device, told).await;
        }
    }

    async fn packet(&mut self, device: &str, kind: &str, body: Value, now: Instant) {
        let off = self
            .sessions
            .get(device)
            .is_none_or(|session| session.state() == State::Off);
        if off {
            if kind == packets::READY {
                self.send(device, packets::STOP).await;
            }
            return;
        }
        let Some(mut session) = self.sessions.remove(device) else {
            return;
        };
        let told = match kind {
            packets::READY => session.ready(&self.kit(), now).await,
            packets::ACK => {
                if let Ok(ack) = serde_json::from_value::<Ack>(body) {
                    session.acked(ack.stream, ack.frame);
                }
                Vec::new()
            }
            packets::INPUT => {
                match serde_json::from_value::<Input>(body) {
                    Ok(input) => session.input(input),
                    Err(error) => log::debug!("an input packet that doesn't add up: {error}"),
                }
                Vec::new()
            }
            packets::ENDED => {
                session.ended_on_the_device(&self.kit(), now).await;
                Vec::new()
            }
            _ => Vec::new(),
        };
        self.sessions.insert(device.to_owned(), session);
        self.after(device, told).await;
    }

    async fn devices_changed(&mut self, now: Instant) {
        let Ok(views) = self.node.devices().await else {
            return;
        };
        let devices: Vec<String> = self.sessions.keys().cloned().collect();
        for device in devices {
            let linked = views
                .iter()
                .any(|view| view.key == device && view.is_linked());
            if linked {
                self.refresh_lane(&device).await;
            }
            let told = match self.sessions.get_mut(&device) {
                Some(session) if linked => session.linked(now),
                Some(session) => {
                    session.link_lost(now);
                    Vec::new()
                }
                None => continue,
            };
            self.after(&device, told).await;
        }
    }

    async fn tick(&mut self) {
        let now = Instant::now();
        let devices: Vec<String> = self.sessions.keys().cloned().collect();
        for device in devices {
            let Some(mut session) = self.sessions.remove(&device) else {
                continue;
            };
            let told = session.tick(&self.kit(), now).await;
            let streaming = session.state() == State::On;
            self.sessions.insert(device.clone(), session);
            self.after(&device, told).await;
            if streaming {
                self.refresh_lane(&device).await;
            }
        }
    }

    async fn refresh_lane(&self, device: &str) {
        let Ok(key) = device.parse::<PublicKey>() else {
            return;
        };
        let Ok(lane) = self.node.lane(key).await else {
            return;
        };
        let shared = self.streams.lane(device);
        let mut current = lock(&shared);
        let same = match (&*current, &lane) {
            (Some(old), Some(new)) => old.same_link(new) && !old.is_closed(),
            _ => false,
        };
        if !same {
            *current = lane;
        }
    }

    async fn after(&mut self, device: &str, told: Vec<Tell>) {
        for tell in told {
            if tell == Tell::Start {
                self.refresh_lane(device).await;
            }
            let kind = match tell {
                Tell::Start => packets::START,
                Tell::Stop => packets::STOP,
            };
            self.send(device, kind).await;
        }
        let output = self.sessions.get(device).and_then(Session::output_rect);
        if !self.pointers.set_output(device, output) {
            return;
        }
        let Some(bus) = &self.bus else {
            return;
        };
        let emitter = SignalEmitter::new(bus, OBJECT_PATH).expect("the object path is valid");
        if let Err(error) = LinkService::pointers_changed(&emitter).await {
            log::debug!("PointersChanged was not sent: {error}");
        }
    }

    async fn send(&self, device: &str, kind: &str) {
        let Ok(key) = device.parse::<PublicKey>() else {
            return;
        };
        let packet = Packet::new(kind, json!({}));
        if self.node.send(key, packet.to_bytes()).await.is_err() {
            log::debug!("{kind} was not sent: mars-link is stopping");
        }
    }

    async fn shut_down(&mut self) {
        let now = Instant::now();
        let devices: Vec<String> = self.sessions.keys().cloned().collect();
        for device in devices {
            let Some(mut session) = self.sessions.remove(&device) else {
                continue;
            };
            let told = session.stop(&self.kit(), now).await;
            self.after(&device, told).await;
        }
    }

    async fn publish(&mut self) {
        let Ok(views) = self.node.devices().await else {
            return;
        };
        let rows: Vec<DisplayRow> = views
            .into_iter()
            .filter(DeviceView::is_linked)
            .filter(|view| self.pointers.display_and_place(&view.key).0.is_some())
            .map(|view| {
                let able = self.devices.supports(&view.key, packets::START);
                let (state, detail) = self
                    .sessions
                    .get(&view.key)
                    .map_or((State::Off.word(), String::new()), |session| {
                        (session.state().word(), session.detail().to_owned())
                    });
                DisplayRow {
                    device: view.key,
                    able,
                    state: state.to_owned(),
                    detail,
                }
            })
            .collect();
        let changed = {
            let mut current = lock(&self.rows);
            let changed = *current != rows;
            *current = rows;
            changed
        };
        if !changed {
            return;
        }
        let Some(bus) = &self.bus else {
            return;
        };
        let emitter = SignalEmitter::new(bus, OBJECT_PATH).expect("the object path is valid");
        if let Err(error) = LinkService::displays_changed(&emitter).await {
            log::debug!("DisplaysChanged was not sent: {error}");
        }
    }
}
