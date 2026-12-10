use serde::Deserialize;
use serde::Serialize;

use crate::secret::Secret;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RepairAction {
    Unlock { secret: Secret },
    FixStartup,
    UndoToSnapshot { snapshot: u32 },
    ReinstallKeepFiles,
}
