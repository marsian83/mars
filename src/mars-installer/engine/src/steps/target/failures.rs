use std::io;

use mars_install_proto::DiskEffect;

use super::entries::EntryError;
use crate::steps::StepError;
use crate::steps::StepErrorCode;

pub(crate) fn target_file_failed(error: &EntryError, effect: &DiskEffect) -> StepError {
    StepError::new(StepErrorCode::ToolFailed, effect.clone()).about(format!(
        "{} in the installed system: {}",
        error.path, error.source
    ))
}

pub(crate) fn host_file_failed(path: &str, error: &io::Error, effect: &DiskEffect) -> StepError {
    StepError::new(StepErrorCode::ToolFailed, effect.clone())
        .about(format!("{path} on the live system: {error}"))
}

pub(crate) fn not_as_planned(action: &str, why: &str, effect: &DiskEffect) -> StepError {
    StepError::new(StepErrorCode::VerifyFailed, effect.clone()).about(format!("{action}: {why}"))
}
