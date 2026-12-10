use std::collections::BTreeMap;
use std::path::PathBuf;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::Machine;
use mars_install_proto::Step;
use mars_install_proto::UnfinishedInstall;
use serde::Deserialize;

use super::repair::RepairFile;
use crate::medium::MediumFault;

const GIB: u64 = 1024 * 1024 * 1024;
const SAMPLE_WIFI: &str = "Home";

#[derive(Deserialize)]
pub(super) struct FixtureFile {
    pub(super) machine: Machine,
    #[serde(default)]
    pub(super) timing: TimingFile,
    #[serde(default)]
    pub(super) fail: Option<FailFile>,
    #[serde(default)]
    pub(super) medium_fault: Option<MediumFault>,
    #[serde(default)]
    pub(super) unfinished: Option<UnfinishedInstall>,
    #[serde(default)]
    pub(super) answers: AnswersFile,
    #[serde(default = "sample_recovery_key")]
    pub(super) recovery_key: String,
    #[serde(default)]
    pub(super) repair: RepairFile,
    #[serde(default)]
    pub(super) network: NetworkFile,
}

#[derive(Deserialize)]
#[serde(default)]
pub(super) struct NetworkFile {
    pub(super) connected_wifi: Option<String>,
}

impl Default for NetworkFile {
    fn default() -> Self {
        Self {
            connected_wifi: Some(SAMPLE_WIFI.to_owned()),
        }
    }
}

#[derive(Deserialize)]
#[serde(default)]
pub(super) struct TimingFile {
    pub(super) tick_ms: u64,
    pub(super) scan_ms: u64,
    pub(super) plan_ms: u64,
    pub(super) step_ms: u64,
    pub(super) copy_seconds: u64,
    pub(super) copy_bytes: u64,
    pub(super) shrink_seconds: u64,
    pub(super) check_shrink_seconds: u64,
}

impl Default for TimingFile {
    fn default() -> Self {
        Self {
            tick_ms: 250,
            scan_ms: 900,
            plan_ms: 300,
            step_ms: 1200,
            copy_seconds: 45,
            copy_bytes: 7 * GIB,
            shrink_seconds: 20,
            check_shrink_seconds: 8,
        }
    }
}

#[derive(Deserialize)]
pub(super) struct FailFile {
    pub(super) step: Step,
    #[serde(default)]
    pub(super) at_percent: Option<u64>,
    pub(super) code: ErrorCode,
    pub(super) disk_effect: DiskEffect,
    #[serde(default)]
    pub(super) tool: Option<ToolFile>,
    #[serde(default = "once")]
    pub(super) times: u32,
}

#[derive(Deserialize)]
pub(super) struct ToolFile {
    pub(super) call: String,
    pub(super) exit_code: Option<i32>,
    #[serde(default)]
    pub(super) stderr_tail: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct AnswersFile {
    pub(super) xkb_rules: Option<PathBuf>,
    pub(super) kbd_model_map: Option<PathBuf>,
    pub(super) zoneinfo_dir: Option<PathBuf>,
    pub(super) keymaps_dir: Option<PathBuf>,
    pub(super) locales: Option<Vec<String>>,
    pub(super) schemes_dir: Option<PathBuf>,
    pub(super) wallpapers_dir: Option<PathBuf>,
    pub(super) typable_beyond_ascii: BTreeMap<String, String>,
}

fn once() -> u32 {
    1
}

fn sample_recovery_key() -> String {
    "hvnrjfeb-dkcultgi-rbnvhcdf-ltjeuigk-fdhcvnbr-kgtliejd-bvncfhrd-uitkljge".to_owned()
}
