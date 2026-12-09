use crate::clock::unix_now;
use std::path::PathBuf;

use log::info;

use super::state::{Live, changed};
use crate::bus::Call;
use crate::lock::lock;
use crate::notify;
use crate::store::{Message, status};
use crate::whatsapp::{Wa, media};

pub(super) enum End {
    Missed,
    Declined,
    Over,
}

fn length(seconds: i64) -> String {
    match (seconds / 60, seconds % 60) {
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s} s"),
    }
}

fn call_line(info: &Call, connected_at: i64, end: &End) -> String {
    let kind = if info.video { "video" } else { "voice" };
    match (end, info.incoming) {
        (End::Over, _) if connected_at > 0 => format!(
            "{} call · {}",
            if info.video { "Video" } else { "Voice" },
            length(unix_now() - connected_at)
        ),
        (End::Missed | End::Over, true) => format!("Missed {kind} call"),
        (End::Missed | End::Over, false) => "No answer".to_string(),
        (End::Declined, true) => format!("Declined {kind} call"),
        (End::Declined, false) => "Call declined".to_string(),
    }
}

fn take_if_ours(wa: &Wa, id: &str) -> Option<Live> {
    let mut slot = lock(&wa.calls.live);
    if slot.as_ref().is_some_and(|live| live.info.id == id) {
        slot.take()
    } else {
        None
    }
}

pub(super) async fn close_note(note: u32) {
    if note != 0 {
        notify::close(note).await;
    }
}

pub(super) async fn finish(wa: &Wa, id: &str, end: End) {
    let Some(live) = take_if_ours(wa, id) else {
        return;
    };
    if let Some(pictures) = live.video.as_ref() {
        pictures.close();
    }
    drop(live.ring);
    close_note(live.note).await;
    let text = call_line(&live.info, live.connected_at, &end);
    let missed = live.info.incoming && live.connected_at == 0 && !matches!(end, End::Declined);
    leave_line(wa, &live.info, text, missed).await;
    info!("call {id} over");
    changed(wa).await;
}

async fn leave_line(wa: &Wa, info: &Call, text: String, missed: bool) {
    let chat = info.chat.as_str();
    let message_id = format!("call-{}", info.id);
    let message = Message {
        chat,
        id: &message_id,
        sender: if info.incoming { chat } else { "" },
        sender_name: "",
        from_me: !info.incoming,
        ts: unix_now(),
        kind: "call",
        text: &text,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: None,
    };
    if wa
        .store
        .add_message(message, false, missed)
        .unwrap_or(false)
        && let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, &message_id))
    {
        bus.message(chat, shown).await;
    }
    if missed && !wa.store.muted(chat) {
        let picture = media::cached_picture(&wa.pictures, chat);
        let picture = (!picture.is_empty()).then(|| PathBuf::from(picture));
        wa.notes
            .show(chat, &info.name, text, picture.as_deref())
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_are_written_in_minutes_and_seconds() {
        assert_eq!(length(7), "7 s");
        assert_eq!(length(120), "2 min");
        assert_eq!(length(125), "2 min 5 s");
    }
}
