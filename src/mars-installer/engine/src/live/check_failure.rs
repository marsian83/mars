use mars_install_proto::ErrorDetail;

use crate::steps::StepError;
use crate::steps::checks::CheckFailed;

pub(super) fn check_failed(failed: CheckFailed) -> StepError {
    let CheckFailed { check, mut error } = failed;
    let detail = error.detail.get_or_insert_with(ErrorDetail::default);
    detail.check = Some(check);
    error
}

#[cfg(test)]
mod tests {
    use mars_install_proto::Check;
    use mars_install_proto::DiskEffect;
    use mars_install_proto::ErrorCode;

    use super::*;

    #[test]
    fn the_wire_error_names_the_check_and_keeps_the_tool() {
        let error = StepError {
            code: ErrorCode::ToolFailed,
            disk_effect: DiskEffect::Untouched,
            detail: Some(ErrorDetail {
                tool: Some("/usr/bin/bootctl list".to_owned()),
                exit_code: Some(1),
                stderr_tail: vec!["no loader".to_owned()],
                ..ErrorDetail::default()
            }),
        };
        let wire = check_failed(CheckFailed {
            check: Check::BootImageCmdline,
            error,
        });
        assert_eq!(wire.code, ErrorCode::ToolFailed);
        assert_eq!(wire.disk_effect, DiskEffect::Untouched);
        assert_eq!(
            wire.detail,
            Some(ErrorDetail {
                check: Some(Check::BootImageCmdline),
                tool: Some("/usr/bin/bootctl list".to_owned()),
                exit_code: Some(1),
                stderr_tail: vec!["no loader".to_owned()],
                ..ErrorDetail::default()
            })
        );
    }

    #[test]
    fn a_check_without_a_tool_still_names_itself() {
        let error = StepError::new(ErrorCode::VerifyFailed, DiskEffect::Untouched);
        let wire = check_failed(CheckFailed {
            check: Check::Fstab,
            error,
        });
        assert_eq!(
            wire.detail.and_then(|detail| detail.check),
            Some(Check::Fstab)
        );
    }
}
