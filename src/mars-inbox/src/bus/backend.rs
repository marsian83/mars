use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

use anyhow::{Result, bail};

use super::availability::{Availability, Me};
use super::call::Call;
use super::draft::Draft;
use super::outgoing::{MailReply, Place, ReplyFile};
use crate::store::{Chat, Receipt, Shown};

pub(crate) type Reply<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

pub(crate) trait Backend: Send + Sync + 'static {
    fn send<'a>(&'a self, chat: &'a str, text: &'a str, reply_to: &'a str) -> Reply<'a, String>;
    fn send_text<'a>(
        &'a self,
        chat: &'a str,
        text: &'a str,
        reply_to: &'a str,
        _preview: bool,
    ) -> Reply<'a, String> {
        self.send(chat, text, reply_to)
    }
    fn link_preview<'a>(&'a self, _url: &'a str) -> Reply<'a, Shown> {
        Box::pin(async { Ok(Shown::default()) })
    }
    fn send_file<'a>(&'a self, chat: &'a str, path: &'a str, caption: &'a str)
    -> Reply<'a, String>;
    fn mark_read<'a>(&'a self, chat: &'a str) -> Reply<'a, ()>;
    fn picture(&self, chat: &str) -> String;
    fn stream<'a>(&'a self, _chat: &'a str, _message: &'a str) -> Reply<'a, (String, bool, bool)> {
        Box::pin(async { bail!("this service can't play a file before it is whole") })
    }
    fn media<'a>(&'a self, chat: &'a str, message: &'a str) -> Reply<'a, String>;
    fn media_asked<'a>(&'a self, chat: &'a str, message: &'a str) -> Reply<'a, String> {
        self.media(chat, message)
    }
    fn cancel_media(&self, _chat: &str, _message: &str) {}
    fn viewing(&self, chat: &str);
    fn more_history<'a>(&'a self, chat: &'a str) -> Reply<'a, ()>;
    fn topics<'a>(&'a self, _chat: &'a str) -> Reply<'a, Vec<(u32, String, u32)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn viewing_topic<'a>(&'a self, _chat: &'a str, _topic: u32) -> Reply<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn folders(&self) -> Reply<'_, Vec<(u32, String, u32)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn folder_chats(&self, _folder: u32, _limit: u32) -> Reply<'_, Vec<Chat>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn find_chats<'a>(&'a self, _query: &'a str, _limit: u32) -> Reply<'a, Option<Vec<Chat>>> {
        Box::pin(async { Ok(None) })
    }
    fn logout(&self) -> Reply<'_, ()>;
    fn password<'a>(&'a self, _password: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no password to sign in with") })
    }
    fn sign_in<'a>(&'a self, _address: &'a str, _password: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service doesn't sign in with an address") })
    }
    fn reply<'a>(&'a self, _chat: &'a str, _reply: MailReply<'a>) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no mail to answer") })
    }
    fn attachment<'a>(
        &'a self,
        _chat: &'a str,
        _message: &'a str,
        _index: u32,
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no attachments") })
    }
    fn original<'a>(&'a self, _chat: &'a str, _message: &'a str) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no mail") })
    }
    fn label<'a>(&'a self, _chat: &'a str, _label: &'a str, _on: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no labels") })
    }
    fn draft<'a>(&'a self, _chat: &'a str) -> Reply<'a, Option<Draft>> {
        Box::pin(async { Ok(None) })
    }
    fn save_draft<'a>(&'a self, _chat: &'a str, _draft: Draft) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no drafts") })
    }
    fn drop_draft<'a>(&'a self, _chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no drafts") })
    }
    fn compose<'a>(&'a self, _draft: Draft, _chat: &'a str) -> Reply<'a, String> {
        Box::pin(async { bail!("this service can't write new mail") })
    }
    fn people<'a>(&'a self, _query: &'a str, _limit: u32) -> Reply<'a, Vec<(String, String)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn listed(&self, _chat: &str) {}

    fn dress(&self, _chat: &str, _message: &mut Shown) {}
    fn address(&self, _search: &str) -> Option<Chat> {
        None
    }
    fn search<'a>(&'a self, _chat: &'a str, _query: &'a str) -> Reply<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn members<'a>(&'a self, _chat: &'a str) -> Reply<'a, Vec<(String, String)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn vote<'a>(
        &'a self,
        _chat: &'a str,
        _message: &'a str,
        _options: &'a [String],
    ) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no polls") })
    }
    fn send_poll<'a>(
        &'a self,
        _chat: &'a str,
        _question: &'a str,
        _options: &'a [String],
        _selectable: u32,
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no polls") })
    }
    fn press<'a>(
        &'a self,
        _chat: &'a str,
        _message: &'a str,
        _row: u32,
        _col: u32,
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no buttons") })
    }
    fn star<'a>(&'a self, _chat: &'a str, _message: &'a str, _starred: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no starred messages") })
    }
    fn pin_message<'a>(
        &'a self,
        _chat: &'a str,
        _message: &'a str,
        _seconds: u32,
    ) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't pin messages") })
    }
    fn pins<'a>(&'a self, _chat: &'a str) -> Reply<'a, Vec<(String, String)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn send_contact<'a>(&'a self, _chat: &'a str, _person: &'a str) -> Reply<'a, String> {
        Box::pin(async { bail!("this service can't share contacts") })
    }
    fn send_place<'a>(&'a self, _chat: &'a str, _place: Place<'a>) -> Reply<'a, String> {
        Box::pin(async { bail!("this service can't share places") })
    }
    fn message_info<'a>(&'a self, _chat: &'a str, _message: &'a str) -> Reply<'a, Vec<Receipt>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn view_status<'a>(&'a self, _id: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no Status") })
    }
    fn post_status<'a>(&'a self, _text: &'a str, _background: u32) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no Status") })
    }
    fn post_status_file<'a>(&'a self, _path: &'a str, _caption: &'a str) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no Status") })
    }
    fn delete_status<'a>(&'a self, _id: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no Status") })
    }
    fn mute_status<'a>(&'a self, _sender: &'a str, _muted: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't mute a Status") })
    }
    fn muted_statuses(&self) -> Reply<'_, Vec<String>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn played<'a>(&'a self, _chat: &'a str, _message: &'a str) -> Reply<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn chat_info<'a>(&'a self, _chat: &'a str) -> Reply<'a, crate::store::ChatInfo> {
        Box::pin(async { bail!("this service has no details to show") })
    }
    fn block<'a>(&'a self, _chat: &'a str, _blocked: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't block") })
    }
    fn leave<'a>(&'a self, _chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't leave groups") })
    }
    fn invite_link<'a>(&'a self, _chat: &'a str, _reset: bool) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no invite links") })
    }
    fn set_expiration<'a>(&'a self, _chat: &'a str, _seconds: u32) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no disappearing messages") })
    }
    fn change_member<'a>(
        &'a self,
        _chat: &'a str,
        _member: &'a str,
        _what: &'a str,
    ) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't change a group's members") })
    }
    fn describe_group<'a>(
        &'a self,
        _chat: &'a str,
        _subject: &'a str,
        _description: &'a str,
    ) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't change a group") })
    }
    fn pin<'a>(&'a self, _chat: &'a str, _pinned: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't pin chats") })
    }
    fn mute_chat<'a>(&'a self, _chat: &'a str, _until: i64) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't mute chats") })
    }
    fn archive<'a>(&'a self, _chat: &'a str, _archived: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't archive chats") })
    }
    fn mark_unread<'a>(&'a self, _chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't mark chats unread") })
    }

    fn react<'a>(&'a self, _chat: &'a str, _message: &'a str, _emoji: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no reactions") })
    }

    fn edit<'a>(&'a self, _chat: &'a str, _message: &'a str, _text: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't change a sent message") })
    }
    fn delete<'a>(&'a self, _chat: &'a str, _message: &'a str, _everyone: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't delete messages") })
    }
    fn forward<'a>(&'a self, _chat: &'a str, _message: &'a str, _to: &'a str) -> Reply<'a, String> {
        Box::pin(async { bail!("this service can't forward messages") })
    }
    fn typing<'a>(&'a self, _chat: &'a str, _what: &'a str) -> Reply<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn record<'a>(&'a self, _chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no voice messages") })
    }
    fn stop_recording(&self, _send: bool) -> Reply<'_, String> {
        Box::pin(async { bail!("this service has no voice messages") })
    }

    fn call(&self) -> Call {
        Call::default()
    }
    fn camera(&self, _on: bool) -> Reply<'_, ()> {
        Box::pin(async { bail!("this service has no video calls") })
    }
    fn raise_hand(&self, _raised: bool) -> Reply<'_, ()> {
        Box::pin(async { bail!("this service has no group calls") })
    }
    fn call_react<'a>(&'a self, _emoji: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no group calls") })
    }
    fn add_to_call<'a>(&'a self, _person: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no group calls") })
    }
    fn share_screen(&self, _on: bool) -> Reply<'_, ()> {
        Box::pin(async { bail!("this service has no video calls") })
    }
    fn start_video_call<'a>(&'a self, _chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no video calls") })
    }
    fn start_call<'a>(&'a self, _chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no calls") })
    }
    fn answer(&self) -> Reply<'_, ()> {
        Box::pin(async { bail!("this service has no calls") })
    }
    fn hang_up(&self) -> Reply<'_, ()> {
        Box::pin(async { bail!("this service has no calls") })
    }
    fn mute(&self, _muted: bool) -> Reply<'_, ()> {
        Box::pin(async { bail!("this service has no calls") })
    }

    fn list_messages(&self, _chat: &str, _before: i64, _limit: u32) -> Option<Vec<Shown>> {
        None
    }
    fn listing_replies<'a>(
        &'a self,
        _chat: &'a str,
        _parent: &'a str,
        _before: i64,
    ) -> Reply<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn send_reply<'a>(
        &'a self,
        _chat: &'a str,
        _parent: &'a str,
        _text: &'a str,
        _in_chat: bool,
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no replies") })
    }
    fn send_reply_file<'a>(&'a self, _chat: &'a str, _file: ReplyFile<'a>) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no replies") })
    }
    fn mark_replies_read<'a>(&'a self, _chat: &'a str, _parent: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no replies") })
    }
    fn follow<'a>(&'a self, _chat: &'a str, _parent: &'a str, _on: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't follow replies") })
    }
    fn viewing_replies(&self, _chat: &str, _parent: &str) {}
    fn reactors<'a>(
        &'a self,
        _chat: &'a str,
        _message: &'a str,
    ) -> Reply<'a, Vec<(String, Vec<String>)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn workspaces(&self) -> Reply<'_, Vec<(String, String, String, String)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn choose_workspace<'a>(&'a self, _id: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no workspaces") })
    }

    fn dress_chat(&self, _chat: &mut Chat) {}
    fn watch(&self, _people: &[String]) {}
    fn availability(&self, _people: &[String]) -> HashMap<String, Availability> {
        HashMap::new()
    }
    fn me(&self) -> Option<Me> {
        None
    }
    fn set_presence(&self, _away: bool) -> Reply<'_, ()> {
        Box::pin(async { bail!("this service has no presence") })
    }
    fn pause_notifications(&self, _minutes: u32) -> Reply<'_, ()> {
        Box::pin(async { bail!("this service can't pause notifications") })
    }
    fn set_status<'a>(&'a self, _emoji: &'a str, _text: &'a str, _until: i64) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no custom status") })
    }
    fn status_choices(&self) -> Reply<'_, Vec<(String, String, String, i64)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn custom_emoji(&self, _name: &str) -> String {
        String::new()
    }

    fn browse<'a>(&'a self, _query: &'a str, _limit: u32) -> Reply<'a, Vec<Chat>> {
        Box::pin(async { bail!("this service has no channels to browse") })
    }
    fn join<'a>(&'a self, _chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't join channels") })
    }
    fn create_channel<'a>(
        &'a self,
        _name: &'a str,
        _private: bool,
        _about: &'a str,
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service can't make channels") })
    }
    fn schedule_send<'a>(
        &'a self,
        _chat: &'a str,
        _parent: &'a str,
        _text: &'a str,
        _at: i64,
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service can't schedule messages") })
    }
    fn reschedule<'a>(&'a self, _id: &'a str, _at: i64) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't schedule messages") })
    }
    fn huddle_link<'a>(&'a self, _chat: &'a str) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no huddles") })
    }
    fn record_reply<'a>(
        &'a self,
        _chat: &'a str,
        _parent: &'a str,
        _in_chat: bool,
    ) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no voice messages among replies") })
    }
}
