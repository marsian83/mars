use std::collections::VecDeque;
use std::future;
use std::time::Duration;

use serde_json::{Value, json};

use super::counting::{Removable, Row};
use super::taking::{Asked, Taken};
use crate::module::Ctx;
use crate::util::helper::{Call, Helper, Program, Reply};

pub(super) const REMOVING: &str = "storage.removing";
pub(super) const REMOVE_OP: &str = "storage.remove";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Waiting,
    Removing,
    CountedAgain,
    Stayed { of_others: u64, failed: u64 },
    Failed,
}

struct Job {
    row: Row,
    seen: Vec<Removable>,
    state: State,
}

pub(super) struct Ended {
    pub(super) row: Row,
    pub(super) taken: Option<Taken>,
}

pub(super) struct Removing {
    ctx: Ctx,
    jobs: VecDeque<Job>,
    running: Option<Call>,
}

impl State {
    fn is_over(self) -> bool {
        !matches!(self, State::Waiting | State::Removing)
    }
}

impl Job {
    fn on_the_wire(&self) -> Value {
        let id = self.row.id();
        match self.state {
            State::Waiting => json!({"id": id, "state": "waiting"}),
            State::Removing | State::CountedAgain => json!({"id": id, "state": "removing"}),
            State::Stayed { of_others, failed } => {
                json!({"id": id, "state": "stayed", "of_others": of_others, "failed": failed})
            }
            State::Failed => json!({"id": id, "state": "failed"}),
        }
    }
}

impl Removing {
    #[must_use]
    pub(super) fn new(ctx: Ctx) -> Removing {
        Removing {
            ctx,
            jobs: VecDeque::new(),
            running: None,
        }
    }

    #[must_use]
    pub(super) fn is_busy(&self) -> bool {
        self.jobs.iter().any(|job| !job.state.is_over())
    }

    pub(super) fn add(&mut self, row: Row, seen: Vec<Removable>) {
        if self
            .jobs
            .iter()
            .any(|job| job.row == row && !job.state.is_over())
        {
            return;
        }
        self.jobs.retain(|job| job.row != row);
        self.jobs.push_back(Job {
            row,
            seen,
            state: State::Waiting,
        });
        self.start_the_next();
        self.publish();
    }

    pub(super) fn numbers_are_new(&mut self) {
        self.drop_those(|state| state == State::CountedAgain);
    }

    pub(super) fn forget_what_stayed(&mut self) {
        self.drop_those(State::is_over);
    }

    pub(super) async fn next(&mut self) -> Ended {
        let reply = match self.running.as_mut() {
            Some(call) => call.next().await,
            None => future::pending().await,
        };
        let taken = match reply {
            Reply::Done(taken) => serde_json::from_value::<Taken>(taken).ok(),
            Reply::Failed(failure) => {
                log::warn!("storage: removing failed: {}", failure.msg);
                None
            }
            Reply::Note(_) | Reply::Gone => None,
        };
        self.running = None;
        self.ended(taken)
    }

    fn ended(&mut self, taken: Option<Taken>) -> Ended {
        let job = self.jobs.iter_mut();
        let mut job = job.filter(|job| job.state == State::Removing);
        let job = job
            .next()
            .expect("a helper runs only for a row being removed");
        job.state = match &taken {
            Some(taken) if taken.left.is_nothing() => State::CountedAgain,
            Some(taken) => State::Stayed {
                of_others: taken.left.of_others,
                failed: taken.left.failed,
            },
            None => State::Failed,
        };
        let row = job.row;
        self.start_the_next();
        self.publish();
        Ended { row, taken }
    }

    fn start_the_next(&mut self) {
        while self.running.is_none() {
            let mut waiting = self.jobs.iter_mut();
            let Some(job) = waiting.find(|job| job.state == State::Waiting) else {
                return;
            };
            let asked = Asked {
                row: job.row.id().to_string(),
                seen: job.seen.clone(),
            };
            let started = Helper::spawn(Program::Core, Duration::ZERO)
                .and_then(|helper| helper.call(REMOVE_OP, json!(asked)));
            match started {
                Ok(call) => {
                    job.state = State::Removing;
                    self.running = Some(call);
                }
                Err(error) => {
                    log::warn!("storage: removing didn't start: {error}");
                    job.state = State::Failed;
                }
            }
        }
    }

    fn drop_those(&mut self, is_dropped: impl Fn(State) -> bool) {
        let before = self.jobs.len();
        self.jobs.retain(|job| !is_dropped(job.state));
        if self.jobs.len() != before {
            self.publish();
        }
    }

    fn publish(&self) {
        let jobs = self.jobs.iter().map(Job::on_the_wire).collect();
        self.ctx.list(REMOVING, jobs);
    }
}
