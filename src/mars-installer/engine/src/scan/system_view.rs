use std::collections::BTreeSet;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use mars_efi::Efivarfs;
use mars_efi::VariableName;
use mars_efi::VariableStore;

use super::ScanError;

const SECURE_BOOT: &str = "SecureBoot";
const SECURE_BOOT_ENFORCED: u8 = 1;

#[derive(Debug, Clone)]
pub struct SystemView {
    pub sys: PathBuf,
    pub proc: PathBuf,
    pub root: PathBuf,
    pub power_supplies: PathBuf,
    pub held_read_only: BTreeSet<String>,
}

impl SystemView {
    #[must_use]
    pub fn live() -> Self {
        Self {
            sys: PathBuf::from("/sys"),
            proc: PathBuf::from("/proc"),
            root: PathBuf::from("/"),
            power_supplies: super::live_power_supplies(),
            held_read_only: BTreeSet::new(),
        }
    }

    pub(super) fn has_efi(&self) -> bool {
        self.sys.join("firmware/efi").is_dir()
    }

    pub(super) fn secure_boot_on(&self) -> bool {
        Efivarfs::under(&self.sys)
            .read(&VariableName::global(SECURE_BOOT))
            .ok()
            .flatten()
            .is_some_and(|variable| variable.data == [SECURE_BOOT_ENFORCED])
    }

    pub(super) fn read_proc(&self, name: &str) -> Result<String, ScanError> {
        read(&self.proc.join(name))
    }

    pub(super) fn read_proc_if_present(&self, name: &str) -> Result<Option<String>, ScanError> {
        let path = self.proc.join(name);
        match fs::read_to_string(&path) {
            Ok(text) => Ok(Some(text)),
            Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(ScanError::Read {
                path: path.display().to_string(),
                source,
            }),
        }
    }

    pub(super) fn device_file(&self, device_path: &str) -> PathBuf {
        self.root.join(device_path.trim_start_matches('/'))
    }

    pub(super) fn resolve_device(&self, device_path: &str) -> Option<String> {
        let resolved = fs::canonicalize(self.device_file(device_path)).ok()?;
        let inside = resolved.strip_prefix(&self.root).ok()?;
        Some(format!("/{}", inside.display()))
    }

    pub(super) fn loop_backing_files(&self) -> Result<HashMap<String, String>, ScanError> {
        let block = self.sys.join("block");
        let entries = fs::read_dir(&block).map_err(|source| ScanError::Read {
            path: block.display().to_string(),
            source,
        })?;
        let mut backing = HashMap::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let file = entry.path().join("loop/backing_file");
            if !name.starts_with("loop") || !file.exists() {
                continue;
            }
            backing.insert(read(&file)?.trim().to_owned(), name);
        }
        Ok(backing)
    }
}

fn read(path: &Path) -> Result<String, ScanError> {
    fs::read_to_string(path).map_err(|source| ScanError::Read {
        path: path.display().to_string(),
        source,
    })
}
