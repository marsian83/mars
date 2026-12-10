use mars_install_proto::DiskEffect;
use mars_install_proto::UnfinishedAction;

use super::StepError;
use super::StepErrorCode;
use super::ToolFailure;
use crate::runner::RunError;
use crate::runner::ToolCall;
use crate::runner::ToolOutput;

const STDERR_TAIL_LINES: usize = 5;

impl StepError {
    pub(crate) fn new(code: StepErrorCode, disk_effect: DiskEffect) -> Self {
        Self {
            code,
            disk_effect,
            tool: None,
        }
    }

    pub(crate) fn tool_failed(
        call: &ToolCall<'_>,
        output: &ToolOutput,
        effect: DiskEffect,
    ) -> Self {
        Self {
            code: StepErrorCode::ToolFailed,
            disk_effect: effect,
            tool: Some(ToolFailure {
                call: call.to_string(),
                exit_code: Some(output.exit_code),
                stderr_tail: stderr_tail(&output.stderr),
            }),
        }
    }

    pub(crate) fn could_not_run(call: &ToolCall<'_>, error: &RunError, effect: DiskEffect) -> Self {
        Self {
            code: StepErrorCode::ToolFailed,
            disk_effect: effect,
            tool: Some(ToolFailure {
                call: call.to_string(),
                exit_code: None,
                stderr_tail: vec![error.to_string()],
            }),
        }
    }

    pub(crate) fn about(mut self, what: String) -> Self {
        self.tool = Some(ToolFailure {
            call: what,
            exit_code: None,
            stderr_tail: Vec::new(),
        });
        self
    }
}

pub(crate) fn erased_and_unfinished() -> DiskEffect {
    DiskEffect::Unfinished {
        next_boot_offers: vec![UnfinishedAction::InstallAgain, UnfinishedAction::Leave],
    }
}

pub(crate) fn complete_but_not_started() -> DiskEffect {
    DiskEffect::Unfinished {
        next_boot_offers: vec![UnfinishedAction::Finish, UnfinishedAction::Leave],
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
