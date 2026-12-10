use std::fmt::Write;

use mars_install_proto::BootPlace;
use mars_install_proto::PartitionRole;
use mars_install_proto::PlanBody;
use mars_install_proto::PlannedPartition;
use mars_install_proto::PlannedShrink;

use super::swap::SwapFile;
use crate::steps::format::MAPPER_NAME;
use crate::steps::nodes;
use crate::steps::target_mounts::MOUNT_OPTIONS;
use crate::steps::target_mounts::SUBVOLUMES;
use crate::table::GptEntry;

pub const ESP_MOUNT_POINT: &str = "/efi";
pub const XBOOTLDR_MOUNT_POINT: &str = "/boot";
pub const SWAP_FILE: &str = "/swap/swapfile";
pub const ESP_OPTIONS: &str = "umask=0077,noauto,x-systemd.automount,x-systemd.idle-timeout=1min";
pub const BOOT_STATE_MOUNT_POINT: &str = "/var/lib/mars-boot";
const NO_GPT_AUTO: [&str; 2] = ["systemd.gpt_auto=0", "rd.systemd.gpt_auto=0"];
const QUIET_BOOT: [&str; 2] = ["quiet", "splash"];
const UNLOCK_OPTIONS: &str = "tries=0";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Encryption {
    Luks { uuid: String },
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EspPlace {
    Ours,
    Windows { partuuid: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledDisk {
    pub disk_path: String,
    pub logical_sector_bytes: u64,
    pub boot: PlannedPartition,
    pub root: PlannedPartition,
    pub encryption: Encryption,
    pub esp: EspPlace,
    pub kept: Vec<GptEntry>,
    pub shrink: Option<PlannedShrink>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LayoutError {
    #[error("the plan has no {0:?} partition")]
    Missing(PartitionRole),
    #[error("the plan has more than one {0:?} partition")]
    Several(PartitionRole),
    #[error("the plan encrypts but names no LUKS UUID")]
    NoLuksUuid,
}

impl EspPlace {
    #[must_use]
    pub fn of(plan: &PlanBody) -> Self {
        match plan.beside.as_ref().map(|beside| &beside.boot) {
            Some(BootPlace::WindowsEsp { partuuid, .. }) => Self::Windows {
                partuuid: partuuid.clone(),
            },
            Some(BootPlace::OwnEsp) | None => Self::Ours,
        }
    }

    #[must_use]
    pub fn boot_role(&self) -> PartitionRole {
        match self {
            Self::Ours => PartitionRole::Esp,
            Self::Windows { .. } => PartitionRole::Xbootldr,
        }
    }

    #[must_use]
    pub fn boot_mount_point(&self) -> &'static str {
        match self {
            Self::Ours => ESP_MOUNT_POINT,
            Self::Windows { .. } => XBOOTLDR_MOUNT_POINT,
        }
    }
}

#[must_use]
pub fn firmware_esp_partuuid(plan: &PlanBody) -> Option<String> {
    match EspPlace::of(plan) {
        EspPlace::Windows { partuuid } => Some(partuuid),
        EspPlace::Ours => only_partition(plan, PartitionRole::Esp)
            .ok()
            .map(|partition| partition.partuuid),
    }
}

impl InstalledDisk {
    pub fn from_plan(
        plan: &PlanBody,
        logical_sector_bytes: u64,
        kept: Vec<GptEntry>,
    ) -> Result<Self, LayoutError> {
        let encryption = match (plan.encrypt, &plan.luks_uuid) {
            (true, Some(uuid)) => Encryption::Luks { uuid: uuid.clone() },
            (true, None) => return Err(LayoutError::NoLuksUuid),
            (false, _) => Encryption::Off,
        };
        let esp = EspPlace::of(plan);
        Ok(Self {
            disk_path: plan.path.clone(),
            logical_sector_bytes,
            boot: only_partition(plan, esp.boot_role())?,
            root: only_partition(plan, PartitionRole::Root)?,
            encryption,
            esp,
            kept,
            shrink: plan
                .beside
                .as_ref()
                .and_then(|beside| beside.shrink.clone()),
        })
    }

    #[must_use]
    pub fn root_device(&self) -> String {
        match self.encryption {
            Encryption::Luks { .. } => nodes::mapper_path(MAPPER_NAME),
            Encryption::Off => self.root_partition_device(),
        }
    }

    #[must_use]
    pub fn root_partition_device(&self) -> String {
        nodes::partuuid_path(&self.root.partuuid)
    }

    #[must_use]
    pub fn boot_device(&self) -> String {
        nodes::partuuid_path(&self.boot.partuuid)
    }

    #[must_use]
    pub fn esp_partuuid(&self) -> &str {
        match &self.esp {
            EspPlace::Ours => &self.boot.partuuid,
            EspPlace::Windows { partuuid } => partuuid,
        }
    }

    #[must_use]
    pub fn esp_device(&self) -> String {
        nodes::partuuid_path(self.esp_partuuid())
    }

    #[must_use]
    pub fn kernel_cmdline(&self) -> String {
        let mut words = match &self.encryption {
            Encryption::Luks { uuid } => vec![
                format!("rd.luks.name={uuid}={MAPPER_NAME}"),
                format!("rd.luks.options={uuid}={UNLOCK_OPTIONS}"),
                format!("root={}", nodes::mapper_path(MAPPER_NAME)),
            ],
            Encryption::Off => vec![format!("root=PARTUUID={}", self.root.partuuid)],
        };
        words.push("rootflags=subvol=@".to_owned());
        words.push("rw".to_owned());
        words.extend(NO_GPT_AUTO.iter().map(|word| (*word).to_owned()));
        words.extend(QUIET_BOOT.iter().map(|word| (*word).to_owned()));
        words.join(" ")
    }

    #[must_use]
    pub fn fstab(&self, swap: Option<SwapFile>) -> String {
        let source = match self.encryption {
            Encryption::Luks { .. } => nodes::mapper_path(MAPPER_NAME),
            Encryption::Off => format!("PARTUUID={}", self.root.partuuid),
        };
        let mut table = String::new();
        for subvolume in SUBVOLUMES {
            writeln!(
                table,
                "{source}\t/{}\tbtrfs\t{MOUNT_OPTIONS},subvol={}\t0 0",
                subvolume.mount_point, subvolume.name
            )
            .expect("writing to a String never fails");
        }
        writeln!(
            table,
            "PARTUUID={}\t{ESP_MOUNT_POINT}\tvfat\t{ESP_OPTIONS}\t0 2",
            self.esp_partuuid()
        )
        .expect("writing to a String never fails");
        if let EspPlace::Windows { .. } = self.esp {
            writeln!(
                table,
                "PARTUUID={}\t{XBOOTLDR_MOUNT_POINT}\tvfat\t{ESP_OPTIONS}\t0 2",
                self.boot.partuuid
            )
            .expect("writing to a String never fails");
        }
        if swap.is_some() {
            writeln!(table, "{SWAP_FILE}\tnone\tswap\tdefaults\t0 0")
                .expect("writing to a String never fails");
        }
        table
    }

    #[must_use]
    pub fn encrypts(&self) -> bool {
        matches!(self.encryption, Encryption::Luks { .. })
    }
}

pub fn fstab_holds_every_line(fstab: &str, planned: &str) -> Result<(), String> {
    let present: Vec<Vec<&str>> = fstab.lines().map(fstab_fields).collect();
    match planned
        .lines()
        .find(|line| !present.contains(&fstab_fields(line)))
    {
        Some(missing) => Err(format!("it lacks {missing:?}")),
        None => Ok(()),
    }
}

fn fstab_fields(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

fn only_partition(plan: &PlanBody, role: PartitionRole) -> Result<PlannedPartition, LayoutError> {
    let mut with_role = plan
        .partitions
        .iter()
        .filter(|planned| planned.role == role);
    let first = with_role.next().ok_or(LayoutError::Missing(role))?;
    if with_role.next().is_some() {
        return Err(LayoutError::Several(role));
    }
    Ok(first.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn partition(number: u32, role: PartitionRole, partuuid: &str) -> PlannedPartition {
        PlannedPartition {
            number,
            role,
            start_bytes: 0,
            size_bytes: 0,
            type_guid: String::new(),
            name: String::new(),
            partuuid: partuuid.to_owned(),
            no_auto: false,
        }
    }

    fn disk(encryption: Encryption) -> InstalledDisk {
        InstalledDisk {
            disk_path: "/dev/vda".to_owned(),
            logical_sector_bytes: 512,
            boot: partition(
                1,
                PartitionRole::Esp,
                "e5e5e5e5-0000-4000-8000-000000000001",
            ),
            root: partition(
                2,
                PartitionRole::Root,
                "a0a0a0a0-0000-4000-8000-000000000002",
            ),
            encryption,
            esp: EspPlace::Ours,
            kept: Vec::new(),
            shrink: None,
        }
    }

    #[test]
    fn the_command_line_unlocks_with_endless_tries_and_no_gpt_auto() {
        let uuid = "5f1c1a52-3b9e-4c55-9a0e-2f63a3b1c0de";
        let encrypted = disk(Encryption::Luks {
            uuid: uuid.to_owned(),
        });
        assert_eq!(
            encrypted.kernel_cmdline(),
            format!(
                "rd.luks.name={uuid}=root rd.luks.options={uuid}=tries=0 root=/dev/mapper/root rootflags=subvol=@ rw systemd.gpt_auto=0 rd.systemd.gpt_auto=0 quiet splash"
            )
        );
        assert_eq!(
            disk(Encryption::Off).kernel_cmdline(),
            "root=PARTUUID=a0a0a0a0-0000-4000-8000-000000000002 rootflags=subvol=@ rw systemd.gpt_auto=0 rd.systemd.gpt_auto=0 quiet splash"
        );
    }

    #[test]
    fn beside_windows_the_esp_is_windows_and_our_boot_files_sit_on_the_xbootldr() {
        let windows_esp = "b1b1b1b1-0000-4000-8000-000000000003";
        let mut shared = disk(Encryption::Off);
        shared.boot.role = PartitionRole::Xbootldr;
        shared.esp = EspPlace::Windows {
            partuuid: windows_esp.to_owned(),
        };
        assert_eq!(shared.esp_partuuid(), windows_esp);
        assert_eq!(shared.esp.boot_mount_point(), XBOOTLDR_MOUNT_POINT);
        let fstab = shared.fstab(None);
        assert!(fstab.contains(&format!(
            "PARTUUID={windows_esp}\t/efi\tvfat\t{ESP_OPTIONS}\t0 2\n"
        )));
        assert!(fstab.contains(&format!(
            "PARTUUID=e5e5e5e5-0000-4000-8000-000000000001\t/boot\tvfat\t{ESP_OPTIONS}\t0 2\n"
        )));
        assert_eq!(
            disk(Encryption::Off).esp.boot_mount_point(),
            ESP_MOUNT_POINT
        );
    }

    #[test]
    fn a_used_fstab_may_hold_more_lines_but_not_fewer() {
        let planned = disk(Encryption::Off).fstab(None);
        let spaced = planned.replace('\t', "  ");
        let with_a_data_disk =
            format!("{spaced}# data\nUUID=d0d0 /data ext4 defaults,nofail 0 2\n");
        assert_eq!(fstab_holds_every_line(&with_a_data_disk, &planned), Ok(()));
        let without_home: String = planned
            .lines()
            .filter(|line| !line.contains("subvol=@home"))
            .fold(String::new(), |mut text, line| {
                text.push_str(line);
                text.push('\n');
                text
            });
        assert!(fstab_holds_every_line(&without_home, &planned).is_err());
        let other_options = planned.replace("compress=zstd:1", "compress=zstd:3");
        assert!(fstab_holds_every_line(&other_options, &planned).is_err());
    }
}
