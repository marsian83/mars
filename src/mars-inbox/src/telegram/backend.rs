use std::time::Instant;

use anyhow::bail;
use log::warn;

use super::{Tg, actions, buttons, format, info, media, pins, polls, reactors, search, share};
use super::{stories, sync, topics, usernames, voice};
use crate::bus::{Backend, Place, Reply};
use crate::lock::lock;
use crate::store::{Chat, ChatInfo, STATUS_CHAT, Shown};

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

    fn link_preview<'a>(&'a self, url: &'a str) -> Reply<'a, Shown> {
        Box::pin(async move { share::link_preview(self, url).await })
    }

    fn address(&self, search: &str) -> Option<Chat> {
        usernames::address(self, search)
    }

    fn press<'a>(
        &'a self,
        chat: &'a str,
        message: &'a str,
        row: u32,
        col: u32,
    ) -> Reply<'a, String> {
        Box::pin(async move { Box::pin(buttons::press(self, chat, message, row, col)).await })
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

    fn send_place<'a>(&'a self, chat: &'a str, place: Place<'a>) -> Reply<'a, String> {
        Box::pin(async move { share::send_place(self, chat, &place).await })
    }

    fn send_file<'a>(
        &'a self,
        chat: &'a str,
        path: &'a str,
        caption: &'a str,
    ) -> Reply<'a, String> {
        Box::pin(async move { actions::send_file(self, chat, path, caption).await })
    }

    fn mark_read<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { actions::mark_read(self, chat).await })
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

    fn muted_statuses(&self) -> Reply<'_, Vec<String>> {
        Box::pin(async move { Ok(stories::muted(self)) })
    }

    fn viewing(&self, chat: &str) {
        let came_on_screen = !self.on_screen(chat);
        *lock(&self.viewing) = (chat.to_string(), Instant::now());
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
        Box::pin(async move { actions::more_history(self, chat).await })
    }

    fn logout(&self) -> Reply<'_, ()> {
        Box::pin(async move { actions::log_out(self).await })
    }

    fn password<'a>(&'a self, password: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { actions::give_password(self, password).await })
    }

    fn dress(&self, chat: &str, message: &mut Shown) {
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

    fn folders(&self) -> Reply<'_, Vec<(u32, String, u32)>> {
        Box::pin(async move { actions::folder_list(self).await })
    }

    fn folder_chats(&self, folder: u32, _limit: u32) -> Reply<'_, Vec<Chat>> {
        Box::pin(async move { actions::folder_chats(self, folder).await })
    }

    fn viewing_topic<'a>(&'a self, chat: &'a str, topic: u32) -> Reply<'a, ()> {
        Box::pin(async move { actions::viewing_topic(self, chat, topic).await })
    }

    fn react<'a>(&'a self, chat: &'a str, message: &'a str, emoji: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { actions::react(self, chat, message, emoji).await })
    }

    fn reactors<'a>(
        &'a self,
        chat: &'a str,
        message: &'a str,
    ) -> Reply<'a, Vec<(String, Vec<String>)>> {
        Box::pin(async move { reactors::reactors(self, chat, message).await })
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
        Box::pin(async move { actions::typing(self, chat, what).await })
    }

    fn pin<'a>(&'a self, chat: &'a str, pinned: bool) -> Reply<'a, ()> {
        Box::pin(async move { actions::pin(self, chat, pinned).await })
    }

    fn mute_chat<'a>(&'a self, chat: &'a str, until: i64) -> Reply<'a, ()> {
        Box::pin(async move { actions::mute_chat(self, chat, until).await })
    }

    fn archive<'a>(&'a self, chat: &'a str, archived: bool) -> Reply<'a, ()> {
        Box::pin(async move { actions::archive(self, chat, archived).await })
    }

    fn mark_unread<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { actions::mark_unread(self, chat).await })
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
        Box::pin(async move { Box::pin(voice::stop(self, send)).await })
    }

    fn members<'a>(&'a self, chat: &'a str) -> Reply<'a, Vec<(String, String)>> {
        Box::pin(async move { info::members(self, chat).await })
    }

    fn chat_info<'a>(&'a self, chat: &'a str) -> Reply<'a, ChatInfo> {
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
