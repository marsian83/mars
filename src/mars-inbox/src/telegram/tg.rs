use crate::lock::lock;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use grammers_client::Client;
use grammers_client::message::Message;
use grammers_client::peer::Peer;
use log::{error, warn};
use tokio::sync::oneshot;

use super::session::SqlSession;
use super::{incoming, media, reach, stories, sync, topics};
use crate::asked::Asked;
use crate::bus::{Activity, Bus, State};
use crate::chat_notes;
use crate::clock::{unix_now, whole_secs};
use crate::notify::{self, Notification};
use crate::store::Store;

pub(crate) const APP: &str = "Telegram";
const VIEWING_FOR: Duration = Duration::from_secs(50);
const WARM_FOR: Duration = Duration::from_mins(10);
pub(super) const PAGE: usize = 50;
pub(super) const EXIT_LOGGED_OUT: i32 = 3;

pub(super) type PasswordAsk = oneshot::Sender<(String, oneshot::Sender<Result<(), String>>)>;

pub(crate) struct Tg {
    pub(super) store: Arc<Store>,
    pub(super) session: Arc<SqlSession>,
    pub(super) pictures: PathBuf,
    pub(super) media: PathBuf,
    pub(super) notes: chat_notes::Notes,
    pub(super) client: OnceLock<Client>,
    pub(super) bus: OnceLock<Bus>,
    pub(super) me: OnceLock<Weak<Tg>>,
    pub(super) self_id: Mutex<String>,
    pub(super) viewing: Mutex<(String, Instant)>,
    pub(super) outbox: Mutex<HashMap<String, i32>>,
    pub(super) warm: Mutex<HashMap<String, i64>>,
    pub(super) password: Mutex<Option<PasswordAsk>>,
    pub(super) typing: Mutex<HashMap<(String, String), u64>>,
    pub(super) typing_pictures_asked: Asked,
    pub(super) topic: Mutex<Option<(String, u32)>>,
    pub(super) topic_from: Mutex<HashMap<(String, u32), i32>>,
    pub(super) earlier: Mutex<HashMap<String, reach::Stretch>>,
    pub(super) last_received: Mutex<HashMap<String, i32>>,
    pub(super) arriving: tokio::sync::Mutex<()>,
    pub(super) recording: Mutex<Option<crate::voice::Recording>>,
    pub(super) stories: stories::Stories,
}

impl Tg {
    pub(super) fn new(
        store: Store,
        session: SqlSession,
        pictures: PathBuf,
        media: PathBuf,
    ) -> Arc<Self> {
        let tg = Arc::new(Tg {
            store: Arc::new(store),
            session: Arc::new(session),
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
            typing_pictures_asked: Asked::default(),
            topic: Mutex::default(),
            topic_from: Mutex::default(),
            earlier: Mutex::default(),
            last_received: Mutex::default(),
            arriving: tokio::sync::Mutex::default(),
            recording: Mutex::new(None),
            stories: stories::Stories::default(),
        });
        tg.me.set(Arc::downgrade(&tg)).ok();
        tg
    }

    pub(super) fn arc(&self) -> Result<Arc<Tg>> {
        self.me
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| anyhow!("shutting down"))
    }

    pub(super) fn client(&self) -> Result<&Client> {
        self.client
            .get()
            .ok_or_else(|| anyhow!("not connected yet"))
    }

    pub(super) fn me(&self) -> String {
        lock(&self.self_id).clone()
    }

    pub(super) fn read_outbox(&self, chat: &str) -> i32 {
        lock(&self.outbox).get(chat).copied().unwrap_or(0)
    }

    pub(super) fn set_read_outbox(&self, chat: &str, max_id: i32) {
        let mut outbox = lock(&self.outbox);
        let known = outbox.entry(chat.to_string()).or_default();
        *known = (*known).max(max_id);
    }

    pub(super) fn on_screen(&self, chat: &str) -> bool {
        let viewing = lock(&self.viewing);
        viewing.0 == chat && viewing.1.elapsed() < VIEWING_FOR
    }

    pub(super) async fn set_state(&self, state: State, code: &str) {
        if let Some(bus) = self.bus.get() {
            bus.set_state(state, code).await;
        }
    }

    pub(super) async fn chat_changed(&self, chat: &str) {
        if let Some(bus) = self.bus.get() {
            bus.chat_changed(chat).await;
        }
    }

    pub(super) async fn history_changed(&self, chat: &str) {
        if let Some(bus) = self.bus.get() {
            bus.history(chat).await;
        }
    }

    pub(super) async fn missed(&self, chat: &str) {
        if let Some(bus) = self.bus.get() {
            bus.missed(chat).await;
        }
    }

    pub(super) async fn deleted(&self, chat: &str, message: &str) {
        if let Some(bus) = self.bus.get() {
            bus.deleted(chat, message).await;
            bus.chat_changed(chat).await;
        }
    }

    pub(super) async fn announce_message(&self, chat: &str, id: &str) {
        if let (Some(bus), Ok(Some(shown))) = (self.bus.get(), self.store.message(chat, id)) {
            bus.message(chat, shown).await;
        }
    }

    pub(super) async fn fetch_picture(&self, chat: &str, peer: &Peer) -> bool {
        let had = !media::cached_picture(&self.pictures, chat).is_empty();
        match media::picture(self, peer).await {
            Ok(picture) => picture.is_some() && !had,
            Err(e) => {
                warn!("{chat}'s picture: {e:#}");
                false
            }
        }
    }

    pub(super) async fn typing(&self, chat: &str, who: &str, what: &str) {
        let Some(bus) = self.bus.get() else { return };
        let name = self.store.known_name(who).unwrap_or_default();
        let picture = media::cached_picture(&self.pictures, who);
        let activity = Activity {
            person: who.to_string(),
            name,
            what: what.to_string(),
            picture: picture.clone(),
            ..Activity::default()
        };
        bus.activity(chat, activity).await;
        if what.is_empty() {
            return;
        }
        if picture.is_empty() && sync::is_group_chat(chat) && self.on_screen(chat) {
            self.want_typing_picture(who);
        }
        let key = (chat.to_string(), who.to_string());
        let turn = {
            let mut typing = lock(&self.typing);
            let turn = typing.entry(key.clone()).or_default();
            *turn += 1;
            *turn
        };
        let Ok(tg) = self.arc() else { return };
        tokio::spawn(async move {
            tokio::time::sleep(incoming::TYPING_FOR).await;
            let latest = lock(&tg.typing).get(&key).copied() == Some(turn);
            if latest && let Some(bus) = tg.bus.get() {
                let stopped = Activity {
                    person: key.1,
                    ..Activity::default()
                };
                bus.activity(&key.0, stopped).await;
            }
        });
    }

    fn want_typing_picture(&self, who: &str) {
        let Ok(tg) = self.arc() else { return };
        if !self.typing_pictures_asked.begin(who, Instant::now()) {
            return;
        }
        let who = who.to_string();
        tokio::spawn(async move {
            if let Err(e) = tg.fetch_person_picture(&who).await {
                warn!("the picture of someone typing: {e:#}");
                tg.typing_pictures_asked.ended(&who, false, Instant::now());
            }
        });
    }

    async fn fetch_person_picture(&self, who: &str) -> Result<()> {
        let person = sync::peer_ref(self, who).await?;
        let peer = self.client()?.resolve_peer(person).await?;
        media::picture(self, &peer).await?;
        Ok(())
    }

    pub(super) async fn notify(&self, chat: &str, message: &Message, text: String) {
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

    fn went_cold(&self, chat: &str, now: i64) -> bool {
        let mut warm = lock(&self.warm);
        let still_warm = warm
            .get(chat)
            .is_some_and(|at| (0..whole_secs(WARM_FOR)).contains(&(now - at)));
        if !still_warm {
            warm.insert(chat.to_string(), now);
        }
        !still_warm
    }

    pub(super) async fn warm(&self, chat: &str) {
        let Ok(client) = self.client() else { return };
        if !self.went_cold(chat, unix_now()) {
            return;
        }
        match sync::page(self, client, chat, 0, PAGE).await {
            Ok(_) => self.history_changed(chat).await,
            Err(e) => {
                warn!("{chat}'s newest messages: {e}");
                lock(&self.warm).remove(chat);
            }
        }
    }

    pub(super) async fn signed_out(&self) -> ! {
        self.set_state(State::LoggedOut, "").await;
        error!("signed out by Telegram: this session was ended");
        notify::send(Notification {
            app: APP,
            icon: "dialog-warning",
            title: "Telegram signed out",
            body: "This computer was signed out. Open Inbox to sign in again.",
            critical: true,
            ..Default::default()
        })
        .await
        .ok();
        self.session.wipe().ok();
        self.store.wipe().ok();
        std::process::exit(EXIT_LOGGED_OUT);
    }

    fn parse_reply(reply_to: &str) -> Option<i32> {
        reply_to.parse().ok()
    }

    pub(super) fn reply_in(&self, chat: &str, reply_to: &str) -> Option<i32> {
        Self::parse_reply(reply_to).or_else(|| match &*lock(&self.topic) {
            Some((c, t)) if c == chat && *t > topics::GENERAL => Some(t.cast_signed()),
            _ => None,
        })
    }

    pub(super) fn topic_in(&self, chat: &str) -> Option<u32> {
        match &*lock(&self.topic) {
            Some((c, t)) if c == chat => Some(*t),
            _ => None,
        }
    }

    pub(super) async fn sent(&self, message: &Message) -> String {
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
