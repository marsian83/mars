mod keys;
mod libinput;
mod touchpad;
mod track;
mod vertical;

use std::thread;

use mars_core_proto::Kind;
use serde_json::json;
use tokio::sync::mpsc;

use crate::mailbox::CmdError;
use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use crate::util::send_if_listening;
use touchpad::Fingers;
use touchpad::Swipe;
use vertical::Rise;

pub const MODULE: &str = "gesture";
pub const POINTER_SPEED: &str = "gesture.pointer_speed";

pub struct Gesture;

impl Module for Gesture {
    fn id(&self) -> &'static str {
        MODULE
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("gesture.swipe".into(), Kind::Stream),
            ("gesture.rise".into(), Kind::Stream),
        ]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let (swipes_tx, mut swipes) = mpsc::unbounded_channel();
            let (speeds_tx, speeds) = mpsc::unbounded_channel();
            thread::Builder::new()
                .name("gesture".into())
                .spawn(move || touchpad::follow_swipes(&swipes_tx, speeds))?;
            let mut moving = false;
            let mut super_held = false;
            let mut reader_alive = true;
            loop {
                tokio::select! {
                    swipe = swipes.recv(), if reader_alive => match swipe {
                        Some(Fingers::Swipe(swipe)) => publish(&ctx, swipe, &mut moving),
                        Some(Fingers::Rise { fingers, rise }) => publish_rise(&ctx, fingers, rise, &mut super_held),
                        None => reader_alive = false,
                    },
                    cmd = ctx.cmd() => match cmd.args["speed"].as_f64() {
                        Some(speed) if cmd.verb == POINTER_SPEED && cmd.from.role.is_none() => {
                            send_if_listening(&speeds_tx, speed);
                            cmd.reply.send(Ok(json!({})));
                        }
                        _ => {
                            let verb = cmd.verb.clone();
                            cmd.reply.err(CmdError::unknown(format!("no command {verb}")));
                        }
                    },
                }
            }
        })
    }
}

fn publish(ctx: &Ctx, swipe: Swipe, moving: &mut bool) {
    let message = match swipe {
        Swipe::Move { from, to, progress } => {
            let phase = if *moving { "update" } else { "begin" };
            *moving = true;
            json!({"phase": phase, "from": from, "to": to, "progress": progress})
        }
        Swipe::End { from } => {
            *moving = false;
            json!({"phase": "end", "from": from, "to": null, "progress": null})
        }
    };
    ctx.val("gesture.swipe", message);
}

fn publish_rise(ctx: &Ctx, fingers: i32, rise: Rise, super_held: &mut bool) {
    if matches!(rise, Rise::Begin { .. }) {
        *super_held = keys::super_held();
    }
    let with_super = *super_held;
    let message = match rise {
        Rise::Begin { travel_mm } => {
            json!({"phase": "begin", "fingers": fingers, "travel": travel_mm, "speed": null, "super": with_super})
        }
        Rise::Move { travel_mm } => {
            json!({"phase": "update", "fingers": fingers, "travel": travel_mm, "speed": null, "super": with_super})
        }
        Rise::End {
            travel_mm,
            speed_mm_s,
        } => {
            json!({"phase": "end", "fingers": fingers, "travel": travel_mm, "speed": speed_mm_s, "super": with_super})
        }
    };
    ctx.val("gesture.rise", message);
}
