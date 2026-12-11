use std::time::Duration;
use std::time::Instant;

use mars_link_camera::packets::ACK_EVERY;
use mars_link_proto::PublicKey;
use serde::Serialize;
use serde_json::Value;
use zbus::zvariant::Type;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Type)]
pub(crate) struct CameraRow {
    pub(crate) key: String,
    pub(crate) state: String,
    pub(crate) detail: String,
    pub(crate) lens: String,
    pub(crate) lenses: Vec<String>,
}

impl CameraRow {
    pub(crate) fn withheld(key: &str) -> Self {
        Self {
            key: key.to_owned(),
            state: WITHHELD.to_owned(),
            detail: String::new(),
            lens: String::new(),
            lenses: Vec::new(),
        }
    }
}

const PREFERRED_LENS: &str = "front";
const OFF: &str = "off";
const READY: &str = "ready";
const STARTING: &str = "starting";
const ON: &str = "on";
const ALLOW: &str = "allow";
const DENIED: &str = "denied";
const BUSY: &str = "busy";
const WITHHELD: &str = "withheld";
const ASKS_FOR_ALLOW: &str = "waits for Allow on the device";
const MAY_NOT: &str = "the app may not use the camera";
const IN_USE: &str = "another app on the device is using the camera";
const KEYFRAME_ASKED_AT_MOST_EVERY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Feed {
    OffInThisMode,
    NotRunning,
    Running,
}

impl Feed {
    pub(crate) fn detail(self) -> &'static str {
        match self {
            Feed::OffInThisMode => super::OFF_IN_THIS_MODE,
            Feed::NotRunning => super::NOT_RUNNING,
            Feed::Running => "",
        }
    }
}

pub(crate) struct CameraDevice {
    pub(crate) peer: PublicKey,
    pub(crate) name: String,
    pub(crate) state: String,
    pub(crate) lenses: Vec<String>,
    pub(crate) offered: Option<(String, Vec<String>)>,
    pub(crate) started: Option<String>,
    pub(crate) waits_for_keyframe: bool,
    keyframe_asked: Option<Instant>,
    frames: u32,
    arrived: bool,
}

impl CameraDevice {
    pub(crate) fn new(peer: PublicKey, name: String) -> Self {
        Self {
            peer,
            name,
            state: String::new(),
            lenses: Vec::new(),
            offered: None,
            started: None,
            waits_for_keyframe: false,
            keyframe_asked: None,
            frames: 0,
            arrived: false,
        }
    }

    pub(crate) fn told(&mut self, body: &Value) {
        let state = body.get("state").and_then(Value::as_str);
        state.unwrap_or_default().clone_into(&mut self.state);
        self.lenses = body
            .get("lenses")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|lens| !lens.is_empty())
            .map(str::to_owned)
            .collect();
    }

    pub(crate) fn offerable(&self) -> bool {
        !self.lenses.is_empty()
    }

    pub(crate) fn lens_for(&self, chosen: Option<&String>) -> String {
        chosen
            .filter(|lens| self.lenses.contains(lens))
            .or_else(|| self.lenses.iter().find(|lens| *lens == PREFERRED_LENS))
            .or_else(|| self.lenses.first())
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn start(&mut self, lens: Option<String>) {
        let switched = self.started.is_some() && lens.is_some();
        self.started = lens;
        self.frames = 0;
        self.arrived = false;
        self.waits_for_keyframe = switched;
        self.keyframe_asked = None;
    }

    pub(crate) fn keyframe_due(&mut self, now: Instant) -> bool {
        let due = self
            .keyframe_asked
            .is_none_or(|asked| now.duration_since(asked) >= KEYFRAME_ASKED_AT_MOST_EVERY);
        if due {
            self.keyframe_asked = Some(now);
        }
        due
    }

    pub(crate) fn keyframe_came(&mut self) {
        self.waits_for_keyframe = false;
        self.keyframe_asked = None;
    }

    pub(crate) fn frame_arrived(&mut self) -> FrameArrived {
        self.frames = self.frames.wrapping_add(1);
        let first = !self.arrived;
        self.arrived = true;
        FrameArrived {
            first,
            ack: self.frames.is_multiple_of(ACK_EVERY),
        }
    }

    pub(crate) fn row(&self, key: &str, feed: Feed, lens: String, withheld: bool) -> CameraRow {
        let (state, detail) = match (feed, self.state.as_str()) {
            _ if withheld => (WITHHELD, ""),
            (Feed::OffInThisMode | Feed::NotRunning, _) => (OFF, feed.detail()),
            (Feed::Running, ALLOW) => (ALLOW, ASKS_FOR_ALLOW),
            (Feed::Running, DENIED) => (DENIED, MAY_NOT),
            (Feed::Running, BUSY) => (BUSY, IN_USE),
            (Feed::Running, _) if self.started.is_some() && self.arrived => (ON, ""),
            (Feed::Running, _) if self.started.is_some() => (STARTING, ""),
            (Feed::Running, _) => (READY, ""),
        };
        CameraRow {
            key: key.to_owned(),
            state: state.to_owned(),
            detail: detail.to_owned(),
            lens,
            lenses: self.lenses.clone(),
        }
    }
}

pub(crate) struct FrameArrived {
    pub(crate) first: bool,
    pub(crate) ack: bool,
}

#[cfg(test)]
mod tests {
    use mars_link_proto::Identity;
    use serde_json::json;

    use super::*;

    fn device(state: &str, lenses: &[&str]) -> CameraDevice {
        let mut device = CameraDevice::new(Identity::generate().public(), "Tab".to_owned());
        device.told(&json!({"state": state, "lenses": lenses}));
        device
    }

    fn state_of(device: &CameraDevice, feed: Feed) -> (String, String) {
        let row = device.row("K", feed, "back".to_owned(), false);
        (row.state, row.detail)
    }

    #[test]
    fn the_front_lens_is_the_default_and_a_choice_it_lacks_is_passed_over() {
        let both = device("idle", &["back", "front"]);
        assert_eq!(both.lens_for(None), "front");
        assert_eq!(both.lens_for(Some(&"back".to_owned())), "back");
        let front = device("idle", &["front"]);
        assert_eq!(front.lens_for(Some(&"back".to_owned())), "front");
        assert!(!device("idle", &[]).offerable());
    }

    #[test]
    fn rows_follow_the_feed_the_device_and_the_frames() {
        let mut camera = device("idle", &["back"]);
        assert_eq!(
            state_of(&camera, Feed::NotRunning),
            ("off".to_owned(), super::super::NOT_RUNNING.to_owned())
        );
        assert_eq!(state_of(&camera, Feed::Running).0, "ready");
        camera.start(Some("back".to_owned()));
        assert_eq!(state_of(&camera, Feed::Running).0, "starting");
        assert!(camera.frame_arrived().first);
        assert!(!camera.frame_arrived().first);
        assert_eq!(state_of(&camera, Feed::Running).0, "on");
        camera.told(&json!({"state": "allow", "lenses": ["back"]}));
        assert_eq!(
            state_of(&camera, Feed::Running),
            ("allow".to_owned(), ASKS_FOR_ALLOW.to_owned())
        );
        let row = camera.row("K", Feed::Running, "back".to_owned(), true);
        assert_eq!(
            (row.state.as_str(), row.lens.as_str()),
            ("withheld", "back")
        );
        assert_eq!(CameraRow::withheld("K").state, row.state);
        camera.start(None);
        assert_eq!(state_of(&camera, Feed::Running).0, "allow");
    }

    #[test]
    fn a_keyframe_is_asked_again_at_most_once_a_second() {
        let mut camera = device("streaming", &["back"]);
        camera.start(Some("back".to_owned()));
        let now = Instant::now();
        assert!(camera.keyframe_due(now));
        assert!(!camera.keyframe_due(now + Duration::from_millis(900)));
        assert!(camera.keyframe_due(now + Duration::from_secs(1)));
        camera.keyframe_came();
        assert!(camera.keyframe_due(now + Duration::from_millis(1100)));
    }

    #[test]
    fn a_new_lens_waits_for_its_first_keyframe() {
        let mut camera = device("streaming", &["front", "back"]);
        camera.start(Some("back".to_owned()));
        assert!(!camera.waits_for_keyframe);
        camera.start(Some("front".to_owned()));
        assert!(camera.waits_for_keyframe);
        camera.keyframe_came();
        camera.start(None);
        assert!(!camera.waits_for_keyframe);
    }

    #[test]
    fn every_fifteenth_frame_is_acknowledged() {
        let mut camera = device("streaming", &["back"]);
        camera.start(Some("back".to_owned()));
        let acked: Vec<bool> = (0..30).map(|_| camera.frame_arrived().ack).collect();
        assert_eq!(acked.iter().filter(|due| **due).count(), 2);
        assert!(acked[14] && acked[29]);
    }
}
