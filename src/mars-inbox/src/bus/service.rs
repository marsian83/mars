use std::sync::{Arc, Mutex};

use anyhow::Result;
use futures_util::StreamExt;
use log::{info, warn};
use zbus::Connection;
use zbus::fdo::{self, RequestNameFlags};

use super::availability::Availability;
use super::backend::Backend;
use super::inbox::{Inbox, PATH, dressed};
use super::state::{Said, State};
use crate::store::{Shown, Store};

/// The service's seat on the bus, and how it announces what happened.
pub struct Bus {
    bus: Connection,
    store: Arc<Store>,
    backend: Arc<dyn Backend>,
    said: Arc<Mutex<Said>>,
}

macro_rules! tell {
    ($self:ident, |$inbox:ident| $body:expr) => {{
        let told = async {
            let $inbox = $self
                .bus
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
    /// `service` as the bus name ends: "WhatsApp", "WhatsApp2" for a second account.
    pub async fn start(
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
            store: store.clone(),
            backend: backend.clone(),
            said: said.clone(),
            landings: Mutex::default(),
        };
        let bus = zbus::connection::Builder::session()?
            .serve_at(PATH, inbox)?
            .build()
            .await?;
        // One daemon per service: a new one takes the name, and the one that had it steps
        // down (a unit starting while a hand-started one runs, a restart that overlaps).
        let name = format!("org.mars.Inbox.{service}");
        let flags = RequestNameFlags::AllowReplacement
            | RequestNameFlags::ReplaceExisting
            | RequestNameFlags::DoNotQueue;
        bus.request_name_with_flags(name.as_str(), flags).await?;
        let dbus = fdo::DBusProxy::new(&bus).await?;
        let mut lost = dbus.receive_name_lost().await?;
        tokio::spawn(async move {
            while let Some(signal) = lost.next().await {
                if signal.args().is_ok_and(|args| args.name.as_str() == name) {
                    info!("another {name} started; leaving it the service");
                    std::process::exit(0);
                }
            }
        });
        Ok(Self {
            bus,
            store,
            backend,
            said,
        })
    }

    /// Where the service stands; `code` is what to scan while pairing.
    pub async fn set_state(&self, state: State, code: &str) {
        {
            let mut said = self.said.lock().unwrap();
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

    pub async fn set_account(&self, account: &str) {
        {
            let mut said = self.said.lock().unwrap();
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

    /// What the account shows itself as (a workspace's name), and its picture as a file.
    pub async fn set_title(&self, title: &str, picture: &str) {
        {
            let mut said = self.said.lock().unwrap();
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

    /// A message was added to `chat`: say so, and say what the chat looks like now.
    pub async fn message(&self, chat: &str, mut message: Shown) {
        self.backend.dress(chat, &mut message);
        tell!(self, |inbox| Inbox::message(
            inbox.signal_emitter(),
            chat,
            message
        )
        .await);
        self.chat_changed(chat).await;
    }

    /// One of our messages got further (or a message's text or media changed: `status` as it is).
    pub async fn status(&self, chat: &str, message: &str, status: u32) {
        tell!(self, |inbox| Inbox::status(
            inbox.signal_emitter(),
            chat,
            message,
            status
        )
        .await);
    }

    /// Something about `chat` changed (unread, name, last line).
    pub async fn chat_changed(&self, chat: &str) {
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

    pub async fn unread_changed(&self) {
        tell!(self, |inbox| inbox
            .get()
            .await
            .unread_changed(inbox.signal_emitter())
            .await);
    }

    /// So much of a message's media has come (bytes, of `total`).
    pub async fn progress(&self, chat: &str, message: &str, done: u64, total: u64) {
        tell!(self, |inbox| Inbox::progress(
            inbox.signal_emitter(),
            chat,
            message,
            done,
            total
        )
        .await);
    }

    /// So much of a message's file (from its start) is checked: it may be played.
    pub async fn checked(&self, chat: &str, message: &str, upto: u64) {
        tell!(self, |inbox| Inbox::checked(
            inbox.signal_emitter(),
            chat,
            message,
            upto
        )
        .await);
    }

    /// A message is gone (deleted for everyone).
    pub async fn deleted(&self, chat: &str, message: &str) {
        tell!(self, |inbox| Inbox::deleted(
            inbox.signal_emitter(),
            chat,
            message
        )
        .await);
    }

    pub async fn call_reaction(&self, who: &str, emoji: &str) {
        tell!(self, |inbox| Inbox::call_reaction(
            inbox.signal_emitter(),
            who,
            emoji
        )
        .await);
    }

    /// Older messages of `chat` arrived (empty: of many chats; lists are worth reloading).
    pub async fn history(&self, chat: &str) {
        tell!(self, |inbox| Inbox::history(inbox.signal_emitter(), chat)
            .await);
    }

    /// The call began, changed or ended.
    pub async fn call_changed(&self) {
        tell!(self, |inbox| inbox
            .get()
            .await
            .call_changed(inbox.signal_emitter())
            .await);
    }

    /// Someone in `chat` started typing or recording, or stopped (`what` empty).
    pub async fn activity(&self, chat: &str, who: &str, what: &str) {
        tell!(self, |inbox| Inbox::activity(
            inbox.signal_emitter(),
            chat,
            who,
            what
        )
        .await);
    }

    /// The person of `chat` is online, or was last at `last_seen` (s; 0 when they don't say).
    pub async fn presence(&self, chat: &str, online: bool, last_seen: i64) {
        tell!(self, |inbox| Inbox::presence(
            inbox.signal_emitter(),
            chat,
            online,
            last_seen
        )
        .await);
    }

    /// Someone's availability changed.
    pub async fn availability(&self, person: &str, availability: Availability) {
        tell!(self, |inbox| Inbox::availability_changed(
            inbox.signal_emitter(),
            person,
            availability
        )
        .await);
    }

    /// Your own availability changed.
    pub async fn me_changed(&self) {
        tell!(self, |inbox| inbox
            .get()
            .await
            .me_changed(inbox.signal_emitter())
            .await);
    }

    /// Ask whatever shows the inbox to show this chat.
    pub async fn open(&self, chat: &str) {
        tell!(self, |inbox| Inbox::open(inbox.signal_emitter(), chat)
            .await);
    }

    /// Ask it to show a message's replies (after `open` of their chat).
    pub async fn open_replies(&self, chat: &str, parent: &str) {
        tell!(self, |inbox| Inbox::open_replies(
            inbox.signal_emitter(),
            chat,
            parent
        )
        .await);
    }
}
