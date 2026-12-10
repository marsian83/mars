use std::io;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;

use super::entries::EntryError;
use crate::steps::StepError;

pub(crate) fn target_file_failed(error: &EntryError, effect: &DiskEffect) -> StepError {
    StepError::new(ErrorCode::ToolFailed, effect.clone())
        .because(FailureReason::TargetFile)
        .with_line(format!("{}: {}", error.path, error.source))
}

pub(crate) fn host_file_failed(path: &str, error: &io::Error, effect: &DiskEffect) -> StepError {
    StepError::new(ErrorCode::ToolFailed, effect.clone())
        .because(FailureReason::LiveFile)
        .with_line(format!("{path}: {error}"))
}

pub(crate) fn not_as_planned(action: &str, why: &str, effect: &DiskEffect) -> StepError {
    StepError::new(ErrorCode::VerifyFailed, effect.clone())
        .because(FailureReason::ReadBackDiffers)
        .with_line(format!("{action}: {why}"))
}
