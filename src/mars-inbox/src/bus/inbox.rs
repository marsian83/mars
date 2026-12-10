use crate::lock::lock;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use log::warn;
use zbus::fdo;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::OwnedValue;

use super::activity::Activity;
use super::availability::{Availability, Me};
use super::backend::Backend;
use super::draft::Draft;
use super::landing::Landing;
use super::outgoing::{MailReply, Place, ReplyFile};
use super::reactions::unmarked_emoji;
use super::state::Said;
use crate::store::{Chat, Shown, Store};

pub(super) const PATH: &str = "/org/mars/Inbox";

pub(super) struct Inbox {
    pub(super) store: Arc<Store>,
    pub(super) backend: Arc<dyn Backend>,
    pub(super) said: Arc<Mutex<Said>>,
    pub(super) landings: Mutex<HashMap<(String, String), Arc<Landing>>>,
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "it is the map_err callback, which hands the error over"
)]
fn failed(e: anyhow::Error) -> fdo::Error {
    fdo::Error::Failed(e.to_string())
}

pub(super) fn dressed(backend: &dyn Backend, chat: &mut Chat) {
    chat.picture = backend.picture(&chat.id);
    backend.dress_chat(chat);
}

impl Inbox {
    fn dressed_messages(&self, found: Vec<(String, String)>) -> Vec<(String, Shown)> {
        let mut messages = Vec::with_capacity(found.len());
        for (chat, id) in found {
            if let Ok(Some(mut shown)) = self.store.message(&chat, &id) {
                self.backend.dress(&chat, &mut shown);
                messages.push((chat, shown));
            }
        }
        messages
    }
}

#[zbus::interface(name = "org.mars.Inbox1")]
impl Inbox {
    fn list_chats(&self, limit: u32, search: &str) -> fdo::Result<Vec<Chat>> {
        let mut chats = self.store.chats(limit, search).map_err(failed)?;
        if let Some(new) = self.backend.address(search)
            && !chats.iter().any(|chat| chat.id == new.id)
        {
            chats.insert(0, new);
        }
        for chat in &mut chats {
            dressed(&*self.backend, chat);
        }
        Ok(chats)
    }

    fn list_archived(&self, limit: u32) -> fdo::Result<Vec<Chat>> {
        let mut chats = self.store.archived(limit).map_err(failed)?;
        for chat in &mut chats {
            dressed(&*self.backend, chat);
        }
        Ok(chats)
    }

    async fn members(&self, chat: &str) -> fdo::Result<Vec<(String, String)>> {
        self.backend.members(chat).await.map_err(failed)
    }

    async fn pin(&self, chat: &str, pinned: bool) -> fdo::Result<()> {
        self.backend.pin(chat, pinned).await.map_err(failed)
    }

    async fn mute_chat(&self, chat: &str, until: i64) -> fdo::Result<()> {
        self.backend.mute_chat(chat, until).await.map_err(failed)
    }

    async fn archive(&self, chat: &str, archived: bool) -> fdo::Result<()> {
        self.backend.archive(chat, archived).await.map_err(failed)
    }

    async fn mark_unread(&self, chat: &str) -> fdo::Result<()> {
        self.backend.mark_unread(chat).await.map_err(failed)
    }

    fn get_chat(&self, chat: &str) -> fdo::Result<Chat> {
        let mut found = self.store.chat(chat).map_err(failed)?.unwrap_or_default();
        if !found.id.is_empty() {
            dressed(&*self.backend, &mut found);
        }
        Ok(found)
    }

    fn list_messages(&self, chat: &str, before: i64, limit: u32) -> fdo::Result<Vec<Shown>> {
        if let Some(listed) = self.backend.list_messages(chat, before, limit) {
            return Ok(listed);
        }
        if before <= 0 {
            self.backend.listed(chat);
        }
        let mut messages = self.store.messages(chat, before, limit).map_err(failed)?;
        for message in &mut messages {
            self.backend.dress(chat, message);
        }
        Ok(messages)
    }

    async fn send(&self, chat: &str, text: &str, reply_to: &str) -> fdo::Result<String> {
        self.backend
            .send(chat, text, reply_to)
            .await
            .map_err(failed)
    }

    async fn send_text(
        &self,
        chat: &str,
        text: &str,
        reply_to: &str,
        preview: bool,
    ) -> fdo::Result<String> {
        self.backend
            .send_text(chat, text, reply_to, preview)
            .await
            .map_err(failed)
    }

    async fn link_preview(&self, url: &str) -> fdo::Result<Shown> {
        self.backend.link_preview(url).await.map_err(failed)
    }

    async fn send_file(&self, chat: &str, path: &str, caption: &str) -> fdo::Result<String> {
        self.backend
            .send_file(chat, path, caption)
            .await
            .map_err(failed)
    }

    async fn vote(&self, chat: &str, message: &str, options: Vec<String>) -> fdo::Result<()> {
        self.backend
            .vote(chat, message, &options)
            .await
            .map_err(failed)
    }

    async fn send_poll(
        &self,
        chat: &str,
        question: &str,
        options: Vec<String>,
        selectable: u32,
    ) -> fdo::Result<String> {
        self.backend
            .send_poll(chat, question, &options, selectable)
            .await
            .map_err(failed)
    }

    async fn press(&self, chat: &str, message: &str, row: u32, col: u32) -> fdo::Result<String> {
        self.backend
            .press(chat, message, row, col)
            .await
            .map_err(failed)
    }

    async fn search(
        &self,
        chat: &str,
        query: &str,
        limit: u32,
    ) -> fdo::Result<Vec<(String, Shown)>> {
        if let Err(e) = self.backend.search(chat, query).await {
            warn!("searching the service for {query:?}: {e}");
        }
        let found = self
            .store
            .search(chat, query, limit.min(200))
            .map_err(failed)?;
        Ok(self.dressed_messages(found))
    }

    async fn star(&self, chat: &str, message: &str, starred: bool) -> fdo::Result<()> {
        self.backend
            .star(chat, message, starred)
            .await
            .map_err(failed)
    }

    fn starred(&self, limit: u32) -> fdo::Result<Vec<(String, Shown)>> {
        let found = self.store.starred(limit.min(500)).map_err(failed)?;
        Ok(self.dressed_messages(found))
    }

    async fn pin_message(&self, chat: &str, message: &str, seconds: u32) -> fdo::Result<()> {
        self.backend
            .pin_message(chat, message, seconds)
            .await
            .map_err(failed)
    }

    async fn pins(&self, chat: &str) -> fdo::Result<Vec<(String, String)>> {
        self.backend.pins(chat).await.map_err(failed)
    }

    async fn send_contact(&self, chat: &str, person: &str) -> fdo::Result<String> {
        self.backend
            .send_contact(chat, person)
            .await
            .map_err(failed)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "a D-Bus method's arguments are its wire signature"
    )]
    async fn send_place(
        &self,
        chat: &str,
        latitude: f64,
        longitude: f64,
        name: &str,
        address: &str,
    ) -> fdo::Result<String> {
        self.backend
            .send_place(
                chat,
                Place {
                    latitude,
                    longitude,
                    name,
                    address,
                },
            )
            .await
            .map_err(failed)
    }

    async fn message_info(
        &self,
        chat: &str,
        message: &str,
    ) -> fdo::Result<Vec<(String, String, i64, i64, i64)>> {
        self.backend
            .message_info(chat, message)
            .await
            .map_err(failed)
    }

    async fn view_status(&self, id: &str) -> fdo::Result<()> {
        self.backend.view_status(id).await.map_err(failed)
    }

    async fn post_status(&self, text: &str, background: u32) -> fdo::Result<String> {
        self.backend
            .post_status(text, background)
            .await
            .map_err(failed)
    }

    async fn post_status_file(&self, path: &str, caption: &str) -> fdo::Result<String> {
        self.backend
            .post_status_file(path, caption)
            .await
            .map_err(failed)
    }

    async fn delete_status(&self, id: &str) -> fdo::Result<()> {
        self.backend.delete_status(id).await.map_err(failed)
    }

    async fn mute_status(&self, sender: &str, muted: bool) -> fdo::Result<()> {
        self.backend
            .mute_status(sender, muted)
            .await
            .map_err(failed)
    }

    async fn muted_statuses(&self) -> fdo::Result<Vec<String>> {
        self.backend.muted_statuses().await.map_err(failed)
    }

    async fn played(&self, chat: &str, message: &str) -> fdo::Result<()> {
        self.backend.played(chat, message).await.map_err(failed)
    }

    async fn chat_info(&self, chat: &str) -> fdo::Result<crate::store::ChatInfo> {
        self.backend.chat_info(chat).await.map_err(failed)
    }

    async fn block(&self, chat: &str, blocked: bool) -> fdo::Result<()> {
        self.backend.block(chat, blocked).await.map_err(failed)
    }

    async fn leave(&self, chat: &str) -> fdo::Result<()> {
        self.backend.leave(chat).await.map_err(failed)
    }

    async fn invite_link(&self, chat: &str, reset: bool) -> fdo::Result<String> {
        self.backend.invite_link(chat, reset).await.map_err(failed)
    }

    async fn set_expiration(&self, chat: &str, seconds: u32) -> fdo::Result<()> {
        self.backend
            .set_expiration(chat, seconds)
            .await
            .map_err(failed)
    }

    async fn change_member(&self, chat: &str, member: &str, what: &str) -> fdo::Result<()> {
        self.backend
            .change_member(chat, member, what)
            .await
            .map_err(failed)
    }

    async fn describe_group(
        &self,
        chat: &str,
        subject: &str,
        description: &str,
    ) -> fdo::Result<()> {
        self.backend
            .describe_group(chat, subject, description)
            .await
            .map_err(failed)
    }

    async fn react(&self, chat: &str, message: &str, emoji: &str) -> fdo::Result<()> {
        let yours_already = self
            .store
            .own_reaction(chat, message)
            .is_some_and(|own| unmarked_emoji(&own) == unmarked_emoji(emoji));
        let emoji = if yours_already { "" } else { emoji };
        self.backend
            .react(chat, message, emoji)
            .await
            .map_err(failed)
    }

    async fn edit(&self, chat: &str, message: &str, text: &str) -> fdo::Result<()> {
        self.backend.edit(chat, message, text).await.map_err(failed)
    }

    async fn delete(&self, chat: &str, message: &str, everyone: bool) -> fdo::Result<()> {
        self.backend
            .delete(chat, message, everyone)
            .await
            .map_err(failed)
    }

    async fn forward(&self, chat: &str, message: &str, to: &str) -> fdo::Result<String> {
        self.backend
            .forward(chat, message, to)
            .await
            .map_err(failed)
    }

    async fn typing(&self, chat: &str, what: &str) -> fdo::Result<()> {
        self.backend.typing(chat, what).await.map_err(failed)
    }

    async fn record(&self, chat: &str) -> fdo::Result<()> {
        self.backend.record(chat).await.map_err(failed)
    }

    async fn stop_recording(&self, send: bool) -> fdo::Result<String> {
        self.backend.stop_recording(send).await.map_err(failed)
    }

    async fn mark_read(&self, chat: &str) -> fdo::Result<()> {
        self.backend.mark_read(chat).await.map_err(failed)
    }

    fn viewing(&self, chat: &str) {
        self.backend.viewing(chat);
    }

    async fn media(&self, chat: &str, message: &str) -> fdo::Result<String> {
        self.landed(chat, message, false).await
    }

    async fn media_asked(&self, chat: &str, message: &str) -> fdo::Result<String> {
        self.landed(chat, message, true).await
    }

    async fn stream(&self, chat: &str, message: &str) -> fdo::Result<(String, bool, bool)> {
        self.backend.stream(chat, message).await.map_err(failed)
    }

    fn cancel_media(&self, chat: &str, message: &str) {
        self.stop_landing(chat, message);
        self.backend.cancel_media(chat, message);
    }

    async fn more_history(&self, chat: &str) -> fdo::Result<()> {
        self.backend.more_history(chat).await.map_err(failed)
    }

    async fn topics(&self, chat: &str) -> fdo::Result<Vec<(u32, String, u32)>> {
        self.backend.topics(chat).await.map_err(failed)
    }

    async fn viewing_topic(&self, chat: &str, topic: u32) -> fdo::Result<()> {
        self.backend
            .viewing_topic(chat, topic)
            .await
            .map_err(failed)
    }

    async fn folders(&self) -> fdo::Result<Vec<(u32, String, u32)>> {
        self.backend.folders().await.map_err(failed)
    }

    async fn list_folder(&self, folder: u32, limit: u32) -> fdo::Result<Vec<Chat>> {
        let mut chats = self
            .backend
            .folder_chats(folder, limit)
            .await
            .map_err(failed)?;
        chats.truncate(limit as usize);
        for chat in &mut chats {
            dressed(&*self.backend, chat);
        }
        Ok(chats)
    }

    async fn find_chats(&self, query: &str, limit: u32) -> fdo::Result<Vec<Chat>> {
        let limit = limit.min(100);
        let mut chats = match self
            .backend
            .find_chats(query, limit)
            .await
            .map_err(failed)?
        {
            Some(found) => found,
            None => self.store.chats(limit, query).map_err(failed)?,
        };
        for chat in &mut chats {
            dressed(&*self.backend, chat);
        }
        Ok(chats)
    }

    async fn label(&self, chat: &str, label: &str, on: bool) -> fdo::Result<()> {
        self.backend.label(chat, label, on).await.map_err(failed)
    }

    async fn draft(&self, chat: &str) -> fdo::Result<HashMap<String, OwnedValue>> {
        Ok(Draft::dict(self.backend.draft(chat).await.map_err(failed)?))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "a D-Bus method's arguments are its wire signature"
    )]
    async fn save_draft(
        &self,
        chat: &str,
        message: &str,
        everyone: bool,
        to: Vec<String>,
        cc: Vec<String>,
        bcc: Vec<String>,
        subject: &str,
        text: &str,
        files: Vec<String>,
    ) -> fdo::Result<String> {
        let draft = Draft {
            message: message.into(),
            everyone,
            to,
            cc,
            bcc,
            subject: subject.into(),
            text: text.into(),
            files,
        };
        self.backend.save_draft(chat, draft).await.map_err(failed)
    }

    async fn drop_draft(&self, chat: &str) -> fdo::Result<()> {
        self.backend.drop_draft(chat).await.map_err(failed)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "a D-Bus method's arguments are its wire signature"
    )]
    async fn compose(
        &self,
        to: Vec<String>,
        cc: Vec<String>,
        bcc: Vec<String>,
        subject: &str,
        text: &str,
        files: Vec<String>,
        chat: &str,
    ) -> fdo::Result<String> {
        let draft = Draft {
            to,
            cc,
            bcc,
            subject: subject.into(),
            text: text.into(),
            files,
            ..Draft::default()
        };
        self.backend.compose(draft, chat).await.map_err(failed)
    }

    async fn people(&self, query: &str, limit: u32) -> fdo::Result<Vec<(String, String)>> {
        self.backend.people(query, limit).await.map_err(failed)
    }

    async fn logout(&self) -> fdo::Result<()> {
        self.backend.logout().await.map_err(failed)
    }

    async fn password(&self, password: &str) -> fdo::Result<()> {
        self.backend.password(password).await.map_err(failed)
    }
    async fn sign_in(&self, address: &str, password: &str) -> fdo::Result<()> {
        self.backend
            .sign_in(address, password)
            .await
            .map_err(failed)
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "a D-Bus method's arguments are its wire signature"
    )]
    async fn reply(
        &self,
        chat: &str,
        message: &str,
        text: &str,
        everyone: bool,
        files: Vec<String>,
    ) -> fdo::Result<String> {
        self.backend
            .reply(
                chat,
                MailReply {
                    message,
                    text,
                    everyone,
                    files: &files,
                },
            )
            .await
            .map_err(failed)
    }
    async fn attachment(&self, chat: &str, message: &str, index: u32) -> fdo::Result<String> {
        self.backend
            .attachment(chat, message, index)
            .await
            .map_err(failed)
    }
    async fn original(&self, chat: &str, message: &str) -> fdo::Result<String> {
        self.backend.original(chat, message).await.map_err(failed)
    }

    async fn camera(&self, on: bool) -> fdo::Result<()> {
        self.backend.camera(on).await.map_err(failed)
    }

    async fn raise_hand(&self, raised: bool) -> fdo::Result<()> {
        self.backend.raise_hand(raised).await.map_err(failed)
    }

    async fn call_react(&self, emoji: &str) -> fdo::Result<()> {
        self.backend.call_react(emoji).await.map_err(failed)
    }

    async fn add_to_call(&self, person: &str) -> fdo::Result<()> {
        self.backend.add_to_call(person).await.map_err(failed)
    }

    async fn share_screen(&self, on: bool) -> fdo::Result<()> {
        self.backend.share_screen(on).await.map_err(failed)
    }

    async fn start_video_call(&self, chat: &str) -> fdo::Result<()> {
        self.backend.start_video_call(chat).await.map_err(failed)
    }

    async fn start_call(&self, chat: &str) -> fdo::Result<()> {
        self.backend.start_call(chat).await.map_err(failed)
    }

    async fn answer(&self) -> fdo::Result<()> {
        self.backend.answer().await.map_err(failed)
    }

    async fn hang_up(&self) -> fdo::Result<()> {
        self.backend.hang_up().await.map_err(failed)
    }

    async fn mute(&self, muted: bool) -> fdo::Result<()> {
        self.backend.mute(muted).await.map_err(failed)
    }

    async fn list_replies(
        &self,
        chat: &str,
        parent: &str,
        before: i64,
        limit: u32,
    ) -> fdo::Result<Vec<Shown>> {
        if let Err(e) = self.backend.listing_replies(chat, parent, before).await {
            warn!("fetching the replies to {chat} {parent}: {e:#}");
        }
        let mut replies = self
            .store
            .replies(chat, parent, before, limit.saturating_add(1))
            .map_err(failed)?;
        if replies.len() > limit as usize {
            replies.remove(0);
        } else if let Some(first) = self.store.message(chat, parent).map_err(failed)? {
            replies.insert(0, first);
        }
        for message in &mut replies {
            self.backend.dress(chat, message);
        }
        Ok(replies)
    }

    async fn send_reply(
        &self,
        chat: &str,
        parent: &str,
        text: &str,
        in_chat: bool,
    ) -> fdo::Result<String> {
        self.backend
            .send_reply(chat, parent, text, in_chat)
            .await
            .map_err(failed)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "a D-Bus method's arguments are its wire signature"
    )]
    #[expect(
        unused_variables,
        reason = "no service sends a file into the chat as well; the argument stays in the wire signature"
    )]
    async fn send_reply_file(
        &self,
        chat: &str,
        parent: &str,
        path: &str,
        caption: &str,
        in_chat: bool,
    ) -> fdo::Result<String> {
        self.backend
            .send_reply_file(
                chat,
                ReplyFile {
                    parent,
                    path,
                    caption,
                },
            )
            .await
            .map_err(failed)
    }

    async fn mark_replies_read(&self, chat: &str, parent: &str) -> fdo::Result<()> {
        self.backend
            .mark_replies_read(chat, parent)
            .await
            .map_err(failed)
    }

    async fn follow(&self, chat: &str, parent: &str, on: bool) -> fdo::Result<()> {
        self.backend.follow(chat, parent, on).await.map_err(failed)
    }

    fn viewing_replies(&self, chat: &str, parent: &str) {
        self.backend.viewing_replies(chat, parent);
    }

    async fn reactors(&self, chat: &str, message: &str) -> fdo::Result<Vec<(String, Vec<String>)>> {
        self.backend.reactors(chat, message).await.map_err(failed)
    }

    async fn workspaces(&self) -> fdo::Result<Vec<(String, String, String, String)>> {
        self.backend.workspaces().await.map_err(failed)
    }

    async fn choose_workspace(&self, id: &str) -> fdo::Result<()> {
        self.backend.choose_workspace(id).await.map_err(failed)
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands a method its D-Bus arguments owned"
    )]
    fn watch(&self, people: Vec<String>) {
        self.backend.watch(&people);
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands a method its D-Bus arguments owned"
    )]
    #[zbus(name = "Availability")]
    fn availability_of(&self, people: Vec<String>) -> HashMap<String, Availability> {
        self.backend.availability(&people)
    }

    async fn set_presence(&self, away: bool) -> fdo::Result<()> {
        self.backend.set_presence(away).await.map_err(failed)
    }

    async fn pause_notifications(&self, minutes: u32) -> fdo::Result<()> {
        self.backend
            .pause_notifications(minutes)
            .await
            .map_err(failed)
    }

    async fn set_status(&self, emoji: &str, text: &str, until: i64) -> fdo::Result<()> {
        self.backend
            .set_status(emoji, text, until)
            .await
            .map_err(failed)
    }

    async fn status_choices(&self) -> fdo::Result<Vec<(String, String, String, i64)>> {
        self.backend.status_choices().await.map_err(failed)
    }

    fn emoji_file(&self, name: &str) -> String {
        self.backend.custom_emoji(name)
    }

    async fn browse(&self, query: &str, limit: u32) -> fdo::Result<Vec<Chat>> {
        let mut chats = self
            .backend
            .browse(query, limit.min(200))
            .await
            .map_err(failed)?;
        chats.truncate(limit as usize);
        Ok(chats)
    }

    async fn join(&self, chat: &str) -> fdo::Result<()> {
        self.backend.join(chat).await.map_err(failed)
    }

    async fn create_channel(&self, name: &str, private: bool, about: &str) -> fdo::Result<String> {
        self.backend
            .create_channel(name, private, about)
            .await
            .map_err(failed)
    }

    async fn schedule_send(
        &self,
        chat: &str,
        parent: &str,
        text: &str,
        at: i64,
    ) -> fdo::Result<String> {
        self.backend
            .schedule_send(chat, parent, text, at)
            .await
            .map_err(failed)
    }

    async fn reschedule(&self, id: &str, at: i64) -> fdo::Result<()> {
        self.backend.reschedule(id, at).await.map_err(failed)
    }

    async fn huddle_link(&self, chat: &str) -> fdo::Result<String> {
        self.backend.huddle_link(chat).await.map_err(failed)
    }

    async fn record_reply(&self, chat: &str, parent: &str, in_chat: bool) -> fdo::Result<()> {
        self.backend
            .record_reply(chat, parent, in_chat)
            .await
            .map_err(failed)
    }

    #[zbus(property)]
    fn me(&self) -> HashMap<String, OwnedValue> {
        Me::dict(self.backend.me())
    }

    #[zbus(property)]
    fn title(&self) -> String {
        lock(&self.said).title.clone()
    }

    #[zbus(property)]
    fn picture(&self) -> String {
        lock(&self.said).picture.clone()
    }

    #[zbus(property)]
    fn call(&self) -> HashMap<String, OwnedValue> {
        self.backend.call().dict()
    }

    #[zbus(property)]
    fn state(&self) -> String {
        lock(&self.said).state.as_str().to_string()
    }

    #[zbus(property)]
    fn pairing_code(&self) -> String {
        lock(&self.said).pairing_code.clone()
    }

    #[zbus(property)]
    fn account(&self) -> String {
        lock(&self.said).account.clone()
    }

    #[zbus(property)]
    fn unread(&self) -> u32 {
        self.store.unread()
    }

    #[zbus(signal)]
    pub(super) async fn message(
        emitter: &SignalEmitter<'_>,
        chat: &str,
        message: Shown,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn chat_changed(emitter: &SignalEmitter<'_>, chat: Chat) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn status(
        emitter: &SignalEmitter<'_>,
        chat: &str,
        message: &str,
        status: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn progress(
        emitter: &SignalEmitter<'_>,
        chat: &str,
        message: &str,
        done: u64,
        total: u64,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn checked(
        emitter: &SignalEmitter<'_>,
        chat: &str,
        message: &str,
        upto: u64,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn deleted(
        emitter: &SignalEmitter<'_>,
        chat: &str,
        message: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn call_reaction(
        emitter: &SignalEmitter<'_>,
        who: &str,
        emoji: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn history(emitter: &SignalEmitter<'_>, chat: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn open(emitter: &SignalEmitter<'_>, chat: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn open_replies(
        emitter: &SignalEmitter<'_>,
        chat: &str,
        parent: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn activity(
        emitter: &SignalEmitter<'_>,
        chat: &str,
        activity: Activity,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn presence(
        emitter: &SignalEmitter<'_>,
        chat: &str,
        online: bool,
        last_seen: i64,
    ) -> zbus::Result<()>;

    #[zbus(signal, name = "Availability")]
    pub(super) async fn availability_changed(
        emitter: &SignalEmitter<'_>,
        person: &str,
        availability: Availability,
    ) -> zbus::Result<()>;
}
