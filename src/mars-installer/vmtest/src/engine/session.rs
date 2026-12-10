use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;
use std::time::Instant;

use anyhow::Context;
use mars_core_proto::patch;
use mars_install_proto::BitlockerAck;
use mars_install_proto::ClientMsg;
use mars_install_proto::EngineMsg;
use mars_install_proto::Failure;
use mars_install_proto::InstallState;
use mars_install_proto::Machine as ScannedMachine;
use mars_install_proto::PROTO;
use mars_install_proto::Phase;
use mars_install_proto::Plan;
use mars_install_proto::Request;
use mars_install_proto::RequestRefusal;
use mars_install_proto::ShrinkCheckStatus;
use mars_install_proto::UnfinishedInstall;
use serde_json::Value;

use crate::line_channel::LineChannel;

const ROLE: &str = "test";
pub(crate) const REPLY_WAIT: Duration = Duration::from_secs(60);

pub(crate) struct OfferedPlan {
    pub(crate) id: u64,
    pub(crate) plan: Plan,
    pub(crate) bitlocker_ack: Option<BitlockerAck>,
}

pub(crate) struct EngineSession {
    channel: LineChannel,
    next_id: u64,
    state: Value,
    replies: BTreeMap<u64, Option<RequestRefusal>>,
    pub(crate) scan: Option<ScannedMachine>,
    pub(crate) plan: Option<OfferedPlan>,
    pub(crate) shrink_checks: BTreeMap<u32, ShrinkCheckStatus>,
    pub(crate) unfinished: Option<UnfinishedInstall>,
    pub(crate) failures: Vec<Failure>,
    pub(crate) recovery_key_shown: bool,
}

impl EngineSession {
    pub(crate) fn open(socket: &Path, limit: Duration) -> anyhow::Result<Self> {
        let mut session = Self {
            channel: LineChannel::connect(socket, limit)?,
            next_id: 1,
            state: Value::Null,
            replies: BTreeMap::new(),
            scan: None,
            plan: None,
            shrink_checks: BTreeMap::new(),
            unfinished: None,
            failures: Vec::new(),
            recovery_key_shown: false,
        };
        let hello = Request::Hello {
            proto: PROTO,
            role: ROLE.to_owned(),
        };
        session.expect_taken(hello, "hello")?;
        session.expect_taken(Request::TakeControl, "take_control")?;
        Ok(session)
    }

    pub(crate) fn expect_taken(&mut self, request: Request, what: &str) -> anyhow::Result<()> {
        if let Some(refused) = self.request(request, REPLY_WAIT)? {
            anyhow::bail!("the engine refused {what}: {}", describe(&refused));
        }
        Ok(())
    }

    pub(crate) fn request(
        &mut self,
        request: Request,
        limit: Duration,
    ) -> anyhow::Result<Option<RequestRefusal>> {
        let id = self.next_id;
        self.next_id += 1;
        self.channel
            .send_line(&serde_json::to_vec(&ClientMsg { id, request })?)?;
        let deadline = Instant::now() + limit;
        loop {
            if let Some(refused) = self.replies.remove(&id) {
                return Ok(refused);
            }
            if !self.pump(deadline)? {
                anyhow::bail!("the engine didn't reply to request {id} within {limit:?}");
            }
        }
    }

    pub(crate) fn pump(&mut self, deadline: Instant) -> anyhow::Result<bool> {
        let Some(line) = self.channel.next_line(deadline)? else {
            return Ok(false);
        };
        let message: EngineMsg = serde_json::from_slice(&line).with_context(|| {
            format!(
                "reading the engine's line {}",
                String::from_utf8_lossy(&line)
            )
        })?;
        self.absorb(message);
        Ok(true)
    }

    pub(crate) fn wait_for(
        &mut self,
        limit: Duration,
        what: &str,
        done: impl Fn(&Self) -> bool,
    ) -> anyhow::Result<()> {
        let deadline = Instant::now() + limit;
        while !done(self) {
            if !self.pump(deadline)? {
                anyhow::bail!("waited {limit:?} for {what}");
            }
        }
        Ok(())
    }

    pub(crate) fn install_state(&self) -> anyhow::Result<InstallState> {
        serde_json::from_value(self.state.clone()).context("reading the engine's install state")
    }

    pub(crate) fn phase(&self) -> Option<Phase> {
        serde_json::from_value(self.state.get("phase")?.clone()).ok()
    }

    fn absorb(&mut self, message: EngineMsg) {
        match message {
            EngineMsg::Reply { id, refused } => {
                self.replies.insert(id, refused);
            }
            EngineMsg::Control { .. } | EngineMsg::PassphraseStrength { .. } => {}
            EngineMsg::State { state } => {
                self.state = serde_json::to_value(state).expect("an install state serialises");
            }
            EngineMsg::StatePatch { patch } => patch::apply(&mut self.state, &patch),
            EngineMsg::Scan { machine } => self.scan = Some(machine),
            EngineMsg::Plan {
                plan_id,
                plan,
                bitlocker_ack,
            } => {
                self.plan = Some(OfferedPlan {
                    id: plan_id,
                    plan,
                    bitlocker_ack,
                });
            }
            EngineMsg::ShrinkCheck {
                partition, status, ..
            } => {
                self.shrink_checks.insert(partition, status);
            }
            EngineMsg::RecoveryKey { .. } => self.recovery_key_shown = true,
            EngineMsg::Error { failure } => self.failures.push(failure),
            EngineMsg::Unfinished { found } => self.unfinished = Some(found),
        }
    }
}

pub(crate) fn describe(refused: &RequestRefusal) -> String {
    serde_json::to_string(refused).expect("a refusal serialises")
}
