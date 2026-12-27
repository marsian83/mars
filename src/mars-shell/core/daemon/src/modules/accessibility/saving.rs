use tokio::task::{self, JoinError};

use super::change::Change;
use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::{ACCESSIBILITY, AccessibilitySetting, SettingsError};
use crate::modules::theme::trial::{Mode, SettingsFiles};

pub(super) async fn chosen_in(
    files: &SettingsFiles,
) -> Result<Result<AccessibilitySetting, SettingsError>, JoinError> {
    let files = files.clone();
    task::spawn_blocking(move || Ok(files.read_in_effect()?.accessibility)).await
}

pub(super) async fn saved(
    files: &SettingsFiles,
    change: Change,
) -> Result<AccessibilitySetting, CmdError> {
    let files = files.clone();
    task::spawn_blocking(move || written_if_new(&files, change))
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?
        .map_err(|error| CmdError::new("failed", error.to_string()))
}

fn written_if_new(
    files: &SettingsFiles,
    change: Change,
) -> Result<AccessibilitySetting, SettingsError> {
    let before = files.read_in_effect()?.accessibility;
    if change.applied_to(before) == before {
        return Ok(before);
    }
    let settings = files.written(Mode::Save, ACCESSIBILITY, &[change.entry()])?;
    Ok(settings.accessibility)
}
