use crate::clock::unix_now;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail};

use super::session::Session;
use super::sync::{self, SCHEDULED};
use super::{
    Sl, availability, channels, clips, files, huddles, me, notes, orgs, people, pins, reactions,
    replies, scheduled, search, text,
};
use crate::bus::{Availability, Backend, Me, Reply, ReplyFile};
use crate::lock::lock;
use crate::store::{Chat, ChatInfo, Shown};
use log::warn;
use tokio::time;

const OLDER_PAGE: u32 = 50;
const LOGOUT_DELAY: Duration = Duration::from_millis(300);
const EXIT_LOGGED_OUT: i32 = 3;

impl Backend for Sl {
    fn send<'a>(&'a self, chat: &'a str, text: &'a str, reply_to: &'a str) -> Reply<'a, String> {
        Box::pin(async move {
            let (chat, parent) = self.reply_target(chat, reply_to);
            replies::send(&self.arc()?, &chat, &parent, text, false).await
        })
    }

    fn send_file<'a>(
        &'a self,
        chat: &'a str,
        path: &'a str,
        caption: &'a str,
    ) -> Reply<'a, String> {
        Box::pin(async move { files::send(&self.arc()?, chat, "", path, caption).await })
    }

    fn mark_read<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { self.mark_chat_read(chat).await })
    }

    fn mark_unread<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { self.mark_chat_unread(chat).await })
    }

    fn picture(&self, chat: &str) -> String {
        match lock(&self.dm_people).get(chat).cloned() {
            Some(person) => people::picture(self, &person),
            None => String::new(),
        }
    }

    fn media<'a>(&'a self, chat: &'a str, message: &'a str) -> Reply<'a, String> {
        Box::pin(async move { files::fetch(&self.arc()?, chat, message).await })
    }

    fn viewing(&self, chat: &str) {
        *lock(&self.viewing) = (chat.to_string(), Instant::now());
        if chat == SCHEDULED {
            self.read_scheduled_again();
        }
        self.warm(chat);
    }

    fn listed(&self, chat: &str) {
        self.warm(chat);
    }

    fn more_history<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            if chat.starts_with('~') {
                return Ok(());
            }
            let sl = self.arc()?;
            let oldest = self.store.oldest_in_chat(chat).map(|(id, _)| id);
            let got = sync::history(&sl, chat, oldest.as_deref(), None, OLDER_PAGE).await?;
            if got > 0
                && let Some(bus) = self.bus.get()
            {
                bus.history(chat).await;
            }
            Ok(())
        })
    }

    fn logout(&self) -> Reply<'_, ()> {
        Box::pin(async move {
            Session::forget(&self.state_dir)?;
            self.store.wipe()?;
            self.people.wipe();
            tokio::spawn(async {
                time::sleep(LOGOUT_DELAY).await;
                std::process::exit(EXIT_LOGGED_OUT);
            });
            Ok(())
        })
    }

    fn dress(&self, chat: &str, message: &mut Shown) {
        self.dress_in(chat, message);
    }

    fn members<'a>(&'a self, chat: &'a str) -> Reply<'a, Vec<(String, String)>> {
        Box::pin(async move { channels::members(&self.arc()?, chat).await })
    }

    fn react<'a>(&'a self, chat: &'a str, message: &'a str, emoji: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { reactions::react(&self.arc()?, chat, message, emoji).await })
    }

    fn edit<'a>(&'a self, chat: &'a str, message: &'a str, text: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            if chat == SCHEDULED {
                return scheduled::edit(&self.arc()?, message, text).await;
            }
            let written = text::write(text, &self.channels());
            self.edit_message(chat, message, &written).await
        })
    }

    fn delete<'a>(&'a self, chat: &'a str, message: &'a str, _everyone: bool) -> Reply<'a, ()> {
        Box::pin(async move {
            if chat == SCHEDULED {
                return scheduled::delete(&self.arc()?, message).await;
            }
            self.delete_message(chat, message).await
        })
    }

    fn typing<'a>(&'a self, chat: &'a str, what: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            if what == "typing" && !chat.starts_with('~') {
                self.tell_typing(chat);
            }
            Ok(())
        })
    }

    fn folders(&self) -> Reply<'_, Vec<(u32, String, u32)>> {
        Box::pin(async move {
            let folders = sync::folders(self);
            Ok(folders
                .into_iter()
                .enumerate()
                .map(|(i, (section, chats))| {
                    let waiting = chats
                        .iter()
                        .filter_map(|id| self.store.chat(id).ok().flatten())
                        .filter(|c| (c.unread > 0 || c.marked) && !c.muted)
                        .count();
                    (
                        u32::try_from(i + 1).unwrap_or(u32::MAX),
                        section.name,
                        u32::try_from(waiting).unwrap_or(u32::MAX),
                    )
                })
                .collect())
        })
    }

    fn folder_chats(&self, folder: u32, limit: u32) -> Reply<'_, Vec<Chat>> {
        Box::pin(async move {
            let folders = sync::folders(self);
            let Some((_, ids)) = folders.into_iter().nth(folder.saturating_sub(1) as usize) else {
                return Ok(Vec::new());
            };
            let mut chats: Vec<Chat> = ids
                .iter()
                .filter_map(|id| self.store.chat(id).ok().flatten())
                .filter(|c| c.ts > 0)
                .collect();
            chats.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.ts.cmp(&a.ts)));
            chats.truncate(limit as usize);
            Ok(chats)
        })
    }

    fn list_messages(&self, chat: &str, before: i64, limit: u32) -> Option<Vec<Shown>> {
        replies::is_threads(chat).then(|| replies::threads_list(self, before, limit))
    }

    fn listing_replies<'a>(&'a self, chat: &'a str, parent: &'a str, before: i64) -> Reply<'a, ()> {
        Box::pin(async move { replies::listing(&self.arc()?, chat, parent, before).await })
    }

    fn send_reply<'a>(
        &'a self,
        chat: &'a str,
        parent: &'a str,
        text: &'a str,
        in_chat: bool,
    ) -> Reply<'a, String> {
        Box::pin(async move { replies::send(&self.arc()?, chat, parent, text, in_chat).await })
    }

    fn send_reply_file<'a>(&'a self, chat: &'a str, file: ReplyFile<'a>) -> Reply<'a, String> {
        Box::pin(async move {
            files::send(&self.arc()?, chat, file.parent, file.path, file.caption).await
        })
    }

    fn mark_replies_read<'a>(&'a self, chat: &'a str, parent: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { replies::mark_read(&self.arc()?, chat, parent).await })
    }

    fn follow<'a>(&'a self, chat: &'a str, parent: &'a str, on: bool) -> Reply<'a, ()> {
        Box::pin(async move { replies::follow(&self.arc()?, chat, parent, on).await })
    }

    fn viewing_replies(&self, chat: &str, parent: &str) {
        *lock(&self.viewing_replies) = (chat.to_string(), parent.to_string(), Instant::now());
    }

    fn reactors<'a>(
        &'a self,
        chat: &'a str,
        message: &'a str,
    ) -> Reply<'a, Vec<(String, Vec<String>)>> {
        Box::pin(async move { Ok(reactions::reactors(self, chat, message)) })
    }

    fn workspaces(&self) -> Reply<'_, Vec<(String, String, String, String)>> {
        Box::pin(async move {
            let (_, teams) = self.look_in_zen(false).await;
            let mut listed = Vec::with_capacity(teams.len());
            for team in teams {
                let icon = self.icon_file(&team.id, &team.icon).await;
                listed.push((team.id.clone(), team.name.clone(), team.host(), icon));
            }
            Ok(listed)
        })
    }

    fn dress_chat(&self, chat: &mut Chat) {
        if !sync::KINDS.contains(&chat.kind.as_str()) {
            return;
        }
        (
            chat.replies_unread,
            chat.replies_ts,
            chat.replies_line,
            chat.replies_parent,
        ) = self.unread_replies(&chat.id);
        chat.huddle = lock(&self.huddles).contains_key(&chat.id);
        let shared = lock(&self.shared_with).get(&chat.id).cloned();
        if let Some(team) = shared {
            chat.org = orgs::name(self, &team);
        }
        if chat.kind != "dm" || chat.person.is_empty() {
            return;
        }
        chat.org = orgs::of_person(self, &chat.person);
        let Availability {
            presence,
            paused,
            huddling,
            status_emoji,
            status_emoji_file,
            status_text,
            status_until,
        } = availability::of(self, &chat.person, unix_now());
        chat.presence = presence;
        chat.paused = paused;
        chat.huddling = huddling;
        chat.status_emoji = status_emoji;
        chat.status_emoji_file = status_emoji_file;
        chat.status_text = status_text;
        chat.status_until = status_until;
    }

    fn watch(&self, people: &[String]) {
        if let Ok(sl) = self.arc() {
            availability::watch(&sl, people);
        }
    }

    fn availability(&self, people: &[String]) -> HashMap<String, Availability> {
        let at = unix_now();
        people
            .iter()
            .map(|id| (id.clone(), availability::of(self, id, at)))
            .collect()
    }

    fn me(&self) -> Option<Me> {
        Some(availability::me(self, unix_now()))
    }

    fn set_presence(&self, away: bool) -> Reply<'_, ()> {
        Box::pin(async move { me::set_presence(&self.arc()?, away).await })
    }

    fn pause_notifications(&self, minutes: u32) -> Reply<'_, ()> {
        Box::pin(async move { me::pause(&self.arc()?, minutes).await })
    }

    fn set_status<'a>(&'a self, emoji: &'a str, text: &'a str, until: i64) -> Reply<'a, ()> {
        Box::pin(async move { me::set_status(&self.arc()?, emoji, text, until).await })
    }

    fn status_choices(&self) -> Reply<'_, Vec<(String, String, String, i64)>> {
        Box::pin(async move { Ok(me::choices(&me::recent(&self.state_dir), unix_now())) })
    }

    fn custom_emoji(&self, name: &str) -> String {
        let name = name.trim().trim_matches(':');
        if self.is_custom(name) {
            self.emoji_file(name)
        } else {
            String::new()
        }
    }

    fn search<'a>(&'a self, chat: &'a str, query: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { search::search(&self.arc()?, chat, query).await.map(|_| ()) })
    }

    fn find_chats<'a>(&'a self, query: &'a str, limit: u32) -> Reply<'a, Option<Vec<Chat>>> {
        Box::pin(async move {
            search::find_chats(&self.arc()?, query, limit)
                .await
                .map(Some)
        })
    }

    fn star<'a>(&'a self, chat: &'a str, message: &'a str, starred: bool) -> Reply<'a, ()> {
        Box::pin(async move { pins::star(&self.arc()?, chat, message, starred).await })
    }

    fn pin_message<'a>(&'a self, chat: &'a str, message: &'a str, seconds: u32) -> Reply<'a, ()> {
        Box::pin(async move { pins::pin(&self.arc()?, chat, message, seconds).await })
    }

    fn pins<'a>(&'a self, chat: &'a str) -> Reply<'a, Vec<(String, String)>> {
        Box::pin(async move { pins::pins(&self.arc()?, chat).await })
    }

    fn chat_info<'a>(&'a self, chat: &'a str) -> Reply<'a, ChatInfo> {
        Box::pin(async move { channels::info(&self.arc()?, chat).await })
    }

    fn leave<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { channels::leave(&self.arc()?, chat).await })
    }

    fn change_member<'a>(&'a self, chat: &'a str, member: &'a str, what: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { channels::change_member(&self.arc()?, chat, member, what).await })
    }

    fn describe_group<'a>(
        &'a self,
        chat: &'a str,
        subject: &'a str,
        description: &'a str,
    ) -> Reply<'a, ()> {
        Box::pin(async move { channels::describe(&self.arc()?, chat, subject, description).await })
    }

    fn browse<'a>(&'a self, query: &'a str, limit: u32) -> Reply<'a, Vec<Chat>> {
        Box::pin(async move { channels::browse(&self.arc()?, query, limit).await })
    }

    fn join<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { channels::join(&self.arc()?, chat).await })
    }

    fn create_channel<'a>(
        &'a self,
        name: &'a str,
        private: bool,
        about: &'a str,
    ) -> Reply<'a, String> {
        Box::pin(async move { channels::create(&self.arc()?, name, private, about).await })
    }

    fn schedule_send<'a>(
        &'a self,
        chat: &'a str,
        parent: &'a str,
        text: &'a str,
        at: i64,
    ) -> Reply<'a, String> {
        Box::pin(async move { scheduled::schedule(&self.arc()?, chat, parent, text, at).await })
    }

    fn reschedule<'a>(&'a self, id: &'a str, at: i64) -> Reply<'a, ()> {
        Box::pin(async move { scheduled::reschedule(&self.arc()?, id, at).await })
    }

    fn huddle_link<'a>(&'a self, chat: &'a str) -> Reply<'a, String> {
        Box::pin(async move {
            let team = self
                .store
                .meta("team")
                .ok_or_else(|| anyhow!("not signed in to Slack yet"))?;
            if chat.is_empty() || chat.starts_with('~') {
                bail!("a huddle is in a channel or a DM");
            }
            Ok(huddles::link(&team, chat))
        })
    }

    fn record<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let (chat, parent) = notes::split(chat);
            clips::start(self, chat, parent, false)
        })
    }

    fn record_reply<'a>(&'a self, chat: &'a str, parent: &'a str, in_chat: bool) -> Reply<'a, ()> {
        Box::pin(async move { clips::start(self, chat, parent, in_chat) })
    }

    fn stop_recording(&self, send: bool) -> Reply<'_, String> {
        Box::pin(async move { clips::stop(&self.arc()?, send).await })
    }

    fn choose_workspace<'a>(&'a self, id: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let waiting = lock(&self.choosing)
                .take()
                .ok_or_else(|| anyhow!("not waiting for a workspace"))?;
            let (d, teams) = self.look_in_zen(false).await;
            let Some(team) = teams.into_iter().find(|team| team.id == id) else {
                *lock(&self.choosing) = Some(waiting);
                bail!("Zen isn't signed in to that workspace any more");
            };
            let session = Session::of(&team, &d);
            session.save(&self.state_dir)?;
            if waiting.send(session).is_err() {
                warn!("a workspace was chosen with nothing waiting for it");
            }
            Ok(())
        })
    }
}
