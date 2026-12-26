mod accounts;
mod commands;
mod crypt;
mod first_desktop;
mod password;
mod picture;
mod root_half;
mod secret;

use std::collections::BTreeSet;
use std::future;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio::task;
use tokio::task::JoinSet;
use tokio::time;
use zbus::MessageStream;

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::util::objmgr;
use crate::util::people::who_can_sign_in;
use crate::util::system_root;
use accounts::Accounts;

const FAMILY: &str = "users/*";
const LOCK_TOPIC: &str = "users/lock";
const BURST_GAP: Duration = Duration::from_millis(50);

pub struct Users;

impl Module for Users {
    fn id(&self) -> &'static str {
        "users"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(FAMILY.into(), Kind::State)]
    }

    fn timeout(&self, _verb: &str) -> Option<Duration> {
        None
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Listing::default().run(&ctx).await })
    }
}

#[derive(Default)]
struct Listing {
    topics: BTreeSet<String>,
    accounts: Option<Accounts>,
    changes: Option<MessageStream>,
    acting: JoinSet<()>,
    admin_turn: Arc<Mutex<()>>,
}

impl Listing {
    async fn run(mut self, ctx: &Ctx) -> anyhow::Result<()> {
        loop {
            tokio::select! {
                cmd = ctx.cmd() => self.answer(ctx, cmd).await,
                () = changed(self.changes.as_mut()) => self.publish(ctx).await,
                Some(_) = self.acting.join_next() => self.publish(ctx).await,
            }
        }
    }

    async fn answer(&mut self, ctx: &Ctx, cmd: Cmd) {
        match cmd.verb.as_str() {
            "topic.open" => self.open(ctx, &cmd.args).await,
            "topic.close" => self.close(&cmd.args),
            "users.set_name" | "users.set_picture" | "users.password" | "users.set_password"
            | "users.add" | "users.remove" | "users.set_admin" | "users.show"
            | "users.set_first" => self.act(ctx, cmd).await,
            verb => cmd
                .reply
                .err(CmdError::unknown(format!("no command {verb}"))),
        }
    }

    async fn open(&mut self, ctx: &Ctx, args: &Value) {
        let Some(topic) = args["topic"].as_str() else {
            return;
        };
        self.topics.insert(topic.to_string());
        if self.changes.is_none()
            && self.needs_accounts().await
            && let Ok(accounts) = self.connected().await
        {
            self.changes = accounts
                .changes()
                .await
                .inspect_err(|error| log::warn!("users: can't follow accounts-daemon: {error}"))
                .ok();
        }
        self.publish(ctx).await;
    }

    fn close(&mut self, args: &Value) {
        let Some(topic) = args["topic"].as_str() else {
            return;
        };
        self.topics.remove(topic);
        if self.topics.is_empty() {
            self.changes = None;
            self.accounts = None;
        }
    }

    async fn act(&mut self, ctx: &Ctx, cmd: Cmd) {
        if let Err(refusal) = ctx.acting() {
            cmd.reply.err(refusal);
            return;
        }
        match self.connected().await {
            Ok(accounts) => {
                let turn = Arc::clone(&self.admin_turn);
                self.acting
                    .spawn(commands::answer(ctx.hub.clone(), accounts, turn, cmd));
            }
            Err(error) => cmd.reply.err(CmdError::unavailable(error)),
        }
    }

    async fn publish(&mut self, ctx: &Ctx) {
        if self.topics.is_empty() {
            return;
        }
        let value = if self.needs_accounts().await {
            match self.listed().await {
                Ok(value) => value,
                Err(error) => json!({"me": null, "others": [], "unavailable": error}),
            }
        } else {
            json!({"me": null, "others": []})
        };
        for topic in &self.topics {
            ctx.state(topic, value.clone());
        }
    }

    async fn needs_accounts(&self) -> bool {
        self.topics.iter().any(|topic| topic != LOCK_TOPIC)
            || task::spawn_blocking(|| who_can_sign_in(&system_root()).len() > 1)
                .await
                .unwrap_or(true)
    }

    async fn listed(&mut self) -> Result<Value, String> {
        let accounts = self.connected().await?;
        let people = accounts.people().await.map_err(|error| error.to_string())?;
        task::spawn_blocking(move || {
            let mut value = people.json();
            value["first"] = first_desktop::chosen(&system_root(), &people).into();
            value
        })
        .await
        .map_err(|error| error.to_string())
    }

    async fn connected(&mut self) -> Result<Accounts, String> {
        if let Some(accounts) = &self.accounts {
            return Ok(accounts.clone());
        }
        let connection = objmgr::system_bus()
            .await
            .map_err(|error| format!("no system bus: {error}"))?;
        Ok(self.accounts.insert(Accounts::new(connection)).clone())
    }
}

async fn changed(changes: Option<&mut MessageStream>) {
    let Some(changes) = changes else {
        return future::pending().await;
    };
    if changes.next().await.is_none() {
        return future::pending().await;
    }
    while let Ok(Some(_)) = time::timeout(BURST_GAP, changes.next()).await {}
}
