use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use anyhow::Context;
use serde::Deserialize;
use serde::Serialize;

use super::GpuMaker;
use super::gpu_lines::gpu_packages;
use crate::result_file;
use crate::result_file::ResultFileError;

pub const RESULT_FILE: &str = "hardware.json";
const SYS: &str = "/sys";
const INSTALLED_PACKAGES: &str = "/var/lib/pacman/local";
const PACKAGE_SUFFIX: &str = ".pkg.tar.zst";
const PACKAGE_FILE_FIELDS: usize = 4;
const INSTALLED_FIELDS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineNeeds {
    pub makers: Vec<GpuMaker>,
    pub install: Vec<String>,
    pub missing: Vec<String>,
}

pub fn probe(store_dir: &Path, out_dir: &Path) -> anyhow::Result<()> {
    let makers = GpuMaker::in_this_machine(Path::new(SYS)).context("reading the PCI devices")?;
    let in_store = names_in(store_dir, PACKAGE_SUFFIX, PACKAGE_FILE_FIELDS)
        .with_context(|| format!("reading the package store {}", store_dir.display()))?;
    let installed = names_in(Path::new(INSTALLED_PACKAGES), "", INSTALLED_FIELDS)
        .context("reading the installed packages")?;
    let needs = MachineNeeds::of(&makers, &in_store, &installed);
    result_file::write_result(out_dir, RESULT_FILE, &needs)
        .with_context(|| format!("writing the result in {}", out_dir.display()))
}

pub(crate) async fn read_result(out_dir: &Path) -> Result<Option<MachineNeeds>, ResultFileError> {
    result_file::read_result(out_dir, RESULT_FILE).await
}

impl MachineNeeds {
    fn of(
        makers: &BTreeSet<GpuMaker>,
        in_store: &BTreeSet<String>,
        installed: &BTreeSet<String>,
    ) -> Self {
        let wanted: BTreeSet<String> = gpu_packages()
            .into_iter()
            .filter(|(maker, _)| makers.contains(maker))
            .flat_map(|(_, names)| names)
            .collect();
        Self {
            makers: makers.iter().copied().collect(),
            install: wanted.intersection(in_store).cloned().collect(),
            missing: wanted
                .iter()
                .filter(|name| !in_store.contains(*name) && !installed.contains(*name))
                .cloned()
                .collect(),
        }
    }
}

fn names_in(dir: &Path, suffix: &str, fields: usize) -> io::Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(dir)? {
        let file_name = entry?.file_name();
        let Some(versioned) = file_name
            .to_str()
            .and_then(|name| name.strip_suffix(suffix))
        else {
            continue;
        };
        if let Some(name) = versioned.rsplitn(fields, '-').nth(fields - 1) {
            names.insert(name.to_owned());
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn package_files_and_installed_folders_give_their_names() {
        let store = tempfile::tempdir().unwrap();
        for file in [
            "vulkan-intel-25.1.3-1-x86_64.pkg.tar.zst",
            "vulkan-intel-25.1.3-1-x86_64.pkg.tar.zst.sig",
            "mars-machine.db.tar.zst",
        ] {
            fs::write(store.path().join(file), b"").unwrap();
        }
        assert_eq!(
            names_in(store.path(), PACKAGE_SUFFIX, PACKAGE_FILE_FIELDS).unwrap(),
            set(&["vulkan-intel"])
        );
        let local = tempfile::tempdir().unwrap();
        fs::create_dir(local.path().join("intel-media-driver-25.2.0-1")).unwrap();
        assert_eq!(
            names_in(local.path(), "", INSTALLED_FIELDS).unwrap(),
            set(&["intel-media-driver"])
        );
    }

    #[test]
    fn a_driver_neither_stored_nor_installed_is_missing() {
        let wanted: BTreeSet<String> = gpu_packages()[&GpuMaker::Intel].iter().cloned().collect();
        let mut names = wanted.iter();
        let stored = names.next().unwrap().clone();
        let installed = names.next().unwrap().clone();
        let needs = MachineNeeds::of(
            &BTreeSet::from([GpuMaker::Intel]),
            &BTreeSet::from([stored.clone()]),
            &BTreeSet::from([installed.clone()]),
        );
        assert_eq!(needs.makers, [GpuMaker::Intel]);
        assert_eq!(needs.install, std::slice::from_ref(&stored));
        let missing: BTreeSet<String> = needs.missing.into_iter().collect();
        let mut expected = wanted;
        expected.remove(&stored);
        expected.remove(&installed);
        assert_eq!(missing, expected);
    }
}
