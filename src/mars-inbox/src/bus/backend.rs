use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

use anyhow::{Result, bail};

use super::availability::{Availability, Me};
use super::call::Call;
use super::draft::Draft;
use crate::store::{Chat, Receipt, Shown};

pub type Reply<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

/// What only the service itself can do.
pub trait Backend: Send + Sync + 'static {
    /// Sends a text (answering `reply_to`, a message id, unless empty); returns the new message's id.
    fn send<'a>(&'a self, chat: &'a str, text: &'a str, reply_to: &'a str) -> Reply<'a, String>;
    /// The same, with a link's preview (`preview`: when the text has a link) or without.
    fn send_text<'a>(
        &'a self,
        chat: &'a str,
        text: &'a str,
        reply_to: &'a str,
        _preview: bool,
    ) -> Reply<'a, String> {
        self.send(chat, text, reply_to)
    }
    /// The preview a link in a message would go with (title empty: none).
    fn link_preview<'a>(&'a self, _url: &'a str) -> Reply<'a, Shown> {
        Box::pin(async { Ok(Shown::default()) })
    }
    /// Sends a file from disk (a photo with `caption`, a document under its name); returns the new message's id.
    fn send_file<'a>(&'a self, chat: &'a str, path: &'a str, caption: &'a str)
    -> Reply<'a, String>;
    /// Tells the service the chat has been read.
    fn mark_read<'a>(&'a self, chat: &'a str) -> Reply<'a, ()>;
    /// The chat's picture as a file, or empty.
    fn picture(&self, chat: &str) -> String;
    /// Starts fetching a video (or joins the fetch under way) and says at once where its
    /// file grows, whether it is whole already, and whether it is checked as it comes
    /// (the `Checked` signal says how far may be played).
    fn stream<'a>(&'a self, _chat: &'a str, _message: &'a str) -> Reply<'a, (String, bool, bool)> {
        Box::pin(async { bail!("this service can't play a file before it is whole") })
    }
    /// Fetches a message's picture or file and returns where it is: it's on screen (where
    /// a photo or a sticker is gone from the server, the phone is asked once to send it again).
    fn media<'a>(&'a self, chat: &'a str, message: &'a str) -> Reply<'a, String>;
    /// The same, asked for by you (opened): where it's gone from the server, the phone is
    /// asked to send it again.
    fn media_asked<'a>(&'a self, chat: &'a str, message: &'a str) -> Reply<'a, String> {
        self.media(chat, message)
    }
    /// Stops a fetch of the message's file that goes on apart from whoever asked for it (a
    /// video streamed as it comes). A Media fetch stops when it is dropped, so a service
    /// whose fetches all run inside the ask needs nothing here.
    fn cancel_media(&self, _chat: &str, _message: &str) {}
    /// The chat on screen right now (empty for none): it needs no notification.
    fn viewing(&self, chat: &str);
    /// Asks the service for messages older than the ones we hold of this chat; they
    /// arrive later, announced by the History signal.
    fn more_history<'a>(&'a self, chat: &'a str) -> Reply<'a, ()>;
    /// A forum's topics, General first: (id, title, unread).
    fn topics<'a>(&'a self, _chat: &'a str) -> Reply<'a, Vec<(u32, String, u32)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// The topic of a forum shown now (0: all of it): its newest messages are fetched (the
    /// History signal says when), older ones on MoreHistory, and what's sent goes there.
    fn viewing_topic<'a>(&'a self, _chat: &'a str, _topic: u32) -> Reply<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    /// The account's folders of chats, in its order: (id, title, chats waiting to be read).
    fn folders<'a>(&'a self) -> Reply<'a, Vec<(u32, String, u32)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// A folder's chats (at most `limit`), its pinned ones first, then the newest.
    fn folder_chats<'a>(&'a self, _folder: u32, _limit: u32) -> Reply<'a, Vec<Chat>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// Chats the service's own search finds (at most `limit`, the newest first), brought
    /// into the store; None for a service without one (the store's search answers then).
    fn find_chats<'a>(&'a self, _query: &'a str, _limit: u32) -> Reply<'a, Option<Vec<Chat>>> {
        Box::pin(async { Ok(None) })
    }
    /// Signs out for good: the account forgets this device.
    fn logout(&self) -> Reply<'_, ()>;
    /// The account's two-step verification password, asked for while State is "password".
    fn password<'a>(&'a self, _password: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no password to sign in with") })
    }
    /// An address and its password, asked for while State is "sign-in"; the error's words
    /// say what to change.
    fn sign_in<'a>(&'a self, _address: &'a str, _password: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service doesn't sign in with an address") })
    }
    /// Answers a mail (`message`; empty: the thread's newest from someone else) to its
    /// sender, or with `everyone` to all it went to; returns the answer's id.
    fn reply<'a>(
        &'a self,
        _chat: &'a str,
        _message: &'a str,
        _text: &'a str,
        _everyone: bool,
        _files: &'a [String],
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no mail to answer") })
    }
    /// A mail's attachment (counted from 0) as a file.
    fn attachment<'a>(
        &'a self,
        _chat: &'a str,
        _message: &'a str,
        _index: u32,
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no attachments") })
    }
    /// A mail as it was sent, as a page for the browser.
    fn original<'a>(&'a self, _chat: &'a str, _message: &'a str) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no mail") })
    }
    /// Puts one of the account's labels (by name) on every mail of a thread, or takes it off.
    fn label<'a>(&'a self, _chat: &'a str, _label: &'a str, _on: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no labels") })
    }
    /// The thread's unsent answer (or a new mail's draft), its attachments fetched as files.
    fn draft<'a>(&'a self, _chat: &'a str) -> Reply<'a, Option<Draft>> {
        Box::pin(async { Ok(None) })
    }
    /// Makes or replaces the thread's draft (`chat` empty: a new mail's first save); an
    /// empty one is dropped. Answers the thread it lives in.
    fn save_draft<'a>(&'a self, _chat: &'a str, _draft: Draft) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no drafts") })
    }
    fn drop_draft<'a>(&'a self, _chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no drafts") })
    }
    /// Sends a new mail (`draft.message` unused), dropping `chat`'s draft; answers the
    /// thread it went into, empty when the service hasn't filed it yet.
    fn compose<'a>(&'a self, _draft: Draft, _chat: &'a str) -> Reply<'a, String> {
        Box::pin(async { bail!("this service can't write new mail") })
    }
    /// Whom a new mail may go to, as (name, address): the ones written to most first.
    fn people<'a>(&'a self, _query: &'a str, _limit: u32) -> Reply<'a, Vec<(String, String)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// The shell asked for a chat's newest messages: one the store holds only a part of
    /// can be brought in whole now (the History signal says when).
    fn listed(&self, _chat: &str) {}

    /// Fills in what only the service can tell of a message (a photo's size and preview).
    fn dress(&self, _chat: &str, _message: &mut Shown) {}
    /// A chat the search names that isn't one yet (a phone number typed in), to start.
    fn address(&self, _search: &str) -> Option<Chat> {
        None
    }
    /// Fetches matches the service holds but the store may not, into the store, before it
    /// is searched (`chat` empty: in every chat).
    fn search<'a>(&'a self, _chat: &'a str, _query: &'a str) -> Reply<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    /// A group's members but you, as (id, name): whom a message can mention. A mention is
    /// written into the text as "@" and the first part of their id.
    fn members<'a>(&'a self, _chat: &'a str) -> Reply<'a, Vec<(String, String)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// Chooses `options` (by name) in a poll; none takes the vote back.
    fn vote<'a>(
        &'a self,
        _chat: &'a str,
        _message: &'a str,
        _options: &'a [String],
    ) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no polls") })
    }
    /// Asks a poll (`selectable`: how many may be chosen, 0 any number); returns its id.
    fn send_poll<'a>(
        &'a self,
        _chat: &'a str,
        _question: &'a str,
        _options: &'a [String],
        _selectable: u32,
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no polls") })
    }
    /// Presses a bot's button under a message (`row`, `col` of its `buttons`): what the bot
    /// answered, to show a moment (empty for nothing).
    fn press<'a>(
        &'a self,
        _chat: &'a str,
        _message: &'a str,
        _row: u32,
        _col: u32,
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no buttons") })
    }
    /// Stars a message (keeps it among your starred ones), or unstars it.
    fn star<'a>(&'a self, _chat: &'a str, _message: &'a str, _starred: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no starred messages") })
    }
    /// Pins a message in its chat for `seconds` (a day, a week or 30 days), or (0) unpins it.
    fn pin_message<'a>(
        &'a self,
        _chat: &'a str,
        _message: &'a str,
        _seconds: u32,
    ) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't pin messages") })
    }
    /// The messages pinned in a chat now, the latest pinned first: (id, its line).
    fn pins<'a>(&'a self, _chat: &'a str) -> Reply<'a, Vec<(String, String)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// Shares a person (a chat's id) in a chat, as a contact card.
    fn send_contact<'a>(&'a self, _chat: &'a str, _person: &'a str) -> Reply<'a, String> {
        Box::pin(async { bail!("this service can't share contacts") })
    }
    /// Shares a place in a chat.
    fn send_place<'a>(
        &'a self,
        _chat: &'a str,
        _latitude: f64,
        _longitude: f64,
        _name: &'a str,
        _address: &'a str,
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service can't share places") })
    }
    /// Who got one of our messages and when: (id, name, delivered, read, played; s, 0 not yet).
    fn message_info<'a>(&'a self, _chat: &'a str, _message: &'a str) -> Reply<'a, Vec<Receipt>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    // Status: posts are messages of the chat "status@broadcast" (ListMessages, Message,
    // Deleted, Media, MessageInfo for who saw one of yours), a day long.
    /// Someone's post was looked at (they're told, unless your read receipts are off).
    fn view_status<'a>(&'a self, _id: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no Status") })
    }
    /// Posts a line on a colour (0xRRGGBB) to whom your Status privacy says; its id.
    fn post_status<'a>(&'a self, _text: &'a str, _background: u32) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no Status") })
    }
    /// Posts a photo or video from disk, with a caption; its id.
    fn post_status_file<'a>(&'a self, _path: &'a str, _caption: &'a str) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no Status") })
    }
    fn delete_status<'a>(&'a self, _id: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no Status") })
    }
    /// Someone's Status, hidden from the list (muted) or shown again; on every device.
    fn mute_status<'a>(&'a self, _sender: &'a str, _muted: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't mute a Status") })
    }
    /// Whose Status is muted (their ids).
    fn muted_statuses<'a>(&'a self) -> Reply<'a, Vec<String>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// A voice message of theirs was played here: the sender sees it as played.
    fn played<'a>(&'a self, _chat: &'a str, _message: &'a str) -> Reply<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    /// A chat's details: a person's about and number, a group's description and members.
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
    /// Messages in the chat disappear after `seconds` (0: they stay).
    fn set_expiration<'a>(&'a self, _chat: &'a str, _seconds: u32) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no disappearing messages") })
    }
    /// A group admin's change to a member: "remove", "admin", "member".
    fn change_member<'a>(
        &'a self,
        _chat: &'a str,
        _member: &'a str,
        _what: &'a str,
    ) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't change a group's members") })
    }
    /// A group's name (empty: as it is) and description (empty: none).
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
    /// Silences a chat until `until` (s), for ever (-1), or no more (0).
    fn mute_chat<'a>(&'a self, _chat: &'a str, _until: i64) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't mute chats") })
    }
    fn archive<'a>(&'a self, _chat: &'a str, _archived: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't archive chats") })
    }
    fn mark_unread<'a>(&'a self, _chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't mark chats unread") })
    }

    /// Answers a message with an emoji (an empty one takes all of yours back). An emoji the
    /// store holds as yours arrives here as empty; a service that keeps its reactions
    /// elsewhere takes back one of yours itself.
    fn react<'a>(&'a self, _chat: &'a str, _message: &'a str, _emoji: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no reactions") })
    }

    /// Changes the text of one of our own messages.
    fn edit<'a>(&'a self, _chat: &'a str, _message: &'a str, _text: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't change a sent message") })
    }
    /// Removes a message: for everyone (our own), or only from our own devices.
    fn delete<'a>(&'a self, _chat: &'a str, _message: &'a str, _everyone: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't delete messages") })
    }
    /// Sends a message on to another chat; returns the new message's id.
    fn forward<'a>(&'a self, _chat: &'a str, _message: &'a str, _to: &'a str) -> Reply<'a, String> {
        Box::pin(async { bail!("this service can't forward messages") })
    }
    /// What we are doing in the chat right now: "typing", "recording", or "" for neither.
    fn typing<'a>(&'a self, _chat: &'a str, _what: &'a str) -> Reply<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    /// Starts recording a voice message for the chat.
    fn record<'a>(&'a self, _chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no voice messages") })
    }
    /// Ends the recording, and sends it or drops it; the new message's id, empty when dropped.
    fn stop_recording(&self, _send: bool) -> Reply<'_, String> {
        Box::pin(async { bail!("this service has no voice messages") })
    }

    // Calls, for a service that has them.
    fn call(&self) -> Call {
        Call::default()
    }
    /// Turns your camera on or off in the call there is (a voice call becomes a video call).
    fn camera<'a>(&'a self, _on: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no video calls") })
    }
    /// Your hand up (or down) in a group call.
    fn raise_hand<'a>(&'a self, _raised: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no group calls") })
    }
    /// An emoji for everyone in a group call to see a moment.
    fn call_react<'a>(&'a self, _emoji: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no group calls") })
    }
    /// Someone into the call (a call between two becomes a group call); one in it already
    /// who isn't on is rung again.
    fn add_to_call<'a>(&'a self, _person: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no group calls") })
    }
    /// Shares a screen or a window (chosen in the desktop's picker) in your camera's place,
    /// or stops.
    fn share_screen<'a>(&'a self, _on: bool) -> Reply<'a, ()> {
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
    /// Declines a call that's ringing, hangs up any other.
    fn hang_up(&self) -> Reply<'_, ()> {
        Box::pin(async { bail!("this service has no calls") })
    }
    fn mute<'a>(&'a self, _muted: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no calls") })
    }

    // Replies: the conversation under one message, kept in the store with its `parent`.
    /// The messages of a chat the service lists itself (one listing messages kept
    /// elsewhere: Slack's `~threads`), oldest first as ListMessages answers; None: the
    /// store's.
    fn list_messages(&self, _chat: &str, _before: i64, _limit: u32) -> Option<Vec<Shown>> {
        None
    }
    /// The shell asks for a message's replies (up to `before`, s; 0 the newest): ones the
    /// store doesn't hold yet are fetched before it is read.
    fn listing_replies<'a>(
        &'a self,
        _chat: &'a str,
        _parent: &'a str,
        _before: i64,
    ) -> Reply<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    /// Sends a text among a message's replies (`in_chat`: to the chat too); its id.
    fn send_reply<'a>(
        &'a self,
        _chat: &'a str,
        _parent: &'a str,
        _text: &'a str,
        _in_chat: bool,
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no replies") })
    }
    /// Sends a file among a message's replies, with a caption; its id.
    fn send_reply_file<'a>(
        &'a self,
        _chat: &'a str,
        _parent: &'a str,
        _path: &'a str,
        _caption: &'a str,
        _in_chat: bool,
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no replies") })
    }
    fn mark_replies_read<'a>(&'a self, _chat: &'a str, _parent: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no replies") })
    }
    /// Follows a message's replies (they count and notify), or no longer.
    fn follow<'a>(&'a self, _chat: &'a str, _parent: &'a str, _on: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't follow replies") })
    }
    /// The replies on screen right now (`parent` empty: none), beside `viewing`.
    fn viewing_replies(&self, _chat: &str, _parent: &str) {}
    /// Who answered a message with each emoji: (emoji, names; yours as "You").
    fn reactors<'a>(
        &'a self,
        _chat: &'a str,
        _message: &'a str,
    ) -> Reply<'a, Vec<(String, Vec<String>)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// While State is "sign-in", the workspaces one could be signed in to: (id, name,
    /// domain, icon file).
    fn workspaces<'a>(&'a self) -> Reply<'a, Vec<(String, String, String, String)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn choose_workspace<'a>(&'a self, _id: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no workspaces") })
    }

    // Availability: who is active or away, paused, in a huddle, and custom statuses.
    /// Fills in what only the service knows of a chat as it is listed (a one-to-one chat's
    /// person's availability).
    fn dress_chat(&self, _chat: &mut Chat) {}
    /// Whose availability is on screen now ([] for nobody's).
    fn watch(&self, _people: &[String]) {}
    /// What is known now of each of `people`.
    fn availability(&self, _people: &[String]) -> HashMap<String, Availability> {
        HashMap::new()
    }
    /// Your own availability; None for a service without one.
    fn me(&self) -> Option<Me> {
        None
    }
    /// Away by hand, or (false) active again whenever you use the laptop.
    fn set_presence<'a>(&'a self, _away: bool) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no presence") })
    }
    /// Pauses the account's notifications for `minutes`; 0 resumes them.
    fn pause_notifications<'a>(&'a self, _minutes: u32) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't pause notifications") })
    }
    /// Your custom status (both empty: none), cleared at `until` (s; 0 never).
    fn set_status<'a>(&'a self, _emoji: &'a str, _text: &'a str, _until: i64) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no custom status") })
    }
    /// Statuses to pick from: (emoji, text, when it clears in words, seconds; 0 never).
    fn status_choices<'a>(&'a self) -> Reply<'a, Vec<(String, String, String, i64)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// A custom emoji's picture (":name:" or "name") as a file, "" until it is fetched.
    fn custom_emoji(&self, _name: &str) -> String {
        String::new()
    }

    // Channels, scheduled messages, huddles.
    /// Channels you aren't in and could join (their `about` the purpose), `query` in a name
    /// or purpose; at most `limit`.
    fn browse<'a>(&'a self, _query: &'a str, _limit: u32) -> Reply<'a, Vec<Chat>> {
        Box::pin(async { bail!("this service has no channels to browse") })
    }
    fn join<'a>(&'a self, _chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't join channels") })
    }
    /// Makes a channel (`about` its purpose, "" none); its chat's id.
    fn create_channel<'a>(
        &'a self,
        _name: &'a str,
        _private: bool,
        _about: &'a str,
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service can't make channels") })
    }
    /// Sends `text` at `at` (s), in the chat or among `parent`'s replies; the scheduled one's id.
    fn schedule_send<'a>(
        &'a self,
        _chat: &'a str,
        _parent: &'a str,
        _text: &'a str,
        _at: i64,
    ) -> Reply<'a, String> {
        Box::pin(async { bail!("this service can't schedule messages") })
    }
    /// A scheduled message goes at `at` (s) instead; at or before now, it goes now.
    fn reschedule<'a>(&'a self, _id: &'a str, _at: i64) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service can't schedule messages") })
    }
    /// Where the chat's huddle opens in the browser.
    fn huddle_link<'a>(&'a self, _chat: &'a str) -> Reply<'a, String> {
        Box::pin(async { bail!("this service has no huddles") })
    }
    /// Starts recording a voice message among a message's replies (`in_chat`: to the chat too).
    fn record_reply<'a>(
        &'a self,
        _chat: &'a str,
        _parent: &'a str,
        _in_chat: bool,
    ) -> Reply<'a, ()> {
        Box::pin(async { bail!("this service has no voice messages among replies") })
    }
}
