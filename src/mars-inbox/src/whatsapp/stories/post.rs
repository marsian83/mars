use anyhow::{Result, anyhow, bail};
use log::info;
use whatsapp_rust::Client;
use whatsapp_rust::features::{StatusPrivacySetting, StatusSendOptions};
use whatsapp_rust::prelude::*;
use whatsapp_rust::waproto::whatsapp as wa;

use super::receive::{Post, gone, keep, told};
use crate::clock::unix_now;
use crate::store::STATUS_CHAT;
use crate::whatsapp::{Wa, media};

fn own_post(id: &str) -> Post<'_> {
    Post {
        id,
        sender: "",
        push_name: "",
        from_me: true,
        ts: unix_now(),
    }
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

pub(crate) async fn post_text(wa: &Wa, text: &str, background: u32) -> Result<String> {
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

pub(crate) async fn post_file(wa: &Wa, path: &str, caption: &str) -> Result<String> {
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

pub(crate) async fn delete(wa: &Wa, id: &str) -> Result<()> {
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
