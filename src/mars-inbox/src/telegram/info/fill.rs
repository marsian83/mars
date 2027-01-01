use anyhow::Result;
use grammers_client::Client;
use grammers_client::media::Photo;
use grammers_client::peer::{Peer, User};
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;
use log::warn;

use super::lookup::{LOOKUP, full_chat, is_me, participants, timed};
use crate::file_name::Part;
use crate::store::{ChatInfo, phone};
use crate::telegram::{Tg, media, sync};

async fn full_picture(
    tg: &Tg,
    client: &Client,
    chat: &str,
    photo: Option<tl::enums::Photo>,
) -> String {
    let Some(photo @ tl::enums::Photo::Photo(_)) = photo else {
        return String::new();
    };
    let path = tg.pictures.join(format!("{chat}.full.jpg"));
    let part = Part::of(&path);
    match tokio::time::timeout(
        LOOKUP,
        client.download_media(&Photo::from_raw(photo), &part.path),
    )
    .await
    {
        Ok(Ok(())) if part.put_in_place(&path).is_ok() => path.to_string_lossy().into_owned(),
        _ => String::new(),
    }
}

pub(crate) async fn info(tg: &Tg, chat: &str) -> Result<ChatInfo> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let known = tg.store.chat(chat)?.unwrap_or_default();
    let group = sync::is_group(peer.id);
    let mut out = ChatInfo {
        id: chat.to_string(),
        name: known.name,
        group,
        expiration: Some(tg.store.expiration(chat)),
        ..ChatInfo::default()
    };
    if group {
        fill_group(tg, client, chat, peer, &mut out).await?;
    } else {
        fill_person(tg, client, chat, peer, &mut out).await?;
    }
    Ok(out)
}

fn period_seconds(period: Option<i32>) -> u32 {
    period.map_or(0, |s| u32::try_from(s).unwrap_or(0))
}

async fn fill_person(
    tg: &Tg,
    client: &Client,
    chat: &str,
    peer: PeerRef,
    out: &mut ChatInfo,
) -> Result<()> {
    let tl::enums::users::UserFull::Full(full) = timed(
        "their details",
        client.invoke(&tl::functions::users::GetFullUser { id: peer.into() }),
    )
    .await?;
    let tl::enums::UserFull::Full(about) = full.full_user;
    out.about = about.about.unwrap_or_default();
    out.blocked = about.blocked;
    let seconds = period_seconds(about.ttl_period);
    out.expiration = Some(seconds);
    tg.store.set_expiration(chat, false, seconds).ok();
    for raw in full.users {
        let user = User::from_raw(client, raw);
        if sync::chat_id(user.id()) != chat {
            continue;
        }
        if let Some(number) = user.phone().filter(|n| !n.is_empty()) {
            out.number = phone(number.trim_start_matches('+'));
        }
        sync::remember(tg, &Peer::User(user));
    }
    let photo = about
        .personal_photo
        .or(about.profile_photo)
        .or(about.fallback_photo);
    out.picture = full_picture(tg, client, chat, photo).await;
    Ok(())
}

async fn fill_group(
    tg: &Tg,
    client: &Client,
    chat: &str,
    peer: PeerRef,
    out: &mut ChatInfo,
) -> Result<()> {
    let full = full_chat(client, peer).await?;
    let photo = match full.full_chat {
        tl::enums::ChatFull::Full(c) => {
            out.about = c.about;
            out.expiration = Some(period_seconds(c.ttl_period));
            c.chat_photo
        }
        tl::enums::ChatFull::ChannelFull(c) => {
            out.about = c.about;
            out.expiration = Some(period_seconds(c.ttl_period));
            Some(c.chat_photo)
        }
        tl::enums::ChatFull::CommunityFull(_) => None,
    };
    if let Some(seconds) = out.expiration {
        tg.store.set_expiration(chat, true, seconds).ok();
    }
    for raw in &full.chats {
        read_group_chat(chat, raw, out);
    }
    out.picture = full_picture(tg, client, chat, photo).await;
    add_members(tg, client, chat, peer, out).await;
    Ok(())
}

fn read_group_chat(chat: &str, raw: &tl::enums::Chat, out: &mut ChatInfo) {
    match raw {
        tl::enums::Chat::Chat(c) if sync::chat_id(PeerRef::from(raw).id) == chat => {
            out.created = i64::from(c.date);
            out.admin = c.creator || c.admin_rights.is_some();
            if let Some(tl::enums::ChatBannedRights::Rights(rights)) = &c.default_banned_rights {
                (out.announce, out.locked) = (rights.send_messages, rights.change_info);
            }
        }
        tl::enums::Chat::Channel(c) if sync::chat_id(PeerRef::from(raw).id) == chat => {
            out.created = if c.creator { i64::from(c.date) } else { 0 };
            out.admin = c.creator || c.admin_rights.is_some();
            out.announce = c.broadcast;
            if let Some(tl::enums::ChatBannedRights::Rights(rights)) = &c.default_banned_rights {
                out.announce |= rights.send_messages;
                out.locked = rights.change_info;
            }
        }
        _ => {}
    }
}

async fn add_members(tg: &Tg, client: &Client, chat: &str, peer: PeerRef, out: &mut ChatInfo) {
    let found = match participants(tg, client, peer).await {
        Ok(found) => found,
        Err(e) => {
            warn!("{chat}'s members: {e}");
            Vec::new()
        }
    };
    for (participant, role) in found {
        let id = sync::chat_id(participant.user.id());
        let picture = media::cached_picture(&tg.pictures, &id);
        if is_me(tg, &participant.user) {
            out.admin |= role != "member";
            if role == "owner" {
                out.creator = "you".to_string();
            }
            out.members
                .push((id, "You".to_string(), format!("you {role}"), picture));
            continue;
        }
        let name = tg.store.name_of(&id, "", true);
        if role == "owner" {
            out.creator.clone_from(&name);
        }
        out.members.push((id, name, role.to_string(), picture));
    }
    out.members.sort_by_key(|(_, name, role, _)| {
        (
            role == "member",
            name.starts_with(['~', '+']),
            name.to_lowercase(),
        )
    });
}
