use std::sync::Arc;

use serde_json::{Value, json};

use super::client::ClientId;
use super::hub_handle::Hub;
use crate::mailbox::{CAPACITY, Caller, Cmd, CmdError, Delivery, Reply};

impl Hub {
    pub fn route(&self, client: ClientId, id: Option<String>, verb: String, args: Value) {
        let (out, role) = {
            let hub = self.lock();
            let Some(connection) = hub.clients.get(&client) else {
                return;
            };
            (Arc::clone(&connection.out), connection.role)
        };
        let reply = Reply::to(&out, id);
        if !args.is_object() {
            return reply.err(CmdError::bad_request("args must be an object".into()));
        }
        let cmd = Cmd {
            verb,
            args,
            from: Caller {
                client,
                role: Some(role),
            },
            reply,
        };
        let owner = owner_of(&cmd.verb).to_string();
        self.deliver(&owner, cmd, Delivery::LatestWins);
    }

    #[expect(
        clippy::must_use_candidate,
        reason = "only some callers act on whether the module is there"
    )]
    pub fn tell(&self, module: &str, verb: &str, args: Value) -> bool {
        if self.mailbox(module).is_none() {
            return false;
        }
        let cmd = Cmd {
            verb: verb.to_string(),
            args,
            from: Caller {
                client: 0,
                role: None,
            },
            reply: Reply::none(),
        };
        self.deliver(module, cmd, Delivery::InOrder);
        true
    }

    #[must_use]
    pub fn ask(
        &self,
        verb: &str,
        args: Value,
    ) -> tokio::sync::oneshot::Receiver<Result<Value, CmdError>> {
        let (reply, rx) = Reply::local();
        let cmd = Cmd {
            verb: verb.to_string(),
            args,
            from: Caller {
                client: 0,
                role: None,
            },
            reply,
        };
        self.deliver(owner_of(verb), cmd, Delivery::InOrder);
        rx
    }

    pub fn forward(&self, module: &str, cmd: Cmd) {
        self.deliver(module, cmd, Delivery::InOrder);
    }

    fn deliver(&self, module: &str, cmd: Cmd, delivery: Delivery) {
        let Some(mailbox) = self.mailbox(module) else {
            let verb = &cmd.verb;
            return cmd.reply.err(
                CmdError::unknown(format!("no command {verb}")).with_detail(json!({"do": verb})),
            );
        };
        if !mailbox.is_running() {
            return cmd
                .reply
                .err(CmdError::unavailable(format!("{module} is restarting")));
        }
        crate::cmdlog::log(&cmd);
        if let Err(cmd) = mailbox.push(cmd, delivery) {
            cmd.reply.err(CmdError::new(
                "busy",
                format!("{module} has {CAPACITY} commands waiting"),
            ));
        }
    }
}

fn owner_of(verb: &str) -> &str {
    match verb.split_once('.').map_or(verb, |(module, _)| module) {
        "ui" | "prompt" | "core" => "core",
        "hotspot" => "wifi",
        module => module,
    }
}
