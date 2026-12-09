use crate::clock::unix_now;
use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow};
use whatsapp_rust::types::call::IncomingCall;
use whatsapp_rust::voip::CallHandle;

use crate::audio::{EchoCancel, Ring};
use crate::bus::Call;
use crate::lock::lock;
use crate::whatsapp::Wa;
use crate::whatsapp::video::Video;

pub(super) const ANSWER: &str = "answer";
pub(super) const DECLINE: &str = "decline";

pub(super) struct Live {
    pub(super) info: Call,
    pub(super) offer: Option<IncomingCall>,
    pub(super) handle: Option<CallHandle>,
    pub(super) ring: Option<Ring>,
    pub(super) note: u32,
    pub(super) connected_at: i64,
    pub(super) echo: Option<EchoCancel>,
    pub(super) video: Option<Arc<Video>>,
    pub(super) camera_before_share: bool,
    pub(super) their_picture_came: bool,
}

impl Live {
    pub(super) fn new(
        info: Call,
        offer: Option<IncomingCall>,
        handle: Option<CallHandle>,
        ring: Option<Ring>,
        echo: Option<EchoCancel>,
    ) -> Self {
        Self {
            info,
            offer,
            handle,
            ring,
            note: 0,
            connected_at: 0,
            echo,
            video: None,
            camera_before_share: false,
            their_picture_came: false,
        }
    }

    pub(super) fn set_video(&mut self, pictures: Arc<Video>) {
        let (theirs, ours) = pictures.pipe_paths();
        self.info.camera = pictures.camera();
        self.info.sharing = pictures.sharing();
        self.info.video_in = theirs.to_string_lossy().into_owned();
        self.info.video_out = ours.to_string_lossy().into_owned();
        self.video = Some(pictures);
    }
}

#[derive(Default)]
pub(in crate::whatsapp) struct Calls {
    pub(super) live: Mutex<Option<Live>>,
    pub(super) telling: tokio::sync::Mutex<()>,
}

impl Calls {
    pub(in crate::whatsapp) fn info(&self) -> Call {
        lock(&self.live)
            .as_ref()
            .map(|live| live.info.clone())
            .unwrap_or_default()
    }

    pub(super) fn is(&self, id: &str) -> bool {
        lock(&self.live)
            .as_ref()
            .is_some_and(|live| live.info.id == id)
    }

    pub(super) fn handle(&self) -> Option<CallHandle> {
        lock(&self.live)
            .as_ref()
            .and_then(|live| live.handle.clone())
    }

    pub(super) fn handle_or_err(&self) -> Result<CallHandle> {
        let live = lock(&self.live);
        let live = live.as_ref().ok_or_else(|| anyhow!("no call"))?;
        live.handle
            .clone()
            .ok_or_else(|| anyhow!("the call isn't on yet"))
    }

    pub(super) fn set_state(&self, id: &str, state: &str) -> bool {
        let mut live = lock(&self.live);
        match live.as_mut() {
            Some(live) if live.info.id == id && live.info.state != state => {
                live.info.state = state.to_string();
                if state == "active" || (state == "connecting" && !live.info.group) {
                    live.ring = None;
                }
                if state == "active" && live.connected_at == 0 {
                    live.connected_at = unix_now();
                    live.info.since = live.connected_at;
                }
                true
            }
            _ => false,
        }
    }

    pub(in crate::whatsapp) fn button(&self, note: u32, key: &str) -> Option<&'static str> {
        let live = lock(&self.live);
        let live = live
            .as_ref()
            .filter(|live| live.note == note && note != 0)?;
        match key {
            ANSWER | "default" if live.info.state == "ringing" => Some(ANSWER),
            DECLINE => Some(DECLINE),
            _ => None,
        }
    }
}

pub(super) async fn changed(wa: &Wa) {
    if let Some(bus) = wa.bus() {
        bus.call_changed().await;
    }
}
