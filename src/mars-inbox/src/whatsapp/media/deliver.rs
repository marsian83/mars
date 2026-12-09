use anyhow::{Result, anyhow};
use log::warn;
use whatsapp_rust::download::ClientDownloadError;
use whatsapp_rust::prelude::*;
use whatsapp_rust::wacore::download::MediaDecryptionError;
use whatsapp_rust::waproto::codec;

use crate::store::Store;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::whatsapp) enum Ask {
    Unasked,
    Shown,
    Opened,
}

pub(super) struct Wanted<'a> {
    pub chat: &'a str,
    pub id: &'a str,
    pub ask: Ask,
}

pub(super) struct Missed {
    pub gone: bool,
    pub why: anyhow::Error,
}

impl From<anyhow::Error> for Missed {
    fn from(why: anyhow::Error) -> Self {
        Self { gone: false, why }
    }
}

pub(super) fn file_is_gone(e: &ClientDownloadError) -> bool {
    use whatsapp_rust::ErrorChainExt;
    match e {
        ClientDownloadError::ReferenceRejected(_) => true,
        ClientDownloadError::HostsUnreachable(_) | ClientDownloadError::NoHostsAfterRefresh(_) => {
            matches!(e.http_status(), Some(401 | 403 | 404 | 410))
                || e.sources()
                    .any(<dyn std::error::Error + 'static>::is::<MediaDecryptionError>)
        }
        ClientDownloadError::WriterCleanup { failure, .. } => file_is_gone(failure),
        _ => false,
    }
}

pub(super) trait Courier {
    async fn transfer(&self, message: &wa::Message) -> Result<(), Missed>;
    async fn resend(&self, message: &wa::Message) -> Option<wa::Message>;
    async fn finish(&self) -> Result<String>;
    fn discard(&self);
    async fn tell(&self, landed: &Result<String>);
}

pub(super) async fn deliver(
    store: &Store,
    wanted: &Wanted<'_>,
    mut message: wa::Message,
    courier: &impl Courier,
) -> Result<String> {
    let (chat, id) = (wanted.chat, wanted.id);
    let mut fetched = courier.transfer(&message).await;
    if let Err(missed) = &fetched
        && may_reask(store, wanted, &message, missed.gone)
        && let Some(moved) = courier.resend(&message).await
    {
        message = moved;
        if let Err(e) = store.set_raw(chat, id, &codec::message_to_vec(&message)) {
            warn!("keeping where {id} now is: {e}");
        }
        fetched = courier.transfer(&message).await;
    }
    let landed = match fetched {
        Ok(()) => courier.finish().await,
        Err(missed) => {
            courier.discard();
            Err(anyhow!(
                "couldn't fetch it (the phone may need to send it again): {}",
                missed.why
            ))
        }
    };
    courier.tell(&landed).await;
    landed
}

fn may_reask(store: &Store, wanted: &Wanted<'_>, message: &wa::Message, gone: bool) -> bool {
    let (chat, id) = (wanted.chat, wanted.id);
    let first = || {
        store.reask(chat, id).unwrap_or_else(|e| {
            warn!("noting that {id} is asked for again: {e}");
            false
        })
    };
    match wanted.ask {
        Ask::Unasked => false,
        Ask::Shown => {
            let base = message.get_base_message();
            let picture = base.image_message.as_option().is_some()
                || base.sticker_message.as_option().is_some();
            gone && picture && first()
        }
        Ask::Opened => {
            first();
            true
        }
    }
}
