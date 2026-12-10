use std::time::Duration;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::Machine;
use mars_install_proto::Plan;

use super::live_steps::LiveSteps;
use super::live_steps::remembered_plan;
use super::tools::LOADKEYS;
use crate::answers::TypableSet;
use crate::plan;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::state::PlanRefusal;
use crate::state::PlanRequest;
use crate::steps::StepError;

const LOADKEYS_TIMEOUT: Duration = Duration::from_secs(20);

impl LiveSteps {
    pub(super) async fn scan_now(&self) -> Result<Machine, StepError> {
        plan::scan_machine(&self.ctx, &self.beside)
            .await
            .map(|scan| scan.machine())
            .map_err(|error| {
                StepError::new(ErrorCode::ToolFailed, DiskEffect::Untouched)
                    .because(FailureReason::ScanFailed)
                    .with_line(error.to_string())
            })
    }

    pub(super) async fn plan_now(&self, request: &PlanRequest) -> Result<Plan, PlanRefusal> {
        let plan = plan::plan_now(&self.ctx, &self.beside, request).await?;
        remembered_plan(self, &plan, request.sequence);
        Ok(plan)
    }

    pub(super) async fn typable_in(&self, keymap: &str) -> Option<TypableSet> {
        let call = ToolCall::new(
            LOADKEYS,
            &["--mktable", "--unicode", "--", keymap],
            LOADKEYS_TIMEOUT,
        );
        let output = self.ctx.runner.run(&call).await.ok()?;
        if !output.succeeded() {
            return None;
        }
        TypableSet::from_mktable(&String::from_utf8_lossy(&output.stdout))
    }
}
