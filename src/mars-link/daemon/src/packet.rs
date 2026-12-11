use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

pub(crate) const PING: &str = "kdeconnect.ping";
pub(crate) const CABLE_PLUGGED: &str = "mars.cable.plugged";
pub(crate) const CAPABILITIES: &str = "mars.capabilities";
pub(crate) const MPRIS: &str = "kdeconnect.mpris";
pub(crate) const MPRIS_REQUEST: &str = "kdeconnect.mpris.request";
pub(crate) const CLIPBOARD: &str = "mars.clipboard";
pub(crate) const CLIPBOARD_CONNECT: &str = "mars.clipboard.connect";
pub(crate) const TEXT: &str = "mars.text";
pub(crate) const DISPLAY: &str = "mars.display";
pub(crate) const UPDATE_CHECK: &str = "mars.update.check";
pub(crate) const UPDATE_LATEST: &str = "mars.update.latest";
pub(crate) const FACE: &str = "mars.face";
pub(crate) const FACE_PICTURE: &str = "mars.face.picture";
pub(crate) const FACE_ASK: &str = "mars.face.ask";
pub(crate) const DEVICE_INFO: &str = "mars.device.info";
pub(crate) const DEVICE_INFO_ASK: &str = "mars.device.info.ask";
pub(crate) const URL_OPEN: &str = "mars.url.open";
pub(crate) const DEBUG_LOG: &str = "mars.debug.log";
pub(crate) const NOTIFICATION: &str = "mars.notification";
pub(crate) const NOTIFICATION_REMOVED: &str = "mars.notification.removed";
pub(crate) const NOTIFICATION_ACTIVE: &str = "mars.notification.active";
pub(crate) const NOTIFICATION_ICON: &str = "mars.notification.icon";
pub(crate) const NOTIFICATION_REPLIED: &str = "mars.notification.replied";
pub(crate) const NOTIFICATION_ACTION: &str = "mars.notification.action";
pub(crate) const NOTIFICATION_REPLY: &str = "mars.notification.reply";
pub(crate) const NOTIFICATION_DISMISS: &str = "mars.notification.dismiss";
pub(crate) const NOTIFICATION_ICON_ASK: &str = "mars.notification.icon.ask";
pub(crate) const NOTIFICATION_RESEND: &str = "mars.notification.resend";
const FILE_OFFER: &str = mars_link_files::OFFER;
const FILE_ANSWER: &str = mars_link_files::ANSWER;
const FILE_ACK: &str = mars_link_files::ACK;
const FILE_CANCEL: &str = mars_link_files::CANCEL;
const BLUETOOTH_STATE: &str = mars_link_bluetooth::STATE;
const BLUETOOTH_PAIR: &str = mars_link_bluetooth::PAIR;
const BLUETOOTH_HELLO: &str = mars_link_bluetooth::HELLO;
const POINTER_HERE: &str = mars_link_bluetooth::HERE;
const DISPLAY_READY: &str = mars_link_display::packets::READY;
const DISPLAY_ACK: &str = mars_link_display::packets::ACK;
const DISPLAY_ENDED: &str = mars_link_display::packets::ENDED;
const DISPLAY_INPUT: &str = mars_link_display::packets::INPUT;
const DISPLAY_START: &str = mars_link_display::packets::START;
const DISPLAY_STOP: &str = mars_link_display::packets::STOP;
const AUDIO_SPEAKER: &str = mars_link_audio::packets::SPEAKER;
const AUDIO_MICROPHONE: &str = mars_link_audio::packets::MICROPHONE;
const AUDIO_STATE: &str = mars_link_audio::packets::STATE;
const CAMERA_START: &str = mars_link_camera::packets::START;
const CAMERA_STOP: &str = mars_link_camera::packets::STOP;
const CAMERA_KEYFRAME: &str = mars_link_camera::packets::KEYFRAME;
const CAMERA_ACK: &str = mars_link_camera::packets::ACK;
const CAMERA_STATE: &str = mars_link_camera::packets::STATE;

pub(crate) const RECEIVED: &[&str] = &[
    PING,
    CABLE_PLUGGED,
    MPRIS_REQUEST,
    CLIPBOARD,
    CLIPBOARD_CONNECT,
    DISPLAY,
    UPDATE_CHECK,
    FACE,
    FACE_PICTURE,
    DEVICE_INFO,
    URL_OPEN,
    DEBUG_LOG,
    NOTIFICATION,
    NOTIFICATION_REMOVED,
    NOTIFICATION_ACTIVE,
    NOTIFICATION_ICON,
    NOTIFICATION_REPLIED,
    DISPLAY_READY,
    DISPLAY_ACK,
    DISPLAY_ENDED,
    DISPLAY_INPUT,
    AUDIO_STATE,
    CAMERA_STATE,
    BLUETOOTH_STATE,
    BLUETOOTH_PAIR,
    FILE_OFFER,
    FILE_ANSWER,
    FILE_ACK,
    FILE_CANCEL,
];
pub(crate) const SENT: &[&str] = &[
    PING,
    UPDATE_LATEST,
    FACE_ASK,
    DEVICE_INFO_ASK,
    URL_OPEN,
    NOTIFICATION_ACTION,
    NOTIFICATION_REPLY,
    NOTIFICATION_DISMISS,
    NOTIFICATION_ICON_ASK,
    NOTIFICATION_RESEND,
    BLUETOOTH_HELLO,
    POINTER_HERE,
    DISPLAY_START,
    DISPLAY_STOP,
    AUDIO_SPEAKER,
    AUDIO_MICROPHONE,
    CAMERA_START,
    CAMERA_STOP,
    CAMERA_KEYFRAME,
    CAMERA_ACK,
    MPRIS,
    CLIPBOARD,
    CLIPBOARD_CONNECT,
    TEXT,
    FILE_OFFER,
    FILE_ANSWER,
    FILE_ACK,
    FILE_CANCEL,
];

#[derive(Serialize, Deserialize)]
pub(crate) struct Packet {
    pub(crate) id: u64,
    #[serde(rename = "type")]
    pub(crate) kind: String,
    pub(crate) body: Value,
}

impl Packet {
    pub(crate) fn new(kind: &str, body: Value) -> Self {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        Self {
            id: u64::try_from(millis).unwrap_or(u64::MAX),
            kind: kind.to_owned(),
            body,
        }
    }

    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("a packet always serialises")
    }
}
