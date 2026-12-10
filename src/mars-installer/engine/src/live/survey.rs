use std::time::Duration;

use mars_install_proto::BootPlace;
use mars_install_proto::DiskEffect;
use mars_install_proto::Machine;
use mars_install_proto::Plan;

use super::live_steps::LiveSteps;
use super::live_steps::remembered_plan;
use crate::answers::TypableSet;
use crate::plan;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::state::PlanRefusal;
use crate::state::PlanRequest;
use crate::steps::StepError;
use crate::steps::StepErrorCode;

const LOADKEYS: &str = "/usr/bin/loadkeys";
const LOADKEYS_TIMEOUT: Duration = Duration::from_secs(20);

impl LiveSteps {
    pub(super) async fn scan_now(&self) -> Result<Machine, StepError> {
        plan::scan_machine(&self.ctx, &self.beside)
            .await
            .map(|scan| scan.machine())
            .map_err(|error| {
                StepError::new(StepErrorCode::ToolFailed, DiskEffect::Untouched)
                    .about(format!("scanning the disks: {error}"))
            })
    }

    pub(super) async fn plan_now(&self, request: &PlanRequest) -> Result<Plan, PlanRefusal> {
        let plan = plan::plan_now(&self.ctx, &self.beside, request).await?;
        if shares_windows_esp(&plan) {
            return Err(PlanRefusal::NotOffered);
        }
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

pub(super) fn shares_windows_esp(plan: &Plan) -> bool {
    plan.body
        .beside
        .as_ref()
        .is_some_and(|beside| matches!(beside.boot, BootPlace::WindowsEsp { .. }))
}
