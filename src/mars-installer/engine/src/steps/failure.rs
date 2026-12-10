use mars_install_proto::Check;
use mars_install_proto::DiskChange;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::ErrorDetail;
use mars_install_proto::FailureReason;
use mars_install_proto::InstallKind;
use mars_install_proto::UnfinishedAction;

use super::StepError;
use crate::runner::RunError;
use crate::runner::ToolCall;
use crate::runner::ToolOutput;

const STDERR_TAIL_LINES: usize = 5;

impl StepError {
    pub(crate) fn new(code: ErrorCode, disk_effect: DiskEffect) -> Self {
        Self {
            code,
            disk_effect,
            detail: None,
        }
    }

    pub(crate) fn tool_failed(
        call: &ToolCall<'_>,
        output: &ToolOutput,
        effect: DiskEffect,
    ) -> Self {
        Self {
            code: ErrorCode::ToolFailed,
            disk_effect: effect,
            detail: Some(ErrorDetail {
                tool: Some(call.to_string()),
                exit_code: Some(output.exit_code),
                stderr_tail: stderr_tail(&output.stderr),
                ..ErrorDetail::default()
            }),
        }
    }

    pub(crate) fn could_not_run(call: &ToolCall<'_>, error: &RunError, effect: DiskEffect) -> Self {
        Self {
            code: ErrorCode::ToolFailed,
            disk_effect: effect,
            detail: Some(ErrorDetail {
                tool: Some(call.to_string()),
                stderr_tail: vec![error.to_string()],
                ..ErrorDetail::default()
            }),
        }
    }

    pub(crate) fn with_code(self, code: ErrorCode) -> Self {
        Self { code, ..self }
    }

    pub(crate) fn because(mut self, reason: FailureReason) -> Self {
        self.detail_mut().reason = Some(reason);
        self
    }

    pub(crate) fn with_line(mut self, line: impl Into<String>) -> Self {
        self.detail_mut().stderr_tail.push(line.into());
        self
    }

    pub(crate) fn of_check(mut self, check: Check) -> Self {
        self.detail_mut().check = Some(check);
        self
    }

    pub(crate) fn detail_mut(&mut self) -> &mut ErrorDetail {
        self.detail.get_or_insert_with(ErrorDetail::default)
    }
}

pub(crate) fn erased_and_unfinished() -> DiskEffect {
    DiskEffect::left_unfinished(InstallKind::WholeDisk)
}

pub(crate) fn complete_but_not_started() -> DiskEffect {
    DiskEffect::Unfinished {
        next_boot_offers: vec![UnfinishedAction::Finish, UnfinishedAction::Leave],
    }
}

pub(crate) fn startup_order_may_have_changed() -> DiskEffect {
    DiskEffect::ChangedSafely {
        changes: vec![DiskChange::StartupOrderMayHaveChanged],
    }
}

fn stderr_tail(stderr: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let start = lines.len().saturating_sub(STDERR_TAIL_LINES);
    lines[start..]
        .iter()
        .map(|line| (*line).to_owned())
        .collect()
}
