use serde::Deserialize;
use serde::Serialize;

use crate::install_state::Progress;
use crate::scan::Refusal;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ShrinkCheckStatus {
    Running {
        progress: Progress,
    },
    Clean {
        min_keep_bytes: u64,
        max_keep_bytes: u64,
    },
    Refused {
        why: Refusal,
    },
}
