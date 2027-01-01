use crate::lock::lock;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use log::{info, warn};
use whatsapp_rust::prelude::*;
use whatsapp_rust::wacore_binary::JidExt;
use whatsapp_rust::{AppStateResyncMode, Client, WAPatchName};

use super::{calls, links, media, voice};
use crate::asked::Asked;
use crate::bus::{Bus, State};
use crate::chat_notes;
use crate::store::{ChatFacts, Store};

pub(crate) const APP: &str = "WhatsApp";
pub(super) const LOOKUP: Duration = Duration::from_secs(3);
pub(super) const VIEWING_FOR: Duration = Duration::from_secs(50);
pub(super) const EXIT_LOGGED_OUT: i32 = 3;
pub(super) const EXIT_NOT_PAIRED: i32 = 4;
const HISTORY_EVERY: Duration = Duration::from_secs(20);
const HISTORY_COUNT: i32 = 50;
const SESSION_FILES: [&str; 3] = ["whatsapp.db", "whatsapp.db-wal", "whatsapp.db-shm"];

pub(super) fn is_group(chat: &str) -> bool {
    chat.ends_with("@g.us")
}

pub(super) fn kept(chat: &Jid) -> bool {
    !(chat.is_status_broadcast()
        || chat.is_broadcast_list()
        || chat.to_string().ends_with("@newsletter"))
}

pub(super) struct Wa {
    pub(super) store: Arc<Store>,
    pub(super) account: crate::Account,
    pub(super) state_dir: PathBuf,
    pub(super) pictures: PathBuf,
    pub(super) media: PathBuf,
    pub(super) notes: chat_notes::Notes,
    pub(super) calls: calls::Calls,
    pub(super) viewing: Mutex<(String, Instant)>,
    pub(super) online: Mutex<bool>,
    pub(super) watching: Mutex<String>,
    pub(super) presence_turn: tokio::sync::Mutex<()>,
    pub(super) recording: Mutex<Option<voice::Recording>>,
    pub(super) history_asked: Mutex<HashMap<String, Instant>>,
    pub(super) typing_pictures_asked: Asked,
    pub(super) fetches: Mutex<HashMap<String, Arc<media::Flight>>>,
    pub(super) previews: links::Previews,
    pub(super) leaving: Mutex<bool>,
    pub(super) client: OnceLock<Arc<Client>>,
    pub(super) bus: OnceLock<Bus>,
    pub(super) weak_self: OnceLock<Weak<Wa>>,
}

impl Wa {
    pub(super) fn open(account: crate::Account) -> Result<Arc<Self>> {
        let state_dir = account.state_dir()?;
        let cache = account.cache_dir()?;
        Self::open_in(account, state_dir, &cache)
    }

    fn open_in(account: crate::Account, state_dir: PathBuf, cache: &Path) -> Result<Arc<Self>> {
        let (pictures, media) = (cache.join("pictures"), cache.join("media"));
        std::fs::create_dir_all(&pictures)?;
        std::fs::create_dir_all(&media)?;
        let wa = Arc::new(Self {
            store: Arc::new(Store::open(&state_dir.join("inbox.db"))?),
            account,
            state_dir,
            pictures,
            media,
            notes: chat_notes::Notes::new(APP, "whatsapp"),
            calls: calls::Calls::default(),
            viewing: Mutex::new((String::new(), Instant::now())),
            online: Mutex::new(false),
            watching: Mutex::default(),
            presence_turn: tokio::sync::Mutex::new(()),
            recording: Mutex::new(None),
            history_asked: Mutex::default(),
            typing_pictures_asked: Asked::default(),
            fetches: Mutex::default(),
            previews: links::Previews::default(),
            leaving: Mutex::new(false),
            client: OnceLock::new(),
            bus: OnceLock::new(),
            weak_self: OnceLock::new(),
        });
        wa.weak_self.set(Arc::downgrade(&wa)).ok();
        Ok(wa)
    }

    #[cfg(test)]
    pub(super) fn for_tests(name: &str) -> (Arc<Self>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mars-inbox-wa-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let account = crate::Account {
            id: format!("test-{name}"),
            service: APP.to_string(),
        };
        let wa = Self::open_in(account, dir.clone(), &dir.join("cache")).unwrap();
        (wa, dir)
    }

    pub(super) fn client(&self) -> Result<&Arc<Client>> {
        let client = self
            .client
            .get()
            .ok_or_else(|| anyhow!("not connected yet"))?;
        if !client.is_logged_in() {
            bail!("WhatsApp isn't connected right now");
        }
        Ok(client)
    }

    pub(super) fn arc(&self) -> Result<Arc<Wa>> {
        self.weak_self
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| anyhow!("shutting down"))
    }

    pub(super) fn on_screen(&self, chat: &str) -> bool {
        let viewing = lock(&self.viewing);
        viewing.0 == chat && viewing.1.elapsed() < VIEWING_FOR
    }

    pub(super) fn bus(&self) -> Option<&Bus> {
        self.bus.get()
    }

    pub(super) async fn changed(&self, chat: &str) {
        if let Some(bus) = self.bus() {
            bus.chat_changed(chat).await;
        }
    }

    pub(super) async fn set_state(&self, state: State, code: &str) {
        if let Some(bus) = self.bus() {
            bus.set_state(state, code).await;
        }
    }

    pub(super) async fn canon(&self, client: &Client, jid: &Jid) -> String {
        let jid = jid.to_non_ad();
        if jid.is_pn()
            && let Ok(Some(entry)) = client.get_lid_pn_entry(&jid).await
        {
            return Jid::lid(&*entry.lid).to_string();
        }
        jid.to_string()
    }

    pub(super) async fn canon_str(&self, client: &Client, id: &str) -> String {
        match id.parse::<Jid>() {
            Ok(jid) => self.canon(client, &jid).await,
            Err(_) => id.to_string(),
        }
    }

    pub(super) async fn unarchive_for_message(&self, chat: &str) {
        match self.store.unarchive_for_message(chat) {
            Ok(true) => self.changed(chat).await,
            Ok(false) => {}
            Err(e) => warn!("unarchiving {chat}: {e}"),
        }
    }

    pub(super) fn fold(&self, chat: &str, alt: Option<&Jid>) {
        let Some(alt) = alt.map(Jid::to_non_ad_string) else {
            return;
        };
        if alt != chat
            && !is_group(chat)
            && let Err(e) = self.store.merge_chat(&alt, chat)
        {
            warn!("merging {alt} into {chat}: {e}");
        }
    }

    pub(super) async fn more_history(&self, chat: &str) -> Result<()> {
        if !self.history_due(chat) {
            return Ok(());
        }
        let client = self.client()?;
        let (_count, Some((id, from_me, ts))) = self.store.oldest(chat)? else {
            return Ok(());
        };
        let jid: Jid = chat
            .parse()
            .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
        client
            .fetch_message_history(&jid, &id, from_me, ts * 1000, HISTORY_COUNT)
            .await?;
        Ok(())
    }

    fn history_due(&self, chat: &str) -> bool {
        let mut asked = lock(&self.history_asked);
        if asked
            .get(chat)
            .is_some_and(|at| at.elapsed() < HISTORY_EVERY)
        {
            return false;
        }
        asked.insert(chat.to_string(), Instant::now());
        true
    }

    pub(super) async fn first_sync(&self, client: &Client) {
        if self.store.meta("synced").is_some() {
            return;
        }
        if self.sync_groups(client).await {
            self.sync_app_state(client).await;
        }
    }

    async fn sync_groups(&self, client: &Client) -> bool {
        match client.groups().list_participating().await {
            Ok(groups) => {
                for group in &groups {
                    let id = group.id.to_string();
                    self.store
                        .describe_chat(&id, true, ChatFacts::named(group.subject.as_deref()))
                        .ok();
                }
                info!("groups: {}", groups.len());
                true
            }
            Err(e) => {
                warn!("listing groups: {e}");
                false
            }
        }
    }

    async fn sync_app_state(&self, client: &Client) {
        let all = [
            WAPatchName::CriticalBlock,
            WAPatchName::CriticalUnblockLow,
            WAPatchName::RegularHigh,
            WAPatchName::RegularLow,
            WAPatchName::Regular,
        ];
        match client
            .resync_app_state(all, AppStateResyncMode::Snapshot)
            .await
        {
            Ok(report) if report.all_synced() => {
                let dropped = client.stats().events_dropped;
                if dropped > 0 {
                    return warn!(
                        "{dropped} events didn't fit the queue; syncing again next start"
                    );
                }
                self.store.set_meta("synced", "1").ok();
                info!("contacts and chat settings synced");
            }
            Ok(_) => warn!("some chat settings didn't sync; trying again next start"),
            Err(e) => warn!("syncing contacts and chat settings: {e}"),
        }
    }

    pub(super) fn forget_session(&self) {
        for name in SESSION_FILES {
            std::fs::remove_file(self.state_dir.join(name)).ok();
        }
        disable_unit();
    }
}

pub(super) async fn send_in(
    wa: &Wa,
    client: &Client,
    chat: &str,
    to: Jid,
    message: wa::Message,
) -> Result<SendResult> {
    let mut request = SendRequest::new(&to, message);
    let seconds = wa.store.expiration(chat);
    if seconds > 0 {
        request = request.with_options(SendOptions::default().with_ephemeral_expiration(seconds));
    }
    let sent = client.send(request).await.map_err(|e| anyhow!("{e}"))?;
    wa.unarchive_for_message(chat).await;
    Ok(sent)
}

pub(super) fn jid(chat: &str) -> Result<Jid> {
    chat.parse().map_err(|e| anyhow!("bad chat id {chat}: {e}"))
}

pub(super) fn disable_unit() {
    if let Ok(unit) = std::env::var("MARS_INBOX_UNIT") {
        std::process::Command::new("systemctl")
            .args(["--user", "disable", &unit])
            .status()
            .ok();
    }
}
