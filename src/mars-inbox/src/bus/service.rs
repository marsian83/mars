use crate::lock::lock;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use futures_util::StreamExt;
use log::{info, warn};
use zbus::Connection;
use zbus::fdo::{self, RequestNameFlags};

use super::activity::Activity;
use super::availability::Availability;
use super::backend::Backend;
use super::inbox::{Inbox, PATH, dressed};
use super::state::{Said, State};
use crate::store::{Shown, Store};

pub(crate) struct Bus {
    connection: Connection,
    store: Arc<Store>,
    backend: Arc<dyn Backend>,
    said: Arc<Mutex<Said>>,
}

macro_rules! tell {
    ($self:ident, |$inbox:ident| $body:expr) => {{
        let told = async {
            let $inbox = $self
                .connection
                .object_server()
                .interface::<_, Inbox>(PATH)
                .await?;
            $body
        };
        let told: zbus::Result<()> = told.await;
        if let Err(e) = told {
            warn!("bus: {e}");
        }
    }};
}

impl Bus {
    pub(crate) async fn start(
        service: &str,
        store: Arc<Store>,
        backend: Arc<dyn Backend>,
    ) -> Result<Self> {
        let said = Arc::new(Mutex::new(Said {
            state: State::Starting,
            pairing_code: String::new(),
            account: String::new(),
            title: String::new(),
            picture: String::new(),
        }));
        let inbox = Inbox {
            store: Arc::clone(&store),
            backend: Arc::clone(&backend),
            said: Arc::clone(&said),
            landings: Mutex::default(),
        };
        let connection = zbus::connection::Builder::session()?
            .serve_at(PATH, inbox)?
            .build()
            .await?;
        let name = format!("org.mars.Inbox.{service}");
        let flags = RequestNameFlags::AllowReplacement
            | RequestNameFlags::ReplaceExisting
            | RequestNameFlags::DoNotQueue;
        let dbus = fdo::DBusProxy::new(&connection).await?;
        let mut lost = dbus.receive_name_lost().await?;
        connection
            .request_name_with_flags(name.as_str(), flags)
            .await?;
        tokio::spawn(async move {
            while let Some(signal) = lost.next().await {
                if signal.args().is_ok_and(|args| args.name.as_str() == name) {
                    info!("another {name} started; leaving it the service");
                    std::process::exit(0);
                }
            }
        });
        Ok(Self {
            connection,
            store,
            backend,
            said,
        })
    }

    pub(crate) async fn set_state(&self, state: State, code: &str) {
        {
            let mut said = lock(&self.said);
            if said.state == state && said.pairing_code == code {
                return;
            }
            said.state = state;
            said.pairing_code = code.to_string();
        }
        tell!(self, |inbox| {
            let it = inbox.get().await;
            it.state_changed(inbox.signal_emitter()).await?;
            it.pairing_code_changed(inbox.signal_emitter()).await
        });
    }

    pub(crate) async fn set_account(&self, account: &str) {
        {
            let mut said = lock(&self.said);
            if said.account == account {
                return;
            }
            said.account = account.to_string();
        }
        tell!(self, |inbox| inbox
            .get()
            .await
            .account_changed(inbox.signal_emitter())
            .await);
    }

    pub(crate) async fn set_title(&self, title: &str, picture: &str) {
        {
            let mut said = lock(&self.said);
            if said.title == title && said.picture == picture {
                return;
            }
            said.title = title.to_string();
            said.picture = picture.to_string();
        }
        tell!(self, |inbox| {
            let it = inbox.get().await;
            it.title_changed(inbox.signal_emitter()).await?;
            it.picture_changed(inbox.signal_emitter()).await
        });
    }

    pub(crate) async fn message(&self, chat: &str, mut message: Shown) {
        self.backend.dress(chat, &mut message);
        tell!(self, |inbox| Inbox::message(
            inbox.signal_emitter(),
            chat,
            message
        )
        .await);
        self.chat_changed(chat).await;
    }

    pub(crate) async fn status(&self, chat: &str, message: &str, status: u32) {
        tell!(self, |inbox| Inbox::status(
            inbox.signal_emitter(),
            chat,
            message,
            status
        )
        .await);
    }

    pub(crate) async fn chat_changed(&self, chat: &str) {
        let Ok(Some(mut row)) = self.store.chat(chat) else {
            return self.unread_changed().await;
        };
        dressed(&*self.backend, &mut row);
        tell!(self, |inbox| {
            Inbox::chat_changed(inbox.signal_emitter(), row).await?;
            inbox
                .get()
                .await
                .unread_changed(inbox.signal_emitter())
                .await
        });
    }

    pub(crate) async fn unread_changed(&self) {
        tell!(self, |inbox| inbox
            .get()
            .await
            .unread_changed(inbox.signal_emitter())
            .await);
    }

    pub(crate) async fn progress(&self, chat: &str, message: &str, done: u64, total: u64) {
        tell!(self, |inbox| Inbox::progress(
            inbox.signal_emitter(),
            chat,
            message,
            done,
            total
        )
        .await);
    }

    pub(crate) async fn checked(&self, chat: &str, message: &str, upto: u64) {
        tell!(self, |inbox| Inbox::checked(
            inbox.signal_emitter(),
            chat,
            message,
            upto
        )
        .await);
    }

    pub(crate) async fn deleted(&self, chat: &str, message: &str) {
        tell!(self, |inbox| Inbox::deleted(
            inbox.signal_emitter(),
            chat,
            message
        )
        .await);
    }

    pub(crate) async fn call_reaction(&self, who: &str, emoji: &str) {
        tell!(self, |inbox| Inbox::call_reaction(
            inbox.signal_emitter(),
            who,
            emoji
        )
        .await);
    }

    pub(crate) async fn history(&self, chat: &str) {
        tell!(self, |inbox| Inbox::history(inbox.signal_emitter(), chat)
            .await);
    }

    pub(crate) async fn missed(&self, chat: &str) {
        tell!(self, |inbox| Inbox::missed(inbox.signal_emitter(), chat)
            .await);
    }

    pub(crate) async fn call_changed(&self) {
        tell!(self, |inbox| inbox
            .get()
            .await
            .call_changed(inbox.signal_emitter())
            .await);
    }

    pub(crate) async fn activity(&self, chat: &str, activity: Activity) {
        tell!(self, |inbox| Inbox::activity(
            inbox.signal_emitter(),
            chat,
            activity
        )
        .await);
    }

    pub(crate) async fn presence(&self, chat: &str, online: bool, last_seen: i64) {
        tell!(self, |inbox| Inbox::presence(
            inbox.signal_emitter(),
            chat,
            online,
            last_seen
        )
        .await);
    }

    pub(crate) async fn availability(&self, person: &str, availability: Availability) {
        tell!(self, |inbox| Inbox::availability_changed(
            inbox.signal_emitter(),
            person,
            availability
        )
        .await);
    }

    pub(crate) async fn me_changed(&self) {
        tell!(self, |inbox| inbox
            .get()
            .await
            .me_changed(inbox.signal_emitter())
            .await);
    }

    pub(crate) async fn open(&self, chat: &str) {
        tell!(self, |inbox| Inbox::open(inbox.signal_emitter(), chat)
            .await);
    }

    pub(crate) async fn open_replies(&self, chat: &str, parent: &str) {
        tell!(self, |inbox| Inbox::open_replies(
            inbox.signal_emitter(),
            chat,
            parent
        )
        .await);
    }
}
