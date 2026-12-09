//! The Telegram daemon: a signed-in Telegram client (grammers, MTProto in Rust) kept
//! connected, its chats in the store, its news on the bus and as notifications.
//!
//! Unlike WhatsApp, Telegram keeps every chat whole on its servers and any number of
//! devices are equal: we keep the chat list and each chat's newest page, and fetch older
//! pages as they are read.

mod buttons;
mod folders;
mod format;
mod incoming;
mod info;
mod login;
mod media;
mod notes;
mod pins;
mod polls;
mod reactors;
mod search;
mod session;
mod share;
mod stories;
mod sync;
mod topics;
mod usernames;
mod voice;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use grammers_client::message::Message;
use grammers_client::{Client, InvocationError, SenderPool};
use grammers_mtsender::UpdatesConfiguration;
use grammers_tl_types as tl;
use log::{error, info, warn};
use tokio::sync::oneshot;

use crate::bus::{Backend, Bus, Reply, State, unmarked_emoji};
use crate::chat_notes;
use crate::notify::{self, Notification};
use crate::store::{STATUS_CHAT, Store};
use session::SqlSession;

pub const APP: &str = "Telegram";
/// The shell repeats Viewing while a chat is on screen; past this it isn't any more.
const VIEWING_FOR: Duration = Duration::from_secs(50);
/// Chats whose newest page is fetched at start (the rest when opened).
const WARM_CHATS: usize = 20;
const PAGE: usize = 50;
const EXIT_LOGGED_OUT: i32 = 3;
const EXIT_NOT_PAIRED: i32 = 4;

/// This program as Telegram knows it (my.telegram.org): its api_id and api_hash, from
/// `telegram-app` beside Cargo.toml, built in.
fn app() -> Result<(i32, &'static str)> {
    const FILE: &str = include_str!("../../telegram-app");
    let mut lines = FILE
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    let id = lines
        .next()
        .and_then(|id| id.parse::<i32>().ok())
        .filter(|id| *id > 0);
    let hash = lines.next().filter(|hash| hash.len() == 32);
    match (id, hash) {
        (Some(id), Some(hash)) => Ok((id, hash)),
        _ => {
            bail!("no Telegram app id: put its api_id and api_hash in src/mars-inbox/telegram-app")
        }
    }
}

type PasswordAsk = oneshot::Sender<(String, oneshot::Sender<Result<(), String>>)>;

pub struct Tg {
    store: Arc<Store>,
    session: Arc<SqlSession>,
    pictures: PathBuf,
    media: PathBuf,
    notes: chat_notes::Notes,
    client: OnceLock<Client>,
    bus: OnceLock<Bus>,
    me: OnceLock<Weak<Tg>>,
    /// The signed-in user's chat id.
    self_id: Mutex<String>,
    viewing: Mutex<(String, Instant)>,
    /// Per chat, the newest of ours they have read.
    outbox: Mutex<HashMap<String, i32>>,
    /// Chats whose newest page was fetched since we started.
    warm: Mutex<HashSet<String>>,
    /// While signing in asks for the password: where `Password` hands it.
    password: Mutex<Option<PasswordAsk>>,
    /// Per (chat, who): which "typing" is the latest, so an older one's end doesn't clear it.
    typing: Mutex<HashMap<(String, String), u64>>,
    /// The forum topic shown now: (chat, topic id), or none.
    topic: Mutex<Option<(String, u32)>>,
    /// The voice message being recorded.
    recording: Mutex<Option<crate::voice::Recording>>,
    stories: stories::Stories,
}

/// Whether someone is online, and when they last were (s; 0 unknown or hidden).
fn presence(status: &tl::enums::UserStatus) -> (bool, i64) {
    match status {
        tl::enums::UserStatus::Online(_) => (true, 0),
        tl::enums::UserStatus::Offline(offline) => (false, i64::from(offline.was_online)),
        _ => (false, 0),
    }
}

impl Tg {
    fn arc(&self) -> Result<Arc<Tg>> {
        self.me
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| anyhow!("shutting down"))
    }

    fn client(&self) -> Result<&Client> {
        self.client
            .get()
            .ok_or_else(|| anyhow!("not connected yet"))
    }

    fn me(&self) -> String {
        self.self_id.lock().unwrap().clone()
    }

    fn read_outbox(&self, chat: &str) -> i32 {
        self.outbox.lock().unwrap().get(chat).copied().unwrap_or(0)
    }

    fn set_read_outbox(&self, chat: &str, max_id: i32) {
        let mut outbox = self.outbox.lock().unwrap();
        let known = outbox.entry(chat.to_string()).or_default();
        *known = (*known).max(max_id);
    }

    fn on_screen(&self, chat: &str) -> bool {
        let viewing = self.viewing.lock().unwrap();
        viewing.0 == chat && viewing.1.elapsed() < VIEWING_FOR
    }

    async fn set_state(&self, state: State, code: &str) {
        if let Some(bus) = self.bus.get() {
            bus.set_state(state, code).await;
        }
    }

    async fn chat_changed(&self, chat: &str) {
        if let Some(bus) = self.bus.get() {
            bus.chat_changed(chat).await;
        }
    }

    async fn deleted(&self, chat: &str, message: &str) {
        if let Some(bus) = self.bus.get() {
            bus.deleted(chat, message).await;
            bus.chat_changed(chat).await;
        }
    }

    /// Tells the shell about a message as the store now has it.
    async fn announce_message(&self, chat: &str, id: &str) {
        if let (Some(bus), Ok(Some(shown))) = (self.bus.get(), self.store.message(chat, id)) {
            bus.message(chat, shown).await;
        }
    }

    /// True when a picture was fetched just now (not kept from before, not none).
    async fn fetch_picture(&self, chat: &str, peer: &grammers_client::peer::Peer) -> bool {
        let had = !media::cached_picture(&self.pictures, chat).is_empty();
        media::picture(self, peer).await.is_some() && !had
    }

    /// Someone is typing (or recording) in a chat; it lasts until told otherwise or a few
    /// seconds pass without Telegram repeating it.
    async fn typing(&self, chat: &str, who: &str, what: &str) {
        let Some(bus) = self.bus.get() else { return };
        bus.activity(chat, who, what).await;
        if what.is_empty() {
            return;
        }
        let key = (chat.to_string(), who.to_string());
        let turn = {
            let mut typing = self.typing.lock().unwrap();
            let turn = typing.entry(key.clone()).or_default();
            *turn += 1;
            *turn
        };
        let Ok(tg) = self.arc() else { return };
        tokio::spawn(async move {
            tokio::time::sleep(incoming::TYPING_FOR).await;
            let latest = tg.typing.lock().unwrap().get(&key).copied() == Some(turn);
            if latest && let Some(bus) = tg.bus.get() {
                bus.activity(&key.0, &key.1, "").await;
            }
        });
    }

    /// A notification for a new message: a person's titled with their name, a group's with
    /// the group's, each line then saying who.
    async fn notify(&self, chat: &str, message: &Message, text: String) {
        let group = sync::peer_id(chat).is_some_and(sync::is_group);
        let who = message
            .sender()
            .and_then(|s| s.name().map(str::to_string))
            .unwrap_or_default();
        let title = if group {
            self.store
                .group_name(chat)
                .unwrap_or_else(|| "Group".to_string())
        } else {
            self.store.name_of(chat, &who, false)
        };
        let line = incoming::line(
            group && message.sender_id() != Some(message.peer_id()),
            &who,
            &text,
        );
        let picture = media::cached_picture(&self.pictures, chat);
        let picture = (!picture.is_empty()).then(|| PathBuf::from(picture));
        self.notes
            .show(chat, &title, line, picture.as_deref())
            .await;
    }

    /// The chat's newest page, once per run, unless the store holds enough of it already.
    async fn warm(&self, chat: &str) {
        if !self.warm.lock().unwrap().insert(chat.to_string()) {
            return;
        }
        let Ok(client) = self.client() else { return };
        match sync::page(self, client, chat, 0, PAGE).await {
            Ok(_) => {
                if let Some(bus) = self.bus.get() {
                    bus.history(chat).await;
                }
            }
            Err(e) => {
                warn!("{chat}'s newest messages: {e}");
                self.warm.lock().unwrap().remove(chat);
            }
        }
    }

    /// Signed out on Telegram's side (the session was ended from another device).
    async fn signed_out(&self) -> ! {
        self.set_state(State::LoggedOut, "").await;
        error!("signed out by Telegram: this session was ended");
        let _ = notify::send(Notification {
            app: APP,
            icon: "dialog-warning",
            title: "Telegram signed out",
            body: "This computer was signed out. Open Inbox to sign in again.",
            critical: true,
            ..Default::default()
        })
        .await;
        let _ = self.session.wipe();
        let _ = self.store.wipe();
        std::process::exit(EXIT_LOGGED_OUT);
    }

    fn parse_reply(reply_to: &str) -> Option<i32> {
        reply_to.parse().ok()
    }

    /// What a message sent to `chat` answers: `reply_to`, or else the forum topic shown
    /// (General needs none).
    pub(super) fn reply_in(&self, chat: &str, reply_to: &str) -> Option<i32> {
        Self::parse_reply(reply_to).or_else(|| match &*self.topic.lock().unwrap() {
            Some((c, t)) if c == chat && *t > topics::GENERAL => Some(*t as i32),
            _ => None,
        })
    }

    /// The forum topic shown in `chat`, if one is.
    fn topic_in(&self, chat: &str) -> Option<u32> {
        match &*self.topic.lock().unwrap() {
            Some((c, t)) if c == chat => Some(*t),
            _ => None,
        }
    }

    /// A message of ours just sent: kept and shown at once (Telegram's own update for it
    /// comes too, and finds it kept).
    async fn sent(&self, message: &Message) -> String {
        let chat = sync::chat_id(message.peer_id());
        let id = message.id().to_string();
        if sync::keep(self, message, true).unwrap_or(false) {
            self.announce_message(&chat, &id).await;
            self.chat_changed(&chat).await;
        }
        self.notes.forget(&chat).await;
        id
    }
}

fn not_authorized(e: &InvocationError) -> bool {
    matches!(e, InvocationError::Rpc(rpc) if rpc.code == 401)
}

impl Backend for Tg {
    fn send<'a>(&'a self, chat: &'a str, text: &'a str, reply_to: &'a str) -> Reply<'a, String> {
        Box::pin(async move { format::send(self, chat, text, reply_to, false).await })
    }

    fn send_text<'a>(
        &'a self,
        chat: &'a str,
        text: &'a str,
        reply_to: &'a str,
        preview: bool,
    ) -> Reply<'a, String> {
        Box::pin(async move { format::send(self, chat, text, reply_to, preview).await })
    }

    fn link_preview<'a>(&'a self, url: &'a str) -> Reply<'a, crate::store::Shown> {
        Box::pin(async move { share::link_preview(self, url).await })
    }

    fn address(&self, search: &str) -> Option<crate::store::Chat> {
        usernames::address(self, search)
    }

    fn press<'a>(
        &'a self,
        chat: &'a str,
        message: &'a str,
        row: u32,
        col: u32,
    ) -> Reply<'a, String> {
        Box::pin(async move { buttons::press(self, chat, message, row, col).await })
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

    fn send_contact<'a>(&'a self, chat: &'a str, person: &'a str) -> Reply<'a, String> {
        Box::pin(async move { share::send_contact(self, chat, person).await })
    }

    fn send_place<'a>(
        &'a self,
        chat: &'a str,
        latitude: f64,
        longitude: f64,
        name: &'a str,
        address: &'a str,
    ) -> Reply<'a, String> {
        Box::pin(
            async move { share::send_place(self, chat, latitude, longitude, name, address).await },
        )
    }

    fn send_file<'a>(
        &'a self,
        chat: &'a str,
        path: &'a str,
        caption: &'a str,
    ) -> Reply<'a, String> {
        Box::pin(async move {
            let client = self.client()?;
            let peer = sync::peer_ref(self, chat).await?;
            let uploaded = client.upload_file(path).await?;
            let lower = path.to_lowercase();
            let photo = [".jpg", ".jpeg", ".png", ".webp"]
                .iter()
                .any(|ext| lower.ends_with(ext));
            let message = format::input(caption).reply_to(self.reply_in(chat, ""));
            let message = if photo {
                message.photo(uploaded)
            } else {
                message.document(uploaded)
            };
            let sent = client.send_message(peer, message).await?;
            Ok(self.sent(&sent).await)
        })
    }

    fn mark_read<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            self.store.set_read(chat)?;
            self.notes.forget(chat).await;
            self.chat_changed(chat).await;
            let client = self.client()?;
            let peer = sync::peer_ref(self, chat).await?;
            client.mark_as_read(peer).await?;
            Ok(())
        })
    }

    fn picture(&self, chat: &str) -> String {
        media::cached_picture(&self.pictures, chat)
    }

    fn media<'a>(&'a self, chat: &'a str, message: &'a str) -> Reply<'a, String> {
        Box::pin(async move {
            if chat == STATUS_CHAT {
                return stories::fetch(self, message).await;
            }
            media::fetch(self, chat, message).await
        })
    }

    fn listed(&self, chat: &str) {
        if chat == STATUS_CHAT
            && let Ok(tg) = self.arc()
        {
            stories::list_if_old(&tg);
        }
    }

    fn view_status<'a>(&'a self, id: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { stories::view(self, id).await })
    }

    fn post_status<'a>(&'a self, _text: &'a str, _background: u32) -> Reply<'a, String> {
        Box::pin(async {
            bail!("Telegram can't post text on a colour: a story is a photo or a video")
        })
    }

    fn post_status_file<'a>(&'a self, path: &'a str, caption: &'a str) -> Reply<'a, String> {
        Box::pin(async move { stories::post(self, path, caption).await })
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

    fn viewing(&self, chat: &str) {
        let came_on_screen = !self.on_screen(chat);
        *self.viewing.lock().unwrap() = (chat.to_string(), Instant::now());
        if chat.is_empty() {
            return;
        }
        if let Ok(tg) = self.arc() {
            let chat = chat.to_string();
            tokio::spawn(async move {
                tg.warm(&chat).await;
                if came_on_screen && let Err(e) = reactors::refresh_newest(&tg, &chat).await {
                    warn!("{chat}'s reactions: {e}");
                }
            });
        }
    }

    fn more_history<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let client = self.client()?;
            if let Some(topic) = self.topic_in(chat) {
                let before = self.store.oldest_in_topic(chat, topic, |raw| {
                    sync::decode(raw).map(|m| topics::topic_of(&m))
                });
                if topics::page(self, client, chat, topic, before, PAGE as i32).await? > 0
                    && let Some(bus) = self.bus.get()
                {
                    bus.history(chat).await;
                }
                return Ok(());
            }
            let (_, oldest) = self.store.oldest(chat)?;
            let before = oldest
                .and_then(|(id, _, _)| id.parse::<i32>().ok())
                .unwrap_or(0);
            let count = sync::page(self, client, chat, before, PAGE).await?;
            if count > 0
                && let Some(bus) = self.bus.get()
            {
                bus.history(chat).await;
            }
            Ok(())
        })
    }

    fn logout(&self) -> Reply<'_, ()> {
        Box::pin(async move {
            if let Ok(client) = self.client()
                && let Err(e) = client.sign_out().await
            {
                warn!("signing out: {e}");
            }
            self.session.wipe()?;
            self.store.wipe()?;
            tokio::spawn(async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                std::process::exit(EXIT_LOGGED_OUT);
            });
            Ok(())
        })
    }

    fn password<'a>(&'a self, password: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let ask = self
                .password
                .lock()
                .unwrap()
                .take()
                .ok_or_else(|| anyhow!("no password is being asked for"))?;
            let (tx, rx) = oneshot::channel();
            ask.send((password.to_string(), tx))
                .map_err(|_| anyhow!("signing in stopped"))?;
            rx.await
                .map_err(|_| anyhow!("signing in stopped"))?
                .map_err(|e| anyhow!(e))
        })
    }

    fn dress(&self, chat: &str, message: &mut crate::store::Shown) {
        media::dress(self, chat, message);
        topics::dress(self, chat, message);
        if matches!(message.kind.as_str(), "image" | "video")
            && let Some(raw) = self
                .store
                .raw(chat, &message.id)
                .ok()
                .flatten()
                .and_then(|(raw, _)| raw)
            && let Some(decoded) = sync::decode(&raw)
        {
            message.album = sync::album_of(&decoded);
        }
    }

    fn topics<'a>(&'a self, chat: &'a str) -> Reply<'a, Vec<(u32, String, u32)>> {
        Box::pin(async move { topics::list(self, self.client()?, chat).await })
    }

    fn folders<'a>(&'a self) -> Reply<'a, Vec<(u32, String, u32)>> {
        Box::pin(async move {
            let all = self.store.every_chat()?;
            let found = folders::list(self, self.client()?).await?;
            Ok(found
                .iter()
                .map(|f| (f.id, f.title.clone(), folders::waiting(f, &all)))
                .collect())
        })
    }

    fn folder_chats<'a>(&'a self, folder: u32, _limit: u32) -> Reply<'a, Vec<crate::store::Chat>> {
        Box::pin(async move {
            let found = folders::list(self, self.client()?).await?;
            let Some(folder) = found.into_iter().find(|f| f.id == folder) else {
                return Ok(Vec::new());
            };
            Ok(folder.chats(self.store.every_chat()?))
        })
    }

    fn viewing_topic<'a>(&'a self, chat: &'a str, topic: u32) -> Reply<'a, ()> {
        Box::pin(async move {
            *self.topic.lock().unwrap() = (topic > 0).then(|| (chat.to_string(), topic));
            if topic == 0 {
                return Ok(());
            }
            if topics::page(self, self.client()?, chat, topic, 0, PAGE as i32).await? > 0
                && let Some(bus) = self.bus.get()
            {
                bus.history(chat).await;
            }
            Ok(())
        })
    }

    fn react<'a>(&'a self, chat: &'a str, message: &'a str, emoji: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let client = self.client()?;
            let peer = sync::peer_ref(self, chat).await?;
            let reactions = if emoji.is_empty() {
                grammers_client::message::InputReactions::from(Vec::new())
            } else {
                grammers_client::message::InputReactions::from(unmarked_emoji(emoji))
            };
            client
                .send_reactions(peer, sync::message_id(message)?, reactions)
                .await?;
            // (Telegram's update with the new counts follows; ours shows at once)
            if self
                .store
                .set_reaction(chat, message, "", &incoming::as_emoji(emoji))?
            {
                self.announce_message(chat, message).await;
            }
            Ok(())
        })
    }

    fn reactors<'a>(
        &'a self,
        chat: &'a str,
        message: &'a str,
    ) -> Reply<'a, Vec<(String, Vec<String>)>> {
        Box::pin(async move { reactors::reactors(self, chat, message).await })
    }

    fn edit<'a>(&'a self, chat: &'a str, message: &'a str, text: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let client = self.client()?;
            let peer = sync::peer_ref(self, chat).await?;
            client
                .edit_message(peer, sync::message_id(message)?, format::input(text))
                .await?;
            if self.store.edit_message(chat, message, text)? {
                self.announce_message(chat, message).await;
                self.chat_changed(chat).await;
            }
            Ok(())
        })
    }

    fn delete<'a>(&'a self, chat: &'a str, message: &'a str, everyone: bool) -> Reply<'a, ()> {
        Box::pin(async move {
            let client = self.client()?;
            let peer = sync::peer_ref(self, chat).await?;
            let id = sync::message_id(message)?;
            if everyone || peer.id.kind() == grammers_session::types::PeerKind::Channel {
                client.delete_messages(peer, &[id]).await?;
            } else {
                // (only from this account's own view of the chat)
                client
                    .invoke(&tl::functions::messages::DeleteMessages {
                        revoke: false,
                        id: vec![id],
                    })
                    .await?;
            }
            if self.store.delete_message(chat, message)? {
                self.deleted(chat, message).await;
            }
            Ok(())
        })
    }

    fn forward<'a>(&'a self, chat: &'a str, message: &'a str, to: &'a str) -> Reply<'a, String> {
        Box::pin(async move {
            let client = self.client()?;
            let (from, dest) = (
                sync::peer_ref(self, chat).await?,
                sync::peer_ref(self, to).await?,
            );
            let sent = client
                .forward_messages(dest, &[sync::message_id(message)?], from)
                .await?;
            match sent.into_iter().flatten().next() {
                Some(sent) => Ok(self.sent(&sent).await),
                None => Ok(String::new()),
            }
        })
    }

    fn typing<'a>(&'a self, chat: &'a str, what: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let client = self.client()?;
            let peer = sync::peer_ref(self, chat).await?;
            let action = client.action(peer);
            match what {
                "typing" => {
                    action
                        .oneshot(tl::enums::SendMessageAction::SendMessageTypingAction)
                        .await?
                }
                "recording" => {
                    action
                        .oneshot(tl::enums::SendMessageAction::SendMessageRecordAudioAction)
                        .await?
                }
                _ => action.cancel().await?,
            }
            Ok(())
        })
    }

    fn pin<'a>(&'a self, chat: &'a str, pinned: bool) -> Reply<'a, ()> {
        Box::pin(async move {
            let client = self.client()?;
            let peer = sync::peer_ref(self, chat).await?;
            let peer: tl::enums::InputPeer = peer.into();
            client
                .invoke(&tl::functions::messages::ToggleDialogPin {
                    pinned,
                    peer: tl::enums::InputDialogPeer::Peer(tl::types::InputDialogPeer { peer }),
                })
                .await?;
            let group = sync::peer_id(chat).is_some_and(sync::is_group);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64);
            self.store
                .set_pinned(chat, group, if pinned { now } else { 0 })?;
            self.chat_changed(chat).await;
            Ok(())
        })
    }

    fn mute_chat<'a>(&'a self, chat: &'a str, until: i64) -> Reply<'a, ()> {
        Box::pin(async move {
            let client = self.client()?;
            let peer = sync::peer_ref(self, chat).await?;
            let peer: tl::enums::InputPeer = peer.into();
            let mute_until = match until {
                0 => 0,
                u if u < 0 => i32::MAX,
                u => i32::try_from(u).unwrap_or(i32::MAX),
            };
            client
                .invoke(&tl::functions::account::UpdateNotifySettings {
                    peer: tl::enums::InputNotifyPeer::Peer(tl::types::InputNotifyPeer { peer }),
                    settings: tl::enums::InputPeerNotifySettings::Settings(
                        tl::types::InputPeerNotifySettings {
                            show_previews: None,
                            silent: None,
                            mute_until: Some(mute_until),
                            sound: None,
                            stories_muted: None,
                            stories_hide_sender: None,
                            stories_sound: None,
                        },
                    ),
                })
                .await?;
            let group = sync::peer_id(chat).is_some_and(sync::is_group);
            let stored = if until < 0 { -1 } else { until * 1000 };
            self.store
                .describe_chat(chat, group, None, None, Some(stored), None)?;
            self.chat_changed(chat).await;
            Ok(())
        })
    }

    fn archive<'a>(&'a self, chat: &'a str, archived: bool) -> Reply<'a, ()> {
        Box::pin(async move {
            let client = self.client()?;
            let peer = sync::peer_ref(self, chat).await?;
            let peer: tl::enums::InputPeer = peer.into();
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
            let group = sync::peer_id(chat).is_some_and(sync::is_group);
            self.store
                .describe_chat(chat, group, None, None, None, Some(archived))?;
            self.chat_changed(chat).await;
            Ok(())
        })
    }

    fn mark_unread<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let client = self.client()?;
            let peer = sync::peer_ref(self, chat).await?;
            let peer: tl::enums::InputPeer = peer.into();
            client
                .invoke(&tl::functions::messages::MarkDialogUnread {
                    unread: true,
                    parent_peer: None,
                    peer: tl::enums::InputDialogPeer::Peer(tl::types::InputDialogPeer { peer }),
                })
                .await?;
            let group = sync::peer_id(chat).is_some_and(sync::is_group);
            self.store.set_marked(chat, group, true)?;
            self.chat_changed(chat).await;
            Ok(())
        })
    }

    fn search<'a>(&'a self, chat: &'a str, query: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { search::fetch(self, chat, query).await })
    }

    fn star<'a>(&'a self, chat: &'a str, message: &'a str, starred: bool) -> Reply<'a, ()> {
        Box::pin(async move { pins::star(self, chat, message, starred).await })
    }

    fn pin_message<'a>(&'a self, chat: &'a str, message: &'a str, seconds: u32) -> Reply<'a, ()> {
        Box::pin(async move { pins::pin(self, chat, message, seconds).await })
    }

    fn pins<'a>(&'a self, chat: &'a str) -> Reply<'a, Vec<(String, String)>> {
        Box::pin(async move { pins::list(self, chat).await })
    }

    fn played<'a>(&'a self, chat: &'a str, message: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { voice::played(self, chat, message).await })
    }

    fn record<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { voice::start(self, chat).await })
    }

    fn stop_recording(&self, send: bool) -> Reply<'_, String> {
        Box::pin(async move { voice::stop(self, send).await })
    }

    fn members<'a>(&'a self, chat: &'a str) -> Reply<'a, Vec<(String, String)>> {
        Box::pin(async move { info::members(self, chat).await })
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
}

pub async fn run(account: crate::Account) -> Result<()> {
    let (api_id, _) = app()?;
    let state_dir = account.state_dir()?;
    let cache = account.cache_dir()?;
    let (pictures, media) = (cache.join("pictures"), cache.join("media"));
    std::fs::create_dir_all(&pictures)?;
    std::fs::create_dir_all(&media)?;
    let store = Store::open(&state_dir.join("inbox.db"))?;
    // the bar counts people writing to you, and groups only where you're named
    store.quiet_groups();
    let tg = Arc::new(Tg {
        store: Arc::new(store),
        session: Arc::new(SqlSession::open(&state_dir.join("session.db"))?),
        pictures,
        media,
        notes: chat_notes::Notes::new(APP, "telegram"),
        client: OnceLock::new(),
        bus: OnceLock::new(),
        me: OnceLock::new(),
        self_id: Mutex::new(String::new()),
        viewing: Mutex::new((String::new(), Instant::now())),
        outbox: Mutex::default(),
        warm: Mutex::default(),
        password: Mutex::new(None),
        typing: Mutex::default(),
        topic: Mutex::default(),
        recording: Mutex::new(None),
        stories: stories::Stories::default(),
    });
    let _ = tg.me.set(Arc::downgrade(&tg));
    let bus = Bus::start(&account.service, tg.store.clone(), tg.clone()).await?;
    let _ = tg.bus.set(bus);
    if let (Some(bus), Some(account)) = (tg.bus.get(), tg.store.meta("account")) {
        bus.set_account(&account).await;
    }

    let SenderPool {
        runner,
        handle,
        mut updates,
    } = SenderPool::new(tg.session.clone(), api_id);
    let client = Client::new(handle);
    tokio::spawn(runner.run());
    let _ = tg.client.set(client.clone());

    let for_buttons = tg.clone();
    tokio::spawn(async move {
        let watched = notify::watch(|outcome| notes::on_outcome(&for_buttons, outcome)).await;
        if let Err(e) = watched {
            error!("notification buttons: {e}");
        }
    });

    let was_signed_in = tg.session.signed_in();
    let authorized = was_signed_in && client.is_authorized().await?;
    if was_signed_in && !authorized {
        tg.signed_out().await;
    }
    if !authorized {
        tg.set_state(State::Pairing, "").await;
        match login::by_qr(&tg, &client, &mut updates).await? {
            login::Outcome::SignedIn => info!("signed in"),
            login::Outcome::GaveUp => {
                info!("nobody scanned the code");
                std::process::exit(EXIT_NOT_PAIRED);
            }
        }
    }
    tg.set_state(State::Connecting, "").await;

    let me = client.get_me().await?;
    *tg.self_id.lock().unwrap() = sync::chat_id(me.id());
    let account = me.phone().map_or_else(
        || me.full_name(),
        |phone| format!("+{}", phone.trim_start_matches('+')),
    );
    // Another account on this store would mix two people's chats.
    if tg.store.meta("account").is_some_and(|was| was != account) {
        tg.store.wipe()?;
    }
    tg.store.set_meta("account", &account)?;
    if let Some(bus) = tg.bus.get() {
        bus.set_account(&account).await;
    }

    // The chat list first (the update stream needs its peers known to fill gaps).
    let chats = sync::dialogs(&tg, &client).await?;
    tg.set_state(State::Connected, "").await;
    stories::sweep(tg.clone());
    stories::list_if_old(&tg);
    if let Some(bus) = tg.bus.get() {
        bus.unread_changed().await;
        bus.history("").await;
    }
    // Behind the live updates: the newest pages of the top chats, then pictures (a few a
    // second; each one the shell asks for later shows as it lands).
    let behind = tg.clone();
    tokio::spawn(async move {
        for (chat, _) in chats.iter().take(WARM_CHATS) {
            behind.warm(chat).await;
        }
        let mut fetched = 0;
        for (chat, peer) in &chats {
            if behind.fetch_picture(chat, peer).await {
                fetched += 1;
                if fetched % 25 == 0
                    && let Some(bus) = behind.bus.get()
                {
                    bus.history("").await;
                }
            }
        }
        if let Some(bus) = behind.bus.get() {
            bus.history("").await;
        }
        info!("pictures: {fetched} fetched");
    });

    let mut stream = client
        .stream_updates(updates, UpdatesConfiguration { catch_up: true })
        .await
        .map_err(|e| anyhow!("updates: {e}"))?;
    let mut saved = Instant::now();
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    loop {
        tokio::select! {
            update = stream.next() => match update {
                Ok(update) => {
                    let small = match &update {
                        grammers_client::update::Update::NewMessage(m) => Some(m.clone()),
                        _ => None,
                    };
                    incoming::on_update(&tg, update).await;
                    if let Some(message) = small {
                        let tg = tg.clone();
                        tokio::spawn(async move { media::fetch_small(&tg, &message).await });
                    }
                    if let Some(bus) = tg.bus.get() {
                        bus.unread_changed().await;
                    }
                }
                Err(e) if not_authorized(&e) => tg.signed_out().await,
                Err(e) => {
                    warn!("updates: {e}");
                    if let Ok(false) = client.is_authorized().await {
                        tg.signed_out().await;
                    }
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            },
            _ = tokio::signal::ctrl_c() => break,
            _ = term.recv() => break,
        }
        if saved.elapsed() > Duration::from_secs(60) {
            let _ = stream.sync_update_state().await;
            saved = Instant::now();
        }
    }
    let _ = stream.sync_update_state().await;
    Ok(())
}
