use tokio::task::{self, JoinError};

use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::{
    ACCESSIBILITY, ACCESSIBILITY_REDUCE_MOTION, AccessibilitySetting, Entry, SettingsError,
};
use crate::modules::theme::trial::{Mode, SettingsFiles};

pub(super) async fn chosen_in(
    files: &SettingsFiles,
) -> Result<Result<AccessibilitySetting, SettingsError>, JoinError> {
    let files = files.clone();
    task::spawn_blocking(move || Ok(files.read_in_effect()?.accessibility)).await
}

pub(super) async fn saved(
    files: &SettingsFiles,
    asked: AccessibilitySetting,
) -> Result<AccessibilitySetting, CmdError> {
    let files = files.clone();
    task::spawn_blocking(move || written_if_new(&files, asked))
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?
        .map_err(|error| CmdError::new("failed", error.to_string()))
}

fn written_if_new(
    files: &SettingsFiles,
    asked: AccessibilitySetting,
) -> Result<AccessibilitySetting, SettingsError> {
    if files.read_in_effect()?.accessibility == asked {
        return Ok(asked);
    }
    let reduce_motion = if asked.reduce_motion {
        Entry::Flag(true)
    } else {
        Entry::Absent
    };
    let entries = [(ACCESSIBILITY_REDUCE_MOTION, reduce_motion)];
    let settings = files.written(Mode::Save, ACCESSIBILITY, &entries)?;
    Ok(settings.accessibility)
}
