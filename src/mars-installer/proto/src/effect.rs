use serde::Deserialize;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum DiskEffect {
    Untouched,
    RolledBack,
    ChangedSafely {
        changes: Vec<DiskChange>,
    },
    Unfinished {
        next_boot_offers: Vec<UnfinishedAction>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum DiskChange {
    PartitionTableWritten {
        disk: String,
    },
    PartitionCreated {
        partuuid: String,
    },
    PartitionShrunk {
        partuuid: String,
        from_bytes: u64,
        to_bytes: u64,
    },
    FilesystemShrunk {
        partuuid: String,
        from_bytes: u64,
        to_bytes: u64,
    },
    FileAddedToEsp {
        path: String,
    },
    FirmwareEntryAdded {
        number: u16,
    },
    StartupFilesWritten,
    SystemSetAside {
        kept_as: String,
    },
    NeighbourUnverified {
        partuuid: String,
    },
    FilesystemRepaired {
        partuuid: String,
    },
    StartupOrderMayHaveChanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnfinishedAction {
    InstallAgain,
    Remove,
    Finish,
    Leave,
    Forget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    WholeDisk,
    Beside,
}

impl DiskEffect {
    #[must_use]
    pub fn left_unfinished(kind: InstallKind) -> Self {
        let next_boot_offers = match kind {
            InstallKind::WholeDisk => vec![UnfinishedAction::InstallAgain, UnfinishedAction::Leave],
            InstallKind::Beside => vec![
                UnfinishedAction::InstallAgain,
                UnfinishedAction::Remove,
                UnfinishedAction::Leave,
            ],
        };
        Self::Unfinished { next_boot_offers }
    }
}
