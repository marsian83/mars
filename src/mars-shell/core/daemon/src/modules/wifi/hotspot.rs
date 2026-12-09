use std::env;
use std::io;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use super::Watcher;
use crate::args;
use crate::mailbox::{Cmd, CmdError, Reply};
use crate::util::{now_s, qr};
use device_edits::{change_settings, edited, keep_out};
use passes::{new_pass, remove_pass};
use settings_store::{edit, new_password, settings_or_first_ones};

mod device_edits;
mod passes;
mod rows;
mod settings_store;
mod state;
mod stations;

pub(super) use device_edits::{allow_device, block_device};
pub(super) use rows::{Shown, topic};
pub(super) use settings_store::settings;
pub(super) use state::{HotspotState, StateFolder, running};
pub(super) use stations::{Station, bound, stations};

pub(super) const START_WAIT: Duration = Duration::from_secs(8);
const NOT_INSTALLED: &str = "The hotspot isn't installed yet: run setup (Super+Shift+R).";
const COULDNT_START: &str = "Couldn't start";

fn user() -> String {
    ["LOGNAME", "USER", "LNAME", "USERNAME"]
        .iter()
        .find_map(|name| env::var(name).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default()
}

fn unit() -> String {
    format!("mars-hotspot@{}.service", user())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Power {
    Start,
    Stop,
}

impl Power {
    fn verb(self) -> &'static str {
        match self {
            Power::Start => "start",
            Power::Stop => "stop",
        }
    }
}

pub(super) struct Asked {
    power: Power,
    at: Instant,
    reply: Reply,
}

impl Asked {
    pub(super) fn deadline(&self) -> Instant {
        self.at + START_WAIT
    }
}

fn failed(error: &io::Error) -> CmdError {
    CmdError::new("failed", error.to_string())
}

async fn systemctl(power: Power) -> Result<(), String> {
    let verb = power.verb();
    let out = tokio::process::Command::new("systemctl")
        .args([verb, "--no-block", "--no-ask-password", &unit()])
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    if err.contains("not found") || err.contains("not loaded") {
        return Err(NOT_INSTALLED.into());
    }
    Err(err
        .trim()
        .lines()
        .last()
        .map_or_else(|| format!("systemctl {verb} failed"), String::from))
}

impl Watcher {
    pub(super) async fn hotspot_act(&mut self, cmd: Cmd) {
        let answer = match cmd.verb.as_str() {
            "hotspot.power" => return self.hotspot_power(cmd).await,
            "hotspot.set" => change_settings(&cmd.args).await,
            "hotspot.allow" => match args::text(&cmd.args, "mac") {
                Ok(mac) => edited(allow_device(mac).await),
                Err(e) => Err(e),
            },
            "hotspot.block" => match args::text(&cmd.args, "mac") {
                Ok(mac) => edited(block_device(mac).await),
                Err(e) => Err(e),
            },
            "hotspot.unblock" => match args::text(&cmd.args, "mac") {
                Ok(mac) => edited(edit(|s| keep_out(s, "blocked", mac)).await),
                Err(e) => Err(e),
            },
            "hotspot.pass_new" => new_pass().await,
            "hotspot.pass_remove" => match args::text(&cmd.args, "id") {
                Ok(id) => edited(edit(|s| remove_pass(s, id)).await),
                Err(e) => Err(e),
            },
            "hotspot.random_password" => Ok(json!({"password": new_password()})),
            "hotspot.qr" => match args::text(&cmd.args, "text") {
                Ok(text) => match qr::rows(text).await {
                    Some(rows) => Ok(json!({"rows": rows})),
                    None => Err(CmdError::new("failed", "Couldn't make the QR code".into())),
                },
                Err(e) => Err(e),
            },
            verb => Err(CmdError::unknown(format!("no command {verb}"))),
        };
        cmd.reply.send(answer);
        self.publish().await;
    }

    async fn hotspot_power(&mut self, cmd: Cmd) {
        let Some(on) = cmd.args.get("on").and_then(Value::as_bool) else {
            return cmd
                .reply
                .err(CmdError::bad_request("on: true or false".into()));
        };
        if on && let Err(e) = settings_or_first_ones().await {
            return cmd.reply.err(failed(&e));
        }
        let power = if on { Power::Start } else { Power::Stop };
        let asked_at_unix_seconds = now_s();
        if let Err(why) = systemctl(power).await {
            return cmd.reply.err(CmdError::new("failed", why));
        }
        if power == Power::Start {
            self.hotspot_failures_from = asked_at_unix_seconds;
        }
        if let Some(earlier) = self.hotspot_asked.take() {
            earlier.reply.ok(json!({}));
        }
        self.hotspot_asked = Some(Asked {
            power,
            at: Instant::now(),
            reply: cmd.reply,
        });
        self.settle_hotspot_ask(Instant::now());
        self.publish().await;
    }

    pub(super) fn settle_hotspot_ask(&mut self, now: Instant) {
        let Some(asked) = self.hotspot_asked.take() else {
            return;
        };
        let agrees = running(&self.hotspot.shown, None) == (asked.power == Power::Start);
        if agrees {
            return asked.reply.ok(json!({}));
        }
        let refused = self
            .hotspot
            .failed_since(self.hotspot_failures_from)
            .or_else(|| self.hotspot.in_use_by());
        if asked.power == Power::Start
            && let Some(why) = refused
        {
            return asked.reply.err(CmdError::new("failed", why));
        }
        if now < asked.deadline() {
            self.hotspot_asked = Some(asked);
            return;
        }
        match asked.power {
            Power::Start => asked
                .reply
                .err(CmdError::new("failed", COULDNT_START.into())),
            Power::Stop => asked.reply.ok(json!({})),
        }
    }

    pub(super) fn hotspot_asked_power(&self) -> Option<Power> {
        self.hotspot_asked.as_ref().map(|a| a.power)
    }
}

#[cfg(test)]
mod tests;
