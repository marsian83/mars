use std::sync::Arc;

use serde_json::{Value, json};

use super::super::apply::ApplyError;
use super::super::awake::Ends;
use super::super::info::{self, FIRMWARE_SWITCHES};
use super::super::sys::Sys;
use super::super::view;
use super::{Reader, Watcher};
use crate::mailbox::{Cmd, CmdError};
use crate::util::now_whole_s;

impl Watcher {
    pub(super) async fn command(&mut self, cmd: Cmd) {
        let a = &cmd.args;
        let r = match cmd.verb.as_str() {
            "power.mode" => match a.get("name").and_then(Value::as_str) {
                Some(n) if info::mode(n).is_some() => {
                    let profile = n.to_string();
                    self.apply(move |sys| sys.set_profile(&profile)).await
                }
                _ => Err(CmdError::bad_request(
                    "name: one of low-power, quiet, balanced, performance".into(),
                )),
            },
            "power.limit" => match a.get("value").and_then(Value::as_i64) {
                Some(v) if (info::LIMIT_MIN..=100).contains(&v) && v % info::LIMIT_STEP == 0 => {
                    self.apply(move |sys| sys.set_limit(v)).await
                }
                _ => Err(CmdError::bad_request(
                    "value: 50 to 100, in steps of 5".into(),
                )),
            },
            "power.full_once" => match a.get("on").and_then(Value::as_bool) {
                Some(on) => self.apply(move |sys| sys.set_full_once(on)).await,
                None => Err(CmdError::bad_request("on: true or false".into())),
            },
            "power.firmware" => match (
                a.get("id").and_then(Value::as_str),
                a.get("on").and_then(Value::as_bool),
            ) {
                (Some(id), Some(on)) => match FIRMWARE_SWITCHES.iter().find(|s| s.id == id) {
                    Some(switch) => {
                        let switch = *switch;
                        self.apply(move |sys| sys.set_firmware_switch(&switch, on))
                            .await
                    }
                    None => Err(firmware_usage()),
                },
                _ => Err(firmware_usage()),
            },
            "power.details_open" => match a.get("on").and_then(Value::as_bool) {
                Some(on) => self.details_open(on).await,
                None => Err(CmdError::bad_request("on: true or false".into())),
            },
            "power.awake" => self.stay_awake(a).await,
            "power.cpu_now" => {
                let sys = Arc::clone(&self.sys);
                match tokio::task::spawn_blocking(move || (sys.load(), sys.cpu_temp())).await {
                    Ok((load, temp)) => {
                        let load = load.unwrap_or(0.0);
                        Ok(
                            json!({"load": load, "temp": temp, "text": view::cpu_tooltip(load, temp)}),
                        )
                    }
                    Err(e) => Err(CmdError::new("internal", e.to_string())),
                }
            }
            other => Err(CmdError::unknown(format!("no command {other}"))),
        };
        cmd.reply.send(r);
    }

    async fn stay_awake(&mut self, args: &Value) -> Result<Value, CmdError> {
        let Some(on) = args.get("on").and_then(Value::as_bool) else {
            return Err(CmdError::bad_request(
                "on: true or false; for_s: seconds, or none for until turned off".into(),
            ));
        };
        let for_s = args.get("for_s").and_then(Value::as_u64).filter(|s| *s > 0);
        self.ctx.acting()?;
        let turned_on = if on {
            let ends = for_s.map_or(Ends::WhenTurnedOff, |s| Ends::At(now_whole_s() + s));
            self.awake.turn_on(ends).await
        } else {
            self.awake.turn_off().await;
            Ok(())
        };
        self.ctx.state("power.awake", self.awake.topic());
        turned_on
            .map(|()| json!({}))
            .map_err(|e| CmdError::new("failed", format!("Couldn't keep the screen awake: {e}")))
    }

    async fn details_open(&mut self, on: bool) -> Result<Value, CmdError> {
        self.details = Some(on);
        if self.ctx.acting().is_ok() {
            let sys = Arc::clone(&self.sys);
            let saved = tokio::task::spawn_blocking(move || {
                sys.save_state(vec![(
                    "details_open",
                    if on { Value::Bool(true) } else { Value::Null },
                )])
            })
            .await;
            if let Ok(Err(e)) = saved {
                log::warn!("power.json: {e}");
            }
        }
        if on {
            self.mem.history_at = None;
        }
        if self.shown {
            self.read(Reader::Panel).await;
        } else if !on {
            self.ctx
                .hub
                .merge_state("power.details", &json!({"open": false}));
        }
        Ok(json!({}))
    }

    async fn apply<F>(&mut self, change: F) -> Result<Value, CmdError>
    where
        F: FnOnce(&Sys) -> Result<(), ApplyError> + Send + 'static,
    {
        self.ctx.acting()?;
        let sys = Arc::clone(&self.sys);
        let applied = tokio::task::spawn_blocking(move || change(&sys))
            .await
            .map_err(|e| CmdError::new("internal", e.to_string()))?;
        self.read(Reader::Bar).await;
        applied
            .map(|()| json!({}))
            .map_err(|e| CmdError::new("failed", e.to_string()))
    }
}

fn firmware_usage() -> CmdError {
    let ids: Vec<&str> = FIRMWARE_SWITCHES.iter().map(|switch| switch.id).collect();
    CmdError::bad_request(format!("id: {}; on: true or false", ids.join(", ")))
}
