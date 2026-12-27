use std::collections::VecDeque;
use std::future;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::task::JoinHandle;

use super::app_downloads::{self, Outcome, Why};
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
    Failed(Why),
}

struct Job {
    row: Row,
    seen: Vec<Removable>,
    state: State,
}

pub(super) struct Ended {
    pub(super) row: Row,
    pub(super) taken: Option<Taken>,
    pub(super) is_as_it_was: bool,
}

struct AtWork {
    row: Row,
    call: Call,
}

pub(super) struct Removing {
    ctx: Ctx,
    jobs: VecDeque<Job>,
    running: Option<AtWork>,
    asking_root: Option<JoinHandle<Outcome>>,
}

impl State {
    fn after(taken: &Taken) -> State {
        if taken.left.is_nothing() {
            return State::CountedAgain;
        }
        State::Stayed {
            of_others: taken.left.of_others,
            failed: taken.left.failed,
        }
    }

    fn is_over(self) -> bool {
        !matches!(self, State::Waiting | State::Removing)
    }
}

impl Drop for Removing {
    fn drop(&mut self) {
        if let Some(asking) = &self.asking_root {
            asking.abort();
        }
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
            State::Failed(why) => {
                json!({"id": id, "state": "failed", "why": why.as_str()})
            }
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
            asking_root: None,
        }
    }

    #[must_use]
    pub(super) fn is_busy(&self) -> bool {
        let ours = self
            .jobs
            .iter()
            .filter(|job| job.row.is_removed_by_storage());
        ours.into_iter().any(|job| !job.state.is_over())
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
        let state = if row.is_removed_by_root() {
            self.asking_root = Some(tokio::spawn(app_downloads::cleared()));
            State::Removing
        } else {
            State::Waiting
        };
        self.jobs.push_back(Job { row, seen, state });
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
        tokio::select! {
            ended = next_of_ours(self.running.as_mut()) => {
                self.running = None;
                let state = ended.taken.as_ref().map_or(State::Failed(Why::Unknown), State::after);
                self.ended(ended, Some(state))
            }
            outcome = next_of_root(self.asking_root.as_mut()) => {
                self.asking_root = None;
                let state = match outcome {
                    Outcome::Cleared { .. } => Some(State::CountedAgain),
                    Outcome::NotAllowed => None,
                    Outcome::Refused(why) => Some(State::Failed(why)),
                };
                let freed_some = matches!(outcome, Outcome::Cleared { freed } if freed > 0);
                let taken = freed_some.then(Taken::everything);
                let ended = Ended {
                    row: Row::AppDownloads,
                    taken,
                    is_as_it_was: outcome == Outcome::NotAllowed,
                };
                self.ended(ended, state)
            }
        }
    }

    fn ended(&mut self, ended: Ended, state: Option<State>) -> Ended {
        match state {
            Some(state) => {
                for job in self.jobs.iter_mut().filter(|job| job.row == ended.row) {
                    job.state = state;
                }
            }
            None => self.jobs.retain(|job| job.row != ended.row),
        }
        self.start_the_next();
        self.publish();
        ended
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
                    self.running = Some(AtWork { row: job.row, call });
                }
                Err(error) => {
                    log::warn!("storage: removing didn't start: {error}");
                    job.state = State::Failed(Why::Unknown);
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

async fn next_of_ours(running: Option<&mut AtWork>) -> Ended {
    let Some(AtWork { row, call }) = running else {
        return future::pending().await;
    };
    let taken = match call.next().await {
        Reply::Done(taken) => serde_json::from_value::<Taken>(taken).ok(),
        Reply::Failed(failure) => {
            log::warn!("storage: removing failed: {}", failure.msg);
            None
        }
        Reply::Note(_) | Reply::Gone => None,
    };
    Ended {
        row: *row,
        taken,
        is_as_it_was: false,
    }
}

async fn next_of_root(asking: Option<&mut JoinHandle<Outcome>>) -> Outcome {
    let Some(asking) = asking else {
        return future::pending().await;
    };
    asking.await.unwrap_or(Outcome::Refused(Why::Unknown))
}
