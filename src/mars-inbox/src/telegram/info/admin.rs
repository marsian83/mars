use anyhow::{Result, anyhow, bail};
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types as tl;

use super::lookup::{full_chat, is_me, participants, timed, unchanged};
use crate::store::ChatFacts;
use crate::telegram::{Tg, sync};

pub(crate) async fn members(tg: &Tg, chat: &str) -> Result<Vec<(String, String)>> {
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

pub(crate) async fn block(tg: &Tg, chat: &str, blocked: bool) -> Result<()> {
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

pub(crate) async fn leave(tg: &Tg, chat: &str) -> Result<()> {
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

pub(crate) async fn invite_link(tg: &Tg, chat: &str, reset: bool) -> Result<String> {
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
        tl::enums::ExportedChatInvite::ChatInvitePublicJoinRequests => {
            bail!("Telegram gave no link")
        }
    }
}

pub(crate) async fn set_expiration(tg: &Tg, chat: &str, seconds: u32) -> Result<()> {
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

pub(crate) async fn change_member(tg: &Tg, chat: &str, member: &str, what: &str) -> Result<()> {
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
                .await?;
        }
        "member" => client.set_admin_rights(peer, who).await?,
        _ => bail!("unknown change {what:?}"),
    }
    Ok(())
}

pub(crate) async fn describe_group(
    tg: &Tg,
    chat: &str,
    subject: &str,
    description: &str,
) -> Result<()> {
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
                .describe_chat(chat, true, ChatFacts::named(Some(subject)))?,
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
