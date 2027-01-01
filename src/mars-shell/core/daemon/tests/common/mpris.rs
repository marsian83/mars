use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value as ZValue};

pub const TRACK: &str = "/org/mpris/MediaPlayer2/track/7";

#[derive(Clone)]
pub struct State {
    pub status: String,
    pub meta: HashMap<String, OwnedValue>,
    pub position: i64,
    pub can_go_next: bool,
    pub calls: Vec<String>,
}

struct Root {
    identity: Arc<Mutex<String>>,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    #[zbus(property)]
    fn identity(&self) -> String {
        self.identity.lock().unwrap().clone()
    }
}

struct PlayerIface {
    state: Arc<Mutex<State>>,
}

#[expect(
    clippy::unused_self,
    reason = "zbus serves properties from methods, fixed ones too"
)]
#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl PlayerIface {
    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.state.lock().unwrap().status.clone()
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        self.state.lock().unwrap().meta.clone()
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        self.state.lock().unwrap().position
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.state.lock().unwrap().can_go_next
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }
    #[zbus(signal)]
    async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    fn play_pause(&self) {
        self.state.lock().unwrap().calls.push("PlayPause".into());
    }
    fn next(&self) {
        self.state.lock().unwrap().calls.push("Next".into());
    }
    fn previous(&self) {
        self.state.lock().unwrap().calls.push("Previous".into());
    }
    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands a method its arguments by value"
    )]
    fn set_position(&self, track: ObjectPath<'_>, position: i64) {
        let call = format!("SetPosition {track} {position}");
        self.state.lock().unwrap().calls.push(call);
    }
}

#[must_use]
pub fn meta(title: &str, artist: &str, url: &str, length_us: i64) -> HashMap<String, OwnedValue> {
    let owned = |value: ZValue| OwnedValue::try_from(value).unwrap();
    HashMap::from([
        ("xesam:title".into(), owned(ZValue::from(title))),
        ("xesam:artist".into(), owned(ZValue::from(vec![artist]))),
        ("xesam:url".into(), owned(ZValue::from(url))),
        ("mpris:length".into(), owned(ZValue::from(length_us))),
        (
            "mpris:trackid".into(),
            owned(ZValue::from(ObjectPath::try_from(TRACK).unwrap())),
        ),
    ])
}

pub struct Fake {
    pub conn: zbus::Connection,
    pub state: Arc<Mutex<State>>,
    pub identity: Arc<Mutex<String>>,
}

impl Fake {
    pub async fn start(address: &str, instance: &str, identity: &str, state: State) -> Fake {
        let state = Arc::new(Mutex::new(state));
        let identity = Arc::new(Mutex::new(identity.to_string()));
        let conn = zbus::connection::Builder::address(address)
            .unwrap()
            .name(format!("org.mpris.MediaPlayer2.{instance}"))
            .unwrap()
            .serve_at(
                "/org/mpris/MediaPlayer2",
                Root {
                    identity: Arc::clone(&identity),
                },
            )
            .unwrap()
            .serve_at(
                "/org/mpris/MediaPlayer2",
                PlayerIface {
                    state: Arc::clone(&state),
                },
            )
            .unwrap()
            .build()
            .await
            .unwrap();
        Fake {
            conn,
            state,
            identity,
        }
    }

    async fn iface(&self) -> zbus::object_server::InterfaceRef<PlayerIface> {
        self.conn
            .object_server()
            .interface::<_, PlayerIface>("/org/mpris/MediaPlayer2")
            .await
            .unwrap()
    }

    pub async fn set_status(&self, status: &str) {
        self.state.lock().unwrap().status = status.into();
        let iface = self.iface().await;
        iface
            .get()
            .await
            .playback_status_changed(iface.signal_emitter())
            .await
            .unwrap();
    }

    pub async fn set_meta(&self, meta: HashMap<String, OwnedValue>) {
        self.state.lock().unwrap().meta = meta;
        let iface = self.iface().await;
        iface
            .get()
            .await
            .metadata_changed(iface.signal_emitter())
            .await
            .unwrap();
    }

    pub async fn set_can_go_next(&self, can_go_next: bool) {
        self.state.lock().unwrap().can_go_next = can_go_next;
        let iface = self.iface().await;
        iface
            .get()
            .await
            .can_go_next_changed(iface.signal_emitter())
            .await
            .unwrap();
    }

    pub async fn set_can_go_next_without_saying_it(&self, can_go_next: bool) {
        self.state.lock().unwrap().can_go_next = can_go_next;
        let iface = self.iface().await;
        zbus::fdo::Properties::properties_changed(
            iface.signal_emitter(),
            <PlayerIface as zbus::object_server::Interface>::name(),
            HashMap::new(),
            (&["CanGoNext"]).into(),
        )
        .await
        .unwrap();
    }

    pub async fn seek(&self, position_us: i64) {
        self.state.lock().unwrap().position = position_us;
        let iface = self.iface().await;
        PlayerIface::seeked(iface.signal_emitter(), position_us)
            .await
            .unwrap();
    }
}

impl Fake {
    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        self.state.lock().unwrap().calls.clone()
    }
}

#[must_use]
pub fn meta_with_art(
    title: &str,
    artist: &str,
    length_us: i64,
    art: &str,
) -> HashMap<String, OwnedValue> {
    let mut with_art = meta(title, artist, "", length_us);
    let art = OwnedValue::try_from(ZValue::from(art)).unwrap();
    with_art.insert("mpris:artUrl".into(), art);
    with_art
}
