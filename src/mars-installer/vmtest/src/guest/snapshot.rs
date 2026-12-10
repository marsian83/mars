use std::collections::BTreeMap;
use std::fmt::Write;
use std::time::Duration;

use anyhow::Context;
use serde::Deserialize;
use serde::Serialize;

use super::agent::Agent;

const SNAPSHOT_TOOL: &str = "/usr/lib/mars-vmtest/snapshot";
const SNAPSHOT_LIMIT: Duration = Duration::from_secs(2 * 3600);
const MARS_INSTALL_VARIABLE: &str = "MarsInstall-";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Snapshot {
    pub(crate) disks: Vec<DiskSnapshot>,
    pub(crate) firmware: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct DiskSnapshot {
    pub(crate) serial: String,
    pub(crate) path: String,
    pub(crate) label: Option<String>,
    pub(crate) sector_bytes: u64,
    pub(crate) sha256: Option<String>,
    pub(crate) partitions: Vec<PartitionSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PartitionSnapshot {
    pub(crate) key: String,
    pub(crate) number: u32,
    pub(crate) node: String,
    pub(crate) start: u64,
    pub(crate) size: u64,
    pub(crate) type_id: String,
    pub(crate) name: Option<String>,
    pub(crate) attrs: Option<String>,
    pub(crate) fs: Option<String>,
    pub(crate) sha256: String,
    pub(crate) esp_files: Option<BTreeMap<String, String>>,
    pub(crate) manifest_ok: Option<bool>,
}

pub(crate) struct DiskRequest {
    pub(crate) serial: String,
    pub(crate) whole: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileCheck {
    Skip,
    Verify,
}

impl Snapshot {
    pub(crate) fn take(
        agent: &mut Agent,
        disks: &[DiskRequest],
        files: FileCheck,
    ) -> anyhow::Result<Self> {
        let mut command = SNAPSHOT_TOOL.to_owned();
        if files == FileCheck::Verify {
            command.push_str(" --files");
        }
        for disk in disks {
            let mode = if disk.whole { "=whole" } else { "" };
            write!(command, " '{}{mode}'", disk.serial).expect("writing to a String never fails");
        }
        let output = agent.output(&command, SNAPSHOT_LIMIT)?;
        serde_json::from_str(&output).context("reading the guest's snapshot")
    }

    pub(crate) fn disk(&self, serial: &str) -> Option<&DiskSnapshot> {
        self.disks.iter().find(|disk| disk.serial == serial)
    }

    pub(crate) fn has_install_record(&self) -> bool {
        self.firmware
            .keys()
            .any(|name| name.starts_with(MARS_INSTALL_VARIABLE))
    }
}

impl DiskSnapshot {
    pub(crate) fn partition(&self, number: u32) -> Option<&PartitionSnapshot> {
        self.partitions
            .iter()
            .find(|partition| partition.number == number)
    }
}
