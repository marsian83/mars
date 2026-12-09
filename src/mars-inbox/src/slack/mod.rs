//! The Slack daemon: one workspace, signed in with the session Zen already has (its `d`
//! cookie and the web client's token), kept live over the web client's socket. A channel,
//! DM or group DM is a chat; a reply is a message with a `parent`. Threads (the replies you
//! follow) and Activity (mentions of you, replies and reactions to yours) are chats of
//! their own, pinned first.
//!
//! It speaks Slack's web API as the browser does, carefully: one limiter for everything,
//! pages capped, people fetched as they're needed, and web-client methods given up on for
//! the run when a workspace refuses them. A session Slack ends stops all traffic; Zen is
//! read again once, and otherwise the shell asks which workspace (State "sign-in").

mod activity;
mod api;
mod availability;
mod channels;
mod clips;
mod emoji;
mod events;
mod files;
mod huddles;
mod me;
mod notes;
mod orgs;
mod people;
mod pins;
mod reactions;
mod replies;
mod rich;
mod scheduled;
mod search;
mod session;
mod snappy;
mod socket;
mod sync;
mod text;
mod unfurls;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, Weak};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use log::{debug, error, info, warn};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::bus::{Availability, Backend, Bus, Me, Reply, State};
use crate::chat_notes;
use crate::store::{Chat, ChatInfo, Shown, Store};
use api::Api;
use session::{Session, Team};
use sync::{ACTIVITY, SCHEDULED, THREADS};

pub const APP: &str = "Slack";
const EXIT_LOGGED_OUT: i32 = 3;
/// The shell repeats Viewing while a chat is on screen; past this it isn't any more.
const VIEWING_FOR: Duration = Duration::from_secs(50);
/// Typing is told to Slack at most this often.
const TYPING_EVERY: Duration = Duration::from_secs(3);
/// Zen is read again at most this often while a workspace is being chosen.
const LOOK_AGAIN: Duration = Duration::from_secs(10);
/// The scheduled messages are read again on screen at most this often.
const SCHEDULED_AGAIN: Duration = Duration::from_secs(30);
/// The newest page fetched when a chat is opened with nothing of it held.
const OPENED_PAGE: u32 = 30;
const OLDER_PAGE: u32 = 50;
const ICON_BYTES: u64 = 1 << 20;
const EMOJI_BYTES: u64 = 512 << 10;
/// A session Zen gave again isn't taken again if it dies within this long.
const REVIVED_FOR: Duration = Duration::from_secs(600);
/// Where Zen says which Firefox it is (for the user agent).
const ZEN_INI: &str = "/opt/zen-browser-bin/application.ini";

/// Now, in seconds.
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// An event as a short line for the log.
/// A fetched file kept in the cache, as a path to show; an empty one (left by a failed
/// fetch) is not kept.
pub fn cached(file: &Path) -> Option<String> {
    file.metadata()
        .is_ok_and(|m| m.len() > 0)
        .then(|| file.to_string_lossy().into_owned())
}

pub fn shortened(value: &Value) -> String {
    let text = value.to_string();
    if text.len() <= 300 {
        text
    } else {
        format!("{}…", &text[..text.floor_char_boundary(300)])
    }
}

/// Someone who may be mentioned: (id, name).
type Member = (String, String);

/// The workspaces Zen is signed in to, as last looked at.
#[derive(Default)]
struct Found {
    at: Option<Instant>,
    d: String,
    teams: Vec<Team>,
}

pub struct Sl {
    store: Arc<Store>,
    state_dir: PathBuf,
    cache_dir: PathBuf,
    pictures: PathBuf,
    media: PathBuf,
    emoji_dir: PathBuf,
    notes: chat_notes::Notes,
    bus: OnceLock<Bus>,
    me: OnceLock<Weak<Sl>>,
    /// The Firefox user agent of the Zen whose session this is.
    ua: String,
    api: RwLock<Option<Arc<Api>>>,
    /// Your own user id in the workspace.
    user: Mutex<String>,
    people: people::People,
    prefs: Mutex<notes::Prefs>,
    /// The two settings the prefs are read from, as Slack last gave them.
    prefs_text: Mutex<(String, String)>,
    /// The user groups you're in.
    my_groups: Mutex<HashSet<String>>,
    /// The workspace's own emoji.
    custom: Mutex<HashMap<String, emoji::Custom>>,
    emoji_asked: Mutex<HashSet<String>>,
    emoji_reload: AtomicBool,
    sections: Mutex<Vec<sync::Section>>,
    /// Per chat, (how far it was read, its newest message) in Slack's times.
    marks: Mutex<HashMap<String, (String, String)>>,
    /// Each DM's person, and each group DM's (people, Slack's name for it).
    dm_people: Mutex<HashMap<String, String>>,
    group_dms: Mutex<HashMap<String, (Vec<String>, String)>>,
    /// Who may be mentioned per chat, kept a little while.
    members: Mutex<HashMap<String, (Instant, Vec<Member>)>>,
    viewing: Mutex<(String, Instant)>,
    viewing_replies: Mutex<(String, String, Instant)>,
    typing_sent: Mutex<HashMap<String, Instant>>,
    typing_turns: Mutex<HashMap<(String, String, String), u64>>,
    /// Frames for the socket, while it is up.
    outbox: Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>,
    reconnect_url: Mutex<Option<String>>,
    frame: AtomicU64,
    /// Chats whose newest page was fetched this run.
    warm: Mutex<HashSet<String>>,
    replies_fetched: Mutex<HashMap<(String, String), Instant>>,
    unknown_events: Mutex<HashSet<String>>,
    found: tokio::sync::Mutex<Found>,
    /// While a workspace is to be chosen: where ChooseWorkspace hands it.
    choosing: Mutex<Option<oneshot::Sender<Session>>>,
    availability: Mutex<availability::Watched>,
    /// The compositor says you're using the laptop.
    at_laptop: AtomicBool,
    browsed: Mutex<channels::Browsed>,
    groups: Mutex<channels::Groups>,
    huddles: Mutex<huddles::Rooms>,
    /// Other workspaces' names (Slack Connect), and each shared channel's other workspace.
    orgs: Mutex<orgs::Names>,
    shared_with: Mutex<HashMap<String, String>>,
    previews_asked: Mutex<HashSet<String>>,
    recording: Mutex<Option<clips::Recorded>>,
    /// Which wait for the soonest scheduled message is the latest; when they were last read.
    scheduled_wake: AtomicU64,
    scheduled_read: Mutex<Option<Instant>>,
}

/// Names as the text conversion asks for them.
pub struct Names<'a>(&'a Sl);

impl text::Names for Names<'_> {
    fn person(&self, id: &str) -> Option<String> {
        self.0.people.name(id)
    }
    fn channel(&self, id: &str) -> Option<String> {
        self.0.store.group_name(id)
    }
    fn custom(&self, name: &str) -> bool {
        self.0.is_custom(name)
    }
}

/// The workspace's channels, for what is sent.
pub struct Channels<'a>(&'a Sl);

impl text::Channels for Channels<'_> {
    fn by_name(&self, name: &str) -> Option<String> {
        let found = self.0.store.chats(50, name).ok()?;
        found
            .into_iter()
            .find(|chat| chat.name == name && matches!(chat.kind.as_str(), "channel" | "private"))
            .map(|chat| chat.id)
    }
    fn is_channel(&self, id: &str) -> bool {
        matches!(self.0.store.kind(id).as_str(), "channel" | "private")
    }
}

impl Sl {
    fn new(store: Store, state_dir: PathBuf, cache_dir: PathBuf, ua: String) -> Arc<Self> {
        let sl = Arc::new(Sl {
            store: Arc::new(store),
            people: people::People::load(&state_dir.join("people.json")),
            pictures: cache_dir.join("pictures"),
            media: cache_dir.join("media"),
            emoji_dir: cache_dir.join("emoji"),
            state_dir,
            cache_dir,
            notes: chat_notes::Notes::new(APP, "slack"),
            bus: OnceLock::new(),
            me: OnceLock::new(),
            ua,
            api: RwLock::new(None),
            user: Mutex::default(),
            prefs: Mutex::default(),
            prefs_text: Mutex::default(),
            my_groups: Mutex::default(),
            custom: Mutex::default(),
            emoji_asked: Mutex::default(),
            emoji_reload: AtomicBool::new(false),
            sections: Mutex::default(),
            marks: Mutex::default(),
            dm_people: Mutex::default(),
            group_dms: Mutex::default(),
            members: Mutex::default(),
            viewing: Mutex::new((String::new(), Instant::now())),
            viewing_replies: Mutex::new((String::new(), String::new(), Instant::now())),
            typing_sent: Mutex::default(),
            typing_turns: Mutex::default(),
            outbox: Mutex::new(None),
            reconnect_url: Mutex::new(None),
            frame: AtomicU64::new(1),
            warm: Mutex::default(),
            replies_fetched: Mutex::default(),
            unknown_events: Mutex::default(),
            found: tokio::sync::Mutex::default(),
            choosing: Mutex::new(None),
            availability: Mutex::default(),
            at_laptop: AtomicBool::new(false),
            browsed: Mutex::default(),
            groups: Mutex::default(),
            huddles: Mutex::default(),
            orgs: Mutex::default(),
            shared_with: Mutex::default(),
            previews_asked: Mutex::default(),
            recording: Mutex::new(None),
            scheduled_wake: AtomicU64::new(0),
            scheduled_read: Mutex::new(None),
        });
        let _ = sl.me.set(Arc::downgrade(&sl));
        sl
    }

    #[cfg(test)]
    pub fn for_tests(store: Store) -> Arc<Self> {
        let dir = std::env::temp_dir().join(format!("mars-inbox-slack-sl-{}", std::process::id()));
        Self::new(store, dir.clone(), dir, "test".into())
    }

    fn arc(&self) -> Result<Arc<Sl>> {
        self.me
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| anyhow!("shutting down"))
    }

    fn api(&self) -> Result<Arc<Api>> {
        self.api
            .read()
            .unwrap()
            .clone()
            .ok_or_else(|| anyhow!("not signed in to Slack yet"))
    }

    fn me_id(&self) -> String {
        let user = self.user.lock().unwrap().clone();
        if user.is_empty() {
            self.store.meta("me").unwrap_or_default()
        } else {
            user
        }
    }

    fn names(&self) -> Names<'_> {
        Names(self)
    }

    fn channels(&self) -> Channels<'_> {
        Channels(self)
    }

    fn next_id(&self) -> u64 {
        self.frame.fetch_add(1, Ordering::Relaxed)
    }

    fn is_custom(&self, name: &str) -> bool {
        matches!(
            self.custom.lock().unwrap().get(name),
            Some(emoji::Custom::Picture(_))
        )
    }

    /// What to call someone: their name in the workspace, else what the store has.
    fn person_name(&self, id: &str) -> String {
        self.people
            .name(id)
            .unwrap_or_else(|| self.store.name_of(id, "", true))
    }

    /// A chat's name as the list shows it.
    fn chat_title(&self, chat: &str) -> String {
        self.store
            .chat(chat)
            .ok()
            .flatten()
            .map_or_else(|| chat.to_string(), |c| c.name)
    }

    fn chats_with_person(&self, id: &str) -> Vec<String> {
        self.dm_people
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, person)| *person == id)
            .map(|(chat, _)| chat.clone())
            .collect()
    }

    fn group_dms_with(&self, id: &str) -> Vec<String> {
        self.group_dms
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, (people, _))| people.iter().any(|p| p == id))
            .map(|(chat, _)| chat.clone())
            .collect()
    }

    fn on_screen(&self, chat: &str) -> bool {
        let viewing = self.viewing.lock().unwrap();
        viewing.0 == chat && viewing.1.elapsed() < VIEWING_FOR
    }

    fn on_screen_replies(&self, chat: &str, parent: &str) -> bool {
        let viewing = self.viewing_replies.lock().unwrap();
        viewing.0 == chat && viewing.1 == parent && viewing.2.elapsed() < VIEWING_FOR
    }

    /// One of the two notification settings changed: read them again.
    fn set_prefs(&self, name: &str, value: &str) {
        let mut text = self.prefs_text.lock().unwrap();
        match name {
            "all_notifications_prefs" => text.0 = value.to_string(),
            _ => text.1 = value.to_string(),
        }
        *self.prefs.lock().unwrap() = notes::Prefs::parse(&text.0, &text.1);
    }

    /// A frame for the socket; false while it's down.
    fn send_frame(&self, frame: Value) -> bool {
        self.outbox
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|tx| tx.send(frame.to_string()).is_ok())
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

    /// Tells the shell about a message as the store now has it.
    async fn announce(&self, chat: &str, id: &str) {
        if let (Some(bus), Ok(Some(shown))) = (self.bus.get(), self.store.message(chat, id)) {
            bus.message(chat, shown).await;
        }
    }

    /// A workspace emoji's picture as a file, or "" (fetched in the background the first
    /// time; lists are reloaded once it's here).
    fn emoji_file(&self, name: &str) -> String {
        let Some(emoji::Custom::Picture(url)) = self.custom.lock().unwrap().get(name).cloned()
        else {
            return String::new();
        };
        let file = emoji::file(&self.emoji_dir, name, &url);
        if let Some(cached) = cached(&file) {
            return cached;
        }
        if !self.emoji_asked.lock().unwrap().insert(name.to_string()) {
            return String::new();
        }
        let Ok(sl) = self.arc() else {
            return String::new();
        };
        tokio::spawn(async move {
            let fetched = api::fetch_public(&url, &sl.ua, EMOJI_BYTES)
                .await
                .and_then(|bytes| {
                    std::fs::create_dir_all(&sl.emoji_dir)?;
                    let part = file.with_extension("part");
                    std::fs::write(&part, bytes)?;
                    std::fs::rename(&part, &file)?;
                    Ok(())
                });
            match fetched {
                Ok(()) => {
                    // (one reload for a batch of them)
                    if !sl.emoji_reload.swap(true, Ordering::Relaxed) {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        sl.emoji_reload.store(false, Ordering::Relaxed);
                        if let Some(bus) = sl.bus.get() {
                            bus.history("").await;
                        }
                    }
                }
                Err(e) => debug!("emoji {url}: {e:#}"),
            }
        });
        String::new()
    }

    /// Fills in what the store can't tell of a message: its text as Slack's formatting
    /// reads (names as they are now), mentions, links, emoji, reactions, its file, who
    /// answered among its replies; on the Activity row, where it is and what happened.
    fn dress_in(&self, chat: &str, shown: &mut Shown) {
        let Ok(Some((Some(raw), _))) = self.store.raw(chat, &shown.id) else {
            return;
        };
        let Ok(raw) = serde_json::from_slice::<Value>(&raw) else {
            return;
        };
        if chat == SCHEDULED {
            let text = |key: &str| {
                raw.get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            let origin = text("_origin");
            self.dress_message(&origin, shown, &raw);
            shown.scheduled = shown.ts;
            shown.parent = text("_parent");
            shown.origin_name = self.chat_title(&origin);
            shown.origin = origin;
            return;
        }
        if chat == ACTIVITY {
            let text = |key: &str| {
                raw.get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            let origin = text("_origin");
            self.dress_message(&origin, shown, &raw);
            shown.origin_name = self.chat_title(&origin);
            shown.origin = origin;
            shown.activity = text("_activity");
            // (a reaction's row: its emoji is the whole of `reactions`)
            let reacted = text("_emoji");
            if !reacted.is_empty() {
                if self.is_custom(&reacted) {
                    shown.reactions = format!(":{reacted}:");
                    if !shown.emoji.iter().any(|(name, _)| *name == shown.reactions) {
                        shown
                            .emoji
                            .push((shown.reactions.clone(), self.emoji_file(&reacted)));
                    }
                } else {
                    shown.reactions = reactions::shown_as(&reacted);
                }
                shown.yours.clear();
                shown.reacted.clear();
            }
            return;
        }
        self.dress_message(chat, shown, &raw);
    }

    fn dress_message(&self, chat: &str, shown: &mut Shown, raw: &Value) {
        let me = self.me_id();
        let read = text::read_message(raw, &self.names());
        if shown.kind != "deleted" {
            if matches!(
                shown.kind.as_str(),
                "image" | "video" | "voice" | "audio" | "document"
            ) || !read.text.trim().is_empty()
            {
                shown.text = read.text.clone();
            }
            let groups = self.my_groups.lock().unwrap().clone();
            shown.for_you = !shown.me
                && read.mention_ids.iter().any(|id| {
                    *id == me
                        || groups.contains(id)
                        || matches!(id.as_str(), "!here" | "!channel" | "!everyone")
                });
            shown.mentions = read.mentions.clone();
            shown.mention_ids = read.mention_ids.clone();
            shown.links = read.links.clone();
        }
        if !shown.sender.is_empty() && !shown.me {
            let own = raw
                .get("username")
                .and_then(Value::as_str)
                .filter(|n| !n.is_empty());
            shown.name = match (own, self.people.name(&shown.sender)) {
                (Some(own), _) => own.to_string(),
                (None, Some(name)) => name,
                (None, None) => shown.name.trim_start_matches("~\u{202f}").to_string(),
            };
        }
        if raw.get("edited").is_some() {
            shown.edited = true;
        }
        let sender_emoji = self
            .people
            .get(&shown.sender)
            .map(|person| person.status_emoji)
            .unwrap_or_default();
        let seen = reactions::seen(raw, &me, |name| self.is_custom(name));
        shown.reactions = seen.line;
        shown.reacted = seen.yours.first().cloned().unwrap_or_default();
        shown.yours = seen.yours;
        files::dress(raw, shown);
        unfurls::dress(self, chat, raw, shown);
        if !shown.me && shown.sender.starts_with(['U', 'W']) {
            shown.org = orgs::of_person(self, &shown.sender);
        }
        if shown.replies > 0
            && let Some(replies) = self.store.replies_of(chat, &shown.id)
        {
            shown.repliers = replies
                .repliers
                .iter()
                .map(|id| (self.person_name(id), people::picture(self, id)))
                .collect();
        }
        let mut custom: Vec<String> = read.emoji;
        for name in seen.custom {
            if !custom.contains(&name) {
                custom.push(name);
            }
        }
        shown.emoji = custom
            .iter()
            .map(|name| (format!(":{name}:"), self.emoji_file(name)))
            .collect();
        if !sender_emoji.is_empty() {
            let status = availability::of(self, &shown.sender, now());
            if status.status_emoji.starts_with(':')
                && !shown
                    .emoji
                    .iter()
                    .any(|(name, _)| *name == status.status_emoji)
            {
                shown
                    .emoji
                    .push((status.status_emoji.clone(), status.status_emoji_file));
            }
            shown.sender_emoji = status.status_emoji;
        }
    }

    /// A chat with nothing held of it, or older than Slack's newest: its newest page.
    fn warm(&self, chat: &str) {
        if chat.is_empty()
            || chat.starts_with('~')
            || !self.warm.lock().unwrap().insert(chat.to_string())
        {
            return;
        }
        let newest = self.store.newest(chat).map(|(id, _)| id);
        let latest = self
            .marks
            .lock()
            .unwrap()
            .get(chat)
            .map(|(_, latest)| latest.clone())
            .unwrap_or_default();
        let behind = match &newest {
            None => true,
            Some(newest) => !latest.is_empty() && sync::later(&latest, newest),
        };
        if !behind {
            return;
        }
        let Ok(sl) = self.arc() else { return };
        let chat = chat.to_string();
        tokio::spawn(async move {
            match sync::history(&sl, &chat, None, newest.as_deref(), OPENED_PAGE).await {
                Ok(_) => {
                    if let Some(bus) = sl.bus.get() {
                        bus.history(&chat).await;
                    }
                }
                Err(e) => {
                    warn!("{chat}'s newest messages: {e:#}");
                    sl.warm.lock().unwrap().remove(&chat);
                }
            }
        });
    }

    /// The workspace's icon as a file, fetched once.
    async fn icon_file(&self, team: &str, url: &str) -> String {
        if url.is_empty() {
            return String::new();
        }
        let dir = self.cache_dir.join("teams");
        let file = emoji::file(&dir, team, url);
        if let Some(cached) = cached(&file) {
            return cached;
        }
        let fetched = api::fetch_public(url, &self.ua, ICON_BYTES)
            .await
            .and_then(|bytes| {
                std::fs::create_dir_all(&dir)?;
                std::fs::write(&file, bytes)?;
                Ok(())
            });
        match fetched {
            Ok(()) => file.to_string_lossy().into_owned(),
            Err(e) => {
                debug!("{team}'s icon: {e:#}");
                String::new()
            }
        }
    }

    /// The workspaces Zen is signed in to, each checked; read again only when `fresh` or
    /// after a little while.
    async fn look_in_zen(&self, fresh: bool) -> (String, Vec<Team>) {
        let mut found = self.found.lock().await;
        if !fresh && found.at.is_some_and(|at| at.elapsed() < LOOK_AGAIN) {
            return (found.d.clone(), found.teams.clone());
        }
        found.at = Some(Instant::now());
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
            return Default::default();
        };
        let Some(profile) = session::zen_profile(&home.join(".zen")) else {
            info!("no Zen profile found");
            *found = Found {
                at: found.at,
                ..Found::default()
            };
            return Default::default();
        };
        let scratch = self.cache_dir.join("zen");
        let read = tokio::task::spawn_blocking(move || session::read_zen(&profile, &scratch)).await;
        let (d, teams) = match read {
            Ok(Ok(read)) => read,
            Ok(Err(e)) => {
                info!("Zen's Slack session: {e:#}");
                *found = Found {
                    at: found.at,
                    ..Found::default()
                };
                return Default::default();
            }
            Err(e) => {
                warn!("reading Zen: {e}");
                return Default::default();
            }
        };
        let mut signed_in = Vec::new();
        for team in &teams {
            if let Some(team) = session::checked(team, &d, &self.ua).await {
                signed_in.push(team);
            }
        }
        *found = Found {
            at: found.at,
            d: d.clone(),
            teams: signed_in.clone(),
        };
        (d, signed_in)
    }

    /// Waits in State "sign-in" until a workspace is chosen (ChooseWorkspace).
    async fn wait_for_choice(&self) -> Session {
        let (tx, rx) = oneshot::channel();
        *self.choosing.lock().unwrap() = Some(tx);
        self.set_state(State::SignIn, "").await;
        self.look_in_zen(true).await;
        match rx.await {
            Ok(session) => session,
            Err(_) => std::process::exit(0),
        }
    }

    /// After Slack ended the session: Zen read again, once; the same workspace signed in
    /// there carries on without asking.
    async fn revive(&self, dead: &Session) -> Option<Session> {
        let (d, teams) = self.look_in_zen(true).await;
        let team = teams.into_iter().find(|team| team.id == dead.team)?;
        info!("Zen is signed in to {} again; carrying on", team.name);
        Some(Session::of(&team, &d))
    }

    /// Takes up a session: the store follows the workspace, and the bus says who it is.
    async fn begin(&self, session: &Session) -> Result<()> {
        if self
            .store
            .meta("team")
            .is_some_and(|team| team != session.team)
        {
            info!("another workspace than before: starting afresh");
            self.store.wipe()?;
            self.people.wipe();
            self.availability.lock().unwrap().forget();
        }
        self.store.set_meta("team", &session.team)?;
        self.store.set_meta("me", &session.user_id)?;
        *self.user.lock().unwrap() = session.user_id.clone();
        let api = Api::new(
            &session.host(),
            &session.team,
            &session.token,
            &session.d,
            &self.ua,
        );
        *self.api.write().unwrap() = Some(Arc::new(api));
        *self.reconnect_url.lock().unwrap() = None;
        self.warm.lock().unwrap().clear();
        for chat in self.store.every_chat().unwrap_or_default() {
            if chat.kind == "dm" && !chat.person.is_empty() {
                self.dm_people.lock().unwrap().insert(chat.id, chat.person);
            }
        }
        let icon = self.icon_file(&session.team, &session.icon).await;
        if let Some(bus) = self.bus.get() {
            bus.set_account(&session.host()).await;
            bus.set_title(&session.name, &icon).await;
        }
        Ok(())
    }

    /// Connected until Slack ends the session.
    async fn connected(self: &Arc<Self>) {
        self.set_state(State::Connecting, "").await;
        match sync::boot(self).await {
            Ok(()) => {}
            Err(e) if e.is::<api::Dead>() => return,
            Err(e) => warn!("the first look at the workspace: {e:#}"),
        }
        if let Some(bus) = self.bus.get() {
            bus.history("").await;
        }
        socket::run(self).await;
    }

    /// Of a chat's followed replies, the unread ones: how many, and the newest as (its
    /// time, "Name: text", its parent).
    fn unread_replies(&self, chat: &str) -> (u32, i64, String, String) {
        let (count, newest) = self.store.unread_replies_in(chat);
        let Some((parent, id, ts)) = newest else {
            return (count, 0, String::new(), String::new());
        };
        let line = match self.store.message(chat, &id).ok().flatten() {
            Some(mut reply) => {
                self.dress_in(chat, &mut reply);
                let who = if reply.me {
                    "You".to_string()
                } else {
                    self.person_name(&reply.sender)
                };
                let first = who.split_whitespace().next().unwrap_or(&who).to_string();
                format!("{first}: {}", crate::store::preview(&reply.text))
            }
            None => String::new(),
        };
        (count, ts, line, parent)
    }

    /// The scheduled messages read again (on screen), at most every half minute.
    fn read_scheduled_again(&self) {
        {
            let mut read = self.scheduled_read.lock().unwrap();
            if read.is_some_and(|at| at.elapsed() < SCHEDULED_AGAIN) {
                return;
            }
            *read = Some(Instant::now());
        }
        let Ok(sl) = self.arc() else { return };
        tokio::spawn(async move {
            if let Err(e) = scheduled::refresh(&sl).await {
                warn!("scheduled messages: {e:#}");
            }
        });
    }

    /// The chat and parent a notification's key or a message names.
    fn reply_target(&self, chat: &str, reply_to: &str) -> (String, String) {
        let (chat, parent) = notes::split(chat);
        if !parent.is_empty() || reply_to.is_empty() {
            return (chat.to_string(), parent.to_string());
        }
        // (Slack has no quoting: answering a message answers among its replies)
        let parent = self
            .store
            .message(chat, reply_to)
            .ok()
            .flatten()
            .map(|m| m.parent)
            .filter(|p| !p.is_empty());
        (
            chat.to_string(),
            parent.unwrap_or_else(|| reply_to.to_string()),
        )
    }
}

/// Fetches the workspace emoji a message uses (its text, its reactions) that aren't here.
pub fn emoji_wanted(sl: &Sl, message: &Value) {
    let read = text::read_message(message, &sl.names());
    for name in read.emoji {
        sl.emoji_file(&name);
    }
    for reaction in message
        .get("reactions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(name) = reaction.get("name").and_then(Value::as_str)
            && sl.is_custom(name)
        {
            sl.emoji_file(name);
        }
    }
}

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
        Box::pin(async move {
            let (chat, parent) = notes::split(chat);
            if !parent.is_empty() {
                return replies::mark_read(&self.arc()?, chat, parent).await;
            }
            if chat == THREADS {
                return Ok(());
            }
            if !chat.starts_with('~') {
                let latest = self
                    .marks
                    .lock()
                    .unwrap()
                    .get(chat)
                    .map(|(_, latest)| latest.clone())
                    .unwrap_or_default();
                let newest = self
                    .store
                    .newest(chat)
                    .map(|(id, _)| id)
                    .unwrap_or_default();
                let ts = if sync::later(&latest, &newest) {
                    latest
                } else {
                    newest
                };
                if !ts.is_empty() {
                    self.api()?
                        .call("conversations.mark", &[("channel", chat), ("ts", &ts)])
                        .await?;
                    self.marks
                        .lock()
                        .unwrap()
                        .entry(chat.to_string())
                        .or_default()
                        .0 = ts;
                }
            }
            self.store.set_read(chat)?;
            self.notes.forget(chat).await;
            self.chat_changed(chat).await;
            Ok(())
        })
    }

    fn mark_unread<'a>(&'a self, chat: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let Some((newest, _)) = self.store.newest(chat) else {
                bail!("nothing here to mark unread")
            };
            if !chat.starts_with('~') {
                let before = sync::just_before(&newest);
                self.api()?
                    .call("conversations.mark", &[("channel", chat), ("ts", &before)])
                    .await?;
                self.marks
                    .lock()
                    .unwrap()
                    .entry(chat.to_string())
                    .or_default()
                    .0 = before;
            }
            let kind = self.store.kind(chat);
            self.store
                .describe_chat(chat, kind != "dm", None, Some(1), None, None)?;
            self.store.set_marked(chat, kind != "dm", true)?;
            self.chat_changed(chat).await;
            Ok(())
        })
    }

    fn picture(&self, chat: &str) -> String {
        match self.dm_people.lock().unwrap().get(chat).cloned() {
            Some(person) => people::picture(self, &person),
            None => String::new(),
        }
    }

    fn media<'a>(&'a self, chat: &'a str, message: &'a str) -> Reply<'a, String> {
        Box::pin(async move { files::fetch(&self.arc()?, chat, message).await })
    }

    fn viewing(&self, chat: &str) {
        *self.viewing.lock().unwrap() = (chat.to_string(), Instant::now());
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
            // (the session is the browser's: it is only forgotten here, never signed out)
            Session::forget(&self.state_dir)?;
            self.store.wipe()?;
            self.people.wipe();
            tokio::spawn(async {
                tokio::time::sleep(Duration::from_millis(300)).await;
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
            let answer = self
                .api()?
                .call(
                    "chat.update",
                    &[
                        ("channel", chat),
                        ("ts", message),
                        ("text", &written),
                        ("link_names", "true"),
                    ],
                )
                .await?;
            if let Some(changed) = answer.get("message") {
                let mut changed = changed.clone();
                if changed.get("ts").is_none() {
                    changed["ts"] = json!(message);
                }
                if changed.get("edited").is_none() {
                    changed["edited"] = json!({"user": self.me_id(), "ts": now().to_string()});
                }
                if let Some((incoming, _)) = sync::keep(self, chat, &changed, false)? {
                    self.store.edit_message(chat, message, &incoming.text)?;
                }
            }
            self.announce(chat, message).await;
            self.chat_changed(chat).await;
            Ok(())
        })
    }

    fn delete<'a>(&'a self, chat: &'a str, message: &'a str, _everyone: bool) -> Reply<'a, ()> {
        Box::pin(async move {
            if chat == SCHEDULED {
                return scheduled::delete(&self.arc()?, message).await;
            }
            self.api()?
                .call("chat.delete", &[("channel", chat), ("ts", message)])
                .await?;
            let has_replies = self
                .store
                .replies_of(chat, message)
                .is_some_and(|r| r.count > 0);
            let gone = if has_replies {
                self.store.revoke_message(chat, message)?
            } else {
                self.store.delete_message(chat, message)?
            };
            if gone && let Some(bus) = self.bus.get() {
                if has_replies {
                    self.announce(chat, message).await;
                } else {
                    bus.deleted(chat, message).await;
                }
                bus.chat_changed(chat).await;
            }
            Ok(())
        })
    }

    fn typing<'a>(&'a self, chat: &'a str, what: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            if what != "typing" || chat.starts_with('~') {
                return Ok(());
            }
            {
                let mut sent = self.typing_sent.lock().unwrap();
                if sent.get(chat).is_some_and(|at| at.elapsed() < TYPING_EVERY) {
                    return Ok(());
                }
                sent.insert(chat.to_string(), Instant::now());
            }
            let mut frame = json!({"id": self.next_id(), "type": "typing", "channel": chat});
            {
                let replies = self.viewing_replies.lock().unwrap();
                if replies.0 == chat && !replies.1.is_empty() && replies.2.elapsed() < VIEWING_FOR {
                    frame["thread_ts"] = json!(replies.1);
                }
            }
            self.send_frame(frame);
            Ok(())
        })
    }

    fn folders<'a>(&'a self) -> Reply<'a, Vec<(u32, String, u32)>> {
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
                    (i as u32 + 1, section.name, waiting as u32)
                })
                .collect())
        })
    }

    fn folder_chats<'a>(&'a self, folder: u32, limit: u32) -> Reply<'a, Vec<Chat>> {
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

    fn send_reply_file<'a>(
        &'a self,
        chat: &'a str,
        parent: &'a str,
        path: &'a str,
        caption: &'a str,
        _in_chat: bool,
    ) -> Reply<'a, String> {
        Box::pin(async move { files::send(&self.arc()?, chat, parent, path, caption).await })
    }

    fn mark_replies_read<'a>(&'a self, chat: &'a str, parent: &'a str) -> Reply<'a, ()> {
        Box::pin(async move { replies::mark_read(&self.arc()?, chat, parent).await })
    }

    fn follow<'a>(&'a self, chat: &'a str, parent: &'a str, on: bool) -> Reply<'a, ()> {
        Box::pin(async move { replies::follow(&self.arc()?, chat, parent, on).await })
    }

    fn viewing_replies(&self, chat: &str, parent: &str) {
        *self.viewing_replies.lock().unwrap() =
            (chat.to_string(), parent.to_string(), Instant::now());
    }

    fn reactors<'a>(
        &'a self,
        chat: &'a str,
        message: &'a str,
    ) -> Reply<'a, Vec<(String, Vec<String>)>> {
        Box::pin(async move { Ok(reactions::reactors(self, chat, message)) })
    }

    fn workspaces<'a>(&'a self) -> Reply<'a, Vec<(String, String, String, String)>> {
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
        chat.huddle = self.huddles.lock().unwrap().contains_key(&chat.id);
        let shared = self.shared_with.lock().unwrap().get(&chat.id).cloned();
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
        } = availability::of(self, &chat.person, now());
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
        let at = now();
        people
            .iter()
            .map(|id| (id.clone(), availability::of(self, id, at)))
            .collect()
    }

    fn me(&self) -> Option<Me> {
        Some(availability::me(self, now()))
    }

    fn set_presence<'a>(&'a self, away: bool) -> Reply<'a, ()> {
        Box::pin(async move { me::set_presence(&self.arc()?, away).await })
    }

    fn pause_notifications<'a>(&'a self, minutes: u32) -> Reply<'a, ()> {
        Box::pin(async move { me::pause(&self.arc()?, minutes).await })
    }

    fn set_status<'a>(&'a self, emoji: &'a str, text: &'a str, until: i64) -> Reply<'a, ()> {
        Box::pin(async move { me::set_status(&self.arc()?, emoji, text, until).await })
    }

    fn status_choices<'a>(&'a self) -> Reply<'a, Vec<(String, String, String, i64)>> {
        Box::pin(async move { Ok(me::choices(&me::recent(&self.state_dir), now())) })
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
            let waiting = self
                .choosing
                .lock()
                .unwrap()
                .take()
                .ok_or_else(|| anyhow!("not waiting for a workspace"))?;
            let (d, teams) = self.look_in_zen(false).await;
            let Some(team) = teams.into_iter().find(|team| team.id == id) else {
                *self.choosing.lock().unwrap() = Some(waiting);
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

/// Says Slack signed this workspace out, in a notification that stays.
async fn signed_out(session: &Session) {
    let body = format!(
        "Slack ended the session for {}. Sign in to it in Zen, then open Inbox to choose it again.",
        session.name
    );
    let told = crate::notify::send(crate::notify::Notification {
        app: APP,
        icon: "dialog-warning",
        title: "Slack signed out",
        body: &body,
        critical: true,
        ..Default::default()
    })
    .await;
    if let Err(e) = told {
        warn!("saying Slack signed out: {e}");
    }
}

fn user_agent() -> String {
    api::user_agent(&std::fs::read_to_string(ZEN_INI).unwrap_or_default())
}

pub async fn run(account: crate::Account) -> Result<()> {
    let state_dir = account.state_dir()?;
    let cache_dir = account.cache_dir()?;
    for dir in ["pictures", "media", "emoji"] {
        std::fs::create_dir_all(cache_dir.join(dir))?;
    }
    let store = Store::open(&state_dir.join("inbox.db"))?;
    // channels count only what's for you; DMs, group DMs and Threads count everything
    store.quiet_groups();
    let sl = Sl::new(store, state_dir, cache_dir, user_agent());
    let bus = Bus::start(&account.service, sl.store.clone(), sl.clone()).await?;
    let _ = sl.bus.set(bus);
    activity::start(&sl);

    let for_buttons = sl.clone();
    tokio::spawn(async move {
        let watched =
            crate::notify::watch(|outcome| notes::on_outcome(&for_buttons, outcome)).await;
        if let Err(e) = watched {
            error!("notification buttons: {e}");
        }
    });

    let working = sl.clone();
    tokio::spawn(async move {
        let mut revived: Option<Instant> = None;
        loop {
            let session = match Session::load(&working.state_dir) {
                Some(session) => session,
                None => working.wait_for_choice().await,
            };
            if let Err(e) = working.begin(&session).await {
                error!("starting {}: {e:#}", session.host());
                tokio::time::sleep(Duration::from_secs(30)).await;
                continue;
            }
            info!("signed in to {} ({})", session.name, session.host());
            working.connected().await;
            *working.api.write().unwrap() = None;
            // (Zen is read again once; a session that dies again soon after isn't revived)
            let again = match revived {
                Some(at) if at.elapsed() < REVIVED_FOR => None,
                _ => working.revive(&session).await,
            };
            match again {
                Some(again) => {
                    revived = Some(Instant::now());
                    if let Err(e) = again.save(&working.state_dir) {
                        warn!("keeping the session: {e:#}");
                    }
                }
                None => {
                    info!(
                        "Slack ended the session and Zen has none for {}: asking",
                        session.host()
                    );
                    if let Err(e) = Session::forget(&working.state_dir) {
                        warn!("forgetting the session: {e:#}");
                    }
                    signed_out(&session).await;
                }
            }
        }
    });
    tokio::signal::ctrl_c().await?;
    Ok(())
}
