use std::fs;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use log::{info, warn};
use whatsapp_rust::Client;
use whatsapp_rust::prelude::*;
use whatsapp_rust::types::message::MessageSource;
use whatsapp_rust::waproto::codec;
use whatsapp_rust::waproto::whatsapp as wa;

use crate::clock::unix_now;
use crate::lock::lock;
use crate::store::{Message, ReceiptMark, STATUS_CHAT, status};
use crate::whatsapp::{Wa, incoming, media};

pub(super) const LASTS: i64 = 24 * 3600;
const SWEEP: Duration = Duration::from_mins(30);
const RECEIPTS_FOR: Duration = Duration::from_mins(10);

fn shown(kind: &str) -> bool {
    matches!(kind, "text" | "image" | "video" | "voice" | "audio")
}

pub(crate) async fn on_post(wa: &Arc<Wa>, info: &MessageInfo, message: &wa::Message) {
    let ts = info.timestamp.timestamp();
    if unix_now() - ts > LASTS {
        return;
    }
    let base = message.get_base_message();
    if let Some(protocol) = base.protocol_message.as_option() {
        use wa::message::protocol_message::Type;
        if protocol.r#type == Some(Type::REVOKE)
            && let Some(target) = protocol.key.as_option().and_then(|key| key.id.as_deref())
        {
            on_revoke(wa, &info.source, target).await;
        }
        return;
    }
    let source = &info.source;
    let sender = if source.is_from_me {
        String::new()
    } else {
        source.sender.to_non_ad_string()
    };
    if let Some(alt) = source
        .sender_alt
        .as_ref()
        .filter(|alt| alt.is_pn() && source.sender.is_lid())
    {
        wa.store.set_alias(&alt.to_non_ad_string(), &sender).ok();
    }
    let post = Post {
        id: info.id.as_ref(),
        sender: &sender,
        push_name: &info.push_name,
        from_me: source.is_from_me,
        ts,
    };
    if keep(wa, &post, message) {
        let id = info.id.to_string();
        if media::fetch_unasked(message) {
            let (wa, id) = (Arc::clone(wa), id.clone());
            tokio::spawn(async move {
                media::fetch(&wa, STATUS_CHAT, &id, media::Ask::Unasked)
                    .await
                    .ok();
            });
        }
        told(wa, &id).await;
    }
}

async fn on_revoke(wa: &Wa, source: &MessageSource, target: &str) {
    let Ok(Some(post)) = wa.store.message(STATUS_CHAT, target) else {
        return;
    };
    if incoming::same_sender(&wa.store, &post, source) {
        gone(wa, target).await;
    }
}

pub(super) struct Post<'a> {
    pub(super) id: &'a str,
    pub(super) sender: &'a str,
    pub(super) push_name: &'a str,
    pub(super) from_me: bool,
    pub(super) ts: i64,
}

pub(super) fn keep(wa: &Wa, post: &Post, message: &wa::Message) -> bool {
    let Some((kind, text)) = incoming::summary(message) else {
        return false;
    };
    if !shown(kind) {
        return false;
    }
    let raw = codec::message_to_vec(message);
    let kept = Message {
        chat: STATUS_CHAT,
        id: post.id,
        sender: post.sender,
        sender_name: post.push_name,
        from_me: post.from_me,
        ts: post.ts,
        kind,
        text: &text,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: Some(&raw),
    };
    wa.store.add_message(kept, true, false).unwrap_or(false)
}

pub(super) async fn told(wa: &Wa, id: &str) {
    if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(STATUS_CHAT, id)) {
        bus.message(STATUS_CHAT, shown).await;
    }
}

pub(super) async fn gone(wa: &Wa, id: &str) {
    if wa.store.delete_message(STATUS_CHAT, id).unwrap_or(false)
        && let Some(bus) = wa.bus()
    {
        bus.deleted(STATUS_CHAT, id).await;
    }
}

pub(crate) async fn from_history(wa: &Wa, client: &Client, posts: &[wa::WebMessageInfo]) {
    use wa::web_message_info::Status;
    let mut kept = 0;
    for post in posts {
        let (Some(key), Some(message)) = (post.key.as_option(), post.message.as_option()) else {
            continue;
        };
        let Some(id) = key.id.as_deref() else {
            continue;
        };
        let ts = i64::try_from(post.message_timestamp.unwrap_or(0)).unwrap_or(i64::MAX);
        if unix_now() - ts > LASTS {
            continue;
        }
        let from_me = key.from_me == Some(true);
        let sender = match key.participant.as_deref().or(post.participant.as_deref()) {
            _ if from_me => String::new(),
            Some(sender) => wa.canon_str(client, sender).await,
            None => continue,
        };
        let kept_post = Post {
            id,
            sender: &sender,
            push_name: post.push_name.as_deref().unwrap_or(""),
            from_me,
            ts,
        };
        if keep(wa, &kept_post, message) {
            kept += 1;
            if !from_me
                && post
                    .status
                    .is_some_and(|s| matches!(s, Status::READ | Status::PLAYED))
            {
                wa.store.set_seen(STATUS_CHAT, id).ok();
            }
        }
    }
    if kept > 0 {
        info!("history: {kept} Status posts");
    }
}

pub(crate) async fn seen_elsewhere(wa: &Wa, ids: &[String]) {
    for id in ids {
        if wa.store.set_seen(STATUS_CHAT, id).unwrap_or(false) {
            told(wa, id).await;
        }
    }
}

pub(crate) fn saw_ours(wa: &Wa, viewer: &str, ids: &[String], what: u32, at: i64) {
    for id in ids {
        wa.store
            .add_receipt(
                STATUS_CHAT,
                id,
                ReceiptMark {
                    who: viewer,
                    what,
                    ts: at,
                },
            )
            .ok();
    }
}

pub(crate) async fn view(wa: &Wa, id: &str) -> Result<()> {
    let post = wa
        .store
        .message(STATUS_CHAT, id)?
        .ok_or_else(|| anyhow!("no such Status post"))?;
    if post.me || post.status >= status::READ {
        return Ok(());
    }
    let client = wa.client()?;
    if !receipts_off(client).await? {
        let poster: Jid = post
            .sender
            .parse()
            .map_err(|e| anyhow!("{}: {e}", post.sender))?;
        client
            .mark_as_read(&Jid::status_broadcast(), Some(&poster), &[id])
            .await?;
    }
    if wa.store.set_seen(STATUS_CHAT, id)? {
        told(wa, id).await;
    }
    Ok(())
}

async fn receipts_off(client: &Client) -> Result<bool> {
    use whatsapp_rust::wacore::iq::privacy::{PrivacyCategory, PrivacyValue};
    static KNOWN: LazyLock<Mutex<Option<(bool, Instant)>>> = LazyLock::new(|| Mutex::new(None));
    let known = *lock(&KNOWN);
    if let Some((off, when)) = known
        && when.elapsed() < RECEIPTS_FOR
    {
        return Ok(off);
    }
    match client.fetch_privacy_settings().await {
        Ok(settings) => {
            let off = settings
                .get(&PrivacyCategory::ReadReceipts)
                .is_some_and(|s| s.value == PrivacyValue::None);
            *lock(&KNOWN) = Some((off, Instant::now()));
            Ok(off)
        }
        Err(e) => known
            .map(|(off, _)| off)
            .ok_or_else(|| anyhow!("privacy settings: {e}")),
    }
}

pub(crate) fn sweep(wa: Arc<Wa>) {
    tokio::spawn(async move {
        loop {
            match wa.store.forget_before(STATUS_CHAT, unix_now() - LASTS) {
                Ok(files) => {
                    for file in files
                        .iter()
                        .filter(|f| f.starts_with(&*wa.media.to_string_lossy()))
                    {
                        fs::remove_file(file).ok();
                    }
                }
                Err(e) => warn!("clearing old Status posts: {e}"),
            }
            tokio::time::sleep(SWEEP).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::whatsapp::bot;

    const ALICE: &str = "111@lid";
    const BOB: &str = "222@lid";

    fn posted_by_alice(wa: &Wa) {
        let post = Post {
            id: "p1",
            sender: ALICE,
            push_name: "Alice",
            from_me: false,
            ts: 1,
        };
        assert!(keep(wa, &post, &wa::Message::text("hello")));
    }

    fn from(sender: &str) -> MessageSource {
        MessageSource {
            chat: Jid::status_broadcast(),
            sender: sender.parse().unwrap(),
            ..MessageSource::default()
        }
    }

    #[tokio::test]
    async fn only_its_poster_takes_a_status_back() {
        let (wa, dir) = Wa::for_tests("status-revoke");
        posted_by_alice(&wa);
        on_revoke(&wa, &from(BOB), "p1").await;
        assert!(wa.store.message(STATUS_CHAT, "p1").unwrap().is_some());
        on_revoke(&wa, &from(ALICE), "p1").await;
        assert!(wa.store.message(STATUS_CHAT, "p1").unwrap().is_none());
        fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_status_opened_offline_stays_new_until_its_poster_can_be_told() {
        let (wa, dir) = Wa::for_tests("status-offline");
        posted_by_alice(&wa);
        assert!(view(&wa, "p1").await.is_err());
        let post = wa.store.message(STATUS_CHAT, "p1").unwrap().unwrap();
        assert!(post.status < status::READ);
        fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn read_receipts_do_not_count_as_off_while_the_setting_is_unknown() {
        let (wa, dir) = Wa::for_tests("status-privacy");
        let never_connected = bot::build(&wa).await.unwrap().client();
        assert!(receipts_off(&never_connected).await.is_err());
        fs::remove_dir_all(dir).ok();
    }
}
