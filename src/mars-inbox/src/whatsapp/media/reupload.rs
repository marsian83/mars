use std::time::Duration;

use log::warn;
use whatsapp_rust::prelude::*;
use whatsapp_rust::wacore::media_retry::MediaRetryResult;
use whatsapp_rust::{Client, MediaReuploadRequest, MessageId, MessageRef};

use super::downloadable::{media_key, set_direct_path};
use crate::whatsapp::Wa;

const ANSWER_WITHIN: Duration = Duration::from_secs(40);

pub(super) async fn reuploaded(
    wa: &Wa,
    client: &Client,
    chat: &str,
    id: &str,
    message: &wa::Message,
) -> Option<wa::Message> {
    log::info!("{id} isn't on the server as it was: asking the phone to send it again");
    let Some(key) = media_key(message).and_then(|k| <[u8; 32]>::try_from(k).ok()) else {
        warn!("asking the phone for {id} again: it has no media key");
        return None;
    };
    let Some(shown) = wa.store.message(chat, id).ok().flatten() else {
        warn!("asking the phone for {id} again: the message isn't kept");
        return None;
    };
    let Ok(chat_jid) = chat.parse::<Jid>() else {
        warn!("asking the phone for {id} again: bad chat {chat}");
        return None;
    };
    let sender: Option<Jid> = if shown.me {
        None
    } else {
        shown.sender.parse().ok()
    };
    let target = match MessageId::new(id)
        .map_err(|e| e.to_string())
        .and_then(|mid| {
            MessageRef::new(&chat_jid, mid, sender.as_ref(), shown.me).map_err(|e| e.to_string())
        }) {
        Ok(target) => target,
        Err(e) => {
            warn!("asking the phone for {id} again: {e}");
            return None;
        }
    };
    let request = MediaReuploadRequest {
        target,
        media_key: &key,
    };
    let answer =
        tokio::time::timeout(ANSWER_WITHIN, client.media_reupload().request(&request)).await;
    match answer {
        Ok(Ok(MediaRetryResult::Success { direct_path })) => {
            log::info!("the phone sent {id} again");
            let mut moved = message.clone();
            set_direct_path(&mut moved, &direct_path);
            Some(moved)
        }
        Ok(Ok(other)) => {
            warn!("asked the phone for {id} again: {other:?}");
            None
        }
        Ok(Err(e)) => {
            warn!("asked the phone for {id} again: {e}");
            None
        }
        Err(_) => {
            warn!("asked the phone for {id} again: no answer");
            None
        }
    }
}
