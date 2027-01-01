use std::borrow::Cow;
use std::collections::VecDeque;
use std::future::{self, Future};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use mars_core_proto::{FromCore, Role};
use serde_json::Value;
use tokio::sync::Notify;

use crate::hub::{ClientId, Outbox, line};
use crate::module::Module;

pub const CAPACITY: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    LatestWins,
    InOrder,
}

#[derive(Clone, Copy, Debug)]
pub struct Caller {
    pub client: ClientId,
    pub role: Option<Role>,
}

impl Caller {
    pub const CORE: Caller = Caller {
        client: 0,
        role: None,
    };

    #[must_use]
    pub const fn is_core(self) -> bool {
        self.role.is_none()
    }
}

pub struct Cmd {
    pub verb: String,
    pub args: Value,
    pub from: Caller,
    pub reply: Reply,
}

impl Cmd {
    #[must_use]
    pub fn short(&self) -> &str {
        self.verb
            .split_once('.')
            .map_or(self.verb.as_str(), |(_, short)| short)
    }
}

#[derive(Debug, Clone)]
pub struct CmdError {
    pub code: &'static str,
    pub msg: String,
    pub detail: Option<Value>,
}

pub const CANCELED: &str = "canceled";
pub const UNREACHABLE: &str = "unreachable";

impl CmdError {
    #[must_use]
    pub fn new(code: &'static str, msg: String) -> CmdError {
        CmdError {
            code,
            msg,
            detail: None,
        }
    }
    #[must_use]
    pub fn bad_request(msg: String) -> CmdError {
        CmdError::new("bad_request", msg)
    }
    #[must_use]
    pub fn unknown(msg: String) -> CmdError {
        CmdError::new("unknown", msg)
    }
    #[must_use]
    pub fn denied(msg: String) -> CmdError {
        CmdError::new("denied", msg)
    }
    #[must_use]
    pub fn unavailable(msg: String) -> CmdError {
        CmdError::new("unavailable", msg)
    }
    #[must_use]
    pub fn unreachable(msg: String) -> CmdError {
        CmdError::new(UNREACHABLE, msg)
    }
    #[must_use]
    pub fn not_found(msg: String) -> CmdError {
        CmdError::new("not_found", msg)
    }
    #[must_use]
    pub fn canceled(msg: String) -> CmdError {
        CmdError::new(CANCELED, msg)
    }
    #[must_use]
    pub fn with_detail(mut self, detail: Value) -> CmdError {
        self.detail = Some(detail);
        self
    }
}

enum Dest {
    Client(Arc<Outbox>, String),
    Local(tokio::sync::oneshot::Sender<Result<Value, CmdError>>),
}

impl Dest {
    fn send(self, answer: Result<Value, CmdError>) {
        match self {
            Dest::Client(out, id) => match answer {
                Ok(data) => out.push(line(&FromCore::Ok {
                    id: id.as_str().into(),
                    data: Cow::Owned(data),
                })),
                Err(error) => send_err(&out, &id, error),
            },
            Dest::Local(asker) => {
                if asker.send(answer).is_err() {
                    log::debug!("an answer nobody waited for any more");
                }
            }
        }
    }
}

struct Unanswered {
    to: Option<Dest>,
    timer: Option<tokio::task::AbortHandle>,
}

struct Slot(Mutex<Unanswered>);

impl Slot {
    fn new(to: Dest) -> Arc<Slot> {
        Arc::new(Slot(Mutex::new(Unanswered {
            to: Some(to),
            timer: None,
        })))
    }

    fn take(&self) -> Option<Dest> {
        let mut unanswered = lock(&self.0);
        if let Some(timer) = unanswered.timer.take() {
            timer.abort();
        }
        unanswered.to.take()
    }
}

pub struct Reply {
    slot: Option<Arc<Slot>>,
}

impl Reply {
    #[must_use]
    pub fn none() -> Reply {
        Reply { slot: None }
    }

    pub fn to(out: &Arc<Outbox>, id: Option<String>) -> Reply {
        Reply {
            slot: id.map(|id| Slot::new(Dest::Client(Arc::clone(out), id))),
        }
    }

    #[must_use]
    pub fn local() -> (
        Reply,
        tokio::sync::oneshot::Receiver<Result<Value, CmdError>>,
    ) {
        let (tx, rx) = tokio::sync::oneshot::channel();
        (
            Reply {
                slot: Some(Slot::new(Dest::Local(tx))),
            },
            rx,
        )
    }

    #[must_use]
    pub fn wanted(&self) -> bool {
        self.slot.is_some()
    }

    pub fn caller_gone(&self) -> impl Future<Output = ()> + Send + use<> {
        let caller = self.slot.as_ref().and_then(|slot| match &lock(&slot.0).to {
            Some(Dest::Client(out, _)) => Some(Arc::clone(out)),
            Some(Dest::Local(_)) | None => None,
        });
        async move {
            match caller {
                Some(out) => out.closed().await,
                None => future::pending().await,
            }
        }
    }

    fn arm(&self, after: Duration) {
        let Some(slot) = &self.slot else { return };
        let mut unanswered = lock(&slot.0);
        if unanswered.timer.is_some() {
            return;
        }
        let weak = Arc::downgrade(slot);
        let task = crate::stall::spawn("core", async move {
            tokio::time::sleep(after).await;
            let Some(slot) = weak.upgrade() else { return };
            let to = lock(&slot.0).to.take();
            if let Some(dest) = to {
                dest.send(Err(CmdError::new(
                    "timeout",
                    format!("no answer within {} s", after.as_secs_f64()),
                )));
            }
        });
        unanswered.timer = Some(task.abort_handle());
    }

    pub fn ok(self, data: Value) {
        self.send(Ok(data));
    }

    pub fn err(self, error: CmdError) {
        self.send(Err(error));
    }

    pub fn send(mut self, answer: Result<Value, CmdError>) {
        if let Some(dest) = self.slot.take().and_then(|slot| slot.take()) {
            dest.send(answer);
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(dest) = self.slot.take().and_then(|slot| slot.take()) {
            dest.send(Err(CmdError::new(
                "internal",
                "the module ended without answering".into(),
            )));
        }
    }
}

fn send_err(out: &Outbox, id: &str, error: CmdError) {
    out.push(line(&FromCore::Err {
        id: Some(id.into()),
        code: error.code.into(),
        msg: error.msg.into(),
        detail: error.detail.map(Cow::Owned),
    }));
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    crate::util::held_or_restart(mutex, "a mailbox")
}

struct Queued {
    latest_key: Option<String>,
    cmd: Cmd,
}

struct Queue {
    open: bool,
    waiting: VecDeque<Queued>,
}

pub enum Refused {
    Closed(Cmd),
    Full(Cmd),
}

pub struct Mailbox {
    queue: Mutex<Queue>,
    wake: Notify,
    module: Arc<dyn Module>,
}

impl Mailbox {
    pub fn new(module: Arc<dyn Module>) -> Arc<Mailbox> {
        Arc::new(Mailbox {
            queue: Mutex::new(Queue {
                open: true,
                waiting: VecDeque::new(),
            }),
            wake: Notify::new(),
            module,
        })
    }

    pub fn push(&self, cmd: Cmd, delivery: Delivery) -> Result<(), Refused> {
        if let Some(after) = self.module.timeout(&cmd.verb) {
            cmd.reply.arm(after);
        }
        let latest_key = (delivery == Delivery::LatestWins && !cmd.reply.wanted())
            .then(|| self.module.latest_key(&cmd.verb, &cmd.args))
            .flatten();
        let mut queue = lock(&self.queue);
        if !queue.open {
            return Err(Refused::Closed(cmd));
        }
        if let Some(key) = &latest_key
            && let Some(earlier) = queue
                .waiting
                .iter_mut()
                .find(|queued| queued.latest_key.as_ref() == Some(key))
        {
            earlier.cmd = cmd;
            return Ok(());
        }
        if queue.waiting.len() >= CAPACITY {
            return Err(Refused::Full(cmd));
        }
        queue.waiting.push_back(Queued { latest_key, cmd });
        drop(queue);
        self.wake.notify_one();
        Ok(())
    }

    pub fn push_internal(&self, cmd: Cmd) {
        lock(&self.queue).waiting.push_back(Queued {
            latest_key: None,
            cmd,
        });
        self.wake.notify_one();
    }

    pub async fn recv(&self) -> Cmd {
        loop {
            if let Some(queued) = lock(&self.queue).waiting.pop_front() {
                return queued.cmd;
            }
            self.wake.notified().await;
        }
    }

    pub fn open(&self) {
        lock(&self.queue).open = true;
    }

    pub fn close(&self) -> Vec<Cmd> {
        let mut queue = lock(&self.queue);
        queue.open = false;
        taken(&mut queue)
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn drain(&self) -> Vec<Cmd> {
        taken(&mut lock(&self.queue))
    }
}

fn taken(queue: &mut Queue) -> Vec<Cmd> {
    queue.waiting.drain(..).map(|queued| queued.cmd).collect()
}
