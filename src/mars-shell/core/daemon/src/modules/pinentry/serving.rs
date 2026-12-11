use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::time::Duration;

use mars_core_proto::Role;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::ask::Ask;
use super::session::Session;
use crate::hub::{ClientId, Follower};
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::util::requester::Requester;
use crate::util::sleep_until;

pub(super) const ASK: &str = "pinentry.ask";
const BEGIN: &str = "pinentry.begin";
const DONE: &str = "pinentry.done";
const UI_TOPIC: &str = "ui.shown";
const GIVE_UP_AFTER_UI_GONE: Duration = Duration::from_secs(30);

pub(super) struct Serving {
    ctx: Ctx,
    ui: Follower,
    ui_gone_since: Option<Instant>,
    sessions: HashMap<ClientId, Session>,
    callers: JoinSet<ClientId>,
}

impl Serving {
    #[must_use]
    pub(super) fn new(ctx: Ctx) -> Serving {
        let ui = ctx.hub.follow(&[UI_TOPIC]);
        Serving {
            ctx,
            ui,
            ui_gone_since: None,
            sessions: HashMap::new(),
            callers: JoinSet::new(),
        }
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        loop {
            self.notice_ui();
            let give_up_at = self.give_up_at();
            tokio::select! {
                cmd = self.ctx.cmd() => self.on_cmd(cmd).await,
                Some(Ok(client)) = self.callers.join_next() => self.end(client),
                _ = self.ui.changed_topics() => {}
                () = sleep_until(give_up_at) => self.give_up(),
            }
        }
    }

    fn ui_here(&self) -> bool {
        let shown = self.ctx.hub.get(UI_TOPIC).unwrap_or_default();
        shown["ui"].as_bool().unwrap_or_default()
    }

    fn notice_ui(&mut self) {
        if self.ui_here() {
            self.ui_gone_since = None;
        } else {
            self.ui_gone_since.get_or_insert_with(Instant::now);
        }
    }

    fn give_up_at(&self) -> Option<Instant> {
        let since = self.ui_gone_since?;
        self.sessions
            .values()
            .any(Session::has_a_row)
            .then(|| since + GIVE_UP_AFTER_UI_GONE)
    }

    fn give_up(&mut self) {
        log::warn!("pinentry: no ui to ask with: a passphrase prompt was dropped");
        for session in self.sessions.values_mut() {
            session.dismiss(&self.ctx.hub);
        }
    }

    fn end(&mut self, client: ClientId) {
        if let Some(mut session) = self.sessions.remove(&client) {
            session.dismiss(&self.ctx.hub);
        }
    }

    async fn on_cmd(&mut self, cmd: Cmd) {
        match cmd.verb.as_str() {
            "prompt.answer" => self.answer(cmd),
            "prompt.cancel" => self.cancel(cmd),
            BEGIN | ASK | DONE if cmd.from.role != Some(Role::Ctl) => {
                cmd.reply
                    .err(CmdError::denied("only a ctl client asks for these".into()));
            }
            BEGIN | ASK if !cmd.reply.wanted() => {
                cmd.reply
                    .err(CmdError::bad_request("the command needs an id".into()));
            }
            BEGIN => self.begin(cmd),
            ASK => self.ask(cmd).await,
            DONE => {
                if let Some(session) = self.sessions.get_mut(&cmd.from.client) {
                    session.dismiss(&self.ctx.hub);
                }
                cmd.reply.ok(json!({}));
            }
            verb => cmd
                .reply
                .err(CmdError::unknown(format!("no command {verb}"))),
        }
    }

    fn begin(&mut self, cmd: Cmd) {
        if !self.ui_here() {
            return cmd
                .reply
                .err(CmdError::unavailable("no ui to ask with".into()));
        }
        let client = cmd.from.client;
        if self.sessions.contains_key(&client) {
            self.end(client);
        } else {
            let gone = cmd.reply.caller_gone();
            self.callers.spawn(async move {
                gone.await;
                client
            });
        }
        let pid = cmd.args["pid"]
            .as_u64()
            .and_then(|pid| u32::try_from(pid).ok());
        self.sessions.insert(client, Session::new(pid));
        cmd.reply.ok(json!({}));
    }

    async fn ask(&mut self, cmd: Cmd) {
        let Some(session) = self.sessions.get_mut(&cmd.from.client) else {
            return cmd
                .reply
                .err(CmdError::bad_request(format!("{BEGIN} comes first")));
        };
        if session.is_asking() {
            return cmd
                .reply
                .err(CmdError::bad_request("already asking something".into()));
        }
        let ask = match Ask::deserialize(&cmd.args) {
            Ok(ask) => ask,
            Err(error) => {
                return cmd.reply.err(CmdError::bad_request(error.to_string()));
            }
        };
        session.pid = ask.pid.or(session.pid);
        let requester = match session.pid {
            Some(pid) if is_mine(pid) => Requester::of(pid).await,
            _ => None,
        };
        session.ask(&self.ctx, &ask, requester.as_ref(), cmd.reply);
    }

    fn answer(&mut self, cmd: Cmd) {
        let answered = owner_of(&mut self.sessions, &cmd.args["id"])
            .and_then(|session| session.answer(&self.ctx.hub, cmd.args["text"].as_str()));
        cmd.reply.send(answered.map(|()| json!({})));
    }

    fn cancel(&mut self, cmd: Cmd) {
        let refused = cmd.args["refused"].as_bool() == Some(true);
        let ended = owner_of(&mut self.sessions, &cmd.args["id"]).map(|session| {
            if refused {
                session.refuse(&self.ctx.hub);
            } else {
                session.dismiss(&self.ctx.hub);
            }
        });
        cmd.reply.send(ended.map(|()| json!({})));
    }
}

fn is_mine(pid: u32) -> bool {
    fs::metadata(format!("/proc/{pid}"))
        .is_ok_and(|process| process.uid() == rustix::process::getuid().as_raw())
}

fn owner_of<'session>(
    sessions: &'session mut HashMap<ClientId, Session>,
    row: &Value,
) -> Result<&'session mut Session, CmdError> {
    let row = row.as_str().unwrap_or_default();
    sessions
        .values_mut()
        .find(|session| session.owns(row))
        .ok_or_else(|| CmdError::not_found(format!("no prompt {row}")))
}
