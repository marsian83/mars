use std::time::Duration;

use tokio::io::AsyncBufReadExt;
use tokio::io::BufReader;
use tokio::sync::mpsc::UnboundedSender;

use super::session::{Session, SessionId, Share};
use crate::modules::hypr::socket;
use crate::util::send_if_listening;

const RECONNECT_AFTER: Duration = Duration::from_secs(2);
const LINE_END: u8 = b'\n';
const EVENT_SEPARATOR: &str = ">>";
const PLUGIN_EVENT: &str = "marscapture";
const HYPRLAND_EVENT: &str = "screencastv2";
const RELOADED_EVENT: &str = "configreloaded";
const STARTED: &str = "start,";
const STOPPED: &str = "stop,";
const GONE: &str = "gone";
const SHARING: &str = "1,";
const NOT_SHARING: &str = "0,";

#[derive(Debug, PartialEq, Eq)]
pub(super) enum CaptureEvent {
    Connected,
    Reloaded,
    Started(Session),
    Stopped(SessionId),
    PluginGone,
    UnnamedStarted(Share),
    UnnamedStopped(Share),
}

pub(super) fn event_of(line: &str) -> Option<CaptureEvent> {
    let (name, data) = line.split_once(EVENT_SEPARATOR)?;
    match name {
        PLUGIN_EVENT => plugin_event(data),
        HYPRLAND_EVENT => {
            if let Some(share) = data.strip_prefix(SHARING) {
                Share::parsed(share).map(CaptureEvent::UnnamedStarted)
            } else {
                Share::parsed(data.strip_prefix(NOT_SHARING)?).map(CaptureEvent::UnnamedStopped)
            }
        }
        RELOADED_EVENT => Some(CaptureEvent::Reloaded),
        _ => None,
    }
}

fn plugin_event(data: &str) -> Option<CaptureEvent> {
    if data == GONE {
        return Some(CaptureEvent::PluginGone);
    }
    if let Some(session) = data.strip_prefix(STARTED) {
        return Session::parsed(session).map(CaptureEvent::Started);
    }
    let id = data.strip_prefix(STOPPED)?.parse().ok()?;
    Some(CaptureEvent::Stopped(SessionId(id)))
}

#[must_use]
pub(super) fn listed(answer: &str) -> Vec<Session> {
    answer
        .lines()
        .filter_map(|line| line.strip_prefix(STARTED))
        .filter_map(Session::parsed)
        .collect()
}

pub(super) async fn watch(events: UnboundedSender<CaptureEvent>) {
    loop {
        if let Ok(stream) = socket::events().await {
            send_if_listening(&events, CaptureEvent::Connected);
            let mut reader = BufReader::new(stream);
            let mut bytes = Vec::new();
            while reader
                .read_until(LINE_END, &mut bytes)
                .await
                .is_ok_and(|read| read > 0)
            {
                let line = String::from_utf8_lossy(&bytes);
                match event_of(line.trim_end_matches(char::from(LINE_END))) {
                    Some(CaptureEvent::Started(session)) => {
                        send_if_listening(&events, CaptureEvent::Started(session.traced()));
                    }
                    Some(event) => send_if_listening(&events, event),
                    None => {}
                }
                bytes.clear();
            }
        }
        tokio::time::sleep(RECONNECT_AFTER).await;
    }
}
