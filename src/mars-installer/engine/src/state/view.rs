use mars_install_proto::BusyKind;
use mars_install_proto::EngineMsg;
use mars_install_proto::InstallState;
use mars_install_proto::Need;
use mars_install_proto::Phase;
use mars_install_proto::Step;
use mars_install_proto::StepStatus;

use super::CommandKind;
use super::Install;
use super::install::Recovery;
use super::repair::Repair;
use super::validity;

impl Install {
    #[must_use]
    pub fn view(&self) -> InstallState {
        let steps = self
            .work
            .as_ref()
            .map(|work| work.board.clone())
            .unwrap_or_default();
        let critical = matches!(steps.get(&Step::Shrink), Some(StepStatus::Running { .. }));
        InstallState {
            phase: self.phase,
            steps,
            answers: self.answers.statuses(),
            answer_values: self.answers.values(),
            needs: self.needs(),
            passphrase_same_as_login: self.answers.passphrase_same_as_login(),
            disk_effect: self.disk_effect.clone(),
            can_cancel: self.waiting.is_none() && validity::accepts(self, CommandKind::Cancel),
            critical,
            finish_pressed: self.finish_pressed(),
            medium: self.medium,
            shrink_checks: self
                .survey
                .shrink_checks
                .iter()
                .map(|(key, check)| (key.clone(), check.status.clone()))
                .collect(),
            busy: self.busy(),
            failure: self.stopped.as_ref().map(|stopped| stopped.failure.clone()),
            plan_id: self.survey.plan.as_ref().map(|current| current.id),
            repair: self.repair.as_ref().map(Repair::view),
        }
    }

    fn busy(&self) -> Option<BusyKind> {
        self.waiting
            .or(self.saving_log.then_some(BusyKind::SaveLog))
            .or(self.survey.scanning.then_some(BusyKind::Scan))
            .or(self.shrink_check_running().then_some(BusyKind::ShrinkCheck))
    }

    #[must_use]
    pub(super) fn facts(&self) -> Vec<EngineMsg> {
        let mut facts = vec![EngineMsg::Catalog {
            keyboards: self.rules.keyboards.clone(),
            zones: self.rules.zones.clone(),
            locales: self.rules.locales.clone(),
            themes: self.rules.themes.clone(),
        }];
        if let Some(machine) = &self.survey.scan {
            facts.push(EngineMsg::Scan {
                machine: machine.clone(),
            });
        }
        if let Some(current) = &self.survey.plan {
            facts.push(EngineMsg::Plan {
                plan_id: current.id,
                plan: current.plan.clone(),
                bitlocker_ack: current.bitlocker_ack.clone(),
            });
        }
        if let Some(found) = &self.unfinished {
            facts.push(EngineMsg::Unfinished {
                found: found.clone(),
            });
        }
        if self.survey.log_targets.asked.is_some() {
            facts.push(EngineMsg::LogTargets {
                targets: self.survey.log_targets.offered.clone(),
            });
        }
        facts
    }

    fn needs(&self) -> Vec<Need> {
        let mut needs = self.needs_before_finish();
        let asking = self.phase == Phase::Asking;
        if asking && !self.finish_pressed() {
            needs.push(Need::Finish);
        }
        needs
    }

    pub(super) fn needs_before_finish(&self) -> Vec<Need> {
        let encrypt = match (&self.work, &self.survey.plan) {
            (Some(work), _) => work.install.encrypts(),
            (None, Some(current)) => current.plan.body.encrypt,
            (None, None) => false,
        };
        let mut needs: Vec<Need> = self
            .answers
            .missing(encrypt)
            .into_iter()
            .map(|kind| Need::Answer { kind })
            .collect();
        let key_unsaved = self
            .work
            .as_ref()
            .is_some_and(|work| work.install.encrypts() && work.keys.recovery != Recovery::Saved);
        if key_unsaved {
            needs.push(Need::RecoveryKeySaved);
        }
        needs
    }
}
