use std::collections::BTreeMap;
use std::panic;
use std::sync::Arc;

use mars_core_proto::patch;
use mars_install_proto::ClientMsg;
use mars_install_proto::EngineMsg;
use mars_install_proto::RequestRefusal;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::sync::mpsc::Receiver;
use tokio::sync::mpsc::Sender;
use tokio::task::AbortHandle;
use tokio::task::JoinSet;

use super::ConnId;
use super::Effect;
use super::Install;
use super::InstallSteps;
use super::Requester;
use super::Routed;
use super::Sessions;
use super::effect::Audience;
use super::jobs;
use super::jobs::EventSink;
use super::sessions::Greeting;
use super::sessions::Handover;

pub enum Inbound {
    Joined {
        conn: ConnId,
        outbox: Sender<Arc<str>>,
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
        work: Vec::new(),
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
            Some(joined) = engine.jobs.join_next() => {
                if let Err(error) = joined
                    && error.is_panic()
                {
                    panic::resume_unwind(error.into_panic());
                }
            }
        }
        engine.publish_state();
    }
}

struct Engine<S> {
    steps: Arc<S>,
    install: Install,
    sessions: Sessions,
    outboxes: BTreeMap<ConnId, Sender<Arc<str>>>,
    jobs: JoinSet<()>,
    work: Vec<AbortHandle>,
    sink: EventSink,
    published: Value,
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
            self.send(controller, &EngineMsg::RecoveryKey { key });
        }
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
                        self.send(controller, &EngineMsg::RecoveryKey { key });
                    }
                }
                Effect::Start(job) => {
                    let install_work = job.is_install_work();
                    let run = jobs::run_job(Arc::clone(&self.steps), job, self.sink.clone());
                    let handle = self.jobs.spawn(run);
                    if install_work {
                        self.work.push(handle);
                    }
                }
                Effect::StopWork => {
                    for handle in self.work.drain(..) {
                        handle.abort();
                    }
                }
            }
        }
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
            self.send_line(conn, Arc::clone(&line));
        }
    }

    fn send(&mut self, conn: ConnId, msg: &EngineMsg) {
        self.send_line(conn, line_of(msg));
    }

    fn send_line(&mut self, conn: ConnId, line: Arc<str>) {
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
