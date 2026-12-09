use std::future::Future;
use std::time::Duration;

use serde_json::{Value, json};
use zbus::zvariant::ObjectPath;

use super::super::Watcher;
use super::super::view::{self, ADAPTER, BLUEZ, Read};
use super::{Act, Busy, CALL_WITHIN, ERROR_LASTS, Finished, device_target};
use crate::mailbox::{Cmd, CmdError, Reply};
use crate::util::bus_call::{self, CallError, Target};
use crate::util::expiring::Expiring;
use crate::util::send_if_listening;

const CONNECT_WITHIN: Duration = Duration::from_mins(1);

const OUT_OF_RANGE: [&str; 4] = [
    "page-timeout",
    "Host is down",
    "abort-by-local",
    "le-connection-abort",
];

fn connect_failure(error: &CallError) -> Option<&'static str> {
    let text = error.to_string();
    match error.short_name() {
        "AlreadyConnected" | "InProgress" => None,
        _ if OUT_OF_RANGE.iter().any(|why| text.contains(why)) => {
            Some("Not in range, or switched off")
        }
        _ if text.contains("profile-unavailable") => Some("Nothing on this computer can use it"),
        "NotReady" => Some("Bluetooth is still starting"),
        _ => Some("Couldn't connect"),
    }
}

fn power_failure(error: &CallError) -> String {
    if error.short_name() == "Blocked" || error.to_string().to_lowercase().contains("rfkill") {
        "Bluetooth is blocked (airplane mode?)".into()
    } else {
        format!("Couldn't switch Bluetooth: {error}")
    }
}

fn device_arg(cmd: &Cmd) -> Option<String> {
    cmd.args
        .get("device")
        .and_then(Value::as_str)
        .map(String::from)
}

impl Watcher {
    pub(crate) fn act(&mut self, cmd: Cmd) {
        if let Err(refused) = self.ctx.acting() {
            return cmd.reply.err(refused);
        }
        let s = view::read(self.objs.as_ref());
        match cmd.verb.as_str() {
            "bluetooth.power" => self.power(cmd, &s),
            "bluetooth.connect" | "bluetooth.disconnect" | "bluetooth.pair" => {
                let Some(device) = device_arg(&cmd) else {
                    return cmd
                        .reply
                        .err(CmdError::bad_request("device: missing".into()));
                };
                self.device_command(cmd, device, &s);
            }
            "bluetooth.forget" => match device_arg(&cmd) {
                Some(device) => self.forget(cmd.reply, device, &s),
                None => cmd
                    .reply
                    .err(CmdError::bad_request("device: missing".into())),
            },
            "bluetooth.cancel_pair" | "prompt.cancel" => {
                self.cancel_pairing();
                cmd.reply.ok(json!({}));
            }
            "prompt.answer" => self.answer_prompt(cmd),
            verb => cmd
                .reply
                .err(CmdError::unknown(format!("no command {verb}"))),
        }
        self.publish();
    }

    fn device_command(&mut self, cmd: Cmd, device: String, s: &Read) {
        if let Some(busy) = self.acting.busy.get(&device) {
            let busy = CmdError::new("busy", format!("{device} is {}", busy.name()));
            return cmd.reply.err(busy);
        }
        if !s.devices.iter().any(|d| d.path == device) {
            return cmd
                .reply
                .err(CmdError::not_found(format!("no device {device}")));
        }
        match cmd.verb.as_str() {
            "bluetooth.pair" => self.pair(device, cmd.reply),
            "bluetooth.disconnect" => self.disconnect(device, cmd.reply),
            _ => self.connect(device, cmd.reply),
        }
    }

    pub(crate) fn front(&mut self, words: &[String]) {
        let Some((verb, who)) = words.split_first() else {
            return log::info!("bluetooth: send bluetooth connect|disconnect|pair|forget NAME");
        };
        let who = who.join(" ").to_lowercase();
        let s = view::read(self.objs.as_ref());
        let Some(d) = s
            .devices
            .iter()
            .find(|d| who == d.address.to_lowercase() || who == d.name.to_lowercase())
        else {
            return log::info!("bluetooth: no device {who:?}");
        };
        if let Some(busy) = self.acting.busy.get(&d.path) {
            return log::info!("bluetooth: {} is busy: {}", d.name, busy.name());
        }
        let device = d.path.clone();
        match verb.as_str() {
            "forget" => self.forget(Reply::none(), device, &s),
            "pair" => self.pair(device, Reply::none()),
            "connect" if !d.connected => self.connect(device, Reply::none()),
            "disconnect" if d.connected => self.disconnect(device, Reply::none()),
            "connect" | "disconnect" => {}
            other => log::info!("bluetooth: no verb {other}"),
        }
        self.publish();
    }

    pub(super) fn spawn_call<F>(&self, act: Act, reply: Reply, call: F)
    where
        F: Future<Output = Result<(), CallError>> + Send + 'static,
    {
        let finished = self.acting.finished.clone();
        self.ctx.spawn(async move {
            let outcome = call.await;
            send_if_listening(
                &finished,
                Finished {
                    act,
                    outcome,
                    reply,
                },
            );
        });
    }

    pub(super) fn connect(&mut self, device: String, reply: Reply) {
        self.acting.busy.insert(device.clone(), Busy::Connecting);
        self.acting.row_errors.remove(&device);
        let conn = self.conn.clone();
        let path = device.clone();
        self.spawn_call(Act::Connect(device), reply, async move {
            bus_call::call(&conn, &device_target(&path), "Connect", &(), CONNECT_WITHIN).await
        });
    }

    fn disconnect(&mut self, device: String, reply: Reply) {
        self.acting.busy.insert(device.clone(), Busy::Disconnecting);
        self.acting.row_errors.remove(&device);
        let conn = self.conn.clone();
        let path = device.clone();
        self.spawn_call(Act::Disconnect(device), reply, async move {
            bus_call::call(&conn, &device_target(&path), "Disconnect", &(), CALL_WITHIN).await
        });
    }

    fn forget(&self, reply: Reply, device: String, s: &Read) {
        let Some(adapter) = s.adapter.clone() else {
            return reply.err(CmdError::not_found("no Bluetooth adapter".into()));
        };
        let conn = self.conn.clone();
        self.spawn_call(Act::Forget, reply, async move {
            let target = Target {
                service: BLUEZ,
                path: &adapter,
                interface: ADAPTER,
            };
            let device = ObjectPath::try_from(device.as_str())
                .map_err(|error| CallError::Bus(error.into()))?;
            bus_call::call(&conn, &target, "RemoveDevice", &(device,), CALL_WITHIN).await
        });
    }

    fn power(&self, cmd: Cmd, s: &Read) {
        let Some(on) = cmd.args.get("on").and_then(Value::as_bool) else {
            return cmd.reply.err(CmdError::bad_request("on: missing".into()));
        };
        let Some(adapter) = s.adapter.clone() else {
            return cmd
                .reply
                .err(CmdError::not_found("no Bluetooth adapter".into()));
        };
        let conn = self.conn.clone();
        self.spawn_call(Act::Power, cmd.reply, async move {
            let target = Target {
                service: BLUEZ,
                path: &adapter,
                interface: ADAPTER,
            };
            bus_call::set_flag(&conn, &target, "Powered", on, CALL_WITHIN).await
        });
    }

    pub(crate) fn finished(&mut self, done: Finished) {
        let Finished {
            act,
            outcome,
            reply,
        } = done;
        match act {
            Act::Registered(device) => self.registered(device, outcome, reply),
            Act::Paired(device) => self.paired(device, outcome.into(), reply),
            Act::Connect(device) => self.connected(device, &outcome, reply),
            Act::Disconnect(device) => {
                self.acting.busy.remove(&device);
                match outcome {
                    Err(error) if error.short_name() != "NotConnected" => {
                        log::info!("bluetooth: disconnect {device}: {error}");
                        self.acting.fail_row(device, "Couldn't disconnect");
                        reply.ok(json!({"disconnected": false, "error": "Couldn't disconnect"}));
                    }
                    Ok(()) | Err(_) => reply.ok(json!({"disconnected": true})),
                }
            }
            Act::Forget => {
                self.reply_or_fail(outcome, reply, |e| format!("Couldn't forget it: {e}"));
            }
            Act::Power => self.reply_or_fail(outcome, reply, power_failure),
        }
        self.publish();
    }

    fn reply_or_fail(
        &mut self,
        outcome: Result<(), CallError>,
        reply: Reply,
        failure: impl FnOnce(&CallError) -> String,
    ) {
        let Err(error) = outcome else {
            return reply.ok(json!({}));
        };
        let text = failure(&error);
        self.acting.panel_error = Some(Expiring::lasting(text.clone(), ERROR_LASTS));
        reply.err(CmdError::new("failed", text));
    }

    fn connected(&mut self, device: String, outcome: &Result<(), CallError>, reply: Reply) {
        self.acting.busy.remove(&device);
        let failure = outcome.as_ref().err().and_then(|error| {
            log::info!("bluetooth: connect {device}: {error}");
            connect_failure(error)
        });
        match failure {
            Some(text) => {
                self.acting.fail_row(device, text);
                reply.ok(json!({"connected": false, "error": text}));
            }
            None => reply.ok(json!({"connected": true})),
        }
    }
}
