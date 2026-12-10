use serde::Deserialize;
use serde::Serialize;

use crate::install_state::Progress;
use crate::scan::DiskId;
use crate::scan::Refusal;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ShrinkCheckStatus {
    Running {
        progress: Option<Progress>,
    },
    Done {
        min_keep_bytes: u64,
        max_keep_bytes: u64,
    },
    Failed {
        why: Refusal,
    },
}

#[must_use]
pub fn shrink_check_key(disk: &DiskId, partition: u32) -> String {
    format!("{}/{partition}", disk.0)
}
