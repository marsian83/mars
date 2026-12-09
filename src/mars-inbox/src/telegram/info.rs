//! A chat's details (a person's about and number, a group's description and members) and
//! what can be done to it from there: block, leave, the invite link, auto-delete, and a
//! group admin's changes. What Telegram itself says about a change (its "… renamed the
//! group" line) comes back as an update, like any message.

use std::future::Future;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use grammers_client::media::Photo;
use grammers_client::peer::{Participant, Peer, Role, User};
use grammers_client::{Client, InvocationError};
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types as tl;
use log::warn;

use super::{Tg, media, sync};
use crate::store::{ChatInfo, phone};

/// Details asked of Telegram stop being waited for after this long.
const LOOKUP: Duration = Duration::from_secs(15);
/// The most members listed for a group (a big one's first), and offered to mention.
const MEMBERS: usize = 200;

async fn timed<T>(what: &str, f: impl Future<Output = Result<T, InvocationError>>) -> Result<T> {
    tokio::time::timeout(LOOKUP, f)
        .await
        .map_err(|_| anyhow!("{what} didn't come"))?
        .map_err(|e| anyhow!("{e}"))
}

/// Telegram refuses a change to what is so already; that's no failure here.
fn unchanged(e: &InvocationError) -> bool {
    matches!(e, InvocationError::Rpc(rpc) if rpc.name.ends_with("_NOT_MODIFIED"))
}

/// The picture at full size, as a file beside the small one (fetched each time it's asked
/// for: the details are opened rarely, and a picture changes).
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
    let part = path.with_extension("part");
    match tokio::time::timeout(
        LOOKUP,
        client.download_media(&Photo::from_raw(photo), &part),
    )
    .await
    {
        Ok(Ok(())) if std::fs::rename(&part, &path).is_ok() => path.to_string_lossy().into_owned(),
        _ => {
            let _ = std::fs::remove_file(&part);
            String::new()
        }
    }
}

/// A group's or a channel's full description, as Telegram keeps it.
async fn full_chat(client: &Client, peer: PeerRef) -> Result<tl::types::messages::ChatFull> {
    let full = match peer.id.kind() {
        PeerKind::Chat => {
            timed(
                "the group's details",
                client.invoke(&tl::functions::messages::GetFullChat {
                    chat_id: peer.into(),
                }),
            )
            .await?
        }
        PeerKind::Channel => {
            timed(
                "the group's details",
                client.invoke(&tl::functions::channels::GetFullChannel {
                    channel: peer.into(),
                }),
            )
            .await?
        }
        PeerKind::User => bail!("a person's chat isn't a group"),
    };
    let tl::enums::messages::ChatFull::Full(full) = full;
    Ok(full)
}

/// A member's role as the details show it: "owner", "admin" or "member"; None for one who
/// isn't in it (left, or taken out).
fn role(participant: &Participant) -> Option<&'static str> {
    match participant.role {
        Role::Creator(_) => Some("owner"),
        Role::Admin(_) => Some("admin"),
        Role::Banned(_) | Role::Left(_) => None,
        _ => Some("member"),
    }
}

/// A group's members (the first `MEMBERS` of a big one), each one remembered by name.
async fn participants(
    tg: &Tg,
    client: &Client,
    peer: PeerRef,
) -> Result<Vec<(Participant, &'static str)>> {
    let mut found = Vec::new();
    let mut members = client.iter_participants(peer);
    while found.len() < MEMBERS {
        let Some(participant) = timed("the members", members.next()).await? else {
            break;
        };
        let Some(role) = role(&participant) else {
            continue;
        };
        sync::remember(tg, &Peer::User(participant.user.clone()));
        found.push((participant, role));
    }
    Ok(found)
}

fn is_me(tg: &Tg, user: &User) -> bool {
    user.is_self() || sync::chat_id(user.id()) == tg.me()
}

pub async fn info(tg: &Tg, chat: &str) -> Result<ChatInfo> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let known = tg.store.chat(chat)?.unwrap_or_default();
    let group = sync::is_group(peer.id);
    let mut out = ChatInfo {
        id: chat.to_string(),
        name: known.name,
        group,
        expiration: tg.store.expiration(chat),
        ..ChatInfo::default()
    };
    if !group {
        let tl::enums::users::UserFull::Full(full) = timed(
            "their details",
            client.invoke(&tl::functions::users::GetFullUser { id: peer.into() }),
        )
        .await?;
        let tl::enums::UserFull::Full(about) = full.full_user;
        out.about = about.about.unwrap_or_default();
        out.blocked = about.blocked;
        out.expiration = about
            .ttl_period
            .map_or(0, |s| u32::try_from(s).unwrap_or(0));
        let _ = tg.store.set_expiration(chat, false, out.expiration);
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
        // (the picture you gave them yourself comes first, as Telegram shows it)
        let photo = about
            .personal_photo
            .or(about.profile_photo)
            .or(about.fallback_photo);
        out.picture = full_picture(tg, client, chat, photo).await;
        return Ok(out);
    }

    let full = full_chat(client, peer).await?;
    let photo = match full.full_chat {
        tl::enums::ChatFull::Full(c) => {
            out.about = c.about;
            out.expiration = c.ttl_period.map_or(0, |s| u32::try_from(s).unwrap_or(0));
            c.chat_photo
        }
        tl::enums::ChatFull::ChannelFull(c) => {
            out.about = c.about;
            out.expiration = c.ttl_period.map_or(0, |s| u32::try_from(s).unwrap_or(0));
            Some(c.chat_photo)
        }
        tl::enums::ChatFull::CommunityFull(_) => None,
    };
    let _ = tg.store.set_expiration(chat, true, out.expiration);
    for raw in full.chats {
        match &raw {
            tl::enums::Chat::Chat(c) if sync::chat_id(PeerRef::from(&raw).id) == chat => {
                out.created = i64::from(c.date);
                out.admin = c.creator || c.admin_rights.is_some();
                if let Some(tl::enums::ChatBannedRights::Rights(rights)) = &c.default_banned_rights
                {
                    (out.announce, out.locked) = (rights.send_messages, rights.change_info);
                }
            }
            tl::enums::Chat::Channel(c) if sync::chat_id(PeerRef::from(&raw).id) == chat => {
                // (a channel's date is when you joined it: the day it was made only for its maker)
                out.created = if c.creator { i64::from(c.date) } else { 0 };
                out.admin = c.creator || c.admin_rights.is_some();
                out.announce = c.broadcast;
                if let Some(tl::enums::ChatBannedRights::Rights(rights)) = &c.default_banned_rights
                {
                    out.announce |= rights.send_messages;
                    out.locked = rights.change_info;
                }
            }
            _ => {}
        }
    }
    out.picture = full_picture(tg, client, chat, photo).await;

    // (a channel shows its members to its admins only)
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
            out.creator = name.clone();
        }
        out.members.push((id, name, role.to_string(), picture));
    }
    // admins first, then by name
    out.members.sort_by_key(|(_, name, role, _)| {
        (
            role == "member",
            name.starts_with(['~', '+']),
            name.to_lowercase(),
        )
    });
    Ok(out)
}

/// Whom a message in `chat` can mention, as (id, what to call them): a group's members but
/// you (the first `MEMBERS` of a big one), or the person of a chat with one.
pub async fn members(tg: &Tg, chat: &str) -> Result<Vec<(String, String)>> {
    let peer = sync::peer_ref(tg, chat).await?;
    if !sync::is_group(peer.id) {
        return Ok(vec![(chat.to_string(), tg.store.name_of(chat, "", true))]);
    }
    let client = tg.client()?;
    let mut found: Vec<(String, String)> = participants(tg, client, peer)
        .await?
        .into_iter()
        .filter(|(participant, _)| !is_me(tg, &participant.user))
        .map(|(participant, _)| {
            let id = sync::chat_id(participant.user.id());
            let name = tg.store.name_of(&id, "", true);
            (id, name)
        })
        .collect();
    found.sort_by_key(|(_, name)| (name.starts_with(['~', '+']), name.to_lowercase()));
    Ok(found)
}

pub async fn block(tg: &Tg, chat: &str, blocked: bool) -> Result<()> {
    let peer = sync::peer_ref(tg, chat).await?;
    if sync::is_group(peer.id) {
        bail!("a group can't be blocked");
    }
    let client = tg.client()?;
    if blocked {
        client
            .invoke(&tl::functions::contacts::Block {
                my_stories_from: false,
                id: peer.into(),
            })
            .await?;
    } else {
        client
            .invoke(&tl::functions::contacts::Unblock {
                my_stories_from: false,
                id: peer.into(),
            })
            .await?;
    }
    Ok(())
}

pub async fn leave(tg: &Tg, chat: &str) -> Result<()> {
    let peer = sync::peer_ref(tg, chat).await?;
    let client = tg.client()?;
    match peer.id.kind() {
        PeerKind::Channel => {
            client
                .invoke(&tl::functions::channels::LeaveChannel {
                    channel: peer.into(),
                })
                .await?;
        }
        PeerKind::Chat => {
            client
                .invoke(&tl::functions::messages::DeleteChatUser {
                    revoke_history: false,
                    chat_id: peer.into(),
                    user_id: tl::enums::InputUser::UserSelf,
                })
                .await?;
        }
        PeerKind::User => bail!("only a group can be left"),
    }
    tg.chat_changed(chat).await;
    Ok(())
}

/// The group's invite link (an admin's to ask for); `reset` revokes it for a new one.
pub async fn invite_link(tg: &Tg, chat: &str, reset: bool) -> Result<String> {
    let peer = sync::peer_ref(tg, chat).await?;
    if !sync::is_group(peer.id) {
        bail!("only a group has an invite link");
    }
    let client = tg.client()?;
    if !reset {
        let full = full_chat(client, peer).await?;
        let invite = match full.full_chat {
            tl::enums::ChatFull::Full(c) => c.exported_invite,
            tl::enums::ChatFull::ChannelFull(c) => c.exported_invite,
            tl::enums::ChatFull::CommunityFull(_) => None,
        };
        if let Some(tl::enums::ExportedChatInvite::ChatInviteExported(invite)) = invite
            && !invite.revoked
        {
            return Ok(invite.link);
        }
        // (a public group's link is its name: anyone in it may hand that on)
        let public = full.chats.iter().find_map(|raw| match raw {
            tl::enums::Chat::Channel(c) if sync::chat_id(PeerRef::from(raw).id) == chat => {
                c.username.clone()
            }
            _ => None,
        });
        if let Some(name) = public {
            return Ok(format!("https://t.me/{name}"));
        }
    }
    // (the group's main link, made anew: the one before it stops working)
    let made = timed(
        "the link",
        client.invoke(&tl::functions::messages::ExportChatInvite {
            legacy_revoke_permanent: true,
            request_needed: false,
            peer: peer.into(),
            expire_date: None,
            usage_limit: None,
            title: None,
            subscription_pricing: None,
        }),
    )
    .await?;
    match made {
        tl::enums::ExportedChatInvite::ChatInviteExported(invite) => Ok(invite.link),
        _ => bail!("Telegram gave no link"),
    }
}

/// Auto-delete for the chat: messages go after `seconds` (0: they stay).
pub async fn set_expiration(tg: &Tg, chat: &str, seconds: u32) -> Result<()> {
    let peer = sync::peer_ref(tg, chat).await?;
    let period = i32::try_from(seconds).map_err(|_| anyhow!("too long: {seconds} s"))?;
    let client = tg.client()?;
    client
        .invoke(&tl::functions::messages::SetHistoryTtl {
            peer: peer.into(),
            period,
        })
        .await?;
    tg.store
        .set_expiration(chat, sync::is_group(peer.id), seconds)?;
    tg.chat_changed(chat).await;
    Ok(())
}

/// A group admin's change to a member: "remove", "admin" (make one), "member" (no longer one).
pub async fn change_member(tg: &Tg, chat: &str, member: &str, what: &str) -> Result<()> {
    let peer = sync::peer_ref(tg, chat).await?;
    if !sync::is_group(peer.id) {
        bail!("only a group has members");
    }
    let who = sync::peer_ref(tg, member).await?;
    let client = tg.client()?;
    match what {
        "remove" => client.kick_participant(peer, who).await?,
        "admin" => {
            let channel = tg
                .store
                .chat(chat)?
                .is_some_and(|known| known.kind == "channel");
            client
                .set_admin_rights(peer, who)
                .change_info(true)
                .post_messages(channel)
                .edit_messages(channel)
                .delete_messages(true)
                .ban_users(true)
                .invite_users(true)
                .pin_messages(true)
                .manage_call(true)
                .await?
        }
        // (no rights at all: an admin no more)
        "member" => client.set_admin_rights(peer, who).await?,
        _ => bail!("unknown change {what:?}"),
    }
    Ok(())
}

/// A group's name (empty: as it is) and description (empty: none), changed by one who may.
pub async fn describe_group(tg: &Tg, chat: &str, subject: &str, description: &str) -> Result<()> {
    let peer = sync::peer_ref(tg, chat).await?;
    if !sync::is_group(peer.id) {
        bail!("only a group can be changed");
    }
    let client = tg.client()?;
    let subject = subject.trim();
    if !subject.is_empty() {
        let renamed = match peer.id.kind() {
            PeerKind::Chat => client
                .invoke(&tl::functions::messages::EditChatTitle {
                    chat_id: peer.into(),
                    title: subject.to_string(),
                })
                .await
                .map(drop),
            PeerKind::Channel => client
                .invoke(&tl::functions::channels::EditTitle {
                    channel: peer.into(),
                    title: subject.to_string(),
                })
                .await
                .map(drop),
            PeerKind::User => bail!("only a group can be renamed"),
        };
        match renamed {
            Err(e) if !unchanged(&e) => return Err(e.into()),
            _ => tg
                .store
                .describe_chat(chat, true, Some(subject), None, None, None)?,
        }
    }
    let about = tl::functions::messages::EditChatAbout {
        peer: peer.into(),
        about: description.trim().to_string(),
    };
    match client.invoke(&about).await {
        Err(e) if !unchanged(&e) => return Err(e.into()),
        _ => {}
    }
    tg.chat_changed(chat).await;
    Ok(())
}
