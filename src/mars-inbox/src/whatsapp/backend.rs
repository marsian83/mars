use crate::lock::lock;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::anyhow;
use whatsapp_rust::prelude::*;

use super::{
    EXIT_LOGGED_OUT, Wa, actions, calls, chats, details, info, is_group, links, media, mentions,
    pins, polls, presence, send_text, share, stories, voice,
};
use crate::bus::{Backend, Call, Place, Reply, reactors_by_emoji};

const ANSWER_LEAVES_FIRST: Duration = Duration::from_millis(300);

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
        Box::pin(async move { send_text::send(self, chat, text, reply_to, preview).await })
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
        *lock(&self.viewing) = (chat.to_string(), Instant::now());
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

    fn send_place<'a>(&'a self, chat: &'a str, place: Place<'a>) -> Reply<'a, String> {
        Box::pin(async move { share::place(self, chat, &place).await })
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

    fn muted_statuses(&self) -> Reply<'_, Vec<String>> {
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

    fn camera(&self, on: bool) -> Reply<'_, ()> {
        Box::pin(async move { calls::camera(&self.arc()?, on).await })
    }

    fn raise_hand(&self, raised: bool) -> Reply<'_, ()> {
        Box::pin(async move { calls::raise_hand(&self.arc()?, raised).await })
    }

    fn call_react<'a>(&'a self, emoji: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { calls::react(&self.arc()?, emoji) })
    }

    fn add_to_call<'a>(&'a self, person: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { calls::add_person(&self.arc()?, person).await })
    }

    fn share_screen(&self, on: bool) -> Reply<'_, ()> {
        Box::pin(async move { calls::share_screen(&self.arc()?, on).await })
    }

    fn answer(&self) -> Reply<'_, ()> {
        Box::pin(async move { calls::answer(&self.arc()?).await })
    }

    fn hang_up(&self) -> Reply<'_, ()> {
        Box::pin(async move { calls::hang_up(&self.arc()?).await })
    }

    fn mute(&self, muted: bool) -> Reply<'_, ()> {
        Box::pin(async move { calls::mute(&self.arc()?, muted).await })
    }

    fn logout(&self) -> Reply<'_, ()> {
        Box::pin(async move {
            let client = Arc::clone(
                self.client
                    .get()
                    .ok_or_else(|| anyhow!("not started yet"))?,
            );
            *lock(&self.leaving) = true;
            let report = client.logout().await;
            log::info!("signed out: {:?}", report.deregistration);
            self.forget_session();
            self.store.wipe().ok();
            tokio::spawn(async {
                tokio::time::sleep(ANSWER_LEAVES_FIRST).await;
                std::process::exit(EXIT_LOGGED_OUT);
            });
            Ok(())
        })
    }
}
