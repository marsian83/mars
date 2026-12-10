use mars_install_proto::DiskEffect;

#[derive(Debug, thiserror::Error)]
#[error("{code:?}: {disk_effect:?}")]
pub struct StepError {
    pub code: StepErrorCode,
    pub disk_effect: DiskEffect,
    pub tool: Option<ToolFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolFailure {
    pub call: String,
    pub exit_code: Option<i32>,
    pub stderr_tail: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepErrorCode {
    DiskChanged,
    ToolFailed,
    VerifyFailed,
    NotEnoughSpace,
    ImageDamaged,
    FirmwareRefused,
    FirmwareRestoreFailed,
    PowerLost,
    Cancelled,
    AnswerRefused,
}
