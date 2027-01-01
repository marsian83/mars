mod actions;
mod agent;
mod bearers;
mod bluetoothd;
mod controllers;
mod dressing;
#[cfg(test)]
mod dual_mode_tests;
#[cfg(test)]
mod goldens;
mod kernel_charges;
mod le_sides;
mod nearby;
pub(crate) mod products;
mod soft_block;
#[cfg(test)]
mod two_adapters_tests;
pub mod view;

pub use controllers::Controllers;
pub use nearby::Nearby;

use std::collections::BTreeSet;
use std::mem;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::sync::mpsc::{self, UnboundedReceiver};
use tokio::time::Instant;
use zbus::Connection;

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::idle;
use crate::util::charge::Levels;
use crate::util::objmgr::{self, Objects};
use crate::util::sleep_until;
use actions::{Acting, Finished};
use agent::{AGENT_PATH, Agent, AgentRequest};
use dressing::Dressing;
use kernel_charges::KernelCharges;
use le_sides::LeSides;

pub struct Bluetooth;

impl Module for Bluetooth {
    fn id(&self) -> &'static str {
        "bluetooth"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("bluetooth".into(), Kind::State),
            ("bluetooth.devices".into(), Kind::List),
            ("bluetooth.bar".into(), Kind::State),
            ("bluetooth.paired".into(), Kind::State),
        ]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Watcher::new(ctx).await?.run().await })
    }
}

const SURFACE: &str = "bluetooth";
const NEARBY_SURFACE: &str = "bluetooth-nearby";
const CONNECTED_SOUND: &str = "device-added";
const DISCONNECTED_SOUND: &str = "device-removed";

struct Watcher {
    ctx: Ctx,
    conn: Connection,
    objs: Option<Objects>,
    le_sides: LeSides,
    connected: Option<BTreeSet<String>>,
    order: view::Order,
    warn_at: i64,
    shown: bool,
    acting: Acting,
    finished: UnboundedReceiver<Finished>,
    agent_requests: UnboundedReceiver<AgentRequest>,
    dressing: Dressing,
    kernel_charges: KernelCharges,
}

impl Watcher {
    async fn new(ctx: Ctx) -> anyhow::Result<Watcher> {
        let conn = objmgr::system_bus().await?;
        let (agent_tx, agent_requests) = mpsc::unbounded_channel();
        if ctx.opts.may_act(ctx.id) {
            let agent = Agent {
                requests: agent_tx,
                conn: conn.clone(),
            };
            conn.object_server().at(AGENT_PATH, agent).await?;
        }
        let (finished_tx, finished) = mpsc::unbounded_channel();
        Ok(Watcher {
            ctx,
            conn,
            objs: None,
            le_sides: LeSides::default(),
            connected: None,
            order: view::Order::default(),
            warn_at: Levels::default().warn_at,
            shown: false,
            acting: Acting::new(finished_tx),
            finished,
            agent_requests,
            dressing: Dressing::shipped().await?,
            kernel_charges: KernelCharges::follow(),
        })
    }

    async fn run(mut self) -> anyhow::Result<()> {
        let mut updates = objmgr::mirror(self.conn.clone(), view::BLUEZ).await?;
        let mut shown_rx = self.ctx.shown();
        self.shown = on_screen(&shown_rx.borrow());
        let mut warn_level = idle::ChosenLevel::follow(&self.ctx, idle::warn_at).await;
        self.warn_at = warn_level.now();
        loop {
            tokio::select! {
                update = updates.recv() => {
                    let Some(mut objs) = update else { anyhow::bail!("the system bus went away") };
                    let bluez_came = self.objs.is_none() && objs.is_some();
                    self.le_sides = objs
                        .as_mut()
                        .map(LeSides::taken_out_of)
                        .unwrap_or_default();
                    self.objs = objs;
                    if bluez_came {
                        self.register_agent();
                    }
                    self.sound_connections();
                    self.publish();
                }
                changed = shown_rx.changed() => {
                    changed?;
                    let shown = on_screen(&shown_rx.borrow());
                    self.shown_changed(shown);
                }
                Some(warn_at) = warn_level.changed() => self.warn_level_changed(warn_at),
                cmd = self.ctx.cmd() => self.answer(cmd),
                Some(done) = self.finished.recv() => self.finished(done),
                Some(request) = self.agent_requests.recv() => self.agent_asks(request),
                Some(()) = self.dressing.pictures_changed() => self.publish(),
                () = self.kernel_charges.changed() => self.publish(),
                () = sleep_until(self.acting.next_expiry()) => {
                    self.acting.expire(Instant::now());
                    self.publish();
                }
            }
        }
    }

    fn sound_connections(&mut self) {
        let now = self.objs.as_ref().map(view::connected_devices);
        let before = mem::replace(&mut self.connected, now);
        let (Some(before), Some(now)) = (before, self.connected.as_ref()) else {
            return;
        };
        let sound = if now.difference(&before).next().is_some() {
            CONNECTED_SOUND
        } else if before.difference(now).next().is_some() {
            DISCONNECTED_SOUND
        } else {
            return;
        };
        if !self
            .ctx
            .hub
            .tell("sounds", "sounds.play", json!({"event": sound}))
        {
            log::debug!("bluetooth: no sounds module to play {sound}");
        }
    }

    fn warn_level_changed(&mut self, warn_at: i64) {
        self.warn_at = warn_at;
        self.publish();
    }

    fn shown_changed(&mut self, shown: bool) {
        if shown == self.shown {
            return;
        }
        self.shown = shown;
        if shown {
            self.dressing.looked_at();
            self.kernel_charges.read_again();
        } else {
            self.cancel_pairing();
            self.stop_discovery();
        }
        self.publish();
    }

    fn answer(&mut self, cmd: Cmd) {
        let verb = cmd.verb.as_str();
        if verb == "bluetooth.front" {
            let words = front_words(&cmd.args);
            if let Err(refused) = self.ctx.acting() {
                log::info!("bluetooth: {words:?}: {}", refused.msg);
            } else {
                self.front(&words);
            }
            return cmd.reply.ok(json!({}));
        }
        if verb.starts_with("bluetooth.") || verb.starts_with("prompt.") {
            return self.act(cmd);
        }
        let refusal = CmdError::unknown(format!("no command {verb}"));
        cmd.reply.err(refusal);
    }

    fn publish(&mut self) {
        let mut s = view::read(self.objs.as_ref());
        self.kernel_charges.fill_in(&mut s.devices);
        self.dressing.dress(&mut s, self.objs.as_ref(), self.shown);
        self.follow_discovery(&s);
        self.pair_again_once_back(&s);
        self.acting.drop_stale_forgot_marks(&s);
        let (mut main, mut rows) = view::main(&s, &mut self.order, self.warn_at);
        self.acting.overlay(&mut main, &mut rows);
        self.ctx.state("bluetooth", main);
        self.ctx.list("bluetooth.devices", rows);
        self.ctx
            .state("bluetooth.bar", view::bar(self.objs.as_ref()));
        self.ctx
            .state("bluetooth.paired", view::paired(self.objs.as_ref()));
    }
}

fn on_screen(surfaces: &BTreeSet<String>) -> bool {
    surfaces.contains(SURFACE) || surfaces.contains(NEARBY_SURFACE)
}

fn front_words(args: &Value) -> Vec<String> {
    args.get("words")
        .and_then(Value::as_array)
        .map(|words| {
            words
                .iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}
