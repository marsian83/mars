use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use log::{debug, error, info, warn};
use tokio::sync::oneshot;
use tokio::task;
use tokio::time;

use super::api::{self, Api};
use super::session::{self, Session, Team};
use super::{APP, Sl, cached, emoji, notes, socket, sync};
use crate::bus::State;
use crate::lock::lock;

const ICON_BYTES: u64 = 1 << 20;
const LOOK_AGAIN: Duration = Duration::from_secs(10);
const REVIVED_FOR: Duration = Duration::from_mins(10);
const START_RETRY: Duration = Duration::from_secs(30);
const ZEN_INI: &str = "/opt/zen-browser-bin/application.ini";

#[derive(Default)]
pub(super) struct Found {
    at: Option<Instant>,
    d: String,
    teams: Vec<Team>,
}

impl Found {
    fn emptied(&mut self) {
        *self = Found {
            at: self.at,
            ..Found::default()
        };
    }
}

pub(super) fn user_agent() -> String {
    api::user_agent(&fs::read_to_string(ZEN_INI).unwrap_or_default())
}

pub(super) fn watch_buttons(sl: &Arc<Sl>) {
    let for_buttons = Arc::clone(sl);
    tokio::spawn(async move {
        let watched =
            crate::notify::watch(|outcome| notes::on_outcome(&for_buttons, outcome)).await;
        if let Err(e) = watched {
            error!("notification buttons: {e}");
        }
    });
}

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

impl Sl {
    pub(super) async fn icon_file(&self, team: &str, url: &str) -> String {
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
                fs::create_dir_all(&dir)?;
                fs::write(&file, bytes)?;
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

    pub(super) async fn look_in_zen(&self, fresh: bool) -> (String, Vec<Team>) {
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
            found.emptied();
            return Default::default();
        };
        let scratch = self.cache_dir.join("zen");
        let read = task::spawn_blocking(move || session::read_zen(&profile, &scratch)).await;
        let (d, teams) = match read {
            Ok(Ok(read)) => read,
            Ok(Err(e)) => {
                info!("Zen's Slack session: {e:#}");
                found.emptied();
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

    async fn wait_for_choice(&self) -> Session {
        let (tx, rx) = oneshot::channel();
        *lock(&self.choosing) = Some(tx);
        self.set_state(State::SignIn, "").await;
        self.look_in_zen(true).await;
        match rx.await {
            Ok(session) => session,
            Err(_) => std::process::exit(0),
        }
    }

    async fn revive(&self, dead: &Session) -> Option<Session> {
        let (d, teams) = self.look_in_zen(true).await;
        let team = teams.into_iter().find(|team| team.id == dead.team)?;
        info!("Zen is signed in to {} again; carrying on", team.name);
        Some(Session::of(&team, &d))
    }

    async fn begin(&self, session: &Session) -> Result<()> {
        if self
            .store
            .meta("team")
            .is_some_and(|team| team != session.team)
        {
            info!("another workspace than before: starting afresh");
            self.store.wipe()?;
            self.people.wipe();
            lock(&self.availability).forget();
        }
        self.store.set_meta("team", &session.team)?;
        self.store.set_meta("me", &session.user_id)?;
        self.set_user(&session.user_id);
        let api = Api::new(
            &session.host(),
            &session.team,
            &session.token,
            &session.d,
            &self.ua,
        );
        self.set_api(Some(Arc::new(api)));
        *lock(&self.reconnect_url) = None;
        lock(&self.warm).clear();
        for chat in self.store.every_chat().unwrap_or_default() {
            if chat.kind == "dm" && !chat.person.is_empty() {
                lock(&self.dm_people).insert(chat.id, chat.person);
            }
        }
        let icon = self.icon_file(&session.team, &session.icon).await;
        if let Some(bus) = self.bus.get() {
            bus.set_account(&session.host()).await;
            bus.set_title(&session.name, &icon).await;
        }
        Ok(())
    }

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

    pub(super) async fn live(self: &Arc<Self>) {
        let mut revived: Option<Instant> = None;
        loop {
            let session = match Session::load(&self.state_dir) {
                Some(session) => session,
                None => self.wait_for_choice().await,
            };
            if let Err(e) = self.begin(&session).await {
                error!("starting {}: {e:#}", session.host());
                time::sleep(START_RETRY).await;
                continue;
            }
            info!("signed in to {} ({})", session.name, session.host());
            self.connected().await;
            self.set_api(None);
            self.session_ended(&session, &mut revived).await;
        }
    }

    async fn session_ended(&self, session: &Session, revived: &mut Option<Instant>) {
        let again = match *revived {
            Some(at) if at.elapsed() < REVIVED_FOR => None,
            _ => self.revive(session).await,
        };
        if let Some(again) = again {
            *revived = Some(Instant::now());
            if let Err(e) = again.save(&self.state_dir) {
                warn!("keeping the session: {e:#}");
            }
        } else {
            info!(
                "Slack ended the session and Zen has none for {}: asking",
                session.host()
            );
            if let Err(e) = Session::forget(&self.state_dir) {
                warn!("forgetting the session: {e:#}");
            }
            signed_out(session).await;
        }
    }
}
