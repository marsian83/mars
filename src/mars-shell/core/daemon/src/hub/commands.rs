use std::os::fd::OwnedFd;
use std::sync::Arc;

use serde_json::{Value, json};

use super::client::ClientId;
use super::hub_handle::Hub;
use crate::mailbox::{CAPACITY, Caller, Cmd, CmdError, Delivery, Refused, Reply};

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

    #[must_use]
    pub fn peer_pidfd(&self, client: ClientId) -> Option<Arc<OwnedFd>> {
        let hub = self.lock();
        let connection = hub.clients.get(&client)?;
        connection.peer_pidfd.as_ref().map(Arc::clone)
    }

    #[expect(
        clippy::must_use_candidate,
        reason = "only some callers act on whether the module took the command"
    )]
    pub fn tell(&self, module: &str, verb: &str, args: Value) -> bool {
        let cmd = Cmd {
            verb: verb.to_string(),
            args,
            from: Caller::CORE,
            reply: Reply::none(),
        };
        self.deliver(module, cmd, Delivery::InOrder)
    }

    #[must_use]
    pub fn ask(
        &self,
        verb: &str,
        args: Value,
    ) -> tokio::sync::oneshot::Receiver<Result<Value, CmdError>> {
        self.ask_as(Caller::CORE, verb, args)
    }

    #[must_use]
    pub fn ask_from(
        &self,
        client: ClientId,
        verb: &str,
        args: Value,
    ) -> tokio::sync::oneshot::Receiver<Result<Value, CmdError>> {
        let role = self
            .lock()
            .clients
            .get(&client)
            .map(|connection| connection.role);
        let Some(role) = role else {
            let (reply, rx) = Reply::local();
            reply.err(CmdError::unavailable(format!("client {client} is gone")));
            return rx;
        };
        let from = Caller {
            client,
            role: Some(role),
        };
        self.ask_as(from, verb, args)
    }

    fn ask_as(
        &self,
        from: Caller,
        verb: &str,
        args: Value,
    ) -> tokio::sync::oneshot::Receiver<Result<Value, CmdError>> {
        let (reply, rx) = Reply::local();
        let cmd = Cmd {
            verb: verb.to_string(),
            args,
            from,
            reply,
        };
        self.deliver(owner_of(verb), cmd, Delivery::InOrder);
        rx
    }

    pub fn forward(&self, module: &str, cmd: Cmd) {
        self.deliver(module, cmd, Delivery::InOrder);
    }

    fn deliver(&self, module: &str, cmd: Cmd, delivery: Delivery) -> bool {
        let Some(mailbox) = self.mailbox(module) else {
            let verb = &cmd.verb;
            let error =
                CmdError::unknown(format!("no command {verb}")).with_detail(json!({"do": verb}));
            cmd.reply.err(error);
            return false;
        };
        crate::cmdlog::log(&cmd);
        let (cmd, error) = match mailbox.push(cmd, delivery) {
            Ok(()) => return true,
            Err(Refused::Closed(cmd)) => {
                let error = CmdError::unavailable(format!("{module} is restarting"));
                (cmd, error)
            }
            Err(Refused::Full(cmd)) => {
                let error =
                    CmdError::new("busy", format!("{module} has {CAPACITY} commands waiting"));
                (cmd, error)
            }
        };
        cmd.reply.err(error);
        false
    }
}

fn owner_of(verb: &str) -> &str {
    match verb.split_once('.').map_or(verb, |(module, _)| module) {
        "ui" | "prompt" | "core" => "core",
        "hotspot" => "wifi",
        module => module,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::hub_declaring;

    #[test]
    fn telling_is_true_only_when_the_module_took_the_command() {
        let (hub, notify) = hub_declaring("notify");
        let told = || hub.tell("notify", "notify.count", json!({}));
        for _ in 0..CAPACITY {
            assert!(told());
        }
        assert!(!told());
        assert_eq!(notify.drain().len(), CAPACITY);

        assert!(told());
        assert_eq!(notify.close().len(), 1);
        assert!(!told());
        assert!(notify.drain().is_empty());
        notify.open();
        assert!(told());
        assert!(!hub.tell("osd", "osd.show", json!({})));
    }
}
