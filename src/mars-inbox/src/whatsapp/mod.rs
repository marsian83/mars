//! WhatsApp, as a linked device.
//!
//!   mod.rs       the daemon: the session, where it stands, what the shell can ask of it
//!   incoming.rs  what arrives: messages, receipts, history, what other devices changed
//!   notes.rs     its notifications: one per chat, their buttons
//!   calls.rs     voice calls: ringing, answering, placing, hanging up
//!   media.rs     pictures of people and groups; a message's photo or file, fetched
//!   actions.rs   a sent message changed, deleted, sent on
//!   presence.rs  who is online or typing, and saying so of us
//!   voice.rs     recording a voice message and sending it
//!   chats.rs     a chat pinned, muted, archived, marked unread; one started by number

mod actions;
mod calls;
mod chats;
mod details;
mod incoming;
mod info;
mod links;
mod media;
mod mentions;
mod notes;
// (Telegram's notifications offer the same "Copy" button for codes)
mod pins;
mod polls;
mod presence;
mod share;
mod stories;
mod stream;
mod video;
mod voice;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow, bail};
use log::{error, info, warn};
use whatsapp_rust::prelude::*;
use whatsapp_rust::proto_helpers::{build_quote_context, build_quote_context_with_info};
use whatsapp_rust::wacore::store::DevicePropsOverride;
use whatsapp_rust::wacore::store::device::default_history_sync_config;
use whatsapp_rust::wacore_binary::JidExt;
use whatsapp_rust::waproto::codec;
use whatsapp_rust::{AppStateResyncMode, Client, EventDelivery, PresencePolicy, WAPatchName};

use crate::bus::{Backend, Bus, Call, Reply, State, reactors_by_emoji};
use crate::chat_notes;
use crate::notify::{self, Notification};
use crate::store::{Message, Store, status};

pub const APP: &str = "WhatsApp";
/// A lookup on the way to a notification (a picture, a group's name) never holds it longer.
const LOOKUP: Duration = Duration::from_secs(3);
/// Older messages are asked of the phone at most this often per chat.
const HISTORY_EVERY: Duration = Duration::from_secs(20);
const HISTORY_COUNT: i32 = 50;
/// The shell says which chat is on screen every 20 s; silent for longer than this, it isn't.
const VIEWING_FOR: Duration = Duration::from_secs(50);
/// Exit codes the unit doesn't restart on (mars-inbox@.service).
const EXIT_LOGGED_OUT: i32 = 3;
const EXIT_NOT_PAIRED: i32 = 4;

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn is_group(chat: &str) -> bool {
    chat.ends_with("@g.us")
}

/// Chats we don't keep: channels, status updates, broadcast lists.
fn kept(chat: &Jid) -> bool {
    !(chat.is_status_broadcast()
        || chat.is_broadcast_list()
        || chat.to_string().ends_with("@newsletter"))
}

struct Wa {
    store: Arc<Store>,
    account: crate::Account,
    state_dir: PathBuf,
    pictures: PathBuf,
    media: PathBuf,
    notes: chat_notes::Notes,
    calls: calls::Calls,
    /// The chat the shell has on screen, and when it last said so (it repeats it while it
    /// is; one that stops saying is taken to have gone away).
    viewing: Mutex<(String, Instant)>,
    /// We have told WhatsApp we are online (only ever while a chat is on screen).
    online: Mutex<bool>,
    /// The person whose coming and going we have asked to be told of.
    watching: Mutex<String>,
    /// Held while our presence is being brought in line (presence::sync), one at a time.
    presence_turn: tokio::sync::Mutex<()>,
    /// The voice message being recorded.
    recording: Mutex<Option<voice::Recording>>,
    /// When each chat's older messages were last asked of the phone.
    asked: Mutex<HashMap<String, Instant>>,
    /// Files being fetched, by "chat/message": a second ask joins the first.
    fetches: Mutex<HashMap<String, Arc<media::Flight>>>,
    /// Link previews made lately, by address.
    previews: links::Previews,
    /// Set once we mean to go: what happens after isn't a lost connection.
    leaving: Mutex<bool>,
    // Both exist only once the pieces that need `Wa` itself have been built.
    client: OnceLock<Arc<Client>>,
    bus: OnceLock<Bus>,
    /// Itself, for the tasks it starts.
    me: OnceLock<Weak<Wa>>,
}

impl Wa {
    fn client(&self) -> Result<&Arc<Client>> {
        let client = self
            .client
            .get()
            .ok_or_else(|| anyhow!("not connected yet"))?;
        if !client.is_logged_in() {
            bail!("WhatsApp isn't connected right now");
        }
        Ok(client)
    }

    fn arc(&self) -> Result<Arc<Wa>> {
        self.me
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| anyhow!("shutting down"))
    }

    /// Whether `chat` is on screen right now, as far as the shell has told us.
    fn on_screen(&self, chat: &str) -> bool {
        let viewing = self.viewing.lock().unwrap();
        viewing.0 == chat && viewing.1.elapsed() < VIEWING_FOR
    }

    fn bus(&self) -> Option<&Bus> {
        self.bus.get()
    }

    async fn changed(&self, chat: &str) {
        if let Some(bus) = self.bus() {
            bus.chat_changed(chat).await;
        }
    }

    async fn set_state(&self, state: State, code: &str) {
        if let Some(bus) = self.bus() {
            bus.set_state(state, code).await;
        }
    }

    /// The id we keep a chat under. One person has two (a phone number and a hidden id)
    /// and WhatsApp addresses them by either; we use the hidden one wherever it's known,
    /// as live messages do.
    async fn canon(&self, client: &Client, jid: &Jid) -> String {
        let jid = jid.to_non_ad();
        if jid.is_pn()
            && let Ok(Some(entry)) = client.get_lid_pn_entry(&jid).await
        {
            return Jid::lid(&*entry.lid).to_string();
        }
        jid.to_string()
    }

    /// The same for an id that reached us as text (history, another device's action).
    async fn canon_str(&self, client: &Client, id: &str) -> String {
        match id.parse::<Jid>() {
            Ok(jid) => self.canon(client, &jid).await,
            Err(_) => id.to_string(),
        }
    }

    /// The account's other ids for a chat seen under `alt`: fold them into `chat`.
    async fn fold(&self, chat: &str, alt: Option<&Jid>) {
        let Some(alt) = alt.map(|jid| jid.to_non_ad_string()) else {
            return;
        };
        if alt != chat
            && !is_group(chat)
            && let Err(e) = self.store.merge_chat(&alt, chat)
        {
            warn!("merging {alt} into {chat}: {e}");
        }
    }

    /// Asks the phone for messages older than the oldest we hold of `chat`. They come
    /// back as history, a moment later, if the phone is online.
    async fn more_history(&self, chat: &str) -> Result<()> {
        {
            let mut asked = self.asked.lock().unwrap();
            if asked
                .get(chat)
                .is_some_and(|at| at.elapsed() < HISTORY_EVERY)
            {
                return Ok(());
            }
            asked.insert(chat.to_string(), Instant::now());
        }
        let client = self.client()?;
        let (_count, Some((id, from_me, ts))) = self.store.oldest(chat)? else {
            return Ok(()); // nothing to ask from: the phone wants a message to start at
        };
        let jid: Jid = chat
            .parse()
            .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
        client
            .fetch_message_history(&jid, &id, from_me, ts * 1000, HISTORY_COUNT)
            .await?;
        Ok(())
    }

    /// The first time this store meets this account: fetch what a fresh pairing would have
    /// brought, so an account paired before the store existed still has its names and mutes.
    async fn first_sync(self: &Arc<Self>, client: Arc<Client>) {
        if self.store.meta("synced").is_some() {
            return;
        }
        match client.groups().list_participating().await {
            Ok(groups) => {
                for group in &groups {
                    let id = group.id.to_string();
                    let _ = self.store.describe_chat(
                        &id,
                        true,
                        group.subject.as_deref(),
                        None,
                        None,
                        None,
                    );
                }
                info!("groups: {}", groups.len());
            }
            Err(e) => return warn!("listing groups: {e}"),
        }
        // Contacts, mutes, archives: everything other devices have set, sent again in full.
        let all = [
            WAPatchName::CriticalBlock,
            WAPatchName::CriticalUnblockLow,
            WAPatchName::RegularHigh,
            WAPatchName::RegularLow,
            WAPatchName::Regular,
        ];
        match client
            .resync_app_state(all, AppStateResyncMode::Snapshot)
            .await
        {
            Ok(report) if report.all_synced() => {
                let dropped = client.stats().events_dropped;
                if dropped > 0 {
                    return warn!(
                        "{dropped} events didn't fit the queue; syncing again next start"
                    );
                }
                let _ = self.store.set_meta("synced", "1");
                info!("contacts and chat settings synced");
            }
            Ok(_) => warn!("some chat settings didn't sync; trying again next start"),
            Err(e) => warn!("syncing contacts and chat settings: {e}"),
        }
    }

    /// Signed out (by us or by the phone): the session's keys are dead. Clear them, so the
    /// next start pairs afresh, and don't come back until someone asks.
    fn forget_session(&self) {
        for name in ["whatsapp.db", "whatsapp.db-wal", "whatsapp.db-shm"] {
            let _ = std::fs::remove_file(self.state_dir.join(name));
        }
        disable_unit();
    }
}

/// Sends a message to a chat as the chat's disappearing messages say (the library keeps
/// no timer of its own: one sent without it would stay where the others go).
async fn send_in(
    wa: &Wa,
    client: &Client,
    chat: &str,
    to: Jid,
    message: wa::Message,
) -> Result<whatsapp_rust::SendResult> {
    let mut request = whatsapp_rust::SendRequest::new(&to, message);
    let seconds = wa.store.expiration(chat);
    if seconds > 0 {
        request = request
            .with_options(whatsapp_rust::SendOptions::default().with_ephemeral_expiration(seconds));
    }
    client.send(request).await.map_err(|e| anyhow!("{e}"))
}

/// Under systemd, stop being started at login: nobody is signed in any more.
fn disable_unit() {
    if let Ok(unit) = std::env::var("MARS_INBOX_UNIT") {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "disable", &unit])
            .status();
    }
}

impl Backend for Wa {
    fn send<'a>(&'a self, chat: &'a str, text: &'a str, reply_to: &'a str) -> Reply<'a, String> {
        self.send_text(chat, text, reply_to, true)
    }

    fn link_preview<'a>(&'a self, url: &'a str) -> Reply<'a, crate::store::Shown> {
        Box::pin(async move {
            let made = links::preview(self, url).await;
            Ok(made.map(|p| links::shown(self, &p)).unwrap_or_default())
        })
    }

    fn send_text<'a>(
        &'a self,
        chat: &'a str,
        text: &'a str,
        reply_to: &'a str,
        preview: bool,
    ) -> Reply<'a, String> {
        Box::pin(async move {
            let to: Jid = chat
                .parse()
                .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
            let client = self.client()?;
            let mut quoted = String::new();
            let mut quoted_id = "";
            let mut kept: Option<Vec<u8>> = None;
            let message = match self.store.message(chat, reply_to)? {
                Some(original) if !reply_to.is_empty() => {
                    // The quote carries the original as we hold it: in full for media, the text otherwise.
                    let raw = self.store.raw(chat, reply_to)?.and_then(|(raw, _)| raw);
                    let content = raw
                        .and_then(|raw| codec::message_decode(&raw).ok())
                        .unwrap_or_else(|| wa::Message::text(original.text.clone()));
                    let sender = if original.me {
                        client
                            .pn()
                            .map(|jid| jid.to_non_ad_string())
                            .unwrap_or_default()
                    } else {
                        original.sender.clone()
                    };
                    quoted = crate::store::preview(&original.text);
                    quoted_id = reply_to;
                    let answer = wa::Message::text_with_context(
                        text,
                        build_quote_context(reply_to, sender, &content),
                    );
                    // Kept as sent, so a later change to it stays an answer.
                    kept = Some(codec::message_to_vec(&answer));
                    answer
                }
                // an answer to someone's Status: quoted from there, sent to them
                _ if !reply_to.is_empty()
                    && let Some(post) =
                        self.store.message(crate::store::STATUS_CHAT, reply_to)? =>
                {
                    let raw = self
                        .store
                        .raw(crate::store::STATUS_CHAT, reply_to)?
                        .and_then(|(raw, _)| raw);
                    let content = raw
                        .and_then(|raw| codec::message_decode(&raw).ok())
                        .unwrap_or_else(|| wa::Message::text(post.text.clone()));
                    let poster: Jid = post
                        .sender
                        .parse()
                        .map_err(|e| anyhow!("bad status sender {}: {e}", post.sender))?;
                    let status: Jid = crate::store::STATUS_CHAT
                        .parse()
                        .map_err(|e| anyhow!("{e}"))?;
                    let said = crate::store::preview(&post.text);
                    quoted = if said.is_empty() {
                        "Status".to_string()
                    } else {
                        format!("Status · {said}")
                    };
                    let answer = wa::Message::text_with_context(
                        text,
                        build_quote_context_with_info(reply_to, &poster, &status, &to, &content),
                    );
                    kept = Some(codec::message_to_vec(&answer));
                    answer
                }
                _ => wa::Message::text(text),
            };
            // whom it names, listed beside it, as WhatsApp marks a mention
            let mut message = message;
            mentions::mark(client, &to, &mut message, text).await;
            // a link's preview, as the phone sends it (made while it was typed, mostly)
            if preview
                && let Some(url) = links::first_url(text)
                && let Ok(Some(made)) =
                    tokio::time::timeout(LOOKUP, links::preview(self, url)).await
            {
                links::attach(client, &mut message, &made).await?;
                kept = Some(codec::message_to_vec(&message));
            }
            let sent = send_in(self, client, chat, to, message).await?;
            let id = sent.message_id.to_string();
            let message = Message {
                chat,
                id: &id,
                sender: "",
                sender_name: "",
                from_me: true,
                ts: now_secs(),
                kind: "text",
                text,
                quoted: &quoted,
                quoted_id,
                status: status::SENT,
                raw: kept.as_deref(),
            };
            self.store.add_message(&message, is_group(chat), true)?;
            if let (Some(bus), Ok(Some(shown))) = (self.bus(), self.store.message(chat, &id)) {
                bus.message(chat, shown).await;
            }
            self.notes.forget(chat).await;
            Ok(id)
        })
    }

    fn send_file<'a>(
        &'a self,
        chat: &'a str,
        path: &'a str,
        caption: &'a str,
    ) -> Reply<'a, String> {
        Box::pin(async move { media::send_file(self, chat, path, caption).await })
    }

    fn react<'a>(&'a self, chat: &'a str, message: &'a str, emoji: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let jid: Jid = chat
                .parse()
                .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
            let client = self.client()?;
            let target = self
                .store
                .message(chat, message)?
                .ok_or_else(|| anyhow!("no such message"))?;
            // A reaction names its message by who sent it, wherever that isn't plain from the chat.
            let sender: Option<Jid> = if target.me {
                None
            } else {
                target.sender.parse().ok()
            };
            let id = MessageId::new(message).map_err(|e| anyhow!("{e}"))?;
            let to = MessageRef::new(&jid, id, sender.as_ref(), target.me)
                .map_err(|e| anyhow!("{e}"))?;
            client
                .send_reaction(&to, emoji)
                .await
                .map_err(|e| anyhow!("{e}"))?;
            self.store.set_reaction(chat, message, "", emoji)?;
            if let (Some(bus), Ok(Some(shown))) = (self.bus(), self.store.message(chat, message)) {
                bus.message(chat, shown).await;
            }
            Ok(())
        })
    }

    fn reactors<'a>(
        &'a self,
        chat: &'a str,
        message: &'a str,
    ) -> Reply<'a, Vec<(String, Vec<String>)>> {
        Box::pin(async move {
            let named =
                self.store
                    .reactions_by(chat, message)?
                    .into_iter()
                    .map(|(sender, emoji)| {
                        let name = if sender.is_empty() {
                            "You".to_string()
                        } else {
                            self.store.name_of(&sender, "", is_group(chat))
                        };
                        (emoji, name)
                    });
            Ok(reactors_by_emoji(named))
        })
    }

    fn mark_read<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let jid: Jid = chat
                .parse()
                .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
            let client = self.client()?;
            // A group's receipt names the sender, so one receipt per sender.
            let mut by_sender: HashMap<String, Vec<String>> = HashMap::new();
            for (id, sender) in self.store.unread_messages(chat)? {
                by_sender.entry(sender).or_default().push(id);
            }
            for (sender, ids) in &by_sender {
                let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                let sender: Option<Jid> = if is_group(chat) {
                    sender.parse().ok()
                } else {
                    None
                };
                client.mark_as_read(&jid, sender.as_ref(), &ids).await?;
            }
            chats::unmark(self, chat).await;
            self.store.set_read(chat)?;
            self.notes.forget(chat).await;
            self.changed(chat).await;
            Ok(())
        })
    }

    fn picture(&self, chat: &str) -> String {
        media::cached_picture(&self.pictures, chat)
    }

    fn media<'a>(&'a self, chat: &'a str, message: &'a str) -> Reply<'a, String> {
        Box::pin(async move { media::fetch(self, chat, message, media::Ask::Shown).await })
    }

    fn media_asked<'a>(&'a self, chat: &'a str, message: &'a str) -> Reply<'a, String> {
        Box::pin(async move { media::fetch(self, chat, message, media::Ask::Opened).await })
    }

    fn cancel_media(&self, chat: &str, message: &str) {
        media::cancel(self, chat, message);
    }

    fn viewing(&self, chat: &str) {
        *self.viewing.lock().unwrap() = (chat.to_string(), Instant::now());
        if let Ok(wa) = self.arc() {
            tokio::spawn(async move { presence::sync(&wa).await });
        }
    }

    fn dress(&self, chat: &str, message: &mut crate::store::Shown) {
        media::dress(self, chat, message);
        details::dress(self, chat, message);
        polls::dress(self, chat, message);
    }

    fn address(&self, search: &str) -> Option<crate::store::Chat> {
        chats::address(search, self.store.meta("account").as_deref())
    }

    fn stream<'a>(&'a self, chat: &'a str, message: &'a str) -> Reply<'a, (String, bool, bool)> {
        Box::pin(async move { media::stream(self, chat, message).await })
    }

    fn vote<'a>(&'a self, chat: &'a str, message: &'a str, options: &'a [String]) -> Reply<'a, ()> {
        Box::pin(async move { polls::vote(self, chat, message, options).await })
    }

    fn send_poll<'a>(
        &'a self,
        chat: &'a str,
        question: &'a str,
        options: &'a [String],
        selectable: u32,
    ) -> Reply<'a, String> {
        Box::pin(async move { polls::send(self, chat, question, options, selectable).await })
    }

    fn star<'a>(&'a self, chat: &'a str, message: &'a str, starred: bool) -> Reply<'a, ()> {
        Box::pin(async move { pins::star(self, chat, message, starred).await })
    }

    fn pin_message<'a>(&'a self, chat: &'a str, message: &'a str, seconds: u32) -> Reply<'a, ()> {
        Box::pin(async move { pins::pin(self, chat, message, seconds).await })
    }

    fn pins<'a>(&'a self, chat: &'a str) -> Reply<'a, Vec<(String, String)>> {
        Box::pin(async move { self.store.pins(chat) })
    }

    fn send_contact<'a>(&'a self, chat: &'a str, person: &'a str) -> Reply<'a, String> {
        Box::pin(async move { share::contact(self, chat, person).await })
    }

    fn send_place<'a>(
        &'a self,
        chat: &'a str,
        latitude: f64,
        longitude: f64,
        name: &'a str,
        address: &'a str,
    ) -> Reply<'a, String> {
        Box::pin(async move { share::place(self, chat, latitude, longitude, name, address).await })
    }

    fn message_info<'a>(
        &'a self,
        chat: &'a str,
        message: &'a str,
    ) -> Reply<'a, Vec<(String, String, i64, i64, i64)>> {
        Box::pin(async move { self.store.receipts(chat, message) })
    }

    fn view_status<'a>(&'a self, id: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { stories::view(self, id).await })
    }

    fn post_status<'a>(&'a self, text: &'a str, background: u32) -> Reply<'a, String> {
        Box::pin(async move { stories::post_text(self, text, background).await })
    }

    fn post_status_file<'a>(&'a self, path: &'a str, caption: &'a str) -> Reply<'a, String> {
        Box::pin(async move { stories::post_file(self, path, caption).await })
    }

    fn delete_status<'a>(&'a self, id: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { stories::delete(self, id).await })
    }

    fn mute_status<'a>(&'a self, sender: &'a str, muted: bool) -> Reply<'a, ()> {
        Box::pin(async move { stories::mute(self, sender, muted).await })
    }

    fn muted_statuses<'a>(&'a self) -> Reply<'a, Vec<String>> {
        Box::pin(async move { Ok(stories::muted(self)) })
    }

    fn played<'a>(&'a self, chat: &'a str, message: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let jid: Jid = chat
                .parse()
                .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
            let client = self.client()?;
            let Some(shown) = self.store.message(chat, message)? else {
                return Ok(());
            };
            if shown.me {
                return Ok(());
            }
            // in a group, the receipt names whose message it was
            let sender: Option<Jid> = if is_group(chat) {
                shown.sender.parse().ok()
            } else {
                None
            };
            client
                .mark_as_played(&jid, sender.as_ref(), &[message])
                .await
                .map_err(|e| anyhow!("{e}"))
        })
    }

    fn chat_info<'a>(&'a self, chat: &'a str) -> Reply<'a, crate::store::ChatInfo> {
        Box::pin(async move { info::info(self, chat).await })
    }

    fn block<'a>(&'a self, chat: &'a str, blocked: bool) -> Reply<'a, ()> {
        Box::pin(async move { info::block(self, chat, blocked).await })
    }

    fn leave<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { info::leave(self, chat).await })
    }

    fn invite_link<'a>(&'a self, chat: &'a str, reset: bool) -> Reply<'a, String> {
        Box::pin(async move { info::invite_link(self, chat, reset).await })
    }

    fn set_expiration<'a>(&'a self, chat: &'a str, seconds: u32) -> Reply<'a, ()> {
        Box::pin(async move { info::set_expiration(self, chat, seconds).await })
    }

    fn change_member<'a>(&'a self, chat: &'a str, member: &'a str, what: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { info::change_member(self, chat, member, what).await })
    }

    fn describe_group<'a>(
        &'a self,
        chat: &'a str,
        subject: &'a str,
        description: &'a str,
    ) -> Reply<'a, ()> {
        Box::pin(async move { info::describe_group(self, chat, subject, description).await })
    }

    fn members<'a>(&'a self, chat: &'a str) -> Reply<'a, Vec<(String, String)>> {
        Box::pin(async move { mentions::members(self, chat).await })
    }

    fn pin<'a>(&'a self, chat: &'a str, pinned: bool) -> Reply<'a, ()> {
        Box::pin(async move { chats::pin(self, chat, pinned).await })
    }

    fn mute_chat<'a>(&'a self, chat: &'a str, until: i64) -> Reply<'a, ()> {
        Box::pin(async move { chats::mute(self, chat, until).await })
    }

    fn archive<'a>(&'a self, chat: &'a str, archived: bool) -> Reply<'a, ()> {
        Box::pin(async move { chats::archive(self, chat, archived).await })
    }

    fn mark_unread<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { chats::mark_unread(self, chat).await })
    }

    fn edit<'a>(&'a self, chat: &'a str, message: &'a str, text: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { actions::edit(self, chat, message, text).await })
    }

    fn delete<'a>(&'a self, chat: &'a str, message: &'a str, everyone: bool) -> Reply<'a, ()> {
        Box::pin(async move { actions::delete(self, chat, message, everyone).await })
    }

    fn forward<'a>(&'a self, chat: &'a str, message: &'a str, to: &'a str) -> Reply<'a, String> {
        Box::pin(async move { actions::forward(self, chat, message, to).await })
    }

    fn typing<'a>(&'a self, chat: &'a str, what: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { presence::typing(self, chat, what).await })
    }

    fn record<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { voice::start(self, chat).await })
    }

    fn stop_recording(&self, send: bool) -> Reply<'_, String> {
        Box::pin(async move { voice::stop(self, send).await })
    }

    fn more_history<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { self.more_history(chat).await })
    }

    fn call(&self) -> Call {
        self.calls.info()
    }

    fn start_call<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { calls::start(&self.arc()?, chat, false).await })
    }

    fn start_video_call<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { calls::start(&self.arc()?, chat, true).await })
    }

    fn camera<'a>(&'a self, on: bool) -> Reply<'a, ()> {
        Box::pin(async move { calls::camera(&self.arc()?, on).await })
    }

    fn raise_hand<'a>(&'a self, raised: bool) -> Reply<'a, ()> {
        Box::pin(async move { calls::raise_hand(&self.arc()?, raised).await })
    }

    fn call_react<'a>(&'a self, emoji: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { calls::react(&self.arc()?, emoji).await })
    }

    fn add_to_call<'a>(&'a self, person: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { calls::add_person(&self.arc()?, person).await })
    }

    fn share_screen<'a>(&'a self, on: bool) -> Reply<'a, ()> {
        Box::pin(async move { calls::share_screen(&self.arc()?, on).await })
    }

    fn answer(&self) -> Reply<'_, ()> {
        Box::pin(async move { calls::answer(&self.arc()?).await })
    }

    fn hang_up(&self) -> Reply<'_, ()> {
        Box::pin(async move { calls::hang_up(&self.arc()?).await })
    }

    fn mute<'a>(&'a self, muted: bool) -> Reply<'a, ()> {
        Box::pin(async move { calls::mute(&self.arc()?, muted).await })
    }

    fn logout(&self) -> Reply<'_, ()> {
        Box::pin(async move {
            let client = self
                .client
                .get()
                .ok_or_else(|| anyhow!("not started yet"))?
                .clone();
            *self.leaving.lock().unwrap() = true;
            let report = client.logout().await;
            info!("signed out: {:?}", report.deregistration);
            self.forget_session();
            let _ = self.store.wipe();
            // Let the answer to this call leave before the process does.
            tokio::spawn(async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                std::process::exit(EXIT_LOGGED_OUT);
            });
            Ok(())
        })
    }
}

async fn on_connected(wa: &Arc<Wa>, client: Arc<Client>) {
    info!("connected");
    presence::reset(wa);
    if let Some(pn) = client.pn() {
        let account = format!("+{}", pn.user_base());
        // Another account on this store would mix two people's chats.
        match wa.store.meta("account") {
            Some(was) if was != account => {
                warn!("a different account ({account}) than this store was for: starting it over");
                let _ = wa.store.wipe();
                let _ = wa.store.set_meta("account", &account);
            }
            Some(_) => {}
            None => {
                let _ = wa.store.set_meta("account", &account);
            }
        }
        if let Some(lid) = client.lid() {
            // (a mention of you may name you by it)
            let _ = wa.store.set_meta("lid", lid.user_base());
        }
        if let Some(bus) = wa.bus() {
            bus.set_account(&account).await;
        }
    }
    wa.set_state(State::Connected, "").await;
    // People we know only by their hidden id: their number, where the session knows it,
    // so they are named by it as WhatsApp names them.
    let (named, by) = (wa.clone(), client.clone());
    tokio::spawn(async move {
        let mut learned = 0;
        for chat in named.store.chats_ending("@lid").unwrap_or_default() {
            if !named.store.has_number(&chat) {
                incoming::know_number(&named, &by, &chat).await;
                learned += usize::from(named.store.has_number(&chat));
            }
        }
        if learned > 0 {
            info!("numbers: {learned} learned");
            if let Some(bus) = named.bus() {
                bus.history("").await;
            }
        }
    });
    let wa = wa.clone();
    tokio::spawn(async move { wa.first_sync(client).await });
}

async fn on_logged_out(wa: &Wa, info: whatsapp_rust::types::events::LoggedOut) {
    if *wa.leaving.lock().unwrap() {
        return; // our own Logout is already on its way out
    }
    wa.set_state(State::LoggedOut, "").await;
    // Only "this device was unlinked" kills the session's keys. Anything else WhatsApp
    // refuses us for (a paused account, a lock) may pass: the session is kept for then.
    use whatsapp_rust::types::events::ConnectFailureReason as Why;
    let unlinked = matches!(info.reason, Why::LoggedOut | Why::UnknownLogout);
    let body = if unlinked {
        error!("signed out by WhatsApp: this device was unlinked");
        "This computer was unlinked. Open Inbox to link it again.".to_string()
    } else {
        error!("WhatsApp refused the connection: {:?}", info.reason);
        format!(
            "WhatsApp refused the connection ({:?}). It will be tried again at the next login.",
            info.reason
        )
    };
    let _ = notify::send(Notification {
        app: APP,
        icon: "dialog-warning",
        title: if unlinked {
            "WhatsApp signed out"
        } else {
            "WhatsApp isn't connecting"
        },
        body: &body,
        critical: true,
        ..Default::default()
    })
    .await;
    if unlinked {
        wa.forget_session();
    }
    std::process::exit(EXIT_LOGGED_OUT);
}

pub async fn run(account: crate::Account) -> Result<()> {
    let state_dir = account.state_dir()?;
    let cache = account.cache_dir()?;
    let (pictures, media) = (cache.join("pictures"), cache.join("media"));
    std::fs::create_dir_all(&pictures)?;
    std::fs::create_dir_all(&media)?;
    let wa = Arc::new(Wa {
        store: Arc::new(Store::open(&state_dir.join("inbox.db"))?),
        account,
        state_dir: state_dir.clone(),
        pictures,
        media,
        notes: chat_notes::Notes::new(APP, "whatsapp"),
        calls: calls::Calls::default(),
        viewing: Mutex::new((String::new(), Instant::now())),
        online: Mutex::new(false),
        watching: Mutex::default(),
        presence_turn: tokio::sync::Mutex::new(()),
        recording: Mutex::new(None),
        asked: Mutex::default(),
        fetches: Mutex::default(),
        previews: links::Previews::default(),
        leaving: Mutex::new(false),
        client: OnceLock::new(),
        bus: OnceLock::new(),
        me: OnceLock::new(),
    });
    let _ = wa.me.set(Arc::downgrade(&wa));
    // (an echo canceller a crash mid-call left loaded)
    crate::audio::clear_left_behind(&wa.account.id);
    for chat in wa.store.chats_ending("@newsletter")? {
        wa.store.delete_chat(&chat)?;
    }
    // View-once messages stored before we knew them for what they are (as photos that
    // could never be fetched): said as they are, once.
    if wa.store.meta("once").is_none() {
        for (chat, id, raw) in wa.store.unfetched()? {
            if let Ok(message) = codec::message_decode(&raw)
                && let Some(("once", text)) = incoming::summary(&message)
            {
                wa.store.retitle(&chat, &id, "once", &text)?;
            }
        }
        wa.store.set_meta("once", "1")?;
    }
    let bus = Bus::start(&wa.account.service, wa.store.clone(), wa.clone()).await?;
    let _ = wa.bus.set(bus);
    if let (Some(bus), Some(account)) = (wa.bus(), wa.store.meta("account")) {
        bus.set_account(&account).await;
    }

    let session = state_dir.join("whatsapp.db");
    let session = session
        .to_str()
        .ok_or_else(|| anyhow!("state path is not UTF-8"))?;
    let session = SqliteStore::open(session)
        .await
        .map_err(|e| anyhow!("session: {e}"))?;

    let (for_qr, for_connect, for_logout, for_events, for_messages) =
        (wa.clone(), wa.clone(), wa.clone(), wa.clone(), wa.clone());
    let bot = Bot::builder()
        .with_backend(session)
        // Never "online" on our own: WhatsApp sends a device that is online the messages'
        // attention, and the phone would stop ringing for them.
        .with_presence_policy(PresencePolicy::Manual)
        // Room for a whole burst: the contacts come all at once (hundreds, each one event)
        // and the library drops what doesn't fit in the queue, names and all.
        .with_event_delivery(EventDelivery::BoundedConcurrent { capacity: 16384, max_concurrency: 16 })
        // What this device says it is when linked (the phone lists it as a desktop program
        // on Linux, which it is), and what the phone then hands over: a year of every chat,
        // as a desktop program asks, and older messages whenever asked for.
        .with_device_props(
            DevicePropsOverride::new()
                .with_os("Linux")
                .with_platform_type(wa::device_props::PlatformType::DESKTOP)
                .with_require_full_sync(true)
                .with_history_sync_config({
                    let mut history = default_history_sync_config();
                    history.full_sync_days_limit = Some(365);
                    history.on_demand_ready = Some(true);
                    history.complete_on_demand_ready = Some(true);
                    history
                }),
        )
        .on_qr_code(move |code, timeout| {
            let wa = for_qr.clone();
            async move {
                info!("not linked: showing a code to scan (valid {} s)", timeout.as_secs());
                wa.set_state(State::Pairing, &code).await;
                if std::io::IsTerminal::is_terminal(&std::io::stderr()) {
                    let _ = std::process::Command::new("qrencode").args(["-t", "ANSIUTF8", &code]).status();
                }
            }
        })
        .on_connected(move |client| {
            let wa = for_connect.clone();
            async move { on_connected(&wa, client).await }
        })
        .on_logged_out(move |info| {
            let wa = for_logout.clone();
            async move { on_logged_out(&wa, info).await }
        })
        .on_event_for(incoming::KINDS, move |event, client| {
            let wa = for_events.clone();
            async move { incoming::on_event(&wa, &client, &event).await }
        })
        .on_message(move |ctx| {
            let wa = for_messages.clone();
            async move { incoming::on_message(&wa, ctx).await }
        })
        .build()
        .await
        .map_err(|e| anyhow!("client: {e}"))?;
    let client = bot.client();
    let _ = wa.client.set(client.clone());
    if client.pn().is_some() {
        wa.set_state(State::Connecting, "").await;
    }

    presence::watch(&wa);
    stories::sweep(wa.clone());
    let for_buttons = wa.clone();
    tokio::spawn(async move {
        let watched = notify::watch(|outcome| notes::on_outcome(&for_buttons, outcome)).await;
        if let Err(e) = watched {
            error!("notification buttons: {e}");
        }
    });

    let mut handle = bot.spawn();
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        outcome = &mut handle => {
            if *wa.leaving.lock().unwrap() {
                // Signed out from here: the client stopping is that, not a failure.
                std::process::exit(EXIT_LOGGED_OUT);
            }
            // The client gave up by itself: nobody scanned the code, or it was told to stop.
            if client.pn().is_none() {
                info!("nobody linked this device; not staying around");
                disable_unit();
                std::process::exit(EXIT_NOT_PAIRED);
            }
            bail!("the client stopped: {outcome:?}");
        }
        _ = term.recv() => {
            *wa.leaving.lock().unwrap() = true;
            info!("stopped: {:?}", handle.shutdown().await.run);
        }
        _ = tokio::signal::ctrl_c() => {
            *wa.leaving.lock().unwrap() = true;
            info!("stopped: {:?}", handle.shutdown().await.run);
        }
    }
    Ok(())
}
