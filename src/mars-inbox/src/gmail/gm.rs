use crate::lock::lock;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use log::{error, info, warn};
use tokio::sync::{Notify, oneshot};

use super::APP;
use super::imap::{self, Folders, Refused, Session};
use super::login::Login;
use super::mail::Mail;
use super::sync::Tail;
use crate::bus::{Bus, State};
use crate::chat_notes;
use crate::store::Store;

const VIEWING_FOR: Duration = Duration::from_secs(50);
const QUIET_FOR: Duration = Duration::from_mins(1);
pub(super) const RETRY_AFTER: Duration = Duration::from_secs(30);

pub(super) struct Kept {
    pub(super) session: Session,
    used: Instant,
}

impl Kept {
    pub(super) fn now(session: Session) -> Self {
        Self {
            session,
            used: Instant::now(),
        }
    }
}

pub(crate) struct Gm {
    pub(super) store: Arc<Store>,
    pub(super) state_dir: PathBuf,
    pub(super) media: PathBuf,
    pub(super) notes: chat_notes::Notes,
    pub(super) bus: OnceLock<Bus>,
    pub(super) login: Mutex<Option<Login>>,
    pub(super) work: tokio::sync::Mutex<Option<Kept>>,
    pub(super) folders: Mutex<Folders>,
    pub(super) signing_in: Mutex<Option<oneshot::Sender<()>>>,
    pub(super) inbox: Mutex<Tail>,
    pub(super) viewing: Mutex<(String, Instant)>,
    pub(super) changed: Notify,
    pub(super) wanted: Mutex<Vec<String>>,
    pub(super) looked: Mutex<HashSet<String>>,
    pub(super) fresh: Mutex<HashMap<String, HashSet<String>>>,
    pub(super) want: Notify,
    pub(super) arrived_after: AtomicU32,
    pub(super) holding_back: AtomicBool,
    pub(super) drafts: Mutex<u32>,
    pub(super) labels_listed: Mutex<Option<Instant>>,
    pub(super) signed_in: Notify,
}

impl Gm {
    pub(super) fn new(store: Store, state_dir: PathBuf, media: PathBuf) -> Self {
        Self {
            store: Arc::new(store),
            state_dir,
            media,
            notes: chat_notes::Notes::new(APP, "mail-unread"),
            bus: OnceLock::new(),
            login: Mutex::new(None),
            work: tokio::sync::Mutex::new(None),
            folders: Mutex::default(),
            signing_in: Mutex::new(None),
            inbox: Mutex::default(),
            viewing: Mutex::new((String::new(), Instant::now())),
            changed: Notify::new(),
            signed_in: Notify::new(),
            wanted: Mutex::default(),
            looked: Mutex::default(),
            fresh: Mutex::default(),
            want: Notify::new(),
            arrived_after: AtomicU32::new(u32::MAX),
            holding_back: AtomicBool::new(false),
            drafts: Mutex::new(0),
            labels_listed: Mutex::new(None),
        }
    }

    pub(super) fn login(&self) -> Result<Login> {
        lock(&self.login)
            .clone()
            .ok_or_else(|| anyhow!("not signed in"))
    }

    pub(super) fn address(&self) -> String {
        lock(&self.login)
            .as_ref()
            .map(|login| login.address.clone())
            .unwrap_or_default()
    }

    pub(super) fn folders(&self) -> Folders {
        lock(&self.folders).clone()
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
            bus.unread_changed().await;
        }
    }

    pub(super) async fn announce(&self, chat: &str, id: &str) {
        if let (Some(bus), Ok(Some(shown))) = (self.bus.get(), self.store.message(chat, id)) {
            bus.message(chat, shown).await;
        }
    }

    async fn open(&self) -> Result<Session> {
        let login = self.login()?;
        let (session, folders) = imap::connect(&login.address, &login.password).await?;
        *lock(&self.folders) = folders;
        *lock(&self.labels_listed) = Some(Instant::now());
        Ok(session)
    }

    pub(super) async fn with_session<T>(
        &self,
        job: impl AsyncFnOnce(&mut Session, &Folders) -> Result<T>,
    ) -> Result<T> {
        let mut work = self.work.lock().await;
        let mut session = self.alive_or_fresh(work.take()).await?;
        let folders = self.folders();
        let done = job(&mut session, &folders).await;
        if !matches!(&done, Err(e) if imap::broken(e)) {
            *work = Some(Kept::now(session));
        }
        done
    }

    async fn alive_or_fresh(&self, kept: Option<Kept>) -> Result<Session> {
        let Some(mut kept) = kept else {
            return self.open().await;
        };
        if kept.used.elapsed() < QUIET_FOR || imap::answers(&mut kept.session).await {
            return Ok(kept.session);
        }
        info!("the working connection died while quiet, opening another");
        self.open().await
    }

    pub(super) fn kept(&self, chat: &str, message: &str) -> Result<Mail> {
        let (raw, _) = self
            .store
            .raw(chat, message)?
            .ok_or_else(|| anyhow!("no such mail"))?;
        let mut mail: Mail = serde_json::from_slice(&raw.unwrap_or_default())?;
        mail.text = self
            .store
            .message(chat, message)?
            .map(|shown| shown.text)
            .unwrap_or_default();
        Ok(mail)
    }

    pub(super) async fn wait_for_sign_in(&self, hint: &str) {
        let (tx, rx) = oneshot::channel();
        *lock(&self.signing_in) = Some(tx);
        self.set_state(State::SignIn, hint).await;
        if rx.await.is_err() {
            std::process::exit(0);
        }
    }

    pub(super) async fn signed_in_as(&self) -> Result<()> {
        let address = self.address();
        info!("signed in as {address}");
        if self.store.meta("account").is_some_and(|was| was != address) {
            self.store.wipe()?;
            *lock(&self.inbox) = Tail::default();
            lock(&self.fresh).clear();
        }
        self.store.set_meta("account", &address)?;
        if let Some(bus) = self.bus.get() {
            bus.set_account(&address).await;
        }
        Ok(())
    }

    pub(super) async fn refused(&self, why: &Refused) -> Result<()> {
        error!("Gmail refused the saved login: {why}");
        let told = crate::notify::send(crate::notify::Notification {
            app: APP,
            icon: "dialog-warning",
            title: "Gmail signed out",
            body: "Google didn't accept the saved app password. Open Inbox to sign in again.",
            critical: true,
            ..Default::default()
        })
        .await;
        if let Err(e) = told {
            warn!("saying Gmail signed out: {e}");
        }
        self.wait_for_sign_in(&self.address()).await;
        self.signed_in_as().await
    }

    pub(super) async fn connect(&self) -> Result<()> {
        loop {
            let Err(e) = self.with_session(async |_, _| Ok(())).await else {
                return Ok(());
            };
            if let Some(why) = e.downcast_ref::<Refused>() {
                self.refused(why).await?;
            } else {
                warn!("connecting: {e:#}");
                self.set_state(State::Connecting, "").await;
                tokio::time::sleep(RETRY_AFTER).await;
            }
        }
    }
}
