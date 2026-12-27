use std::collections::HashMap;
use std::hash::Hash;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use mars_core_proto::child::{Down, Up};
use mars_fetch::stop_with_core;
use rustix::process::{Pid, PidfdFlags, Signal};
use serde_json::Value;
use thiserror::Error;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use super::lines::read_line;
use super::placed_in_background::{placed_among_apps, placed_in_background};

pub const SUBCOMMAND: &str = "helper";
pub const TEST_CHILD: &str = "MARS_CORE_TEST_HELPER";
const TEST_CHILD_TEST: &str = "helper_child";
const THIS_PROGRAM: &str = "/proc/self/exe";
const SCOPE_PREFIX: &str = "mars-core-helper";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Core,
    TestBinary,
}

impl Program {
    fn command(self) -> Command {
        let mut command = Command::new(THIS_PROGRAM);
        match self {
            Program::Core => command.arg0("mars-core").arg(SUBCOMMAND),
            Program::TestBinary => command
                .args([TEST_CHILD_TEST, "--exact", "--nocapture", "-q"])
                .env(TEST_CHILD, "1"),
        };
        command
    }

    fn placement(self) -> Placement {
        match self {
            Program::Core => Placement::InBackground,
            Program::TestBinary => Placement::WithItsParent,
        }
    }

    fn placement_when_waited_for(self) -> Placement {
        match self {
            Program::Core => Placement::AmongApps,
            Program::TestBinary => Placement::WithItsParent,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placement {
    InBackground,
    AmongApps,
    WithItsParent,
}

impl Placement {
    async fn takes(self, pid: u32) {
        match self {
            Placement::InBackground => placed_in_background(SCOPE_PREFIX, pid).await,
            Placement::AmongApps => placed_among_apps(SCOPE_PREFIX, pid).await,
            Placement::WithItsParent => {}
        }
    }
}

#[derive(Debug)]
pub enum Reply {
    Note(Value),
    Done(Value),
    Failed(Failure),
    Gone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub code: String,
    pub msg: String,
}

#[derive(Debug, Error)]
pub enum HelperError {
    #[error("starting a helper: {0}")]
    Spawn(#[from] io::Error),
    #[error("the helper stopped")]
    Gone,
    #[error("the helper didn't answer in time")]
    TimedOut,
    #[error("{}", .0.msg)]
    Failed(Failure),
}

enum Op {
    Call {
        id: u64,
        line: Vec<u8>,
        replies: UnboundedSender<Reply>,
    },
    Tell(Vec<u8>),
    CloseInput,
}

#[derive(Clone, Copy)]
enum Lifetime {
    EndsWithCoreOrIdle(Duration),
    EndsWhenInputCloses,
}

#[derive(Clone)]
pub struct Helper {
    ops: UnboundedSender<Op>,
    pidfd: Arc<OwnedFd>,
    pid: u32,
    ids: Arc<AtomicU64>,
}

pub struct Call {
    id: u64,
    replies: UnboundedReceiver<Reply>,
    helper: Helper,
}

impl Helper {
    pub fn spawn(program: Program, idle: Duration) -> Result<Helper, HelperError> {
        Helper::start(
            program.command(),
            program.placement(),
            Lifetime::EndsWithCoreOrIdle(idle),
            None,
        )
    }

    pub fn spawn_waited_for(program: Program, idle: Duration) -> Result<Helper, HelperError> {
        Helper::start(
            program.command(),
            program.placement_when_waited_for(),
            Lifetime::EndsWithCoreOrIdle(idle),
            None,
        )
    }

    pub fn spawn_program(path: &Path, args: &[&str]) -> Result<Helper, HelperError> {
        let mut command = Command::new(path);
        command.args(args);
        Helper::start(
            command,
            Placement::InBackground,
            Lifetime::EndsWhenInputCloses,
            None,
        )
    }

    fn start(
        mut command: Command,
        placement: Placement,
        lifetime: Lifetime,
        home: Option<Box<dyn Home>>,
    ) -> Result<Helper, HelperError> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let idle = match lifetime {
            Lifetime::EndsWithCoreOrIdle(idle) => {
                stop_with_core(&mut command);
                Some(idle)
            }
            Lifetime::EndsWhenInputCloses => None,
        };
        let mut child = tokio::process::Command::from(command)
            .kill_on_drop(idle.is_some())
            .spawn()?;
        let pid = child.id().ok_or(HelperError::Gone)?;
        let pidfd = opened_pidfd(pid)?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(HelperError::Gone);
        };
        let (ops, received) = mpsc::unbounded_channel();
        let running = Running {
            child,
            stdin: Some(stdin),
            lines: BufReader::new(stdout),
            ops: received,
            ops_open: true,
            open: HashMap::new(),
            idle,
            home,
        };
        tokio::spawn(running.run(pid, placement));
        Ok(Helper {
            ops,
            pidfd: Arc::new(pidfd),
            pid,
            ids: Arc::new(AtomicU64::new(1)),
        })
    }

    pub fn call(&self, op: &str, args: Value) -> Result<Call, HelperError> {
        let id = self.ids.fetch_add(1, Ordering::Relaxed);
        let (replies, received) = mpsc::unbounded_channel();
        let line = Down::Call {
            id,
            op: op.to_string(),
            args,
        }
        .encode();
        self.ops
            .send(Op::Call { id, line, replies })
            .map_err(|_| HelperError::Gone)?;
        Ok(Call {
            id,
            replies: received,
            helper: self.clone(),
        })
    }

    pub fn close_input(&self) {
        self.ops.send(Op::CloseInput).ok();
    }

    pub fn kill(&self) {
        if let Err(error) = rustix::process::pidfd_send_signal(&*self.pidfd, Signal::KILL)
            && error != rustix::io::Errno::SRCH
        {
            log::warn!("stopping helper {}: {error}", self.pid);
        }
    }

    #[must_use]
    pub fn pid(&self) -> u32 {
        self.pid
    }

    #[must_use]
    pub fn pidfd(&self) -> Arc<OwnedFd> {
        Arc::clone(&self.pidfd)
    }

    fn is_gone(&self) -> bool {
        self.ops.is_closed()
    }
}

impl Call {
    pub async fn next(&mut self) -> Reply {
        self.replies.recv().await.unwrap_or(Reply::Gone)
    }

    pub async fn answer(mut self) -> Result<Value, HelperError> {
        loop {
            match self.next().await {
                Reply::Note(_) => {}
                Reply::Done(answer) => return Ok(answer),
                Reply::Failed(failure) => return Err(HelperError::Failed(failure)),
                Reply::Gone => return Err(HelperError::Gone),
            }
        }
    }

    pub async fn answer_within(mut self, quiet: Duration) -> Result<Value, HelperError> {
        loop {
            match self.next_within(quiet).await? {
                Reply::Note(_) => {}
                Reply::Done(answer) => return Ok(answer),
                Reply::Failed(failure) => return Err(HelperError::Failed(failure)),
                Reply::Gone => return Err(HelperError::Gone),
            }
        }
    }

    pub async fn next_within(&mut self, quiet: Duration) -> Result<Reply, HelperError> {
        if let Ok(reply) = tokio::time::timeout(quiet, self.next()).await {
            return Ok(reply);
        }
        self.helper.kill();
        Err(HelperError::TimedOut)
    }

    #[cfg(test)]
    pub(crate) fn tell(&self, body: Value) {
        self.teller().tell(body);
    }

    #[must_use]
    pub fn teller(&self) -> Teller {
        Teller {
            id: self.id,
            helper: self.helper.clone(),
        }
    }

    #[must_use]
    pub fn helper(&self) -> &Helper {
        &self.helper
    }
}

#[derive(Clone)]
pub struct Teller {
    id: u64,
    helper: Helper,
}

impl Teller {
    pub fn tell(&self, body: Value) {
        let line = Down::Tell { id: self.id, body }.encode();
        self.helper.ops.send(Op::Tell(line)).ok();
    }

    #[must_use]
    pub fn helper(&self) -> &Helper {
        &self.helper
    }
}

trait Home: Send {
    fn leave(&self, pid: u32, close: &mut dyn FnMut());
}

type Members<K> = Mutex<HashMap<K, Helper>>;

struct PoolHome<K> {
    members: Weak<Members<K>>,
    key: K,
}

impl<K: Eq + Hash + Send + Sync> Home for PoolHome<K> {
    fn leave(&self, pid: u32, close: &mut dyn FnMut()) {
        let Some(members) = self.members.upgrade() else {
            close();
            return;
        };
        let mut members = lock(&members);
        if members
            .get(&self.key)
            .is_some_and(|helper| helper.pid == pid)
        {
            members.remove(&self.key);
        }
        close();
    }
}

pub struct HelperPool<K> {
    members: Arc<Members<K>>,
    program: Program,
    idle: Duration,
}

impl<K> Clone for HelperPool<K> {
    fn clone(&self) -> HelperPool<K> {
        HelperPool {
            members: Arc::clone(&self.members),
            program: self.program,
            idle: self.idle,
        }
    }
}

impl<K: Eq + Hash + Clone + Send + Sync + 'static> HelperPool<K> {
    #[must_use]
    pub fn new(program: Program, idle: Duration) -> HelperPool<K> {
        HelperPool {
            members: Arc::new(Mutex::new(HashMap::new())),
            program,
            idle,
        }
    }

    pub fn call(&self, key: &K, op: &str, args: Value) -> Result<Call, HelperError> {
        let mut members = lock(&self.members);
        let helper = if let Some(helper) = members.get(key).filter(|helper| !helper.is_gone()) {
            helper.clone()
        } else {
            let home = PoolHome {
                members: Arc::downgrade(&self.members),
                key: key.clone(),
            };
            let helper = Helper::start(
                self.program.command(),
                self.program.placement(),
                Lifetime::EndsWithCoreOrIdle(self.idle),
                Some(Box::new(home)),
            )?;
            members.insert(key.clone(), helper.clone());
            helper
        };
        drop(members);
        helper.call(op, args)
    }

    #[cfg(test)]
    pub(crate) fn kill(&self, key: &K) {
        if let Some(helper) = lock(&self.members).get(key) {
            helper.kill();
        }
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn len(&self) -> usize {
        lock(&self.members).len()
    }
}

fn lock<K>(members: &Members<K>) -> std::sync::MutexGuard<'_, HashMap<K, Helper>> {
    members.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Running {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: BufReader<ChildStdout>,
    ops: UnboundedReceiver<Op>,
    ops_open: bool,
    open: HashMap<u64, UnboundedSender<Reply>>,
    idle: Option<Duration>,
    home: Option<Box<dyn Home>>,
}

impl Running {
    async fn run(mut self, pid: u32, placement: Placement) {
        let mut placing = std::pin::pin!(placement.takes(pid));
        let mut placed = false;
        let mut asked = false;
        let mut line = Vec::new();
        loop {
            let resting = asked && self.open.is_empty();
            let rest = rested(self.idle);
            tokio::select! {
                () = &mut placing, if !placed => placed = true,
                op = self.ops.recv(), if self.ops_open => match op {
                    Some(op) => {
                        asked = true;
                        if self.sent(op).await.is_err() {
                            break;
                        }
                    }
                    None => self.ops_open = false,
                },
                read = read_line(&mut self.lines, &mut line) => match read {
                    Ok(true) => {
                        self.route(&line);
                        line.clear();
                    }
                    Ok(false) | Err(_) => break,
                },
                () = rest, if resting && self.ops_open => {
                    if self.retired(pid).await.is_err() {
                        break;
                    }
                },
            }
            if !self.ops_open && self.open.is_empty() {
                break;
            }
        }
        self.end(pid).await;
    }

    async fn retired(&mut self, pid: u32) -> io::Result<()> {
        let mut raced = Vec::new();
        let ops = &mut self.ops;
        let mut close = || {
            ops.close();
            while let Ok(op) = ops.try_recv() {
                raced.push(op);
            }
        };
        match &self.home {
            Some(home) => home.leave(pid, &mut close),
            None => close(),
        }
        self.ops_open = false;
        for op in raced {
            self.sent(op).await?;
        }
        Ok(())
    }

    async fn sent(&mut self, op: Op) -> io::Result<()> {
        let line = match op {
            Op::Call { id, line, replies } => {
                self.open.insert(id, replies);
                line
            }
            Op::Tell(line) => line,
            Op::CloseInput => {
                self.stdin = None;
                return Ok(());
            }
        };
        let Some(stdin) = self.stdin.as_mut() else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        stdin.write_all(&line).await
    }

    fn route(&mut self, line: &[u8]) {
        let Some(up) = Up::decode(line) else {
            log::debug!("a helper wrote a line that isn't a reply");
            return;
        };
        let (id, reply) = match up {
            Up::Note { id, body } => (id, Reply::Note(body)),
            Up::Done { id, body } => (id, Reply::Done(body)),
            Up::Failed { id, code, msg } => (id, Reply::Failed(Failure { code, msg })),
        };
        let ends = !matches!(reply, Reply::Note(_));
        let replies = if ends {
            self.open.remove(&id)
        } else {
            self.open.get(&id).cloned()
        };
        if let Some(replies) = replies {
            replies.send(reply).ok();
        }
    }

    async fn end(mut self, pid: u32) {
        self.ops.close();
        if let Some(home) = &self.home {
            home.leave(pid, &mut || {});
        }
        for (_, replies) in self.open.drain() {
            replies.send(Reply::Gone).ok();
        }
        drop(self.stdin.take());
        if let Err(error) = self.child.wait().await {
            log::warn!("reaping helper {pid}: {error}");
        }
    }
}

async fn rested(idle: Option<Duration>) {
    match idle {
        Some(idle) => tokio::time::sleep(idle).await,
        None => std::future::pending().await,
    }
}

fn opened_pidfd(pid: u32) -> io::Result<OwnedFd> {
    let pid = Pid::from_raw(pid.cast_signed()).ok_or(io::ErrorKind::InvalidInput)?;
    Ok(rustix::process::pidfd_open(pid, PidfdFlags::empty())?)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;
    use std::time::Instant;

    use serde_json::json;

    use super::*;
    use crate::util::helper_child::Request;
    use mars_core_testkit::DeadMount;

    const SHORT_IDLE: Duration = Duration::from_millis(200);

    pub(crate) fn answer(request: Request) {
        match request.op.as_str() {
            "test.echo" => echo(request),
            "test.hang" => hang(request),
            "test.crash" => std::process::abort(),
            _ => {
                let msg = format!("no helper op {}", request.op);
                request.fail("bad_request", &msg);
            }
        }
    }

    fn echo(mut request: Request) {
        request.note(json!({"step": 1}));
        let told = request
            .take_told()
            .and_then(|told| told.recv_timeout(Duration::from_secs(5)).ok());
        let args = request.args.clone();
        request.done(json!({"args": args, "told": told}));
    }

    fn hang(request: Request) {
        let path = request.args["path"].as_str().unwrap_or("/").to_string();
        let found = std::fs::read_dir(path).map(Iterator::count);
        request.done(json!({"count": found.ok()}));
    }

    fn is_running(pid: u32) -> bool {
        Path::new(&format!("/proc/{pid}")).exists()
    }

    async fn gone_within(pid: u32, limit: Duration) -> bool {
        let until = Instant::now() + limit;
        while Instant::now() < until {
            if !is_running(pid) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        false
    }

    #[tokio::test]
    async fn a_call_gets_notes_hears_tells_and_ends_with_its_answer() {
        let helper = Helper::spawn(Program::TestBinary, Duration::ZERO).unwrap();
        let pid = helper.pid();
        let mut call = helper.call("test.echo", json!({"a": 1})).unwrap();
        drop(helper);
        let Reply::Note(note) = call.next().await else {
            panic!("a note first");
        };
        assert_eq!(note, json!({"step": 1}));
        call.tell(json!("go"));
        let answer = call.answer().await.unwrap();
        assert_eq!(answer, json!({"args": {"a": 1}, "told": "go"}));
        assert!(gone_within(pid, Duration::from_secs(2)).await);
    }

    #[tokio::test]
    async fn a_crash_fails_only_its_calls_and_the_next_call_starts_a_new_helper() {
        let pool = HelperPool::new(Program::TestBinary, Duration::from_secs(30));
        let crashed = pool.call(&1, "test.crash", Value::Null).unwrap();
        let first = crashed.helper().pid();
        assert!(matches!(crashed.answer().await, Err(HelperError::Gone)));
        let unknown = pool.call(&1, "test.nothing", Value::Null).unwrap();
        assert_ne!(unknown.helper().pid(), first);
        let Err(HelperError::Failed(failure)) = unknown.answer().await else {
            panic!("an unknown op fails");
        };
        assert_eq!(failure.code, "bad_request");
        pool.kill(&1);
    }

    #[tokio::test]
    async fn an_idle_helper_exits_and_leaves_nothing_behind() {
        let pool = HelperPool::new(Program::TestBinary, SHORT_IDLE);
        let call = pool.call(&"a", "test.echo", json!({})).unwrap();
        let pid = call.helper().pid();
        call.helper().kill();
        assert!(call.answer().await.is_err());
        assert!(gone_within(pid, Duration::from_secs(2)).await);
        let call = pool.call(&"a", "test.hang", json!({"path": "/"})).unwrap();
        let pid = call.helper().pid();
        assert!(call.answer().await.is_ok());
        assert_eq!(pool.len(), 1);
        assert!(gone_within(pid, SHORT_IDLE * 10).await);
        assert_eq!(pool.len(), 0);
    }

    #[tokio::test]
    async fn a_dead_mount_times_out_and_its_helper_is_killed_without_a_stuck_thread() {
        let folder = std::env::temp_dir().join(format!("mars-core-dead-{}", std::process::id()));
        let Ok(mount) = DeadMount::new(&folder) else {
            eprintln!("no FUSE here, skipped");
            return;
        };
        let pool = HelperPool::new(Program::TestBinary, SHORT_IDLE);
        let path = mount.path.to_string_lossy().into_owned();
        let started = Instant::now();
        let call = pool.call(&0, "test.hang", json!({"path": path})).unwrap();
        let pid = call.helper().pid();
        let answered = call.answer_within(Duration::from_millis(500)).await;
        assert!(matches!(answered, Err(HelperError::TimedOut)));
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(gone_within(pid, Duration::from_secs(2)).await);
        assert_eq!(pool.len(), 0);
        assert_eq!(mount.stuck_threads(), 0);
        drop(mount);
        std::fs::remove_dir(&folder).ok();
    }
}
