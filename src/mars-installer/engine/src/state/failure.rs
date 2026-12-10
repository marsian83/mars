use mars_install_proto::ErrorCode;
use mars_install_proto::ErrorDetail;
use mars_install_proto::Failure;
use mars_install_proto::Step;

use super::resume::Resume;
use crate::steps::StepError;
use crate::steps::StepErrorCode;
use crate::steps::ToolFailure;

pub(super) fn failure_of(step: Option<Step>, error: StepError, resume: Resume) -> Failure {
    Failure {
        code: error_code(error.code),
        step,
        disk_effect: error.disk_effect,
        detail: error.tool.map(detail_of),
        actions: resume.actions(),
    }
}

pub(super) fn error_code(code: StepErrorCode) -> ErrorCode {
    match code {
        StepErrorCode::DiskChanged => ErrorCode::DiskChanged,
        StepErrorCode::ToolFailed => ErrorCode::ToolFailed,
        StepErrorCode::VerifyFailed => ErrorCode::VerifyFailed,
        StepErrorCode::NotEnoughSpace => ErrorCode::NotEnoughSpace,
        StepErrorCode::ImageDamaged => ErrorCode::ImageDamaged,
        StepErrorCode::FirmwareRefused => ErrorCode::FirmwareRefused,
        StepErrorCode::PowerLost => ErrorCode::PowerLost,
        StepErrorCode::Cancelled => ErrorCode::Cancelled,
        StepErrorCode::AnswerRefused => ErrorCode::AnswerRefused,
    }
}

fn detail_of(tool: ToolFailure) -> ErrorDetail {
    ErrorDetail {
        tool: tool.call,
        exit_code: tool.exit_code,
        stderr_tail: tool.stderr_tail,
    }
}
