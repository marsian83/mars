use std::io;
use std::process::Output;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;
use tokio::time;

use crate::mailbox::CmdError;

const REBOOT: &str = "session.reboot";
const REBOOT_FIRMWARE: &str = "session.reboot_firmware";
const SYSTEMCTL: &str = "systemctl";
const FAILED: &str = "failed";
const DIDNT_RESTART: &str = "The computer didn't restart.";
const PASSWORD_TYPED_WITHIN: Duration = Duration::from_mins(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Restart {
    Now,
    IntoFirmwareSettings,
}

impl Restart {
    #[must_use]
    pub(super) fn asked_by(verb: &str) -> Option<Restart> {
        match verb {
            REBOOT => Some(Restart::Now),
            REBOOT_FIRMWARE => Some(Restart::IntoFirmwareSettings),
            _ => None,
        }
    }

    fn systemctl_args(self) -> &'static [&'static str] {
        match self {
            Restart::Now => &["reboot"],
            Restart::IntoFirmwareSettings => &["reboot", "--firmware-setup"],
        }
    }

    pub(super) async fn started(self) -> Result<(), CmdError> {
        let mut command = Command::new(SYSTEMCTL);
        command
            .args(self.systemctl_args())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        answered_within(command.output(), PASSWORD_TYPED_WITHIN).await
    }
}

pub(super) async fn answered_within(
    systemctl: impl Future<Output = io::Result<Output>>,
    within: Duration,
) -> Result<(), CmdError> {
    let output = time::timeout(within, systemctl)
        .await
        .map_err(|_| CmdError::new(FAILED, DIDNT_RESTART.into()))?
        .map_err(|error| CmdError::unavailable(format!("{SYSTEMCTL}: {error}")))?;
    answered(&output)
}

fn answered(output: &Output) -> Result<(), CmdError> {
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let words = if said.is_empty() {
        DIDNT_RESTART.to_owned()
    } else {
        said
    };
    Err(CmdError::new(FAILED, words))
}
