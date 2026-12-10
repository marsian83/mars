use std::collections::BTreeMap;
use std::mem;
use std::panic;
use std::sync::Arc;

use mars_core_proto::patch;
use mars_install_proto::ClientMsg;
use mars_install_proto::EngineMsg;
use mars_install_proto::RequestRefusal;
use mars_install_proto::Secret;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::sync::mpsc::Receiver;
use tokio::sync::mpsc::Sender;
use tokio::task::AbortHandle;
use tokio::task::Id;
use tokio::task::JoinSet;
use zeroize::Zeroizing;

use super::ConnId;
use super::Effect;
use super::Event;
use super::Install;
use super::InstallSteps;
use super::Requester;
use super::Routed;
use super::Sessions;
use super::effect::Audience;
use super::effect::JobGroup;
use super::jobs;
use super::jobs::EventSink;
use super::sessions::Greeting;
use super::sessions::Handover;

const SECRET_LINE_BYTES: usize = 512;

pub enum Outgoing {
    Shared(Arc<str>),
    Secret(Zeroizing<String>),
}

impl AsRef<str> for Outgoing {
    fn as_ref(&self) -> &str {
        match self {
            Self::Shared(line) => line,
            Self::Secret(line) => line.as_str(),
        }
    }
}

pub enum Inbound {
    Joined {
        conn: ConnId,
        outbox: Sender<Outgoing>,
    },
    Message {
        conn: ConnId,
        msg: ClientMsg,
    },
    Unreadable {
        conn: ConnId,
        id: u64,
    },
    Left {
        conn: ConnId,
    },
}

pub async fn run_engine<S: InstallSteps>(
    steps: Arc<S>,
    install: Install,
    mut inbound: Receiver<Inbound>,
) {
    let (events_out, mut events) = mpsc::unbounded_channel();
    let mut engine = Engine {
        steps,
        install,
        sessions: Sessions::default(),
        outboxes: BTreeMap::new(),
        jobs: JoinSet::new(),
        stoppable: Vec::new(),
        sink: EventSink(events_out),
        published: Value::Null,
    };
    engine.published = engine.state_value();
    let started = engine.install.start();
    engine.apply(started);
    loop {
        tokio::select! {
            next = inbound.recv() => {
                let Some(next) = next else {
                    return;
                };
                engine.on_inbound(next);
            }
            Some(event) = events.recv() => {
                let effects = engine.install.on_event(event);
                engine.apply(effects);
            }
            Some(joined) = engine.jobs.join_next_with_id() => {
                let ended = match joined {
                    Ok((id, ())) => id,
                    Err(error) if error.is_panic() => panic::resume_unwind(error.into_panic()),
                    Err(error) => error.id(),
                };
                engine.job_ended(ended);
            }
        }
        engine.publish_state();
    }
}

struct Engine<S> {
    steps: Arc<S>,
    install: Install,
    sessions: Sessions,
    outboxes: BTreeMap<ConnId, Sender<Outgoing>>,
    jobs: JoinSet<()>,
    stoppable: Vec<StoppableJob>,
    sink: EventSink,
    published: Value,
}

struct StoppableJob {
    group: JobGroup,
    handle: AbortHandle,
}

impl<S: InstallSteps> Engine<S> {
    fn on_inbound(&mut self, inbound: Inbound) {
        match inbound {
            Inbound::Joined { conn, outbox } => {
                self.outboxes.insert(conn, outbox);
                self.sessions.join(conn);
            }
            Inbound::Message { conn, msg } => self.on_message(conn, msg),
            Inbound::Unreadable { conn, id } => {
                self.reply(Requester { conn, id }, Some(RequestRefusal::BadMessage));
            }
            Inbound::Left { conn } => self.forget(conn),
        }
    }

    fn on_message(&mut self, conn: ConnId, msg: ClientMsg) {
        let requester = Requester { conn, id: msg.id };
        match Routed::from(msg.request) {
            Routed::Hello { proto, role } => match self.sessions.hello(conn, proto, &role) {
                Greeting::Welcome { controls } => self.welcome(requester, controls),
                Greeting::Refused(why) => self.reply(requester, Some(why)),
            },
            Routed::TakeControl => match self.sessions.take_control(conn) {
                Handover::Moved { from } => {
                    self.reply(requester, None);
                    if let Some(from) = from {
                        self.send(from, &EngineMsg::Control { yours: false });
                    }
                    self.send(conn, &EngineMsg::Control { yours: true });
                    self.resend_unsaved_recovery_key(conn);
                }
                Handover::Refused(why) => self.reply(requester, Some(why)),
            },
            Routed::Malformed => self.reply(requester, Some(RequestRefusal::BadMessage)),
            Routed::Install(command) => match self.sessions.may_command(conn) {
                Ok(()) => {
                    let effects = self.install.handle(requester, command);
                    self.apply(effects);
                }
                Err(why) => self.reply(requester, Some(why)),
            },
        }
    }

    fn welcome(&mut self, requester: Requester, controls: bool) {
        self.reply(requester, None);
        let conn = requester.conn;
        self.send(conn, &EngineMsg::Control { yours: controls });
        self.send(
            conn,
            &EngineMsg::State {
                state: self.install.view(),
            },
        );
        for fact in self.install.facts() {
            self.send(conn, &fact);
        }
        if controls {
            self.resend_unsaved_recovery_key(conn);
        }
    }

    fn resend_unsaved_recovery_key(&mut self, controller: ConnId) {
        if let Some(key) = self.install.unsaved_recovery_key() {
            self.send_recovery_key(controller, key);
        }
    }

    fn send_recovery_key(&mut self, controller: ConnId, key: Secret) {
        let msg = EngineMsg::RecoveryKey { key };
        let mut bytes = Zeroizing::new(Vec::with_capacity(SECRET_LINE_BYTES));
        serde_json::to_writer(&mut *bytes, &msg).expect("engine messages are plain data");
        let line = String::from_utf8(mem::take(&mut *bytes)).expect("serde_json writes UTF-8");
        self.send_line(controller, Outgoing::Secret(Zeroizing::new(line)));
    }

    fn apply(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Send { to, msg } => match to {
                    Audience::All => self.send_to_everyone(&msg),
                    Audience::One(conn) => self.send(conn, &msg),
                },
                Effect::Reply { to, refused } => self.reply(to, refused),
                Effect::ShowRecoveryKey(key) => {
                    if let Some(controller) = self.sessions.controller() {
                        self.send_recovery_key(controller, key);
                    }
                }
                Effect::Start(job) => {
                    let group = job.group();
                    let run = jobs::run_job(Arc::clone(&self.steps), job, self.sink.clone());
                    let handle = self.jobs.spawn(run);
                    if let Some(group) = group {
                        self.stoppable.push(StoppableJob { group, handle });
                    }
                }
                Effect::Stop(group) => self.stop(group),
            }
        }
    }

    fn stop(&mut self, group: JobGroup) {
        for job in self.stoppable.iter().filter(|job| job.group == group) {
            job.handle.abort();
        }
    }

    fn job_ended(&mut self, ended: Id) {
        let Some(at) = self
            .stoppable
            .iter()
            .position(|job| job.handle.id() == ended)
        else {
            return;
        };
        let job = self.stoppable.swap_remove(at);
        let effects = self.install.on_event(Event::JobEnded { group: job.group });
        self.apply(effects);
    }

    fn publish_state(&mut self) {
        let now = self.state_value();
        let Some(changes) = patch::diff(&self.published, &now) else {
            return;
        };
        self.published = now;
        self.send_to_everyone(&EngineMsg::StatePatch { patch: changes });
    }

    fn state_value(&self) -> Value {
        let mut value =
            serde_json::to_value(self.install.view()).expect("the install state is plain data");
        patch::normalize(&mut value);
        value
    }

    fn reply(&mut self, to: Requester, refused: Option<RequestRefusal>) {
        self.send(to.conn, &EngineMsg::Reply { id: to.id, refused });
    }

    fn send_to_everyone(&mut self, msg: &EngineMsg) {
        let line = line_of(msg);
        let greeted: Vec<ConnId> = self.sessions.greeted().collect();
        for conn in greeted {
            self.send_line(conn, Outgoing::Shared(Arc::clone(&line)));
        }
    }

    fn send(&mut self, conn: ConnId, msg: &EngineMsg) {
        self.send_line(conn, Outgoing::Shared(line_of(msg)));
    }

    fn send_line(&mut self, conn: ConnId, line: Outgoing) {
        let Some(outbox) = self.outboxes.get(&conn) else {
            return;
        };
        if outbox.try_send(line).is_err() {
            self.forget(conn);
        }
    }

    fn forget(&mut self, conn: ConnId) {
        self.outboxes.remove(&conn);
        self.sessions.leave(conn);
    }
}

fn line_of(msg: &EngineMsg) -> Arc<str> {
    serde_json::to_string(msg)
        .expect("engine messages are plain data")
        .into()
}
