use std::collections::HashMap;

use mars_install_proto::Contents;

use super::ScanError;
use super::TOOL_TIMEOUT;
use super::lsblk::BlockNode;
use crate::runner::Runner;
use crate::runner::ToolCall;

const BLKID: &str = "/usr/bin/blkid";
const NOTHING_FOUND: i32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Signature {
    PartitionTable,
    Contents(Contents),
    Nothing,
}

pub(super) struct Probes<'tree> {
    pub(super) disk: Option<Signature>,
    pub(super) partitions: Vec<(&'tree BlockNode, Option<Signature>)>,
}

pub(super) async fn probe_disk<'tree, R: Runner>(
    runner: &R,
    disk: &'tree BlockNode,
) -> Result<Probes<'tree>, ScanError> {
    let disk_signature = probe(runner, &disk.path).await?;
    let mut partitions = Vec::new();
    for node in disk.partitions() {
        partitions.push((node, probe(runner, &node.path).await?));
    }
    Ok(Probes {
        disk: disk_signature,
        partitions,
    })
}

async fn probe<R: Runner>(runner: &R, device: &str) -> Result<Option<Signature>, ScanError> {
    let call = ToolCall::new(BLKID, &["-p", "-o", "export", device], TOOL_TIMEOUT);
    let output = runner.run(&call).await?;
    let complained = !output.stderr.is_empty();
    Ok(match output.exit_code {
        0 if !complained => Some(signature_from_export(&String::from_utf8_lossy(
            &output.stdout,
        ))),
        NOTHING_FOUND if !complained => Some(Signature::Nothing),
        _ => None,
    })
}

pub(super) fn signature_from_export(export: &str) -> Signature {
    let fields: HashMap<&str, String> = export
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key, unescaped(value)))
        .collect();
    let Some(kind) = fields.get("TYPE") else {
        return if fields.contains_key("PTTYPE") {
            Signature::PartitionTable
        } else {
            Signature::Contents(Contents::Unknown)
        };
    };
    let usage = fields.get("USAGE").map(String::as_str);
    Signature::Contents(match kind.as_str() {
        "crypto_LUKS" => Contents::Luks,
        "BitLocker" => Contents::BitLocker,
        "linux_raid_member" => Contents::RaidMember,
        "LVM2_member" => Contents::LvmMember,
        "swap" => Contents::Swap { hibernated: false },
        "swsuspend" => Contents::Swap { hibernated: true },
        firmware if firmware.ends_with("_raid_member") => Contents::FirmwareRaidMember,
        _ if usage == Some("raid") => Contents::FirmwareRaidMember,
        fs if usage == Some("filesystem") => Contents::Filesystem {
            fs: fs.to_owned(),
            label: fields.get("LABEL").cloned(),
        },
        _ => Contents::Unknown,
    })
}

fn unescaped(value: &str) -> String {
    let mut plain = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        match character {
            '\\' => plain.extend(characters.next()),
            other => plain.push(other),
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_filesystem_with_its_label() {
        let export = "DEVNAME=/dev/sda2\nLABEL=My\\ Files\\\\2\nTYPE=ext4\nUSAGE=filesystem\n";
        assert_eq!(
            signature_from_export(export),
            Signature::Contents(Contents::Filesystem {
                fs: "ext4".to_owned(),
                label: Some("My Files\\2".to_owned())
            })
        );
    }

    #[test]
    fn a_hibernation_image_in_swap_is_named() {
        assert_eq!(
            signature_from_export("TYPE=swsuspend\nUSAGE=other\n"),
            Signature::Contents(Contents::Swap { hibernated: true })
        );
    }

    #[test]
    fn a_disk_with_only_a_table_has_a_table() {
        assert_eq!(
            signature_from_export("PTUUID=0b8c1c3e\nPTTYPE=gpt\n"),
            Signature::PartitionTable
        );
    }

    #[test]
    fn every_firmware_raid_kind_is_firmware_raid() {
        for kind in [
            "isw_raid_member",
            "nvidia_raid_member",
            "jmicron_raid_member",
            "new_raid",
        ] {
            let export = format!("TYPE={kind}\nUSAGE=raid\n");
            assert_eq!(
                signature_from_export(&export),
                Signature::Contents(Contents::FirmwareRaidMember)
            );
        }
        assert_eq!(
            signature_from_export("TYPE=linux_raid_member\nUSAGE=raid\n"),
            Signature::Contents(Contents::RaidMember)
        );
    }

    #[test]
    fn bitlocker_is_never_a_plain_filesystem() {
        assert_eq!(
            signature_from_export("TYPE=BitLocker\nUSAGE=crypto\n"),
            Signature::Contents(Contents::BitLocker)
        );
    }
}
