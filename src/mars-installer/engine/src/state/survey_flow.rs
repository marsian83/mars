use std::sync::Arc;

use mars_install_proto::DiskEffect;
use mars_install_proto::EngineMsg;
use mars_install_proto::Machine;
use mars_install_proto::MediumCheck;
use mars_install_proto::Phase;
use mars_install_proto::Plan;
use mars_install_proto::RequestRefusal;
use mars_install_proto::TypedWord;

use super::Confirmation;
use super::Confirmed;
use super::Effect;
use super::Install;
use super::Job;
use super::PlanRefusal;
use super::PlanRequest;
use super::Requester;
use super::bitlocker::surviving_bitlocker;
use super::effect::JobGroup;
use super::failure::step_failed;
use super::install::CurrentPlan;
use super::install::Work;
use super::install::refuse;
use super::install::reply_ok;
use super::install::send_all;
use super::resume::Resume;
use crate::steps::StepError;

impl Install {
    pub(super) fn rescan(&mut self, requester: Requester) -> Vec<Effect> {
        if self.survey.scanning {
            return refuse(requester, RequestRefusal::Busy);
        }
        self.survey.scanning = true;
        vec![Effect::Start(Job::Scan {
            requester: Some(requester),
        })]
    }

    pub(super) fn scanned(
        &mut self,
        requester: Option<Requester>,
        result: Result<Machine, StepError>,
    ) -> Vec<Effect> {
        self.survey.scanning = false;
        let machine = match result {
            Ok(machine) => machine,
            Err(error) => return self.scan_failed(requester, error),
        };
        let surveying = matches!(self.phase, Phase::Scanning | Phase::Reviewing);
        if surveying && self.plan_disk_changed(&machine) {
            self.survey.plan = None;
            self.phase = Phase::Scanning;
        }
        if self.phase == Phase::Booting {
            self.phase = Phase::Scanning;
        }
        self.survey.log_targets.stale = true;
        self.survey.scan = Some(machine.clone());
        let mut effects = vec![send_all(EngineMsg::Scan { machine })];
        effects.extend(requester.map(reply_ok));
        effects
    }

    fn scan_failed(&mut self, requester: Option<Requester>, error: StepError) -> Vec<Effect> {
        let reply = requester.map(|to| Effect::Reply {
            to,
            refused: Some(step_failed(&error)),
        });
        if self.phase == Phase::Booting {
            self.fail(None, error, Resume::Scan);
        }
        reply.into_iter().collect()
    }

    pub(super) fn enter_survey(&mut self) -> Vec<Effect> {
        if self.survey.scan.is_some() {
            self.phase = Phase::Scanning;
            return Vec::new();
        }
        self.phase = Phase::Booting;
        self.scan_again().into_iter().collect()
    }

    fn plan_disk_changed(&self, machine: &Machine) -> bool {
        let Some(current) = &self.survey.plan else {
            return false;
        };
        let now = machine
            .disks
            .iter()
            .find(|disk| disk.id == current.plan.body.disk);
        now != current.disk_seen.as_ref()
    }

    pub(super) fn plan(&mut self, requester: Requester, request: PlanRequest) -> Vec<Effect> {
        if self.survey.planning {
            return refuse(requester, RequestRefusal::Busy);
        }
        self.survey.planning = true;
        vec![Effect::Start(Job::Plan { requester, request })]
    }

    pub(super) fn planned(
        &mut self,
        requester: Requester,
        request: &PlanRequest,
        result: Result<Plan, PlanRefusal>,
    ) -> Vec<Effect> {
        self.survey.planning = false;
        if !matches!(self.phase, Phase::Scanning | Phase::Reviewing) {
            return refuse(requester, RequestRefusal::WrongState);
        }
        let plan = match result {
            Ok(plan) => plan,
            Err(refusal) => return refuse(requester, refusal_of(refusal)),
        };
        self.survey.plans_made += 1;
        let scan = self.survey.scan.as_ref();
        let current = CurrentPlan {
            id: self.survey.plans_made,
            bitlocker_ack: scan
                .and_then(|machine| surviving_bitlocker(machine, &plan.body.disk, request.kind)),
            disk_seen: scan
                .and_then(|machine| machine.disks.iter().find(|disk| disk.id == plan.body.disk))
                .cloned(),
            plan,
            kind: request.kind,
        };
        let announced = EngineMsg::Plan {
            plan_id: current.id,
            plan: current.plan.clone(),
            bitlocker_ack: current.bitlocker_ack.clone(),
        };
        self.survey.plan = Some(current);
        self.phase = Phase::Reviewing;
        vec![send_all(announced), reply_ok(requester)]
    }

    pub(super) fn confirm(
        &mut self,
        requester: Requester,
        confirmation: &Confirmation,
    ) -> Vec<Effect> {
        if self.survey.planning || self.survey.scanning {
            return refuse(requester, RequestRefusal::Busy);
        }
        match self.medium {
            MediumCheck::Passed => {}
            MediumCheck::Checking => return refuse(requester, RequestRefusal::MediumUnchecked),
            MediumCheck::Failed => return refuse(requester, RequestRefusal::MediumFailed),
        }
        let Some(current) = &self.survey.plan else {
            return refuse(requester, RequestRefusal::StalePlan);
        };
        if let Err(why) = check_confirmation(current, confirmation) {
            return refuse(requester, why);
        }
        let install = Arc::new(Confirmed {
            plan: current.plan.clone(),
            kind: current.kind,
        });
        let run = self.next_run();
        self.work = Some(Work::new(run, Arc::clone(&install)));
        self.disk_effect = DiskEffect::Untouched;
        self.phase = Phase::Committing;
        self.survey.shrink_checks.clear();
        vec![
            Effect::Stop(JobGroup::ShrinkChecks),
            Effect::Start(Job::Commit { run, install }),
            reply_ok(requester),
        ]
    }

    pub(super) fn drop_plan(&mut self, requester: Requester) -> Vec<Effect> {
        self.survey.plan = None;
        self.phase = Phase::Scanning;
        vec![reply_ok(requester)]
    }
}

fn check_confirmation(
    current: &CurrentPlan,
    confirmation: &Confirmation,
) -> Result<(), RequestRefusal> {
    if confirmation.plan_id != current.id {
        return Err(RequestRefusal::StalePlan);
    }
    if confirmation.plan_digest != current.plan.digest {
        return Err(RequestRefusal::DigestMismatch);
    }
    let asked = current.plan.body.typed_word.map_or("", TypedWord::word);
    if confirmation.typed != asked {
        return Err(RequestRefusal::TypedWordWrong);
    }
    match (
        current.bitlocker_ack.is_some(),
        confirmation.bitlocker_key_ack,
    ) {
        (true, false) => Err(RequestRefusal::BitlockerAckMissing),
        (false, true) => Err(RequestRefusal::BitlockerAckNotAsked),
        (true, true) | (false, false) => Ok(()),
    }
}

fn refusal_of(refusal: PlanRefusal) -> RequestRefusal {
    match refusal {
        PlanRefusal::NotOffered => RequestRefusal::NotOffered,
        PlanRefusal::DiskGone => RequestRefusal::DiskGone,
        PlanRefusal::DiskChanged => RequestRefusal::DiskChanged,
        PlanRefusal::CantRead => RequestRefusal::CantRead,
        PlanRefusal::Refused(why) => RequestRefusal::DiskRefused { why },
    }
}
