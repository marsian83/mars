pub(crate) const ESP_TYPE: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
pub(crate) const XBOOTLDR_TYPE: &str = "bc13c2ff-59e6-4262-a352-b275fd6f7172";
pub(crate) const MARS_BOOT_NAME: &str = "mars-boot";
const MSR_TYPE: &str = "e3c9e316-0b5c-4db8-817d-f92df00215ae";
const WINDOWS_DATA_TYPE: &str = "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7";
const WINDOWS_RECOVERY_TYPE: &str = "de94bba4-06d1-4d40-a16a-bfd50179d6ac";
const LDM_METADATA_TYPE: &str = "5808c8aa-7e8f-42e0-85d2-e1e90434cfb3";
const LDM_DATA_TYPE: &str = "af9b60a0-1431-4f62-bc68-3311714a69ad";
const STORAGE_SPACES_TYPE: &str = "e75caf8f-f680-4cee-afa3-b001e56efc2d";
const LINUX_SWAP_TYPE: &str = "0657fd6d-a4ab-43c4-84e5-0933c84b4f4f";
const LINUX_RAID_TYPE: &str = "a19d880f-05fc-4d3b-a006-743f0f84911e";
const LINUX_LVM_TYPE: &str = "e6d6d379-f507-44c2-a23c-238f2a3df928";
const LINUX_LUKS_TYPE: &str = "ca7d7ccb-63ed-4c53-861c-1742536059cc";
const NO_DRIVE_LETTER: u64 = 1 << 63;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PartKind {
    Esp,
    Msr,
    WindowsRecovery,
    WindowsData,
    Xbootldr,
    Dynamic,
    LinuxSwap,
    LinuxRaid,
    LinuxLvm,
    LinuxLuks,
    Other,
}

pub(crate) fn classify(type_guid: &str, attributes: u64) -> PartKind {
    match type_guid {
        ESP_TYPE => PartKind::Esp,
        XBOOTLDR_TYPE => PartKind::Xbootldr,
        MSR_TYPE => PartKind::Msr,
        WINDOWS_RECOVERY_TYPE => PartKind::WindowsRecovery,
        WINDOWS_DATA_TYPE if attributes & NO_DRIVE_LETTER != 0 => PartKind::WindowsRecovery,
        WINDOWS_DATA_TYPE => PartKind::WindowsData,
        LDM_METADATA_TYPE | LDM_DATA_TYPE | STORAGE_SPACES_TYPE => PartKind::Dynamic,
        LINUX_SWAP_TYPE => PartKind::LinuxSwap,
        LINUX_RAID_TYPE => PartKind::LinuxRaid,
        LINUX_LVM_TYPE => PartKind::LinuxLvm,
        LINUX_LUKS_TYPE => PartKind::LinuxLuks,
        _ => PartKind::Other,
    }
}
