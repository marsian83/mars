use crate::steps::StepError;
use crate::steps::ToolFailure;
use crate::steps::checks::Check;
use crate::steps::checks::CheckFailed;

const CHECK_PREFIX: &str = "check:";

pub(super) fn check_failed(failed: CheckFailed) -> StepError {
    let CheckFailed { check, mut error } = failed;
    let mut stderr_tail = Vec::new();
    let mut exit_code = None;
    if let Some(tool) = error.tool.take() {
        stderr_tail.push(tool.call);
        stderr_tail.extend(tool.stderr_tail);
        exit_code = tool.exit_code;
    }
    error.tool = Some(ToolFailure {
        call: format!("{CHECK_PREFIX}{}", check_name(check)),
        exit_code,
        stderr_tail,
    });
    error
}

fn check_name(check: Check) -> String {
    serde_json::to_value(check)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{check:?}"))
}

#[cfg(test)]
mod tests {
    use mars_install_proto::DiskEffect;

    use super::*;
    use crate::steps::StepErrorCode;

    #[test]
    fn the_wire_error_names_the_check_and_keeps_the_tool() {
        let error = StepError {
            code: StepErrorCode::ToolFailed,
            disk_effect: DiskEffect::Untouched,
            tool: Some(ToolFailure {
                call: "/usr/bin/bootctl list".to_owned(),
                exit_code: Some(1),
                stderr_tail: vec!["no loader".to_owned()],
            }),
        };
        let wire = check_failed(CheckFailed {
            check: Check::BootImageCmdline,
            error,
        });
        assert_eq!(wire.code, StepErrorCode::ToolFailed);
        assert_eq!(wire.disk_effect, DiskEffect::Untouched);
        assert_eq!(
            wire.tool,
            Some(ToolFailure {
                call: "check:boot_image_cmdline".to_owned(),
                exit_code: Some(1),
                stderr_tail: vec!["/usr/bin/bootctl list".to_owned(), "no loader".to_owned()],
            })
        );
    }

    #[test]
    fn a_check_without_a_tool_still_names_itself() {
        let error = StepError::new(StepErrorCode::VerifyFailed, DiskEffect::Untouched);
        let wire = check_failed(CheckFailed {
            check: Check::Fstab,
            error,
        });
        assert_eq!(
            wire.tool.map(|tool| tool.call).as_deref(),
            Some("check:fstab")
        );
    }
}
