use serde::Deserialize;
use serde::Serialize;

use crate::effect::UnfinishedAction;
use crate::scan::DiskId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnfinishedInstall {
    pub disk: DiskId,
    pub model: String,
    pub stage: UnfinishedStage,
    pub offers: Vec<UnfinishedAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnfinishedStage {
    NothingChanged,
    ShrinkInterrupted,
    ShrunkOnly,
    Partial,
    Complete,
}
