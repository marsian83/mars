use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use mars_link_audio::clock::ClockSync;
use mars_link_audio::clock::monotonic_ns;
use mars_link_audio::microphone;
use mars_link_audio::node::NodeKind;
use mars_link_audio::node::NodeLink;
use mars_link_audio::node::node_name;
use mars_link_audio::speaker;
use mars_link_audio::speaker::SpeakerFeed;
use mars_link_audio::speaker::Timing;
use mars_link_audio::speaker::Transport;
use mars_link_audio::wire::Told;
use mars_link_core::Lane;
use mars_link_core::Via;
use serde_json::Value;
use tokio::process::Child;
use tokio::task::JoinHandle;

pub(crate) type SoundRow = (String, String, String, String, String, String);

const FAST_PINGS_FOR: Duration = Duration::from_secs(1);
const FAST_PING_EVERY: Duration = Duration::from_millis(50);
const PING_EVERY: Duration = Duration::from_millis(250);
pub(crate) const RESTART_AFTER: Duration = Duration::from_secs(2);

const OFF: &str = "off";
const READY: &str = "ready";
const PLAYING: &str = "playing";
const STARTING: &str = "starting";
const RECORDING: &str = "recording";
const ASKS_THE_DEVICE: [&str; 3] = ["allow", "denied", "busy"];

pub(crate) struct RunningNode {
    pub(crate) link: Arc<NodeLink>,
    pub(crate) generation: u64,
    pub(crate) ready: bool,
    _child: Child,
    reader: JoinHandle<()>,
}

impl RunningNode {
    pub(crate) fn new(
        child: Child,
        link: Arc<NodeLink>,
        generation: u64,
        reader: JoinHandle<()>,
    ) -> Self {
        Self {
            link,
            generation,
            ready: false,
            _child: child,
            reader,
        }
    }
}

impl Drop for RunningNode {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

pub(crate) enum LiveLane {
    Missing,
    Asked,
    Open(Lane),
}

#[derive(Default)]
pub(crate) struct MicrophoneUse {
    recording: bool,
    asked: bool,
    release_at: Option<Instant>,
}

impl MicrophoneUse {
    pub(crate) fn started(&mut self) -> bool {
        self.recording = true;
        self.release_at = None;
        !std::mem::replace(&mut self.asked, true)
    }

    pub(crate) fn stopped(&mut self, now: Instant) {
        self.recording = false;
        self.release_at = Some(now + microphone::RELEASE_AFTER);
    }

    pub(crate) fn release_due(&mut self, now: Instant) -> bool {
        if self.release_at.is_none_or(|at| at > now) {
            return false;
        }
        self.release_at = None;
        !self.recording && self.asked
    }

    pub(crate) fn released(&mut self) -> bool {
        std::mem::replace(&mut self.asked, false)
    }
}

#[derive(Default)]
struct DeviceTold {
    speaker: String,
    microphone: String,
    output_latency: Option<Duration>,
}

pub(crate) struct DeviceSound {
    pub(crate) key: String,
    pub(crate) name: String,
    pub(crate) via: Option<Via>,
    pub(crate) unlinked_since: Option<Instant>,
    pub(crate) speaker: Option<RunningNode>,
    pub(crate) microphone: Option<RunningNode>,
    speaker_retry_at: Option<Instant>,
    microphone_retry_at: Option<Instant>,
    pub(crate) lane: LiveLane,
    pub(crate) microphone_use: MicrophoneUse,
    pub(crate) speaker_moves: bool,
    feed: SpeakerFeed,
    clock: ClockSync,
    sounding: bool,
    next_ping: Option<Instant>,
    fast_pings_until: Option<Instant>,
    latency: Duration,
    told: DeviceTold,
}

impl DeviceSound {
    pub(crate) fn new(key: String, name: String, via: Option<Via>) -> Self {
        let first_stream = u32::try_from(monotonic_ns() & u64::from(u32::MAX)).unwrap_or_default();
        let mut device = Self {
            key,
            name,
            via,
            unlinked_since: None,
            speaker: None,
            microphone: None,
            speaker_retry_at: None,
            microphone_retry_at: None,
            lane: LiveLane::Missing,
            microphone_use: MicrophoneUse::default(),
            speaker_moves: true,
            feed: SpeakerFeed::new(first_stream),
            clock: ClockSync::default(),
            sounding: false,
            next_ping: None,
            fast_pings_until: None,
            latency: Duration::ZERO,
            told: DeviceTold::default(),
        };
        device.latency = device.wanted_latency();
        device
    }

    pub(crate) fn speaker_name(&self) -> String {
        node_name(NodeKind::Speaker, &self.key)
    }

    pub(crate) fn microphone_name(&self) -> String {
        node_name(NodeKind::Microphone, &self.key)
    }

    fn transport(&self) -> Transport {
        match self.via {
            Some(Via::Cable) => Transport::Cable,
            _ => Transport::Network,
        }
    }

    fn wanted_latency(&self) -> Duration {
        speaker::latency(self.transport(), self.told.output_latency)
    }

    pub(crate) fn microphone_target(&self) -> Duration {
        microphone::target(self.transport())
    }

    pub(crate) fn follow_latency(&mut self) {
        let wanted = self.wanted_latency();
        if !speaker::worth_changing(self.latency, wanted) {
            return;
        }
        self.latency = wanted;
        if let Some(node) = &self.speaker {
            node.link.tell(&Told::Latency(wanted));
        }
    }

    pub(crate) fn moved(&mut self, via: Option<Via>) {
        if via == self.via {
            return;
        }
        self.via = via;
        self.lane = LiveLane::Missing;
        self.follow_latency();
        if let Some(node) = &self.microphone {
            node.link.tell(&Told::Target(self.microphone_target()));
        }
    }

    pub(crate) fn sounding(&mut self, now: Instant) {
        self.feed.sounding();
        self.sounding = true;
        self.next_ping = Some(now);
        self.fast_pings_until = Some(now + FAST_PINGS_FOR);
    }

    pub(crate) fn quiet(&mut self) {
        self.sounding = false;
        self.next_ping = None;
        self.fast_pings_until = None;
    }

    pub(crate) fn speaker_records(&mut self, heard_at_ns: i64, opus: Vec<u8>) -> Vec<Vec<u8>> {
        let timing = self.clock.offset_ns().map(|offset_ns| Timing {
            offset_ns,
            latency: self.latency,
        });
        self.feed.packet(heard_at_ns, opus, timing)
    }

    pub(crate) fn answered(&mut self, sent_ns: u64, device_ns: u64) {
        self.clock.answered(sent_ns, device_ns, monotonic_ns());
    }

    pub(crate) fn ping_due(&mut self, now: Instant) -> bool {
        let Some(due) = self.next_ping.filter(|due| *due <= now) else {
            return false;
        };
        let fast = self.fast_pings_until.is_some_and(|until| now < until);
        self.next_ping = Some(due.max(now) + if fast { FAST_PING_EVERY } else { PING_EVERY });
        true
    }

    pub(crate) fn link_lost(&mut self) {
        self.clock.forget();
        self.lane = LiveLane::Missing;
    }

    pub(crate) fn device_told(&mut self, body: &Value) {
        let text = |field: &str| {
            body.get(field)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        self.told.speaker = text("speaker");
        self.told.microphone = text("microphone");
        self.told.output_latency = body
            .get("outputLatencyMs")
            .and_then(Value::as_u64)
            .filter(|millis| *millis > 0)
            .map(Duration::from_millis);
        self.follow_latency();
    }

    pub(crate) fn next_wake(&self) -> Option<Instant> {
        [
            self.next_ping,
            self.microphone_use.release_at,
            self.speaker_retry_at,
            self.microphone_retry_at,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    pub(crate) fn node_slot(&mut self, kind: NodeKind) -> &mut Option<RunningNode> {
        match kind {
            NodeKind::Speaker => &mut self.speaker,
            NodeKind::Microphone => &mut self.microphone,
        }
    }

    fn retry_slot(&mut self, kind: NodeKind) -> &mut Option<Instant> {
        match kind {
            NodeKind::Speaker => &mut self.speaker_retry_at,
            NodeKind::Microphone => &mut self.microphone_retry_at,
        }
    }

    pub(crate) fn retry_later(&mut self, kind: NodeKind, now: Instant) {
        *self.retry_slot(kind) = Some(now + RESTART_AFTER);
    }

    pub(crate) fn node_due(&mut self, kind: NodeKind, now: Instant) -> bool {
        if self.unlinked_since.is_some() || self.node_slot(kind).is_some() {
            return false;
        }
        let retry = self.retry_slot(kind);
        if retry.is_some_and(|at| at > now) {
            return false;
        }
        *retry = None;
        true
    }

    pub(crate) fn first_told(&self, kind: NodeKind) -> Told<'static> {
        match kind {
            NodeKind::Speaker => Told::Latency(self.latency),
            NodeKind::Microphone => Told::Target(self.microphone_target()),
        }
    }

    pub(crate) fn microphone_recording(&self) -> bool {
        self.told.microphone == RECORDING
    }

    pub(crate) fn row(&self, speaker_on: bool) -> SoundRow {
        let (speaker_node, speaker_state) = match &self.speaker {
            _ if !speaker_on => (String::new(), OFF),
            None => (String::new(), STARTING),
            Some(node) => (self.speaker_name(), self.speaker_state(node)),
        };
        let (microphone_node, microphone_state) = match &self.microphone {
            None => (String::new(), OFF),
            Some(node) => (self.microphone_name(), self.microphone_state(node)),
        };
        (
            self.key.clone(),
            self.name.clone(),
            speaker_node,
            speaker_state.to_owned(),
            microphone_node,
            microphone_state.to_owned(),
        )
    }

    fn speaker_state(&self, node: &RunningNode) -> &str {
        if !node.ready {
            return STARTING;
        }
        if self.told.speaker == "allow" {
            return "allow";
        }
        if self.sounding { PLAYING } else { READY }
    }

    fn microphone_state(&self, node: &RunningNode) -> &str {
        if !node.ready {
            return OFF;
        }
        if let Some(asked) = ASKS_THE_DEVICE
            .into_iter()
            .find(|state| *state == self.told.microphone)
        {
            return asked;
        }
        if self.told.microphone == RECORDING {
            return RECORDING;
        }
        if self.microphone_use.asked {
            STARTING
        } else {
            READY
        }
    }
}

#[cfg(test)]
mod tests;
