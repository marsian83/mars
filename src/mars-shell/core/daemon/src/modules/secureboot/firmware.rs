use std::fs;
use std::io;
use std::io::ErrorKind;
use std::path::Path;

use thiserror::Error;

const EFIVARS: &str = "sys/firmware/efi/efivars";
const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
const SECURE_BOOT: &str = "SecureBoot";
const SETUP_MODE: &str = "SetupMode";
const OS_INDICATIONS_SUPPORTED: &str = "OsIndicationsSupported";
const BOOT_TO_FIRMWARE_UI: u64 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Firmware {
    pub(super) secure_boot: Option<bool>,
    pub(super) setup_mode: bool,
    pub(super) opens_setup: bool,
}

#[derive(Debug, Error)]
#[error("the firmware's {variable} variable couldn't be read: {source}")]
pub(super) struct Unreadable {
    variable: &'static str,
    source: io::Error,
}

impl Firmware {
    pub(super) fn read(root: &Path) -> Result<Firmware, Unreadable> {
        let secure_boot = variable(root, SECURE_BOOT)?;
        let setup_mode = variable(root, SETUP_MODE)?;
        let indications = variable(root, OS_INDICATIONS_SUPPORTED)?;
        Ok(Firmware {
            secure_boot: secure_boot.as_deref().and_then(flag_in),
            setup_mode: setup_mode.as_deref().and_then(flag_in).unwrap_or(false),
            opens_setup: indications
                .as_deref()
                .and_then(indications_in)
                .is_some_and(|bits| bits & BOOT_TO_FIRMWARE_UI != 0),
        })
    }

    #[must_use]
    pub(super) fn has_secure_boot(self) -> bool {
        self.secure_boot.is_some()
    }
}

fn variable(root: &Path, name: &'static str) -> Result<Option<Vec<u8>>, Unreadable> {
    let path = root.join(EFIVARS).join(format!("{name}-{GLOBAL}"));
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Unreadable {
            variable: name,
            source,
        }),
    }
}

#[must_use]
pub(super) fn flag_in(variable: &[u8]) -> Option<bool> {
    match variable {
        [_, _, _, _, 0] => Some(false),
        [_, _, _, _, 1] => Some(true),
        _ => None,
    }
}

#[must_use]
pub(super) fn indications_in(variable: &[u8]) -> Option<u64> {
    let [_, _, _, _, value @ ..] = variable else {
        return None;
    };
    let value: [u8; 8] = value.try_into().ok()?;
    Some(u64::from_le_bytes(value))
}
