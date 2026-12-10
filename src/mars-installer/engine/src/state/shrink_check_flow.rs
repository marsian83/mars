use mars_install_proto::ShrinkCheckStatus;
use mars_install_proto::shrink_check_key;

use super::Effect;
use super::Install;
use super::Job;
use super::Requester;
use super::RunId;
use super::ShrinkTarget;
use super::install::ShrinkCheck;
use super::install::reply_ok;

impl Install {
    pub(super) fn check_shrink(
        &mut self,
        requester: Requester,
        target: ShrinkTarget,
    ) -> Vec<Effect> {
        let key = shrink_check_key(&target.disk, target.partition);
        let running = self
            .survey
            .shrink_checks
            .get(&key)
            .is_some_and(|check| matches!(check.status, ShrinkCheckStatus::Running { .. }));
        if running {
            return vec![reply_ok(requester)];
        }
        let run = self.next_run();
        self.survey.shrink_checks.insert(
            key,
            ShrinkCheck {
                run,
                status: ShrinkCheckStatus::Running { progress: None },
            },
        );
        vec![
            Effect::Start(Job::CheckShrink { run, target }),
            reply_ok(requester),
        ]
    }

    pub(super) fn shrink_checked(
        &mut self,
        run: RunId,
        target: &ShrinkTarget,
        status: ShrinkCheckStatus,
    ) {
        let key = shrink_check_key(&target.disk, target.partition);
        let Some(check) = self.survey.shrink_checks.get_mut(&key) else {
            return;
        };
        if check.run == run {
            check.status = status;
        }
    }

    pub(super) fn shrink_check_running(&self) -> bool {
        self.survey
            .shrink_checks
            .values()
            .any(|check| matches!(check.status, ShrinkCheckStatus::Running { .. }))
    }
}
