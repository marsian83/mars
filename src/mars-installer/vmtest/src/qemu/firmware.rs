use std::fs;
use std::path::Path;
use std::path::PathBuf;

use anyhow::Context;

use crate::matrix::FirmwareKind;

const OVMF_DIR: &str = "/usr/share/edk2/x64";
const CODE_PLAIN: &str = "OVMF_CODE.4m.fd";
const CODE_SECURE_BOOT: &str = "OVMF_CODE.secboot.4m.fd";
const VARS_EMPTY: &str = "OVMF_VARS.4m.fd";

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
