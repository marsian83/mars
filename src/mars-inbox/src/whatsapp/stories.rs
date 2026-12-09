//! Status: what people post for a day (a line on a colour, a photo, a video, a voice note),
//! and ours. Kept as messages of their own chat (STATUS_CHAT, in no chat list), so they are
//! fetched, shown and deleted as messages are; gone a day after they were posted.
//!
//! Seen: one of theirs is marked seen when it's looked at (here, or on the phone), and they
//! are told, unless your read receipts are off (as WhatsApp does: then neither side learns
//! who saw what). Ours: posted to whom the phone's Status privacy says (the people in the
//! address book, all or some), and who saw it comes back as receipts (MessageInfo).

use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use log::{info, warn};
use whatsapp_rust::Client;
use whatsapp_rust::features::{StatusPrivacySetting, StatusSendOptions};
use whatsapp_rust::prelude::*;
use whatsapp_rust::waproto::codec;
use whatsapp_rust::waproto::whatsapp as wa;

use super::{Wa, incoming, media, now_secs};
use crate::store::{Message, STATUS_CHAT, status};

/// How long a post lasts.
pub const LASTS: i64 = 24 * 3600;
/// How often the ones past it are cleared away.
const SWEEP: Duration = Duration::from_secs(30 * 60);
/// How long the read receipts setting is trusted before it's asked again.
const RECEIPTS_FOR: Duration = Duration::from_secs(10 * 60);

/// Only what Status shows is kept of it.
fn shown(kind: &str) -> bool {
    matches!(kind, "text" | "image" | "video" | "voice" | "audio")
}

/// A post (or a post's deletion) as it arrives.
pub async fn on_post(
    wa: &Arc<Wa>,
    client: &Arc<Client>,
    info: &MessageInfo,
    message: &wa::Message,
) {
    let ts = info.timestamp.timestamp();
    if now_secs() - ts > LASTS {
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
        let _ = wa.store.set_alias(&alt.to_non_ad_string(), &sender);
    }
    if keep(
        wa,
        info.id.as_ref(),
        &sender,
        &info.push_name,
        source.is_from_me,
        ts,
        message,
    ) {
        let id = info.id.to_string();
        // a photo is fetched now, as the phone does: there when the post is looked at
        if media::fetch_unasked(message) {
            let (wa, id) = (wa.clone(), id.clone());
            tokio::spawn(async move {
                let _ = media::fetch(&wa, STATUS_CHAT, &id, media::Ask::Unasked).await;
            });
        }
        let _ = client; // (the client is the caller's; nothing more is asked of it here)
        told(wa, &id).await;
    }
}

/// Keeps a post; false when it isn't one Status shows, or we had it.
fn keep(
    wa: &Wa,
    id: &str,
    sender: &str,
    push_name: &str,
    from_me: bool,
    ts: i64,
    message: &wa::Message,
) -> bool {
    let Some((kind, text)) = incoming::summary(message) else {
        return false;
    };
    if !shown(kind) {
        return false;
    }
    let raw = codec::message_to_vec(message);
    let kept = Message {
        chat: STATUS_CHAT,
        id,
        sender,
        sender_name: push_name,
        from_me,
        ts,
        kind,
        text: &text,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: Some(&raw),
    };
    wa.store.add_message(&kept, true, false).unwrap_or(false)
}

/// The shell is told of a post (new, or changed: seen, fetched).
async fn told(wa: &Wa, id: &str) {
    if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(STATUS_CHAT, id)) {
        bus.message(STATUS_CHAT, shown).await;
    }
}

/// A post is no more (deleted by whoever posted it).
pub async fn gone(wa: &Wa, id: &str) {
    if wa.store.delete_message(STATUS_CHAT, id).unwrap_or(false)
        && let Some(bus) = wa.bus()
    {
        bus.deleted(STATUS_CHAT, id).await;
    }
}

/// The posts history brought (the day's, as the phone has them).
pub async fn from_history(wa: &Wa, client: &Client, posts: &[wa::WebMessageInfo]) {
    let mut kept = 0;
    for post in posts {
        let (Some(key), Some(message)) = (post.key.as_option(), post.message.as_option()) else {
            continue;
        };
        let Some(id) = key.id.as_deref() else {
            continue;
        };
        let ts = post.message_timestamp.unwrap_or(0) as i64;
        if now_secs() - ts > LASTS {
            continue;
        }
        let from_me = key.from_me == Some(true);
        let sender = match key.participant.as_deref().or(post.participant.as_deref()) {
            _ if from_me => String::new(),
            Some(sender) => wa.canon_str(client, sender).await,
            None => continue,
        };
        if keep(
            wa,
            id,
            &sender,
            post.push_name.as_deref().unwrap_or(""),
            from_me,
            ts,
            message,
        ) {
            kept += 1;
            // (seen on the phone already: the history says so)
            use wa::web_message_info::Status;
            if !from_me
                && post
                    .status
                    .is_some_and(|s| matches!(s, Status::READ | Status::PLAYED))
            {
                let _ = wa.store.set_seen(STATUS_CHAT, id);
            }
        }
    }
    if kept > 0 {
        info!("history: {kept} Status posts");
    }
}

/// Their post was seen on the phone (or another of your devices).
pub async fn seen_elsewhere(wa: &Wa, ids: &[String]) {
    for id in ids {
        if wa.store.set_seen(STATUS_CHAT, id).unwrap_or(false) {
            told(wa, id).await;
        }
    }
}

/// Someone saw (or played) a post of ours.
pub fn saw_ours(wa: &Wa, viewer: &str, ids: &[String], what: u32, at: i64) {
    for id in ids {
        let _ = wa.store.add_receipt(STATUS_CHAT, id, viewer, what, at);
    }
}

/// Their post looked at here: kept as seen, and they're told (unless read receipts are off).
pub async fn view(wa: &Wa, id: &str) -> Result<()> {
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

/// Your read receipts are off (asked of the server, then trusted a while).
async fn receipts_off(client: &Client) -> bool {
    use whatsapp_rust::wacore::iq::privacy::{PrivacyCategory, PrivacyValue};
    static KNOWN: LazyLock<Mutex<Option<(bool, Instant)>>> = LazyLock::new(|| Mutex::new(None));
    if let Some((off, when)) = *KNOWN.lock().unwrap()
        && when.elapsed() < RECEIPTS_FOR
    {
        return off;
    }
    let off = match client.fetch_privacy_settings().await {
        Ok(settings) => settings
            .get(&PrivacyCategory::ReadReceipts)
            .is_some_and(|s| s.value == PrivacyValue::None),
        Err(e) => {
            // not known: as if off (nobody is told something you may have chosen not to tell)
            warn!("privacy settings: {e}");
            return true;
        }
    };
    *KNOWN.lock().unwrap() = Some((off, Instant::now()));
    off
}

/// Whom a post of ours goes to, as the phone's Status privacy says.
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
    // a listed person may be listed by either of their ids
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

/// Posts a line on a colour (background: 0xRRGGBB). Returns its id.
pub async fn post_text(wa: &Wa, text: &str, background: u32) -> Result<String> {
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
    keep(wa, &id, "", "", true, now_secs(), &message);
    info!("posted a Status ({} people)", people.len());
    told(wa, &id).await;
    Ok(id)
}

/// Posts a photo or a video from disk, with a caption. Returns its id.
pub async fn post_file(wa: &Wa, path: &str, caption: &str) -> Result<String> {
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
    keep(wa, &id, "", "", true, now_secs(), &message);
    // it's on disk already: shown from where it is
    wa.store.set_media(STATUS_CHAT, &id, path)?;
    info!("posted a Status {kind} ({} people)", people.len());
    told(wa, &id).await;
    Ok(id)
}

/// Deletes a post of ours, for everyone it went to.
pub async fn delete(wa: &Wa, id: &str) -> Result<()> {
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
            whatsapp_rust::MessageId::new(id).map_err(|e| anyhow!("{e}"))?,
            &people,
            StatusSendOptions::default().with_privacy(setting),
        )
        .await
        .map_err(|e| anyhow!("{e}"))?;
    gone(wa, id).await;
    Ok(())
}

/// Clears away what's past a day, now and every so often.
pub fn sweep(wa: Arc<Wa>) {
    tokio::spawn(async move {
        loop {
            match wa.store.forget_before(STATUS_CHAT, now_secs() - LASTS) {
                Ok(files) => {
                    for file in files
                        .iter()
                        .filter(|f| f.starts_with(&*wa.media.to_string_lossy()))
                    {
                        let _ = std::fs::remove_file(file);
                    }
                }
                Err(e) => warn!("clearing old Status posts: {e}"),
            }
            tokio::time::sleep(SWEEP).await;
        }
    });
}

// ── muted: someone's Status kept out of the list (WhatsApp's "Mute status updates") ──

const MUTED_KEY: &str = "status_muted";

/// Whose Status is muted, by id.
pub fn muted(wa: &Wa) -> Vec<String> {
    wa.store
        .meta(MUTED_KEY)
        .map(|kept| kept.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

static MUTING: Mutex<()> = Mutex::new(()); // (one change to the list at a time: none lost)

/// Kept here: someone's Status muted, or not (as the phone or this computer said), under
/// each of their ids: their posts may come under either (a number, or the hidden one).
pub fn set_muted(wa: &Wa, ids: &[String], muted: bool) {
    let _one = MUTING.lock().unwrap();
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

/// Both of someone's ids (as given, and the other where the account knows it).
pub async fn ids_of(client: &Client, jid: &Jid) -> Vec<String> {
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

/// `sender`'s Status muted or shown again, on every device.
pub async fn mute(wa: &Wa, sender: &str, muted: bool) -> Result<()> {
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
