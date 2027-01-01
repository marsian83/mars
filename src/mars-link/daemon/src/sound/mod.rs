mod device;
mod microphone;
mod speakers;
mod together;

use std::collections::HashMap;
use std::env;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use mars_link_audio::clock::monotonic_ns;
use mars_link_audio::node;
use mars_link_audio::node::NodeKind;
use mars_link_audio::node::NodeLink;
use mars_link_audio::node::NodeSpec;
use mars_link_audio::packets;
use mars_link_audio::record;
use mars_link_audio::record::AudioRecord;
use mars_link_audio::together::Together;
use mars_link_audio::wire::Heard;
use mars_link_audio::wire::Told;
use mars_link_core::Lane;
use mars_link_core::LaneBusy;
use mars_link_core::NodeHandle;
use mars_link_core::lock;
use mars_link_proto::PublicKey;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use zbus::Connection;
use zbus::object_server::SignalEmitter;

use self::device::DeviceSound;
use self::device::LiveLane;
use self::device::RunningNode;
pub(crate) use self::device::SoundRow;
use self::microphone::OneMicrophone;
use self::speakers::Speakers;
use self::together::Pick;
use self::together::TogetherOutput;
use crate::Radios;
use crate::bus::LinkService;
use crate::bus::OBJECT_PATH;
use crate::devices::Devices;
use crate::packet::Packet;

pub(crate) type TogetherRow = (Vec<String>, String);

const UNLINKED_GRACE: Duration = Duration::from_secs(10);
const PIPEWIRE_FOR_TESTS: &str = "MARS_LINK_PIPEWIRE";
const RUNTIME_DIR: &str = "XDG_RUNTIME_DIR";
const SOUND_OFF: &str = "sound is off in this mode";
const SPEAKER_WORD: &str = "Speaker";
const MICROPHONE_WORD: &str = "Microphone";

struct SoundPlace {
    program: PathBuf,
    pipewire_dir: Option<PathBuf>,
    runtime_dir: PathBuf,
}

impl SoundPlace {
    fn find(radios: Radios, state_dir: &Path) -> Option<Self> {
        let program = env::current_exe()
            .inspect_err(|error| log::error!("no sound: can't find this program: {error}"))
            .ok()?;
        let pipewire_dir = if radios.on() {
            None
        } else {
            Some(PathBuf::from(env::var_os(PIPEWIRE_FOR_TESTS)?))
        };
        let runtime_dir = pipewire_dir
            .clone()
            .or_else(|| env::var_os(RUNTIME_DIR).map(PathBuf::from))
            .unwrap_or_else(|| state_dir.to_path_buf());
        Some(Self {
            program,
            pipewire_dir,
            runtime_dir,
        })
    }
}

fn turn_on_packet(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Speaker => packets::SPEAKER,
        NodeKind::Microphone => packets::MICROPHONE,
    }
}

enum Event {
    CapabilitiesTold,
    DevicesChanged,
    DeviceState {
        device: PublicKey,
        body: Value,
    },
    Record {
        device: PublicKey,
        message: Vec<u8>,
    },
    Node {
        device: PublicKey,
        kind: NodeKind,
        generation: u64,
        heard: Option<Heard>,
    },
    Lane {
        device: PublicKey,
        lane: Option<Lane>,
    },
    SetTogether {
        pick: Pick,
        reply: oneshot::Sender<Result<(), String>>,
    },
    SetMicrophone {
        source: String,
        reply: oneshot::Sender<Result<(), String>>,
    },
    SetSpeaker {
        device: String,
        on: bool,
        reply: oneshot::Sender<Result<(), String>>,
    },
    Forget {
        device: PublicKey,
    },
    ShutDown {
        done: oneshot::Sender<()>,
    },
}

#[derive(Default)]
struct Shown {
    rows: Vec<SoundRow>,
    pick: Pick,
    microphone: String,
}

#[derive(Clone)]
pub(crate) struct Sound {
    events: mpsc::UnboundedSender<Event>,
    shown: Arc<Mutex<Shown>>,
}

impl Sound {
    pub(crate) fn start(
        node: NodeHandle,
        radios: Radios,
        state_dir: &Path,
        devices: &Devices,
    ) -> (Self, Pending) {
        let place = SoundPlace::find(radios, state_dir);
        let (events, heard) = mpsc::unbounded_channel();
        let runtime_dir = place.as_ref().map_or_else(
            || state_dir.to_path_buf(),
            |place| place.runtime_dir.clone(),
        );
        let pipewire_dir = place.as_ref().and_then(|place| place.pipewire_dir.clone());
        let microphone = OneMicrophone::new(state_dir, pipewire_dir.clone());
        let speakers = Speakers::new(state_dir, pipewire_dir.clone());
        let together = TogetherOutput::new(state_dir, &runtime_dir, pipewire_dir);
        let shown = Arc::new(Mutex::new(Shown {
            rows: Vec::new(),
            pick: together.pick.clone(),
            microphone: microphone.source.clone(),
        }));
        let sound = Self {
            events: events.clone(),
            shown: Arc::clone(&shown),
        };
        let actor = Actor {
            node,
            place,
            events,
            devices: HashMap::new(),
            registry: devices.clone(),
            together,
            microphone,
            speakers,
            shown,
            generations: 0,
            bus: None,
        };
        let forgetting = sound.clone();
        devices.on_forget(move |device| {
            if let Ok(key) = device.parse() {
                forgetting.forget(key);
            }
        });
        (sound, Pending { actor, heard })
    }

    fn tell(&self, event: Event) {
        self.events.send(event).ok();
    }

    fn shown(&self) -> std::sync::MutexGuard<'_, Shown> {
        lock(&self.shown)
    }

    pub(crate) fn rows(&self) -> Vec<SoundRow> {
        self.shown().rows.clone()
    }

    pub(crate) fn together(&self) -> TogetherRow {
        let shown = self.shown();
        (shown.pick.sinks.clone(), shown.pick.description.clone())
    }

    pub(crate) async fn set_together(
        &self,
        sinks: Vec<String>,
        description: String,
    ) -> Result<(), String> {
        let (reply, answer) = oneshot::channel();
        self.tell(Event::SetTogether {
            pick: Pick { sinks, description },
            reply,
        });
        answer
            .await
            .unwrap_or_else(|_| Err("mars-link is stopping".to_owned()))
    }

    pub(crate) fn microphone_source(&self) -> String {
        self.shown().microphone.clone()
    }

    pub(crate) async fn set_microphone_source(&self, source: String) -> Result<(), String> {
        let (reply, answer) = oneshot::channel();
        self.tell(Event::SetMicrophone { source, reply });
        answer
            .await
            .unwrap_or_else(|_| Err("mars-link is stopping".to_owned()))
    }

    pub(crate) async fn set_speaker(&self, device: String, on: bool) -> Result<(), String> {
        let (reply, answer) = oneshot::channel();
        self.tell(Event::SetSpeaker { device, on, reply });
        answer
            .await
            .unwrap_or_else(|_| Err("mars-link is stopping".to_owned()))
    }

    pub(crate) fn capabilities_told(&self) {
        self.tell(Event::CapabilitiesTold);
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
        if !record::is_audio(message) {
            return false;
        }
        self.tell(Event::Record {
            device: peer,
            message: message.to_vec(),
        });
        true
    }

    pub(crate) fn forget(&self, device: PublicKey) {
        self.tell(Event::Forget { device });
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
        tokio::spawn(self.actor.run(self.heard))
    }
}

enum Woke {
    Event(Option<Event>),
    Timer,
    TogetherEnded,
}

struct Actor {
    node: NodeHandle,
    place: Option<SoundPlace>,
    events: mpsc::UnboundedSender<Event>,
    devices: HashMap<PublicKey, DeviceSound>,
    registry: Devices,
    together: TogetherOutput,
    microphone: OneMicrophone,
    speakers: Speakers,
    shown: Arc<Mutex<Shown>>,
    generations: u64,
    bus: Option<Connection>,
}

impl Actor {
    async fn run(mut self, mut heard: mpsc::UnboundedReceiver<Event>) {
        if self.place.is_some()
            && let Err(error) = self.together.follow().await
        {
            log::warn!("no together output yet: {error}");
        }
        if self.place.is_some() {
            self.microphone.aim().await;
        }
        loop {
            let wake = self.next_wake();
            let woke = tokio::select! {
                event = heard.recv() => Woke::Event(event),
                () = sleep_until(wake) => Woke::Timer,
                () = together_ended(&mut self.together.running) => Woke::TogetherEnded,
            };
            let changed = match woke {
                Woke::Event(None) => return,
                Woke::Event(Some(Event::ShutDown { done })) => {
                    self.devices.clear();
                    self.together.running = None;
                    done.send(()).ok();
                    return;
                }
                Woke::Event(Some(event)) => self.handle(event).await,
                Woke::Timer => {
                    self.woke(Instant::now()).await;
                    true
                }
                Woke::TogetherEnded => {
                    log::warn!("the together output ended; it is made again shortly");
                    self.together.ended();
                    true
                }
            };
            if changed {
                self.publish().await;
            }
        }
    }

    fn next_wake(&self) -> Option<Instant> {
        self.devices
            .values()
            .flat_map(|device| {
                [
                    device.next_wake(),
                    device.unlinked_since.map(|since| since + UNLINKED_GRACE),
                ]
            })
            .chain([self.together.retry_at, self.microphone.next_wake()])
            .flatten()
            .min()
    }

    async fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::CapabilitiesTold | Event::DevicesChanged => {
                self.follow_devices().await;
                true
            }
            Event::DeviceState { device, body } => {
                self.device_told(device, &body);
                true
            }
            Event::Record { device, message } => {
                self.record(device, &message);
                false
            }
            Event::Node {
                device,
                kind,
                generation,
                heard,
            } => self.node_heard(device, kind, generation, heard).await,
            Event::Lane { device, lane } => {
                if let Some(sound) = self.devices.get_mut(&device) {
                    sound.lane = lane.map_or(LiveLane::Missing, LiveLane::Open);
                }
                false
            }
            Event::SetTogether { pick, reply } => {
                let answer = if self.place.is_some() {
                    self.together.set(pick).await
                } else {
                    Err(SOUND_OFF.to_owned())
                };
                if answer.is_ok() {
                    self.speakers.together_picked_elsewhere();
                }
                reply.send(answer).ok();
                true
            }
            Event::SetMicrophone { source, reply } => {
                let live = self.place.is_some();
                reply.send(self.microphone.choose(source, live).await).ok();
                true
            }
            Event::SetSpeaker { device, on, reply } => {
                reply.send(self.set_speaker(&device, on).await).ok();
                true
            }
            Event::Forget { device } => {
                self.forget_device(device).await;
                true
            }
            Event::ShutDown { .. } => false,
        }
    }

    fn device_told(&mut self, device: PublicKey, body: &Value) {
        let Some(sound) = self.devices.get_mut(&device) else {
            return;
        };
        sound.device_told(body);
        if sound.microphone_recording() {
            self.microphone.device_recording(&sound.key, Instant::now());
        }
    }

    fn supports(&self, device: &str, kind: NodeKind) -> bool {
        self.registry.supports(device, turn_on_packet(kind))
    }

    fn has_sound(&self, device: &str) -> bool {
        [NodeKind::Speaker, NodeKind::Microphone]
            .into_iter()
            .any(|kind| self.supports(device, kind))
    }

    async fn follow_devices(&mut self) {
        let Ok(views) = self.node.devices().await else {
            return;
        };
        let now = Instant::now();
        let mut present = Vec::new();
        for view in views {
            let Ok(key) = view.key.parse::<PublicKey>() else {
                continue;
            };
            if !self.has_sound(&view.key) {
                continue;
            }
            present.push(key);
            let sound = self.devices.entry(key).or_insert_with(|| {
                DeviceSound::new(view.key.clone(), view.name.clone(), view.via())
            });
            let via = view.via();
            sound.name = view.name;
            if via.is_some() {
                sound.unlinked_since = None;
                sound.moved(via);
            } else if sound.unlinked_since.is_none() {
                sound.unlinked_since = Some(now);
                sound.link_lost();
            }
        }
        self.devices.retain(|key, _| present.contains(key));
        for key in present {
            self.make_nodes(key, now);
        }
    }

    fn make_nodes(&mut self, key: PublicKey, now: Instant) {
        for kind in [NodeKind::Speaker, NodeKind::Microphone] {
            self.make_node(key, kind, now);
        }
    }

    fn make_node(&mut self, key: PublicKey, kind: NodeKind, now: Instant) {
        let (Some(place), Some(device)) = (&self.place, self.devices.get_mut(&key)) else {
            return;
        };
        if !device.node_due(kind, now) || !self.registry.supports(&device.key, turn_on_packet(kind))
        {
            return;
        }
        if kind == NodeKind::Speaker && !self.speakers.is_on(&device.key) {
            return;
        }
        let word = match kind {
            NodeKind::Speaker => SPEAKER_WORD,
            NodeKind::Microphone => MICROPHONE_WORD,
        };
        let name = node::node_name(kind, &device.key);
        let description = format!("{} {word}", device.name);
        let spec = NodeSpec {
            kind,
            name: &name,
            description: &description,
            device: &device.key,
        };
        let (child, link) = match node::spawn(&place.program, &spec, place.pipewire_dir.as_deref())
        {
            Ok(spawned) => spawned,
            Err(error) => {
                log::warn!("no {name}: {error}");
                device.retry_later(kind, now);
                return;
            }
        };
        self.generations += 1;
        let link = Arc::new(link);
        link.tell(&device.first_told(kind));
        let reader = tokio::spawn(read_node(
            Arc::clone(&link),
            self.events.clone(),
            key,
            kind,
            self.generations,
        ));
        *device.node_slot(kind) = Some(RunningNode::new(child, link, self.generations, reader));
    }

    async fn node_heard(
        &mut self,
        key: PublicKey,
        kind: NodeKind,
        generation: u64,
        heard: Option<Heard>,
    ) -> bool {
        let now = Instant::now();
        let Some(device) = self.devices.get_mut(&key) else {
            return false;
        };
        let Some(running) = device
            .node_slot(kind)
            .as_mut()
            .filter(|node| node.generation == generation)
        else {
            return false;
        };
        match heard {
            None => {
                *device.node_slot(kind) = None;
                device.retry_later(kind, now);
                log::warn!(
                    "the {} node for {} ended; it is made again shortly",
                    kind.as_str(),
                    device.name
                );
                match kind {
                    NodeKind::Speaker => device.quiet(),
                    NodeKind::Microphone => self.release_microphone(key).await,
                }
            }
            Some(Heard::Ready) => {
                running.ready = true;
                match kind {
                    NodeKind::Speaker => {
                        let name = device.speaker_name();
                        let moves = std::mem::take(&mut device.speaker_moves);
                        self.together.rejoin(&name).await;
                        if moves {
                            self.speakers_moved().await;
                        }
                    }
                    NodeKind::Microphone => self.microphone.input_made(&device.key).await,
                }
            }
            Some(Heard::Sounding) => device.sounding(now),
            Some(Heard::Quiet) => device.quiet(),
            Some(Heard::Packet { heard_at_ns, opus }) => {
                for message in device.speaker_records(heard_at_ns, opus) {
                    send_live(device, &self.events, &self.node, key, message);
                }
                return false;
            }
            Some(Heard::Recording) => {
                if device.microphone_use.started() {
                    self.switch_microphone(key, true).await;
                }
            }
            Some(Heard::Idle) => {
                device.microphone_use.stopped(now);
            }
        }
        true
    }

    fn record(&mut self, key: PublicKey, message: &[u8]) {
        let Some(device) = self.devices.get_mut(&key) else {
            return;
        };
        match AudioRecord::read(message) {
            Some(AudioRecord::ClockPong {
                laptop_ns,
                device_ns,
            }) => device.answered(laptop_ns, device_ns),
            Some(AudioRecord::Microphone {
                stream,
                sequence,
                opus,
            }) => {
                if let Some(node) = &device.microphone {
                    node.link.tell(&Told::Packet {
                        stream,
                        sequence,
                        opus,
                    });
                }
            }
            _ => {}
        }
    }

    async fn woke(&mut self, now: Instant) {
        let mut released = Vec::new();
        let mut gone = Vec::new();
        for (key, device) in &mut self.devices {
            if device
                .unlinked_since
                .is_some_and(|since| since + UNLINKED_GRACE <= now)
            {
                gone.push(*key);
                continue;
            }
            if device.ping_due(now) {
                let ping = AudioRecord::ClockPing {
                    laptop_ns: monotonic_ns(),
                }
                .message();
                send_live(device, &self.events, &self.node, *key, ping);
            }
            if device.microphone_use.release_due(now) {
                released.push(*key);
            }
        }
        for key in gone {
            if let Some(device) = self.devices.remove(&key) {
                log::info!("{} is gone: its sound nodes are removed", device.name);
                self.speaker_gone(&device).await;
            }
        }
        for key in released {
            self.release_microphone(key).await;
        }
        let keys: Vec<PublicKey> = self.devices.keys().copied().collect();
        for key in keys {
            self.make_nodes(key, now);
        }
        self.microphone.woke(now).await;
        if self.together.retry_at.is_some_and(|at| at <= now)
            && let Err(error) = self.together.follow().await
        {
            log::warn!("the together output wasn't made again: {error}");
        }
    }

    async fn release_microphone(&mut self, key: PublicKey) {
        let Some(device) = self.devices.get_mut(&key) else {
            return;
        };
        if !device.microphone_use.released() {
            return;
        }
        self.switch_microphone(key, false).await;
    }

    async fn switch_microphone(&self, key: PublicKey, on: bool) {
        let packet = Packet::new(packets::MICROPHONE, json!({ "on": on }));
        if self.node.send(key, packet.to_bytes()).await.is_err() {
            log::debug!("the microphone switch was not sent: mars-link is stopping");
        }
    }

    async fn publish(&mut self) {
        let mut rows: Vec<SoundRow> = self
            .devices
            .values()
            .filter(|device| device.unlinked_since.is_none())
            .map(|device| device.row(self.speaker_wanted(&device.key)))
            .collect();
        rows.sort();
        let pick = self.together.pick.clone();
        let microphone = self.microphone.source.clone();
        {
            let mut shown = lock(&self.shown);
            if shown.rows == rows && shown.pick == pick && shown.microphone == microphone {
                return;
            }
            shown.rows = rows;
            shown.pick = pick;
            shown.microphone = microphone;
        }
        let Some(bus) = &self.bus else {
            return;
        };
        let emitter = SignalEmitter::new(bus, OBJECT_PATH).expect("the object path is valid");
        if let Err(error) = LinkService::sound_changed(&emitter).await {
            log::debug!("a D-Bus signal was not sent: {error}");
        }
    }
}

fn send_live(
    device: &mut DeviceSound,
    events: &mpsc::UnboundedSender<Event>,
    node: &NodeHandle,
    key: PublicKey,
    message: Vec<u8>,
) {
    let needs_a_lane = match &device.lane {
        LiveLane::Open(lane) => lane.try_send(message) == Err(LaneBusy::Closed),
        LiveLane::Missing => true,
        LiveLane::Asked => false,
    };
    if !needs_a_lane || device.unlinked_since.is_some() {
        return;
    }
    device.lane = LiveLane::Asked;
    let node = node.clone();
    let events = events.clone();
    tokio::spawn(async move {
        let lane = node.live_lane(key).await.ok().flatten();
        events.send(Event::Lane { device: key, lane }).ok();
    });
}

async fn read_node(
    link: Arc<NodeLink>,
    events: mpsc::UnboundedSender<Event>,
    device: PublicKey,
    kind: NodeKind,
    generation: u64,
) {
    loop {
        let heard = link
            .heard()
            .await
            .inspect_err(|error| log::debug!("an audio node's link failed: {error}"))
            .ok()
            .flatten();
        let ended = heard.is_none();
        let told = events.send(Event::Node {
            device,
            kind,
            generation,
            heard,
        });
        if told.is_err() || ended {
            return;
        }
    }
}

async fn sleep_until(wake: Option<Instant>) {
    match wake {
        Some(at) => tokio::time::sleep_until(at.into()).await,
        None => std::future::pending().await,
    }
}

async fn together_ended(running: &mut Option<Together>) {
    match running {
        Some(together) => {
            together.ended().await.ok();
        }
        None => std::future::pending().await,
    }
}
