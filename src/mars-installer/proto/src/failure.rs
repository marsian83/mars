use serde::Deserialize;
use serde::Serialize;

use crate::effect::DiskEffect;
use crate::install_state::Step;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub code: ErrorCode,
    pub step: Option<Step>,
    pub disk_effect: DiskEffect,
    pub detail: Option<ErrorDetail>,
    pub actions: Vec<ErrorAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    DiskChanged,
    ToolFailed,
    VerifyFailed,
    NotEnoughSpace,
    ImageDamaged,
    FirmwareRefused,
    FirmwareRestoreFailed,
    PowerLost,
    Cancelled,
    AnswerRefused,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorDetail {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<FailureReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<Check>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(default)]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub stderr_tail: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureReason {
    ScanFailed,
    DiskGone,
    TableChanged,
    NotOnSectors,
    NotThisPlan,
    NoInstallForPlan,
    FilesystemSize,
    FilesystemFeaturesChanged,
    ReadBackDiffers,
    MemoryNotLocked,
    MemoryUnreadable,
    FolderNotMade,
    MountsUnreadable,
    ImageContents,
    CopyStoppedEarly,
    HardwareListMissing,
    PackageNameRefused,
    AnswerNotWritable,
    WifiProfileNotFound,
    FirmwareEntryBeforeChecks,
    OnBattery,
    ReleaseFailed,
    TargetFile,
    LiveFile,
    UnfinishedNotFound,
    UnfinishedNotBeside,
    UnfinishedNotFinishable,
    LogNotSaved,
    UnfinishedPending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    Image,
    LuksHeader,
    LuksSlots,
    Table,
    Subvolumes,
    Fstab,
    BootImageConfig,
    Splash,
    BootImage,
    BootImageCmdline,
    BootImageKernel,
    BootImageOs,
    StartupKeymap,
    Loader,
    WindowsEsp,
    Signatures,
    SwapFile,
    Packages,
    UpdateDone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorAction {
    Retry,
    Cancel,
    SaveLog,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_check_names_itself_apart_from_the_tool_it_ran() {
        let detail = ErrorDetail {
            check: Some(Check::BootImageCmdline),
            tool: Some("/usr/bin/bootctl list --json=short".to_owned()),
            exit_code: Some(1),
            stderr_tail: vec!["no loader".to_owned()],
            ..ErrorDetail::default()
        };
        let wire = serde_json::to_value(&detail).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({"check": "boot_image_cmdline",
                "tool": "/usr/bin/bootctl list --json=short", "exit_code": 1,
                "stderr_tail": ["no loader"]})
        );
        assert_eq!(serde_json::from_value::<ErrorDetail>(wire).unwrap(), detail);
    }

    #[test]
    fn a_reason_is_a_code_and_needs_no_tool() {
        let detail = ErrorDetail {
            reason: Some(FailureReason::TableChanged),
            ..ErrorDetail::default()
        };
        assert_eq!(
            serde_json::to_value(&detail).unwrap(),
            serde_json::json!({"reason": "table_changed", "exit_code": null, "stderr_tail": []})
        );
    }
}
