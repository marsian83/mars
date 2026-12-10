use std::path::Path;
use std::process::Stdio;

use tokio::process::Command;

use crate::mailbox::CmdError;

const PROGRAM: &str = "mars-theme";
const SETTINGS_OVERRIDE: &str = "MARS_THEME_SETTINGS";

pub async fn applied(in_effect: &Path) -> Result<(), CmdError> {
    let output = Command::new(PROGRAM)
        .env(SETTINGS_OVERRIDE, in_effect)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|error| CmdError::new("failed", format!("{PROGRAM}: {error}")))?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let reason = said.lines().last().unwrap_or("").trim();
    log::warn!("{PROGRAM} ended with {}: {reason}", output.status);
    Err(CmdError::new(
        "failed",
        if reason.is_empty() {
            format!("{PROGRAM} ended with {}", output.status)
        } else {
            reason.to_string()
        },
    ))
}
