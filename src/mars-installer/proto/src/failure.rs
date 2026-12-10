use serde::Deserialize;
use serde::Serialize;

use crate::effect::DiskEffect;
use crate::install_state::Step;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub code: ErrorCode,
    pub step: Option<Step>,
    pub disk_effect: DiskEffect,
    pub detail: Option<ErrorDetail>,
    pub actions: Vec<ErrorAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    DiskChanged,
    ToolFailed,
    VerifyFailed,
    NotEnoughSpace,
    ImageDamaged,
    FirmwareRefused,
    PowerLost,
    Cancelled,
    AnswerRefused,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorDetail {
    pub tool: String,
    pub exit_code: Option<i32>,
    pub stderr_tail: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorAction {
    Retry,
    Cancel,
    Repair,
    SaveLog,
}
