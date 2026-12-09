use std::future;
use std::io;

use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::task;

use super::places::Places;
use super::published;
use super::sources::Sources;
use super::undo;
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::util::send_if_listening;

pub(super) const TOPIC: &str = "history";
pub(super) const UNDO_TO: &str = "history.undo_to";
const CANCEL: &str = "history.cancel";
const BUSY: &str = "busy";
const UNDO_UNDER_WAY: &str = "An undo is already being set up";

#[derive(Clone, Copy, Debug)]
enum Finished {
    UndoTo,
    Cancel,
}

pub(super) struct Runner {
    ctx: Ctx,
    places: Places,
    followed: watch::Receiver<bool>,
    sources: Option<Sources>,
    finished_sender: mpsc::UnboundedSender<Finished>,
    finished: mpsc::UnboundedReceiver<Finished>,
    undo_under_way: bool,
}

impl Runner {
    #[must_use]
    pub(super) fn start(ctx: Ctx) -> Runner {
        let followed = ctx
            .hub
            .subscribed(TOPIC)
            .expect("the module declares its topic before it runs");
        ctx.state(TOPIC, published::unread());
        let (finished_sender, finished) = mpsc::unbounded_channel();
        Runner {
            ctx,
            places: Places::of_system(),
            followed,
            sources: None,
            finished_sender,
            finished,
            undo_under_way: false,
        }
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let followed = *self.followed.borrow_and_update();
        self.follow(followed).await;
        loop {
            tokio::select! {
                changed = self.followed.changed() => {
                    changed?;
                    let followed = *self.followed.borrow_and_update();
                    self.follow(followed).await;
                }
                changed = next_change(self.sources.as_mut()) => match changed {
                    Ok(()) => self.publish().await,
                    Err(error) => {
                        log::warn!("history: live updates stopped: {error}");
                        self.sources = None;
                    }
                },
                Some(verb) = self.finished.recv() => self.verb_finished(verb).await,
                cmd = self.ctx.cmd() => self.answer(cmd),
            }
        }
    }

    async fn follow(&mut self, followed: bool) {
        if !followed {
            self.sources = None;
            return;
        }
        if self.sources.is_some() {
            return;
        }
        match Sources::watching(&self.places) {
            Ok(sources) => self.sources = Some(sources),
            Err(error) => log::warn!("history: shown without live updates: {error}"),
        }
        self.publish().await;
    }

    async fn publish(&self) {
        let places = self.places.clone();
        match task::spawn_blocking(move || published::read_now(&places)).await {
            Ok(value) => self.ctx.state(TOPIC, value),
            Err(error) => log::warn!("history: reading stopped: {error}"),
        }
    }

    async fn verb_finished(&mut self, verb: Finished) {
        match verb {
            Finished::UndoTo => self.undo_under_way = false,
            Finished::Cancel => {}
        }
        if *self.followed.borrow() {
            self.publish().await;
        }
    }

    fn answer(&mut self, cmd: Cmd) {
        match cmd.verb.as_str() {
            UNDO_TO => self.undo_to(cmd),
            CANCEL => self.cancel(cmd),
            verb => cmd
                .reply
                .err(CmdError::unknown(format!("no command {verb}"))),
        }
    }

    fn undo_to(&mut self, cmd: Cmd) {
        if let Err(error) = self.ctx.acting() {
            return cmd.reply.err(error);
        }
        if self.undo_under_way {
            return cmd
                .reply
                .err(CmdError::new(BUSY, UNDO_UNDER_WAY.to_string()));
        }
        let n = match undo::point_number(&cmd.args) {
            Ok(n) => n,
            Err(error) => return cmd.reply.err(error),
        };
        self.undo_under_way = true;
        let finished = self.finished_sender.clone();
        self.ctx.spawn(async move {
            cmd.reply.send(undo::undo_to(n).await);
            send_if_listening(&finished, Finished::UndoTo);
        });
    }

    fn cancel(&self, cmd: Cmd) {
        if let Err(error) = self.ctx.acting() {
            return cmd.reply.err(error);
        }
        let finished = self.finished_sender.clone();
        self.ctx.spawn(async move {
            cmd.reply.send(undo::cancel().await);
            send_if_listening(&finished, Finished::Cancel);
        });
    }
}

async fn next_change(sources: Option<&mut Sources>) -> io::Result<()> {
    match sources {
        Some(sources) => Box::pin(sources.changed()).await,
        None => future::pending().await,
    }
}
