use std::process::Command;

use super::SealError;

pub(super) fn run_tool(tool: &'static str, command: &mut Command) -> Result<(), SealError> {
    let status = command
        .status()
        .map_err(|source| SealError::Tool { tool, source })?;
    if status.success() {
        Ok(())
    } else {
        Err(SealError::ToolFailed { tool, status })
    }
}
