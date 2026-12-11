use std::future::Future;

use crate::util::user_manager::{JobError, UserManager};

const INSTALL_UNIT: &str = "mars-dictate-install.service";

pub(super) trait InstallUnit {
    fn is_running(&self) -> impl Future<Output = Result<bool, JobError>> + Send;
    fn ran(&self) -> impl Future<Output = Result<(), JobError>> + Send;
}

pub(super) struct UserInstallUnit;

impl InstallUnit for UserInstallUnit {
    async fn is_running(&self) -> Result<bool, JobError> {
        let manager = UserManager::shared().await?;
        Ok(manager.is_starting(INSTALL_UNIT).await?)
    }

    async fn ran(&self) -> Result<(), JobError> {
        UserManager::shared().await?.ran(INSTALL_UNIT).await
    }
}

pub(super) async fn ran_after_any_going(unit: &impl InstallUnit) -> Result<(), JobError> {
    if unit.is_running().await? {
        match unit.ran().await {
            Ok(()) | Err(JobError::JobEnded { .. }) => {}
            Err(gone) => return Err(gone),
        }
    }
    unit.ran().await
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::super::gpu_runtime::RunEnd;
    use super::*;

    struct FakeUnit {
        running: bool,
        ends: Vec<RunEnd>,
        runs: AtomicUsize,
    }

    impl FakeUnit {
        fn new(running: bool, ends: Vec<RunEnd>) -> FakeUnit {
            FakeUnit {
                running,
                ends,
                runs: AtomicUsize::new(0),
            }
        }

        fn runs(&self) -> usize {
            self.runs.load(Ordering::Relaxed)
        }
    }

    impl InstallUnit for FakeUnit {
        async fn is_running(&self) -> Result<bool, JobError> {
            Ok(self.running)
        }

        async fn ran(&self) -> Result<(), JobError> {
            let run = self.runs.fetch_add(1, Ordering::Relaxed);
            match self.ends[run] {
                RunEnd::Done => Ok(()),
                RunEnd::Failed => Err(JobError::JobEnded {
                    unit: INSTALL_UNIT.to_string(),
                    result: "failed".to_string(),
                }),
            }
        }
    }

    #[tokio::test]
    async fn an_idle_unit_runs_once_and_its_end_is_the_answer() {
        let done = FakeUnit::new(false, vec![RunEnd::Done]);
        assert!(ran_after_any_going(&done).await.is_ok());
        assert_eq!(done.runs(), 1);
        let failed = FakeUnit::new(false, vec![RunEnd::Failed]);
        assert!(matches!(
            ran_after_any_going(&failed).await,
            Err(JobError::JobEnded { .. })
        ));
        assert_eq!(failed.runs(), 1);
    }

    #[tokio::test]
    async fn a_run_already_going_is_waited_for_then_the_unit_runs_once_more() {
        let going = FakeUnit::new(true, vec![RunEnd::Failed, RunEnd::Done]);
        assert!(ran_after_any_going(&going).await.is_ok());
        assert_eq!(going.runs(), 2);
        let then_fails = FakeUnit::new(true, vec![RunEnd::Done, RunEnd::Failed]);
        assert!(ran_after_any_going(&then_fails).await.is_err());
        assert_eq!(then_fails.runs(), 2);
    }
}
