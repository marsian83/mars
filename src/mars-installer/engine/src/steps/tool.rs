use mars_install_proto::DiskEffect;

use super::StepError;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::runner::ToolOutput;

pub(crate) async fn finished<R: Runner>(
    runner: &R,
    call: &ToolCall<'_>,
    effect_if_not: &DiskEffect,
) -> Result<ToolOutput, StepError> {
    runner
        .run(call)
        .await
        .map_err(|error| StepError::could_not_run(call, &error, effect_if_not.clone()))
}

pub(crate) async fn succeeded<R: Runner>(
    runner: &R,
    call: &ToolCall<'_>,
    effect_if_not: &DiskEffect,
) -> Result<ToolOutput, StepError> {
    let output = finished(runner, call, effect_if_not).await?;
    if output.succeeded() {
        Ok(output)
    } else {
        Err(StepError::tool_failed(call, &output, effect_if_not.clone()))
    }
}
