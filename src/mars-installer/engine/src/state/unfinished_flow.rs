use mars_install_proto::BusyKind;
use mars_install_proto::DiskEffect;
use mars_install_proto::Phase;
use mars_install_proto::RequestRefusal;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedStage;

use super::Effect;
use super::Install;
use super::Job;
use super::Requester;
use super::failure::step_failed;
use super::install::refuse;
use super::install::reply_ok;
use super::resume::Resume;
use crate::steps::StepError;

impl Install {
    pub(super) fn resolve_unfinished(
        &mut self,
        requester: Requester,
        action: UnfinishedAction,
    ) -> Vec<Effect> {
        let Some(found) = &self.unfinished else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        if !found.offers.contains(&action) {
            return refuse(requester, RequestRefusal::NotOffered);
        }
        let only_a_record = matches!(
            found.stage,
            UnfinishedStage::ShrinkInterrupted
                | UnfinishedStage::ShrunkOnly
                | UnfinishedStage::UnreadableRecord
        );
        match action {
            UnfinishedAction::InstallAgain if !only_a_record => {
                self.stopped = None;
                self.repair = None;
                self.unfinished = None;
                let mut effects = self.enter_survey();
                effects.push(reply_ok(requester));
                effects
            }
            UnfinishedAction::Leave if !only_a_record => {
                self.stopped = None;
                self.unfinished = None;
                let mut effects = Vec::new();
                if self.repair.is_none() {
                    effects.extend(self.enter_survey());
                }
                effects.push(reply_ok(requester));
                effects
            }
            UnfinishedAction::InstallAgain
            | UnfinishedAction::Leave
            | UnfinishedAction::Remove
            | UnfinishedAction::Finish
            | UnfinishedAction::Forget => {
                let job = Job::Unfinished {
                    requester,
                    found: found.clone(),
                    action,
                };
                self.stopped = None;
                self.waiting = Some(BusyKind::UnfinishedAction);
                vec![Effect::Start(job)]
            }
        }
    }

    pub(super) fn unfinished_resolved(
        &mut self,
        requester: Requester,
        action: UnfinishedAction,
        result: Result<DiskEffect, StepError>,
    ) -> Vec<Effect> {
        self.waiting = None;
        let effect = match result {
            Ok(effect) => effect,
            Err(error) => {
                let refusal = step_failed(&error);
                self.record_failure(None, error, Resume::Nothing);
                return refuse(requester, refusal);
            }
        };
        self.disk_effect = effect;
        self.unfinished = None;
        if action == UnfinishedAction::InstallAgain {
            self.repair = None;
        }
        let mut effects = Vec::new();
        if self.repair.is_some() {
            effects.extend(self.scan_again());
        } else if action == UnfinishedAction::Finish {
            self.phase = Phase::Done;
        } else {
            effects.extend(self.enter_survey());
            effects.extend(self.scan_again());
        }
        effects.push(reply_ok(requester));
        effects
    }
}
