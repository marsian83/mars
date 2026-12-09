use std::sync::Arc;

use serde_json::json;
use tokio::sync::watch;
use tokio::task::{self, JoinError, JoinSet};

use super::firmware::Firmware;
use super::root_half::{EnrollFailure, RootHalf};
use super::state::StateRead;
use super::tracked::{self, Tracked};
use crate::mailbox::{Cmd, CmdError, Reply};
use crate::module::Ctx;

pub(super) const TOPIC: &str = "secureboot";
pub(super) const ENROLL: &str = "secureboot.enroll";
pub(super) const READ: &str = "secureboot.read";
const BUSY: &str = "busy";
const FAILED: &str = "failed";
const INTERNAL: &str = "internal";
const ENROLLING_ALREADY: &str = "Secure Boot is being turned on already";
const NO_SECURE_BOOT: &str = "This computer has no Secure Boot.";

struct Enrolled {
    outcome: Result<(), EnrollFailure>,
    after: Result<StateRead, CmdError>,
}

pub(super) struct Runner {
    ctx: Ctx,
    root: Arc<RootHalf>,
    followed: watch::Receiver<bool>,
    tracked: Tracked,
    reads: JoinSet<Result<StateRead, CmdError>>,
    enrolling: JoinSet<Enrolled>,
    enroll_reply: Option<Reply>,
}

impl Runner {
    pub(super) async fn start(ctx: Ctx) -> anyhow::Result<Runner> {
        let followed = ctx
            .hub
            .subscribed(TOPIC)
            .expect("the module declares its topic before it runs");
        let root = Arc::new(RootHalf::of_system());
        let read_from = Arc::clone(&root);
        let firmware = task::spawn_blocking(move || read_from.firmware()).await?;
        if let Err(error) = &firmware {
            log::warn!("secureboot: {}", error.msg);
        }
        let runner = Runner {
            ctx,
            root,
            followed,
            tracked: Tracked::of(firmware),
            reads: JoinSet::new(),
            enrolling: JoinSet::new(),
            enroll_reply: None,
        };
        runner.publish();
        Ok(runner)
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let followed = *self.followed.borrow_and_update();
        self.follow(followed);
        loop {
            tokio::select! {
                changed = self.followed.changed() => {
                    changed?;
                    let followed = *self.followed.borrow_and_update();
                    self.follow(followed);
                }
                Some(read) = self.reads.join_next() => self.state_read(read),
                Some(done) = self.enrolling.join_next() => self.enrolled(done),
                cmd = self.ctx.cmd() => self.answer(cmd),
            }
        }
    }

    fn answer(&mut self, cmd: Cmd) {
        match cmd.verb.as_str() {
            ENROLL => self.start_enroll(cmd.reply),
            READ => {
                self.read();
                cmd.reply.ok(json!({}));
            }
            verb => cmd
                .reply
                .err(CmdError::unknown(format!("no command {verb}"))),
        }
    }

    fn follow(&mut self, followed: bool) {
        if followed {
            self.read();
        } else {
            self.tracked.unfollowed();
            self.publish();
        }
    }

    fn read(&mut self) {
        if self.tracked.read_now() {
            self.spawn_read();
        }
    }

    fn spawn_read(&mut self) {
        let root = Arc::clone(&self.root);
        self.reads.spawn_blocking(move || root.state());
    }

    fn state_read(&mut self, read: Result<Result<StateRead, CmdError>, JoinError>) {
        let read = read.unwrap_or_else(|error| Err(internal(&error)));
        if let Err(error) = &read {
            log::warn!("secureboot: {}", error.msg);
        }
        if self.tracked.read_done(read) {
            self.spawn_read();
        }
        self.publish();
    }

    fn start_enroll(&mut self, reply: Reply) {
        if self.tracked.lacks_secure_boot() {
            return reply.err(no_secure_boot());
        }
        if let Err(error) = self.ctx.acting() {
            return reply.err(error);
        }
        if self.tracked.is_enrolling() {
            return reply.err(CmdError::new(BUSY, ENROLLING_ALREADY.into()));
        }
        self.tracked.enroll_started();
        self.reads = JoinSet::new();
        let root = Arc::clone(&self.root);
        let known = self.tracked.firmware();
        self.enrolling
            .spawn_blocking(move || enrolled_on(&root, known));
        self.enroll_reply = Some(reply);
        self.publish();
    }

    fn enrolled(&mut self, done: Result<Enrolled, JoinError>) {
        let outcome = match done {
            Ok(enrolled) => {
                self.tracked.enroll_done(&enrolled.outcome, enrolled.after);
                enrolled.outcome.map_err(|failure| failure.error)
            }
            Err(error) => {
                log::warn!("secureboot: turning on stopped: {error}");
                if self.tracked.enroll_stopped() {
                    self.spawn_read();
                }
                Err(CmdError::new(FAILED, tracked::ENROLL_STOPPED.into()))
            }
        };
        self.publish();
        if let Some(reply) = self.enroll_reply.take() {
            reply.send(outcome.map(|()| json!({})));
        }
    }

    fn publish(&self) {
        self.ctx.state(TOPIC, self.tracked.published());
    }
}

fn enrolled_on(root: &RootHalf, known: Option<Firmware>) -> Enrolled {
    let firmware = known.map_or_else(|| root.firmware(), Ok);
    let outcome = match firmware {
        Ok(firmware) if firmware.has_secure_boot() => root.enroll(),
        Ok(_) => Err(no_secure_boot().into()),
        Err(error) => Err(error.into()),
    };
    Enrolled {
        outcome,
        after: root.state(),
    }
}

fn no_secure_boot() -> CmdError {
    CmdError::unavailable(NO_SECURE_BOOT.into())
}

fn internal(error: &JoinError) -> CmdError {
    CmdError::new(INTERNAL, error.to_string())
}
