use mars_install_proto::DiskEffect;
use mars_install_proto::Phase;
use mars_install_proto::RequestRefusal;
use mars_install_proto::UnfinishedAction;

use super::Effect;
use super::Install;
use super::Job;
use super::Requester;
use super::install::refuse;
use super::install::reply_ok;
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
        match action {
            UnfinishedAction::Leave | UnfinishedAction::InstallAgain => {
                self.unfinished = None;
                self.phase = self.survey_phase();
                vec![reply_ok(requester)]
            }
            UnfinishedAction::Remove | UnfinishedAction::Finish => {
                let job = Job::Unfinished {
                    requester,
                    found: found.clone(),
                    action,
                };
                self.waiting = true;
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
        self.waiting = false;
        let effect = match result {
            Ok(effect) => effect,
            Err(error) => return self.failed_on_request(requester, error),
        };
        self.disk_effect = effect;
        self.unfinished = None;
        let mut effects = Vec::new();
        if action == UnfinishedAction::Finish {
            self.phase = Phase::Done;
        } else {
            self.phase = self.survey_phase();
            effects.extend(self.scan_again());
        }
        effects.push(reply_ok(requester));
        effects
    }

    fn survey_phase(&self) -> Phase {
        if self.survey.scan.is_some() {
            Phase::Scanning
        } else {
            Phase::Booting
        }
    }
}
