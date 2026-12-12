use serde::Deserialize;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub firmware: Firmware,
    #[serde(default)]
    pub secure_boot: bool,
    pub disks: Vec<Disk>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Firmware {
    Uefi,
    Bios,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DiskId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disk {
    pub id: DiskId,
    pub path: String,
    pub model: String,
    pub size_bytes: u64,
    pub logical_sector_bytes: u64,
    pub physical_sector_bytes: u64,
    pub sequence: Option<u64>,
    pub transport: Transport,
    pub removable: bool,
    pub signature: Option<Contents>,
    pub partitions: Vec<Partition>,
    pub whole: Availability,
    #[serde(default)]
    pub beside: Vec<BesideOption>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    Nvme,
    Sata,
    Usb,
    Mmc,
    Virtio,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Partition {
    pub path: String,
    pub number: Option<u32>,
    pub start_bytes: u64,
    pub size_bytes: u64,
    pub contents: Contents,
    #[serde(default)]
    pub system: Option<NamedSystem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedSystem {
    pub kind: SystemKind,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemKind {
    Windows,
    Linux,
    Mars,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BesideOption {
    #[serde(flatten)]
    pub kind: BesideKind,
    pub availability: Availability,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BesideKind {
    FreeSpace {
        region: Region,
    },
    Shrink {
        partition: u32,
        min_keep_bytes: u64,
        max_keep_bytes: u64,
        needs_check: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Region {
    pub start_bytes: u64,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Contents {
    Filesystem { fs: String, label: Option<String> },
    Swap { hibernated: bool },
    Luks,
    BitLocker,
    RaidMember,
    FirmwareRaidMember,
    LvmMember,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Availability {
    Available,
    Refused { why: Refusal },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Refusal {
    NotUefi,
    ReadOnly,
    TooSmall { need_bytes: u64, have_bytes: u64 },
    Mounted { device: String, at: String },
    SwapOn { device: String },
    Held { device: String, holder: String },
    Busy { device: String },
    FirmwareRaid { device: String },
    SharedId,
    CantTell { what: String },
    UnalignedStart { device: String },
    Hibernated { device: String },
    Bitlocker { device: String },
    NtfsDirty { device: String },
    MbrTable,
    NoRoom { need_bytes: u64, have_bytes: u64 },
    CantShrinkFs { fs: String },
    CantShrinkEncrypted,
    CantShrinkLvm,
    BtrfsMultiDevice,
    BtrfsDuplicateFsid,
    LinuxHibernated { device: String },
    LinuxUnclean { device: String },
    ForeignXbootldr { device: String },
    NameCollision,
    ShrinkNotChecked,
    HybridMbr,
    DamagedGpt,
    NoTable,
    DynamicDisk,
    NvramNotWritable,
    OnBattery,
    ShrinkCheckFailed { device: String },
    ShrinkCheckStale,
}
