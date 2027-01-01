#[cfg(test)]
mod goldens;
mod gpu_runtime;
mod history;
mod install_unit;
mod pill;
mod settings;
mod setup;
mod snippets;
mod store;
mod view;
mod window;
mod words;

use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::util::machine_zone::REGION_TOPIC;
use crate::util::{mono, sleep_until};
use pill::{Out, Pill};
use setup::Setup;
use window::Window;

pub struct Dictate;

impl Module for Dictate {
    fn id(&self) -> &'static str {
        "dictate"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("dictate.pill".into(), Kind::State),
            ("dictate.level".into(), Kind::Stream),
            ("dictate.history".into(), Kind::List),
            ("dictate.words".into(), Kind::List),
            ("dictate.snippets".into(), Kind::List),
            ("dictate.settings".into(), Kind::State),
            (setup::TOPIC.into(), Kind::State),
        ]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(run(ctx))
    }
}

#[derive(Clone, Debug)]
enum Timer {
    Done,
    Message(String),
}

#[derive(Debug)]
struct PendingTimer {
    due: Instant,
    timer: Timer,
}

#[derive(Default)]
struct Timers {
    pending: Vec<PendingTimer>,
}

impl Timers {
    fn next_due(&self) -> Option<Instant> {
        self.pending.iter().map(|t| t.due).min()
    }

    fn start(&mut self, after: Duration, timer: Timer) {
        let due = Instant::now() + after;
        self.pending.push(PendingTimer { due, timer });
    }

    fn take_due(&mut self, now: Instant) -> Vec<Timer> {
        let (due, later) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|t| t.due <= now);
        self.pending = later;
        due.into_iter().map(|t: PendingTimer| t.timer).collect()
    }
}

async fn run(ctx: Ctx) -> anyhow::Result<()> {
    let mut pill = Pill::default();
    ctx.state("dictate.pill", pill.json());
    ctx.val("dictate.level", json!(0.0));
    let mut window = Window::new(ctx.clone(), store::data_dir());
    window.publish_all();
    let (gpu_run_ends, mut gpu_run_ended) = mpsc::unbounded_channel();
    let mut setup = Setup::new(ctx.clone(), window.dir(), gpu_run_ends);
    let mut setup_followed = ctx
        .hub
        .subscribed(setup::TOPIC)
        .expect("the module declares its topics before it runs");
    setup.set_followed(*setup_followed.borrow_and_update());
    let mut timers = Timers::default();
    let mut region = ctx.hub.follow(&[REGION_TOPIC]);
    loop {
        tokio::select! {
            events = window.events(), if window.is_watching() => {
                let events = events?;
                window.files_changed(&events);
                if setup::DATA_FILES.iter().any(|name| window.saw_file(&events, name)) {
                    setup.data_changed();
                }
            }
            _ = region.changed_topics() => window.publish_history(),
            followed = setup_followed.changed() => {
                followed?;
                setup.set_followed(*setup_followed.borrow_and_update());
            }
            events = setup.events(), if setup.is_watching() => {
                setup.files_changed(&events?);
            }
            () = sleep_until(setup.database_settles_at()) => setup.database_settled(),
            Some(ended) = gpu_run_ended.recv() => setup.gpu_run_ended(ended),
            () = sleep_until(window.settles_at()) => window.settled(),
            () = sleep_until(timers.next_due()) => {
                for timer in timers.take_due(Instant::now()) {
                    match timer {
                        Timer::Done => pill.done_over(),
                        Timer::Message(key) => pill.message_over(&key),
                    }
                }
            }
            cmd = ctx.cmd() => {
                for out in command(&ctx, &mut pill, &mut window, &mut setup, cmd).await {
                    match out {
                        Out::DoneTimer => timers.start(pill::DONE_STAYS, Timer::Done),
                        Out::MessageTimer(stays, key) => timers.start(stays, Timer::Message(key)),
                        Out::Level(level) => ctx.val("dictate.level", json!(level)),
                        Out::Log(line) => log::info!("{line}"),
                    }
                }
            }
        }
        if !pill.shown() {
            timers.pending.clear();
        }
        ctx.state("dictate.pill", pill.json());
    }
}

async fn command(
    ctx: &Ctx,
    pill: &mut Pill,
    window: &mut Window,
    setup: &mut Setup,
    cmd: Cmd,
) -> Vec<Out> {
    use serde::Deserialize;

    let args = &cmd.args;
    match cmd.verb.as_str() {
        "dictate.front" => {
            let words: Vec<String> = Deserialize::deserialize(&args["words"]).unwrap_or_default();
            cmd.reply.ok(json!({}));
            pill.command(&words, mono())
        }
        "dictate.pointer" => {
            if let Some(on) = args.get("on").and_then(Value::as_bool) {
                pill.set_pointed(on);
                cmd.reply.ok(json!({}));
            } else {
                cmd.reply
                    .err(CmdError::bad_request("on: true or false".into()));
            }
            Vec::new()
        }
        "dictate.undo_learned" => undo_learned(ctx, pill, window, cmd),
        verb if window::VERBS.contains(&verb) => {
            window.command(cmd).await;
            Vec::new()
        }
        setup::TURN_ON => {
            setup.turn_on(cmd);
            Vec::new()
        }
        setup::TURN_OFF => {
            setup.turn_off(cmd);
            Vec::new()
        }
        setup::SWITCHED => {
            setup.switched(cmd);
            Vec::new()
        }
        setup::RETEST => {
            setup.retest(cmd);
            Vec::new()
        }
        setup::SET_UP_GPU => {
            setup.set_up_gpu(cmd);
            Vec::new()
        }
        other => {
            cmd.reply
                .err(CmdError::unknown(format!("no command {other}")));
            Vec::new()
        }
    }
}

fn undo_learned(ctx: &Ctx, pill: &mut Pill, window: &Window, cmd: Cmd) -> Vec<Out> {
    let args = &cmd.args;
    let (Some(heard), Some(meant)) = (
        args.get("heard").and_then(Value::as_str),
        args.get("meant").and_then(Value::as_str),
    ) else {
        cmd.reply
            .err(CmdError::bad_request("heard and meant: strings".into()));
        return Vec::new();
    };
    if let Err(e) = ctx.acting() {
        cmd.reply.err(e);
        return Vec::new();
    }
    if !pill.take_undo(heard, meant) {
        cmd.reply.err(CmdError::not_found(format!(
            "“{meant}” isn't offered for undo now"
        )));
        return Vec::new();
    }
    match words::forget(window.dir(), heard) {
        Ok(forgotten) => {
            window.publish_words();
            cmd.reply.ok(json!({"forgotten": forgotten}));
            pill.forgotten(meant)
        }
        Err(e) => {
            log::warn!("undo: {e}");
            cmd.reply.ok(json!({"forgotten": false}));
            pill.forget_failed()
        }
    }
}
