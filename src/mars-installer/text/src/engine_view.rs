use mars_core_proto::patch;
use mars_install_proto::AnswerValues;
use mars_install_proto::BitlockerAck;
use mars_install_proto::BusyKind;
use mars_install_proto::DiskId;
use mars_install_proto::EngineMsg;
use mars_install_proto::Failure;
use mars_install_proto::InstallState;
use mars_install_proto::LogTarget;
use mars_install_proto::Machine;
use mars_install_proto::PassphraseStrength;
use mars_install_proto::Phase;
use mars_install_proto::Plan;
use mars_install_proto::Secret;
use mars_install_proto::ShrinkCheckStatus;
use mars_install_proto::UnfinishedInstall;
use mars_install_proto::shrink_check_key;
use serde_json::Value;

pub(crate) struct OfferedPlan {
    pub(crate) plan_id: u64,
    pub(crate) plan: Plan,
    pub(crate) bitlocker_ack: Option<BitlockerAck>,
}

pub(crate) struct MeasuredStrength {
    pub(crate) id: u64,
    pub(crate) strength: PassphraseStrength,
}

#[derive(Default)]
pub(crate) struct EngineView {
    pub(crate) connected: bool,
    pub(crate) in_control: Option<bool>,
    state_wire: Value,
    pub(crate) state: Option<InstallState>,
    pub(crate) machine: Option<Machine>,
    pub(crate) plan: Option<OfferedPlan>,
    pub(crate) strength: Option<MeasuredStrength>,
    pub(crate) recovery_key: Option<Secret>,
    pub(crate) unfinished: Option<UnfinishedInstall>,
    pub(crate) log_targets: Vec<LogTarget>,
}

impl EngineView {
    pub(crate) fn hear(&mut self, msg: EngineMsg) {
        match msg {
            EngineMsg::Reply { .. }
            | EngineMsg::Catalog { .. }
            | EngineMsg::SuggestedNames { .. } => {}
            EngineMsg::Control { yours } => self.in_control = Some(yours),
            EngineMsg::State { state } => {
                self.state_wire = serde_json::to_value(&state)
                    .expect("an install state has only string keys, so it always serialises");
                self.state = Some(state);
            }
            EngineMsg::StatePatch { patch } => self.merge(&patch),
            EngineMsg::Scan { machine } => self.machine = Some(machine),
            EngineMsg::Plan {
                plan_id,
                plan,
                bitlocker_ack,
            } => {
                self.plan = Some(OfferedPlan {
                    plan_id,
                    plan,
                    bitlocker_ack,
                });
            }
            EngineMsg::PassphraseStrength { id, strength } => {
                self.strength = Some(MeasuredStrength { id, strength });
            }
            EngineMsg::RecoveryKey { key } => self.recovery_key = Some(key),
            EngineMsg::Unfinished { found } => self.unfinished = Some(found),
            EngineMsg::LogTargets { targets } => self.log_targets = targets,
        }
    }

    fn merge(&mut self, change: &Value) {
        patch::apply(&mut self.state_wire, change);
        if let Ok(state) = serde_json::from_value(self.state_wire.clone()) {
            self.state = Some(state);
        }
    }

    pub(crate) fn lost(&mut self) {
        *self = Self::default();
    }

    #[must_use]
    pub(crate) fn failure(&self) -> Option<&Failure> {
        self.state.as_ref()?.failure.as_ref()
    }

    #[must_use]
    pub(crate) fn busy(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|state| state.busy.is_some())
    }

    #[must_use]
    pub(crate) fn busy_with(&self) -> Option<BusyKind> {
        self.state.as_ref()?.busy
    }

    #[must_use]
    pub(crate) fn shrink_check(&self, disk: &DiskId, partition: u32) -> Option<&ShrinkCheckStatus> {
        self.state
            .as_ref()?
            .shrink_checks
            .get(&shrink_check_key(disk, partition))
    }

    #[must_use]
    pub(crate) fn phase(&self) -> Option<Phase> {
        self.state.as_ref().map(|state| state.phase)
    }

    #[must_use]
    pub(crate) fn can_cancel(&self) -> bool {
        self.state.as_ref().is_some_and(|state| state.can_cancel)
    }

    #[must_use]
    pub(crate) fn answer_values(&self) -> Option<&AnswerValues> {
        self.state.as_ref().map(|state| &state.answer_values)
    }

    #[must_use]
    pub(crate) fn critical(&self) -> bool {
        self.state.as_ref().is_some_and(|state| state.critical)
    }

    #[must_use]
    pub(crate) fn controls(&self) -> bool {
        self.connected && self.in_control == Some(true)
    }
}
