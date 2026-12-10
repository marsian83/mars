use mars_install_proto::EngineMsg;
use mars_install_proto::LogTarget;

use super::Effect;
use super::Install;
use super::Job;
use super::RunId;
use super::install::AskedLogTargets;
use super::install::send_all;
use crate::steps::StepError;

impl Install {
    pub(super) fn refresh_log_targets(&mut self) -> Option<Effect> {
        if self.survey.scan.is_none() {
            return None;
        }
        let in_use = self.disks_in_use();
        let targets = &self.survey.log_targets;
        let asked_for_these = targets
            .asked
            .as_ref()
            .is_some_and(|asked| asked.in_use == in_use);
        if asked_for_these && !targets.stale {
            return None;
        }
        let run = self.next_run();
        let targets = &mut self.survey.log_targets;
        targets.stale = false;
        targets.asked = Some(AskedLogTargets {
            run,
            in_use: in_use.clone(),
        });
        Some(Effect::Start(Job::LogTargets { run, in_use }))
    }

    pub(super) fn log_targets_read(
        &mut self,
        run: RunId,
        result: Result<Vec<LogTarget>, StepError>,
    ) -> Vec<Effect> {
        let targets = &mut self.survey.log_targets;
        if targets.asked.as_ref().is_none_or(|asked| asked.run != run) {
            return Vec::new();
        }
        targets.offered = match result {
            Ok(found) => found,
            Err(_unreadable) => Vec::new(),
        };
        vec![send_all(EngineMsg::LogTargets {
            targets: targets.offered.clone(),
        })]
    }
}
