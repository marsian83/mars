use serde::Deserialize;

use super::DeviceNumber;
use super::ScanError;
use super::TOOL_TIMEOUT;
use crate::runner::LSBLK;
use crate::runner::Runner;
use crate::runner::ToolCall;

const COLUMNS: &str = "NAME,KNAME,PATH,TYPE,SIZE,START,RO,RM,TRAN,MODEL,SERIAL,WWN,LOG-SEC,PHY-SEC,PARTN,UUID,LABEL,MOUNTPOINTS,MAJ:MIN,DISK-SEQ";
const NOT_TARGET_PREFIXES: [&str; 4] = ["zram", "ram", "nbd", "loop"];
const NOT_TARGET_SUFFIXES: [&str; 3] = ["boot0", "boot1", "rpmb"];
const SYSFS_SECTOR_BYTES: u64 = 512;

#[derive(Debug, Deserialize)]
struct LsblkOutput {
    blockdevices: Vec<BlockNode>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct BlockNode {
    pub(super) name: String,
    pub(super) kname: String,
    pub(super) path: String,
    #[serde(rename = "type")]
    pub(super) kind: String,
    pub(super) size: u64,
    pub(super) start: Option<u64>,
    pub(super) ro: bool,
    pub(super) rm: bool,
    pub(super) tran: Option<String>,
    pub(super) model: Option<String>,
    pub(super) serial: Option<String>,
    pub(super) wwn: Option<String>,
    #[serde(rename = "log-sec")]
    pub(super) logical_sector: u64,
    #[serde(rename = "phy-sec")]
    pub(super) physical_sector: u64,
    pub(super) partn: Option<u32>,
    pub(super) uuid: Option<String>,
    pub(super) label: Option<String>,
    #[serde(default)]
    pub(super) mountpoints: Vec<Option<String>>,
    #[serde(rename = "maj:min")]
    pub(super) device_number: DeviceNumber,
    #[serde(rename = "disk-seq")]
    pub(super) disk_seq: Option<u64>,
    #[serde(default)]
    pub(super) children: Vec<BlockNode>,
}

impl BlockNode {
    pub(super) fn descendants(&self) -> impl Iterator<Item = &BlockNode> {
        let mut pending: Vec<&BlockNode> = self.children.iter().collect();
        std::iter::from_fn(move || {
            let node = pending.pop()?;
            pending.extend(node.children.iter());
            Some(node)
        })
    }

    pub(super) fn start_bytes(&self) -> Option<u64> {
        self.start?.checked_mul(SYSFS_SECTOR_BYTES)
    }

    pub(super) fn kernel_path(&self) -> String {
        format!("/dev/{}", self.kname)
    }

    pub(super) fn is_partition(&self) -> bool {
        self.kind == "part"
    }

    pub(super) fn partitions(&self) -> impl Iterator<Item = &BlockNode> {
        self.children.iter().filter(|child| child.is_partition())
    }
}

pub(super) async fn block_tree<R: Runner>(runner: &R) -> Result<Vec<BlockNode>, ScanError> {
    let call = ToolCall::new(
        LSBLK,
        &["--json", "--bytes", "--tree", "-o", COLUMNS],
        TOOL_TIMEOUT,
    );
    let output = runner.run(&call).await?;
    if !output.succeeded() {
        return Err(ScanError::ToolFailed {
            tool: call.to_string(),
            exit_code: output.exit_code,
        });
    }
    let parsed: LsblkOutput =
        serde_json::from_slice(&output.stdout).map_err(|source| ScanError::Unreadable {
            tool: call.to_string(),
            source,
        })?;
    Ok(parsed.blockdevices)
}

pub(super) fn is_install_target(node: &BlockNode) -> bool {
    node.kind == "disk"
        && node.size > 0
        && !NOT_TARGET_PREFIXES
            .iter()
            .any(|prefix| node.kname.starts_with(prefix))
        && !NOT_TARGET_SUFFIXES
            .iter()
            .any(|suffix| node.kname.ends_with(suffix))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(kname: &str, kind: &str) -> BlockNode {
        serde_json::from_value(serde_json::json!({
            "name": kname,
            "kname": kname,
            "path": format!("/dev/{kname}"),
            "type": kind,
            "size": 8_589_934_592_u64,
            "start": null,
            "ro": false,
            "rm": false,
            "tran": null,
            "model": null,
            "serial": null,
            "wwn": null,
            "log-sec": 512,
            "phy-sec": 512,
            "partn": null,
            "uuid": null,
            "label": null,
            "mountpoints": [null],
            "maj:min": "7:0",
            "disk-seq": 9
        }))
        .unwrap()
    }

    #[test]
    fn the_live_roots_seed_and_overlay_loops_are_never_targets() {
        for kname in ["loop0", "loop1"] {
            assert!(!is_install_target(&node(kname, "loop")), "{kname}");
            assert!(!is_install_target(&node(kname, "disk")), "{kname}");
        }
        assert!(is_install_target(&node("nvme0n1", "disk")));
    }
}
