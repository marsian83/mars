use crate::clock::unix_now;
use crate::lock::lock;
use std::fs;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use log::{info, warn};
use whatsapp_rust::Client;
use whatsapp_rust::features::{StatusPrivacySetting, StatusSendOptions};
use whatsapp_rust::prelude::*;
use whatsapp_rust::waproto::codec;
use whatsapp_rust::waproto::whatsapp as wa;

use super::{Wa, incoming, media};
use crate::store::{Message, ReceiptMark, STATUS_CHAT, status};

pub(super) const LASTS: i64 = 24 * 3600;
const SWEEP: Duration = Duration::from_mins(30);
const RECEIPTS_FOR: Duration = Duration::from_mins(10);

fn shown(kind: &str) -> bool {
    matches!(kind, "text" | "image" | "video" | "voice" | "audio")
}

pub(super) async fn on_post(wa: &Arc<Wa>, info: &MessageInfo, message: &wa::Message) {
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
            gone(wa, target).await;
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

struct Post<'a> {
    id: &'a str,
    sender: &'a str,
    push_name: &'a str,
    from_me: bool,
    ts: i64,
}

fn own_post(id: &str) -> Post<'_> {
    Post {
        id,
        sender: "",
        push_name: "",
        from_me: true,
        ts: unix_now(),
    }
}

fn keep(wa: &Wa, post: &Post, message: &wa::Message) -> bool {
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

async fn told(wa: &Wa, id: &str) {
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

pub(super) async fn from_history(wa: &Wa, client: &Client, posts: &[wa::WebMessageInfo]) {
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

pub(super) async fn seen_elsewhere(wa: &Wa, ids: &[String]) {
    for id in ids {
        if wa.store.set_seen(STATUS_CHAT, id).unwrap_or(false) {
            told(wa, id).await;
        }
    }
}

pub(super) fn saw_ours(wa: &Wa, viewer: &str, ids: &[String], what: u32, at: i64) {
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

pub(super) async fn view(wa: &Wa, id: &str) -> Result<()> {
    let post = wa
        .store
        .message(STATUS_CHAT, id)?
        .ok_or_else(|| anyhow!("no such Status post"))?;
    if post.me || !wa.store.set_seen(STATUS_CHAT, id)? {
        return Ok(());
    }
    told(wa, id).await;
    let client = wa.client()?;
    if receipts_off(client).await {
        return Ok(());
    }
    let poster: Jid = post
        .sender
        .parse()
        .map_err(|e| anyhow!("{}: {e}", post.sender))?;
    client
        .mark_as_read(&Jid::status_broadcast(), Some(&poster), &[id])
        .await?;
    Ok(())
}

async fn receipts_off(client: &Client) -> bool {
    use whatsapp_rust::wacore::iq::privacy::{PrivacyCategory, PrivacyValue};
    static KNOWN: LazyLock<Mutex<Option<(bool, Instant)>>> = LazyLock::new(|| Mutex::new(None));
    if let Some((off, when)) = *lock(&KNOWN)
        && when.elapsed() < RECEIPTS_FOR
    {
        return off;
    }
    let off = match client.fetch_privacy_settings().await {
        Ok(settings) => settings
            .get(&PrivacyCategory::ReadReceipts)
            .is_some_and(|s| s.value == PrivacyValue::None),
        Err(e) => {
            warn!("privacy settings: {e}");
            return true;
        }
    };
    *lock(&KNOWN) = Some((off, Instant::now()));
    off
}

fn audience(wa: &Wa, client: &Client) -> Result<(Vec<Jid>, StatusPrivacySetting)> {
    use wa::sync_action_value::status_privacy_action::StatusDistributionMode as Mode;
    let Some(chosen) = client.status().audience() else {
        bail!(
            "who sees your Status isn't known here yet: open Settings → Privacy → Status on your phone once"
        );
    };
    let mode = chosen.modes.first().copied().or(chosen.mode);
    let is = |wanted: Mode| mode.is_some_and(|m| m == wanted);
    let listed: std::collections::HashSet<String> = chosen.user_jid.iter().cloned().collect();
    let named = |id: &str| {
        listed.contains(id)
            || wa
                .store
                .other_id(id)
                .is_some_and(|other| listed.contains(&other))
    };
    let (ids, setting): (Vec<String>, _) = if is(Mode::ALLOW_LIST) {
        (chosen.user_jid.clone(), StatusPrivacySetting::AllowList)
    } else if is(Mode::DENY_LIST) {
        (
            wa.store
                .contacts()?
                .into_iter()
                .filter(|id| !named(id))
                .collect(),
            StatusPrivacySetting::DenyList,
        )
    } else if mode.is_none() || is(Mode::CONTACTS) {
        (wa.store.contacts()?, StatusPrivacySetting::Contacts)
    } else {
        bail!(
            "your Status goes to a list this laptop can't post to (close friends, a custom list): post it from your phone"
        );
    };
    let people: Vec<Jid> = ids
        .iter()
        .filter_map(|id| id.parse().ok())
        .filter(|jid: &Jid| jid.is_pn() || jid.is_lid())
        .collect();
    if people.is_empty() {
        bail!("nobody would see it: your address book hasn't reached this laptop");
    }
    Ok((people, setting))
}

pub(super) async fn post_text(wa: &Wa, text: &str, background: u32) -> Result<String> {
    use wa::message::extended_text_message::FontType;
    let text = text.trim();
    if text.is_empty() {
        bail!("nothing to post");
    }
    let client = wa.client()?;
    let (people, setting) = audience(wa, client)?;
    let argb = 0xFF00_0000 | (background & 0x00FF_FFFF);
    let sent = client
        .status()
        .send_text(
            text,
            argb,
            FontType::SYSTEM,
            &people,
            StatusSendOptions::default().with_privacy(setting),
        )
        .await
        .map_err(|e| anyhow!("{e}"))?;
    let id = sent.message_id.to_string();
    let mut message = wa::Message::default();
    let mut extended = wa::message::ExtendedTextMessage::default();
    extended.text = Some(text.to_string());
    extended.background_argb = Some(argb);
    extended.font = Some(FontType::SYSTEM);
    message.extended_text_message = extended.into();
    keep(wa, &own_post(&id), &message);
    info!("posted a Status ({} people)", people.len());
    told(wa, &id).await;
    Ok(id)
}

pub(super) async fn post_file(wa: &Wa, path: &str, caption: &str) -> Result<String> {
    let client = wa.client()?;
    let (people, setting) = audience(wa, client)?;
    let (message, kind, _name) = media::file_message(client, path, caption).await?;
    if !matches!(kind, "image" | "video") {
        bail!("a Status is a photo or a video (JPEG, PNG or MP4)");
    }
    let sent = client
        .status()
        .send_raw(
            message.clone(),
            &people,
            StatusSendOptions::default().with_privacy(setting),
        )
        .await
        .map_err(|e| anyhow!("{e}"))?;
    let id = sent.message_id.to_string();
    keep(wa, &own_post(&id), &message);
    wa.store.set_media(STATUS_CHAT, &id, path)?;
    info!("posted a Status {kind} ({} people)", people.len());
    told(wa, &id).await;
    Ok(id)
}

pub(super) async fn delete(wa: &Wa, id: &str) -> Result<()> {
    let post = wa
        .store
        .message(STATUS_CHAT, id)?
        .ok_or_else(|| anyhow!("no such Status post"))?;
    if !post.me {
        bail!("only your own Status can be deleted");
    }
    let client = wa.client()?;
    let (people, setting) = audience(wa, client)?;
    client
        .status()
        .revoke(
            MessageId::new(id).map_err(|e| anyhow!("{e}"))?,
            &people,
            StatusSendOptions::default().with_privacy(setting),
        )
        .await
        .map_err(|e| anyhow!("{e}"))?;
    gone(wa, id).await;
    Ok(())
}

pub(super) fn sweep(wa: Arc<Wa>) {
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

const MUTED_KEY: &str = "status_muted";

pub(super) fn muted(wa: &Wa) -> Vec<String> {
    wa.store
        .meta(MUTED_KEY)
        .map(|kept| kept.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

static MUTING: Mutex<()> = Mutex::new(());

pub(super) fn set_muted(wa: &Wa, ids: &[String], muted: bool) {
    let _one = lock(&MUTING);
    let mut all = self::muted(wa);
    all.retain(|one| !ids.contains(one));
    if muted {
        all.extend(ids.iter().cloned());
    }
    all.sort();
    all.dedup();
    if let Err(e) = wa.store.set_meta(MUTED_KEY, &all.join("\n")) {
        warn!("keeping the muted Status list: {e}");
    }
}

pub(super) async fn ids_of(client: &Client, jid: &Jid) -> Vec<String> {
    let jid = jid.to_non_ad();
    let mut ids = vec![jid.to_string()];
    if let Ok(Some(entry)) = client.get_lid_pn_entry(&jid).await {
        for other in [Jid::lid(&*entry.lid), Jid::pn(&*entry.phone_number)] {
            if !ids.contains(&other.to_string()) {
                ids.push(other.to_string());
            }
        }
    }
    ids
}

pub(super) async fn mute(wa: &Wa, sender: &str, muted: bool) -> Result<()> {
    let jid: Jid = sender
        .parse()
        .map_err(|e| anyhow!("bad id {sender}: {e}"))?;
    let client = wa.client()?;
    client
        .chat_actions()
        .set_user_status_mute(&jid, muted)
        .await
        .map_err(|e| anyhow!("{e}"))?;
    set_muted(wa, &ids_of(client, &jid).await, muted);
    Ok(())
}
