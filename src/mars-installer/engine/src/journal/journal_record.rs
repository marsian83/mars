use std::fmt;

use mars_efi::FirmwareSnapshot;
use mars_install_proto::PlanBody;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use super::EspWritten;
use crate::units;

pub const JOURNAL_FORMAT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InstallId(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Preflight,
    ShrinkPlanned,
    ShrinkRunning,
    ShrinkChecked,
    ShrinkFsDone,
    ShrinkDone,
    PartitionsPlanned,
    Formatting,
    Formatted,
    Writing,
    Applying,
    Boot,
    Checked,
    EntryWriting,
    EntryWritten,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepName {
    Preflight,
    Shrink,
    Partition,
    FormatAndOpen,
    WriteImage,
    Keys,
    ApplyAnswers,
    MachinePackages,
    BootSetup,
    Checks,
    FirmwareEntry,
    Finalize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalRecord {
    pub format: u32,
    pub install_id: InstallId,
    pub iso_build: String,
    pub plan: PlanBody,
    pub plan_digest: String,
    pub firmware: Option<FirmwareSnapshot>,
    pub phase: Phase,
    pub finished: Vec<StepName>,
    #[serde(default)]
    pub windows_esp: Option<EspWritten>,
}

impl InstallId {
    #[must_use]
    pub fn random() -> Self {
        Self(units::hex(Uuid::new_v4().as_bytes()))
    }
}

impl fmt::Display for InstallId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
