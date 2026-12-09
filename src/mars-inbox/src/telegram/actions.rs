use crate::clock::unix_now;
use std::time::Duration;

use anyhow::{Result, anyhow};
use grammers_client::Client;
use grammers_client::message::InputReactions;
use grammers_session::types::PeerKind;
use grammers_tl_types as tl;
use log::warn;
use tokio::sync::oneshot;

use super::tg::{EXIT_LOGGED_OUT, PAGE};
use super::topics::TopicPage;
use super::{Tg, folders, format, incoming, sync, topics};
use crate::bus::unmarked_emoji;
use crate::lock::lock;
use crate::store::ChatFacts;

const EXIT_DELAY: Duration = Duration::from_millis(300);
const PHOTO_EXTENSIONS: [&str; 4] = [".jpg", ".jpeg", ".png", ".webp"];

async fn input_peer<'a>(tg: &'a Tg, chat: &str) -> Result<(&'a Client, tl::enums::InputPeer)> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    Ok((client, peer.into()))
}

pub(super) async fn send_file(tg: &Tg, chat: &str, path: &str, caption: &str) -> Result<String> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let uploaded = client.upload_file(path).await?;
    let lower = path.to_lowercase();
    let photo = PHOTO_EXTENSIONS.iter().any(|ext| lower.ends_with(ext));
    let message = format::input(caption).reply_to(tg.reply_in(chat, ""));
    let message = if photo {
        message.photo(uploaded)
    } else {
        message.document(uploaded)
    };
    let sent = client.send_message(peer, message).await?;
    Ok(tg.sent(&sent).await)
}

pub(super) async fn mark_read(tg: &Tg, chat: &str) -> Result<()> {
    tg.store.set_read(chat)?;
    tg.notes.forget(chat).await;
    tg.chat_changed(chat).await;
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    client.mark_as_read(peer).await?;
    Ok(())
}

fn topic_page_limit() -> i32 {
    i32::try_from(PAGE).unwrap_or(i32::MAX)
}

pub(super) async fn more_history(tg: &Tg, chat: &str) -> Result<()> {
    let client = tg.client()?;
    if let Some(topic) = tg.topic_in(chat) {
        let before = tg.store.oldest_in_topic(chat, topic, |raw| {
            sync::decode(raw).map(|m| topics::topic_of(&m))
        });
        let wanted = TopicPage {
            topic,
            before,
            limit: topic_page_limit(),
        };
        if topics::page(tg, client, chat, wanted).await? > 0 {
            tg.history_changed(chat).await;
        }
        return Ok(());
    }
    let (_, oldest) = tg.store.oldest(chat)?;
    let before = oldest
        .and_then(|(id, _, _)| id.parse::<i32>().ok())
        .unwrap_or(0);
    if sync::page(tg, client, chat, before, PAGE).await? > 0 {
        tg.history_changed(chat).await;
    }
    Ok(())
}

pub(super) async fn viewing_topic(tg: &Tg, chat: &str, topic: u32) -> Result<()> {
    *lock(&tg.topic) = (topic > 0).then(|| (chat.to_string(), topic));
    if topic == 0 {
        return Ok(());
    }
    let wanted = TopicPage {
        topic,
        before: 0,
        limit: topic_page_limit(),
    };
    if topics::page(tg, tg.client()?, chat, wanted).await? > 0 {
        tg.history_changed(chat).await;
    }
    Ok(())
}

pub(super) async fn folder_list(tg: &Tg) -> Result<Vec<(u32, String, u32)>> {
    let all = tg.store.every_chat()?;
    let found = folders::list(tg, tg.client()?).await?;
    Ok(found
        .iter()
        .map(|f| (f.id, f.title.clone(), folders::waiting(f, &all)))
        .collect())
}

pub(super) async fn folder_chats(tg: &Tg, folder: u32) -> Result<Vec<crate::store::Chat>> {
    let found = folders::list(tg, tg.client()?).await?;
    let Some(folder) = found.into_iter().find(|f| f.id == folder) else {
        return Ok(Vec::new());
    };
    Ok(folder.chats(tg.store.every_chat()?))
}

pub(super) async fn edit(tg: &Tg, chat: &str, message: &str, text: &str) -> Result<()> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    client
        .edit_message(peer, sync::message_id(message)?, format::input(text))
        .await?;
    if tg.store.edit_message(chat, message, text)? {
        tg.announce_message(chat, message).await;
        tg.chat_changed(chat).await;
    }
    Ok(())
}

pub(super) async fn react(tg: &Tg, chat: &str, message: &str, emoji: &str) -> Result<()> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let reactions = if emoji.is_empty() {
        InputReactions::from(Vec::new())
    } else {
        InputReactions::from(unmarked_emoji(emoji))
    };
    client
        .send_reactions(peer, sync::message_id(message)?, reactions)
        .await?;
    if tg
        .store
        .set_reaction(chat, message, "", &incoming::as_emoji(emoji))?
    {
        tg.announce_message(chat, message).await;
    }
    Ok(())
}

pub(super) async fn delete(tg: &Tg, chat: &str, message: &str, everyone: bool) -> Result<()> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let id = sync::message_id(message)?;
    if everyone || peer.id.kind() == PeerKind::Channel {
        client.delete_messages(peer, &[id]).await?;
    } else {
        client
            .invoke(&tl::functions::messages::DeleteMessages {
                revoke: false,
                id: vec![id],
            })
            .await?;
    }
    if tg.store.delete_message(chat, message)? {
        tg.deleted(chat, message).await;
    }
    Ok(())
}

pub(super) async fn forward(tg: &Tg, chat: &str, message: &str, to: &str) -> Result<String> {
    let client = tg.client()?;
    let (from, dest) = (
        sync::peer_ref(tg, chat).await?,
        sync::peer_ref(tg, to).await?,
    );
    let sent = client
        .forward_messages(dest, &[sync::message_id(message)?], from)
        .await?;
    match sent.into_iter().flatten().next() {
        Some(sent) => Ok(tg.sent(&sent).await),
        None => Ok(String::new()),
    }
}

pub(super) async fn typing(tg: &Tg, chat: &str, what: &str) -> Result<()> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let action = client.action(peer);
    match what {
        "typing" => {
            action
                .oneshot(tl::enums::SendMessageAction::SendMessageTypingAction)
                .await?;
        }
        "recording" => {
            action
                .oneshot(tl::enums::SendMessageAction::SendMessageRecordAudioAction)
                .await?;
        }
        _ => action.cancel().await?,
    }
    Ok(())
}

pub(super) async fn pin(tg: &Tg, chat: &str, pinned: bool) -> Result<()> {
    let (client, peer) = input_peer(tg, chat).await?;
    client
        .invoke(&tl::functions::messages::ToggleDialogPin {
            pinned,
            peer: tl::enums::InputDialogPeer::Peer(tl::types::InputDialogPeer { peer }),
        })
        .await?;
    let pinned_at = if pinned { unix_now() } else { 0 };
    tg.store
        .set_pinned(chat, sync::is_group_chat(chat), pinned_at)?;
    tg.chat_changed(chat).await;
    Ok(())
}

fn mute_until(until: i64) -> i32 {
    match until {
        0 => 0,
        u if u < 0 => i32::MAX,
        u => i32::try_from(u).unwrap_or(i32::MAX),
    }
}

fn mute_settings(mute_until: i32) -> tl::enums::InputPeerNotifySettings {
    tl::enums::InputPeerNotifySettings::Settings(tl::types::InputPeerNotifySettings {
        show_previews: None,
        silent: None,
        mute_until: Some(mute_until),
        sound: None,
        stories_muted: None,
        stories_hide_sender: None,
        stories_sound: None,
    })
}

pub(super) async fn mute_chat(tg: &Tg, chat: &str, until: i64) -> Result<()> {
    let (client, peer) = input_peer(tg, chat).await?;
    client
        .invoke(&tl::functions::account::UpdateNotifySettings {
            peer: tl::enums::InputNotifyPeer::Peer(tl::types::InputNotifyPeer { peer }),
            settings: mute_settings(mute_until(until)),
        })
        .await?;
    let stored = if until < 0 { -1 } else { until * 1000 };
    tg.store.describe_chat(
        chat,
        sync::is_group_chat(chat),
        ChatFacts::muted_until(stored),
    )?;
    tg.chat_changed(chat).await;
    Ok(())
}

pub(super) async fn archive(tg: &Tg, chat: &str, archived: bool) -> Result<()> {
    let (client, peer) = input_peer(tg, chat).await?;
    client
        .invoke(&tl::functions::folders::EditPeerFolders {
            folder_peers: vec![tl::enums::InputFolderPeer::Peer(
                tl::types::InputFolderPeer {
                    peer,
                    folder_id: i32::from(archived),
                },
            )],
        })
        .await?;
    tg.store.describe_chat(
        chat,
        sync::is_group_chat(chat),
        ChatFacts::archived(archived),
    )?;
    tg.chat_changed(chat).await;
    Ok(())
}

pub(super) async fn mark_unread(tg: &Tg, chat: &str) -> Result<()> {
    let (client, peer) = input_peer(tg, chat).await?;
    client
        .invoke(&tl::functions::messages::MarkDialogUnread {
            unread: true,
            parent_peer: None,
            peer: tl::enums::InputDialogPeer::Peer(tl::types::InputDialogPeer { peer }),
        })
        .await?;
    tg.store.set_marked(chat, sync::is_group_chat(chat), true)?;
    tg.chat_changed(chat).await;
    Ok(())
}

pub(super) async fn log_out(tg: &Tg) -> Result<()> {
    if let Ok(client) = tg.client()
        && let Err(e) = client.sign_out().await
    {
        warn!("signing out: {e}");
    }
    tg.session.wipe()?;
    tg.store.wipe()?;
    tokio::spawn(async {
        tokio::time::sleep(EXIT_DELAY).await;
        std::process::exit(EXIT_LOGGED_OUT);
    });
    Ok(())
}

pub(super) async fn give_password(tg: &Tg, password: &str) -> Result<()> {
    let ask = lock(&tg.password)
        .take()
        .ok_or_else(|| anyhow!("no password is being asked for"))?;
    let (tx, rx) = oneshot::channel();
    ask.send((password.to_string(), tx))
        .map_err(|_| anyhow!("signing in stopped"))?;
    rx.await
        .map_err(|_| anyhow!("signing in stopped"))?
        .map_err(|e| anyhow!(e))
}
