use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;

use anyhow::Context;

use crate::matrix::FirmwareKind;

const OVMF_DIR: &str = "/usr/share/edk2/x64";
const CODE_PLAIN: &str = "OVMF_CODE.4m.fd";
const CODE_SECURE_BOOT: &str = "OVMF_CODE.secboot.4m.fd";
const VARS_EMPTY: &str = "OVMF_VARS.4m.fd";
pub(crate) const VARS_TOOL: &str = "virt-fw-vars";

pub(crate) fn code(kind: FirmwareKind) -> PathBuf {
    let file = match kind {
        FirmwareKind::Plain => CODE_PLAIN,
        FirmwareKind::SetupMode => CODE_SECURE_BOOT,
    };
    Path::new(OVMF_DIR).join(file)
}

pub(crate) fn has_secure_boot(kind: FirmwareKind) -> bool {
    match kind {
        FirmwareKind::Plain => false,
        FirmwareKind::SetupMode => true,
    }
}

pub(crate) fn copy_empty_vars(to: &Path) -> anyhow::Result<()> {
    let empty = Path::new(OVMF_DIR).join(VARS_EMPTY);
    fs::copy(&empty, to)
        .with_context(|| format!("copying {} to {}", empty.display(), to.display()))?;
    Ok(())
}

pub(crate) fn has_vars_tool() -> bool {
    Command::new(VARS_TOOL)
        .arg("--help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

pub(crate) fn enroll_microsoft_keys(vars: &Path) -> anyhow::Result<()> {
    let output = Command::new(VARS_TOOL)
        .arg("--input")
        .arg(vars)
        .arg("--output")
        .arg(vars)
        .args(["--enroll-redhat", "--secure-boot"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .with_context(|| format!("running {VARS_TOOL}"))?;
    if !output.status.success() {
        anyhow::bail!(
            "{VARS_TOOL} couldn't enroll Microsoft's keys into {}: {}",
            vars.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}
