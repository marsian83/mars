use std::time::Duration;

use mars_install_proto::DiskEffect;

use super::StepContext;
use super::StepError;
use super::target::Released;
use super::tool;
use crate::devices::Devices;
use crate::runner::SYSTEMCTL;
use crate::runner::Runner;
use crate::runner::ToolCall;

const RESTART_TIMEOUT: Duration = Duration::from_secs(30);

pub async fn restart<R: Runner, D: Devices>(
    context: &StepContext<R, D>,
    _released: &Released,
) -> Result<(), StepError> {
    let installed = DiskEffect::ChangedSafely {
        changes: Vec::new(),
    };
    let reboot = ToolCall::write(SYSTEMCTL, &["reboot"], RESTART_TIMEOUT);
    tool::succeeded(&context.runner, &reboot, &installed).await?;
    Ok(())
}
