use mars_install_proto::ErrorCode;
use serde::Deserialize;
use serde_json::Value;

use super::machine_options::MachineOptions;

const MIB: u64 = 1024 * 1024;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Case {
    pub(crate) name: String,
    pub(crate) tier: u8,
    pub(crate) fixture: String,
    #[serde(default)]
    pub(crate) machine: MachineOptions,
    #[serde(default)]
    pub(crate) prepare: Vec<String>,
    #[serde(default)]
    pub(crate) refused: Vec<ExpectedRefusal>,
    #[serde(default)]
    pub(crate) scan_only: Option<ScanOnly>,
    #[serde(default)]
    pub(crate) plan: Option<PlanRequest>,
    #[serde(default)]
    pub(crate) plan_refused: Option<ExpectedRequestRefusal>,
    #[serde(default)]
    pub(crate) answers: Vec<Value>,
    #[serde(default)]
    pub(crate) bitlocker_tick: bool,
    #[serde(default)]
    pub(crate) error: Option<ErrorCode>,
    #[serde(default)]
    pub(crate) install: Option<ExpectedInstall>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExpectedRefusal {
    pub(crate) disk: String,
    pub(crate) option: RefusedOption,
    pub(crate) code: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RefusedOption {
    Whole,
    Beside,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScanOnly {
    pub(crate) rescans: u32,
    pub(crate) idle_s: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExpectedRequestRefusal {
    pub(crate) code: String,
    #[serde(default)]
    pub(crate) why: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlanRequest {
    pub(crate) disk: String,
    pub(crate) kind: PlanShape,
    #[serde(default = "encrypt_by_default")]
    pub(crate) encrypt: bool,
    #[serde(default)]
    pub(crate) partition: Option<u32>,
    #[serde(default)]
    pub(crate) keep: Keep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PlanShape {
    Whole,
    FreeSpace,
    Shrink,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Keep {
    Min,
    #[default]
    Middle,
    Max,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExpectedInstall {
    #[serde(default)]
    pub(crate) esp_may_add: Vec<String>,
    #[serde(default)]
    pub(crate) firmware: FirmwareOutcome,
    #[serde(default)]
    pub(crate) neighbours: Vec<String>,
    #[serde(default)]
    pub(crate) verify_files: bool,
    #[serde(default)]
    pub(crate) identical_disks: Vec<String>,
    #[serde(default)]
    pub(crate) secure_boot: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FirmwareOutcome {
    #[default]
    MarsFirst,
    NoEntry,
}

impl Keep {
    pub(crate) fn pick(self, min_bytes: u64, max_bytes: u64) -> u64 {
        match self {
            Self::Min => min_bytes,
            Self::Max => max_bytes,
            Self::Middle => {
                let middle = min_bytes + max_bytes.saturating_sub(min_bytes) / 2;
                (middle / MIB * MIB).max(min_bytes)
            }
        }
    }
}

fn encrypt_by_default() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_keep_is_whole_mebibytes_within_the_bounds() {
        let min = 10 * MIB + 7;
        let max = 30 * MIB;
        let middle = Keep::Middle.pick(min, max);
        assert!((min..=max).contains(&middle));
        assert!(middle.is_multiple_of(MIB) || middle == min);
        assert_eq!(Keep::Min.pick(min, max), min);
        assert_eq!(Keep::Max.pick(min, max), max);
    }
}
