use mars_install_proto::DiskEffect;

use super::install_log::described;
use super::live_steps::LiveSteps;
use super::tools::QUICK;
use super::tools::SYSTEMCTL;
use crate::runner::ToolCall;
use crate::state::PowerAction;
use crate::steps::StepError;
use crate::steps::done;
use crate::steps::tool;

const INSTALLER_SESSION: &str = "mars-installer-session.service";
const LIVE_SESSION: &str = "mars-session@mars.service";

impl LiveSteps {
    pub(super) async fn power_now(&self, action: PowerAction) -> Result<(), StepError> {
        let mut session = self.session.lock().await;
        let released = session.as_ref().and_then(|held| held.released.as_ref());
        match (action, released) {
            (PowerAction::Restart, Some(released)) => {
                self.log.line("restarting into the installed system");
                done::restart(&self.ctx, released).await?;
            }
            (PowerAction::Restart, None) => self.systemctl(&["reboot"]).await?,
            (PowerAction::PowerOff, _) => self.systemctl(&["poweroff"]).await?,
        }
        session.take();
        Ok(())
    }

    pub(super) async fn try_mars_now(&self) -> Result<(), StepError> {
        self.systemctl(&["stop", INSTALLER_SESSION]).await?;
        let Err(error) = self.systemctl(&["start", LIVE_SESSION]).await else {
            self.log
                .line("the live session started in place of the installer");
            return Ok(());
        };
        self.log.line(&format!(
            "the live session did not start: {}",
            described(&error)
        ));
        self.systemctl(&["start", INSTALLER_SESSION]).await?;
        Err(error)
    }

    async fn systemctl(&self, args: &[&str]) -> Result<(), StepError> {
        let call = ToolCall::write(SYSTEMCTL, args, QUICK);
        tool::succeeded(&self.ctx.runner, &call, &DiskEffect::Untouched).await?;
        Ok(())
    }
}
