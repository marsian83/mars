use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::Value;
use tokio::sync::watch;

use crate::hub::{Hub, RowEdit, Shown};
use crate::mailbox::{Cmd, CmdError, Mailbox};
use crate::options::Options;

pub const DEFAULT_COMMAND_TIMEOUT: Duration = Duration::from_secs(30);

pub type BoxFuture = Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send>>;

pub trait Module: Send + Sync + 'static {
    fn id(&self) -> &'static str;

    fn topics(&self) -> Vec<(String, Kind)> {
        Vec::new()
    }

    fn timeout(&self, _verb: &str) -> Option<Duration> {
        Some(DEFAULT_COMMAND_TIMEOUT)
    }

    fn latest_key(&self, verb: &str, _args: &Value) -> Option<String> {
        Some(verb.to_string())
    }

    fn run(&self, ctx: Ctx) -> BoxFuture;
}

pub struct Host {
    pub hub: Hub,
    pub opts: Arc<Options>,
}

#[derive(Clone)]
pub struct Ctx {
    pub id: &'static str,
    pub hub: Hub,
    pub opts: Arc<Options>,
    mail: Arc<Mailbox>,
}

impl Ctx {
    pub fn new(id: &'static str, host: &Host, mail: Arc<Mailbox>) -> Ctx {
        Ctx {
            id,
            hub: host.hub.clone(),
            opts: Arc::clone(&host.opts),
            mail,
        }
    }

    pub async fn cmd(&self) -> Cmd {
        self.mail.recv().await
    }

    pub fn acting(&self) -> Result<(), CmdError> {
        if self.opts.may_act(self.id) {
            Ok(())
        } else {
            Err(CmdError::denied(format!(
                "{} is observing (dev core): it changes nothing",
                self.id
            )))
        }
    }

    pub async fn observe_only(&self, topic: &str, value: Value) -> anyhow::Result<()> {
        self.state(topic, value);
        self.refuse_every_command().await
    }

    pub async fn refuse_every_command(&self) -> anyhow::Result<()> {
        loop {
            let cmd = self.cmd().await;
            let refusal = self
                .acting()
                .expect_err("an observing core refuses every command");
            cmd.reply.err(refusal);
        }
    }

    pub fn state(&self, topic: &str, value: Value) {
        self.hub.set_state(topic, value);
    }

    pub fn list(&self, topic: &str, rows: Vec<Value>) {
        self.hub.set_list(topic, rows);
    }

    pub fn edit_list(&self, topic: &str, edits: Vec<RowEdit>) {
        self.hub.edit_list(topic, edits);
    }

    pub fn val(&self, topic: &str, value: Value) {
        self.hub.set_val(topic, value);
    }

    pub fn event(&self, channel: &str, ev: &str, data: Value) {
        self.hub.emit(channel, ev, data);
    }

    #[must_use]
    pub fn shown(&self) -> watch::Receiver<Shown> {
        self.hub.shown()
    }

    pub fn spawn<F>(&self, future: F) -> tokio::task::JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        crate::stall::spawn(self.id, future)
    }
}
