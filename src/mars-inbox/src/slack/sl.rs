use crate::lock::lock;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, Weak};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use serde_json::Value;
use tokio::sync::oneshot;

use super::api::Api;
use super::session::Session;
use super::workspace::Found;
use super::{APP, availability, channels, clips, emoji, huddles, notes, orgs, people, sync};
use crate::bus::{Bus, State};
use crate::chat_notes;
use crate::store::Store;

pub(super) const VIEWING_FOR: Duration = Duration::from_secs(50);

const API_LOCK_MESSAGE: &str = "no thread panics while holding the api lock";

type Member = (String, String);

pub(crate) struct Sl {
    pub(super) store: Arc<Store>,
    pub(super) state_dir: PathBuf,
    pub(super) cache_dir: PathBuf,
    pub(super) pictures: PathBuf,
    pub(super) media: PathBuf,
    pub(super) emoji_dir: PathBuf,
    pub(super) notes: chat_notes::Notes,
    pub(super) bus: OnceLock<Bus>,
    me: OnceLock<Weak<Sl>>,
    pub(super) ua: String,
    api: RwLock<Option<Arc<Api>>>,
    user: Mutex<String>,
    pub(super) people: people::People,
    pub(super) prefs: Mutex<notes::Prefs>,
    pub(super) prefs_text: Mutex<(String, String)>,
    pub(super) my_groups: Mutex<HashSet<String>>,
    pub(super) custom: Mutex<HashMap<String, emoji::Custom>>,
    pub(super) emoji_asked: Mutex<HashSet<String>>,
    pub(super) emoji_reload: AtomicBool,
    pub(super) sections: Mutex<Vec<sync::Section>>,
    pub(super) marks: Mutex<HashMap<String, (String, String)>>,
    pub(super) dm_people: Mutex<HashMap<String, String>>,
    pub(super) group_dms: Mutex<HashMap<String, (Vec<String>, String)>>,
    pub(super) members: Mutex<HashMap<String, (Instant, Vec<Member>)>>,
    pub(super) viewing: Mutex<(String, Instant)>,
    pub(super) viewing_replies: Mutex<(String, String, Instant)>,
    pub(super) typing_sent: Mutex<HashMap<String, Instant>>,
    pub(super) typing_turns: Mutex<HashMap<(String, String, String), u64>>,
    pub(super) outbox: Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>,
    pub(super) reconnect_url: Mutex<Option<String>>,
    frame: AtomicU64,
    pub(super) warm: Mutex<HashSet<String>>,
    pub(super) replies_fetched: Mutex<HashMap<(String, String), Instant>>,
    pub(super) unknown_events: Mutex<HashSet<String>>,
    pub(super) found: tokio::sync::Mutex<Found>,
    pub(super) choosing: Mutex<Option<oneshot::Sender<Session>>>,
    pub(super) availability: Mutex<availability::Watched>,
    pub(super) at_laptop: AtomicBool,
    pub(super) browsed: Mutex<channels::Browsed>,
    pub(super) groups: Mutex<channels::Groups>,
    pub(super) huddles: Mutex<huddles::Rooms>,
    pub(super) orgs: Mutex<orgs::Names>,
    pub(super) shared_with: Mutex<HashMap<String, String>>,
    pub(super) previews_asked: Mutex<HashSet<String>>,
    pub(super) recording: Mutex<Option<clips::Recorded>>,
    pub(super) scheduled_wake: AtomicU64,
    pub(super) scheduled_read: Mutex<Option<Instant>>,
}

impl Sl {
    pub(super) fn new(
        store: Store,
        state_dir: PathBuf,
        cache_dir: PathBuf,
        ua: String,
    ) -> Arc<Self> {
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
        sl.me.set(Arc::downgrade(&sl)).ok();
        sl
    }

    #[cfg(test)]
    pub(crate) fn for_tests(store: Store) -> Arc<Self> {
        let dir = std::env::temp_dir().join(format!("mars-inbox-slack-sl-{}", std::process::id()));
        Self::new(store, dir.clone(), dir, "test".into())
    }

    pub(super) fn arc(&self) -> Result<Arc<Sl>> {
        self.me
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| anyhow!("shutting down"))
    }

    pub(super) fn api(&self) -> Result<Arc<Api>> {
        self.api
            .read()
            .expect(API_LOCK_MESSAGE)
            .clone()
            .ok_or_else(|| anyhow!("not signed in to Slack yet"))
    }

    pub(super) fn set_api(&self, api: Option<Arc<Api>>) {
        *self.api.write().expect(API_LOCK_MESSAGE) = api;
    }

    pub(super) fn set_user(&self, user_id: &str) {
        user_id.clone_into(&mut lock(&self.user));
    }

    pub(super) fn me_id(&self) -> String {
        let user = lock(&self.user).clone();
        if user.is_empty() {
            self.store.meta("me").unwrap_or_default()
        } else {
            user
        }
    }

    pub(super) fn next_id(&self) -> u64 {
        self.frame.fetch_add(1, Ordering::Relaxed)
    }

    pub(super) fn is_custom(&self, name: &str) -> bool {
        matches!(
            lock(&self.custom).get(name),
            Some(emoji::Custom::Picture(_))
        )
    }

    pub(super) fn person_name(&self, id: &str) -> String {
        self.people
            .name(id)
            .unwrap_or_else(|| self.store.name_of(id, "", true))
    }

    pub(super) fn chat_title(&self, chat: &str) -> String {
        self.store
            .chat(chat)
            .ok()
            .flatten()
            .map_or_else(|| chat.to_string(), |c| c.name)
    }

    pub(super) fn chats_with_person(&self, id: &str) -> Vec<String> {
        lock(&self.dm_people)
            .iter()
            .filter(|(_, person)| *person == id)
            .map(|(chat, _)| chat.clone())
            .collect()
    }

    pub(super) fn group_dms_with(&self, id: &str) -> Vec<String> {
        lock(&self.group_dms)
            .iter()
            .filter(|(_, (people, _))| people.iter().any(|p| p == id))
            .map(|(chat, _)| chat.clone())
            .collect()
    }

    pub(super) fn on_screen(&self, chat: &str) -> bool {
        let viewing = lock(&self.viewing);
        viewing.0 == chat && viewing.1.elapsed() < VIEWING_FOR
    }

    pub(super) fn on_screen_replies(&self, chat: &str, parent: &str) -> bool {
        let viewing = lock(&self.viewing_replies);
        viewing.0 == chat && viewing.1 == parent && viewing.2.elapsed() < VIEWING_FOR
    }

    pub(super) fn set_prefs(&self, name: &str, value: &str) {
        let mut text = lock(&self.prefs_text);
        match name {
            "all_notifications_prefs" => text.0 = value.to_string(),
            _ => text.1 = value.to_string(),
        }
        *lock(&self.prefs) = notes::Prefs::parse(&text.0, &text.1);
    }

    pub(super) fn send_frame(&self, frame: &Value) -> bool {
        lock(&self.outbox)
            .as_ref()
            .is_some_and(|tx| tx.send(frame.to_string()).is_ok())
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

    pub(super) async fn announce(&self, chat: &str, id: &str) {
        if let (Some(bus), Ok(Some(shown))) = (self.bus.get(), self.store.message(chat, id)) {
            bus.message(chat, shown).await;
        }
    }
}
