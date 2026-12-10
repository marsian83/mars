use std::collections::BTreeMap;

use serde::Deserialize;
use serde::Serialize;

const DEFAULT_SECTOR_BYTES: u32 = 512;
const SERIAL_PREFIX: &str = "vmtest-";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FixtureSpec {
    pub(crate) disks: Vec<DiskSpec>,
    #[serde(default)]
    pub(crate) script: Option<String>,
    #[serde(default)]
    pub(crate) env: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) firmware: FirmwareKind,
    #[serde(default)]
    pub(crate) standins: Vec<String>,
    #[serde(default)]
    pub(crate) neighbours: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DiskSpec {
    pub(crate) name: String,
    pub(crate) size: String,
    #[serde(default)]
    pub(crate) bus: Bus,
    #[serde(default = "default_sector")]
    pub(crate) logical_sector: u32,
    #[serde(default = "default_sector")]
    pub(crate) physical_sector: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Bus {
    #[default]
    Virtio,
    Nvme,
    Sata,
    Usb,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FirmwareKind {
    #[default]
    Plain,
    SetupMode,
}

impl DiskSpec {
    pub(crate) fn serial(&self) -> String {
        format!("{SERIAL_PREFIX}{}", self.name)
    }

    pub(crate) fn variable(&self) -> String {
        format!("DISK_{}", self.name.to_ascii_uppercase())
    }
}

impl FixtureSpec {
    pub(crate) fn disk(&self, name: &str) -> Option<&DiskSpec> {
        self.disks.iter().find(|disk| disk.name == name)
    }
}

fn default_sector() -> u32 {
    DEFAULT_SECTOR_BYTES
}
