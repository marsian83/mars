use std::fs;
use std::path::Path;

use super::pci_function::{self, PciFunction};
use super::places::Places;
use crate::modules::activity::summary;
use crate::util::installed_package;
use crate::util::sysfs;

const MODULES: &str = "/usr/lib/modules";
const PKGBASE: &str = "pkgbase";
const IMAGE: &str = "vmlinuz";
const FILES: &str = "files";
const RUNNING_RELEASE: &str = "/proc/sys/kernel/osrelease";
const STAT: &str = "/proc/stat";
const BOOT_TIME: &str = "btime";
const CPUINFO: &str = "/proc/cpuinfo";
const VENDOR_FIELD: &str = "vendor_id";
const LOCKDOWN: &str = "/sys/kernel/security/lockdown";
const LOCKDOWN_OFF: &str = "[none]";
const SIGNATURES_ENFORCED: &str = "/sys/module/module/parameters/sig_enforce";
const LOADED_MODULES: &str = "/sys/module";
const MODULE_VERSION: &str = "version";
const INTEL: &str = "GenuineIntel";
const AMD: &str = "AuthenticAMD";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Kernel {
    pub(super) release: String,
    pub(super) package: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CpuMaker {
    Intel,
    Amd,
    Other,
}

#[derive(Debug)]
pub(super) struct Machine {
    pub(super) functions: Vec<PciFunction>,
    pub(super) kernels: Vec<Kernel>,
    pub(super) running_release: String,
    pub(super) booted_at: i64,
    pub(super) signed_only: bool,
    pub(super) cpu_maker: CpuMaker,
    pub(super) cpu_model: String,
}

impl Machine {
    #[must_use]
    pub(super) fn read(places: &Places) -> Machine {
        let cpuinfo = fs::read_to_string(places.system(CPUINFO)).unwrap_or_default();
        Machine {
            functions: pci_function::grouped_functions(&places.system("/")),
            kernels: kernels(&places.system(MODULES), &places.pacman_local()),
            running_release: sysfs::text(&places.system(RUNNING_RELEASE)).unwrap_or_default(),
            booted_at: booted_at(&places.system(STAT)).unwrap_or_default(),
            signed_only: signed_only(places),
            cpu_maker: CpuMaker::of(&cpuinfo),
            cpu_model: summary::cpu_model(&cpuinfo),
        }
    }

    #[must_use]
    pub(super) fn is_hybrid(&self) -> bool {
        self.functions
            .iter()
            .filter(|function| function.group == pci_function::Group::Graphics)
            .count()
            > 1
    }
}

#[must_use]
pub(super) fn module_loaded(places: &Places, module: &str) -> bool {
    places
        .system(LOADED_MODULES)
        .join(module.replace('-', "_"))
        .exists()
}

#[must_use]
pub(super) fn module_version(places: &Places, module: &str) -> Option<String> {
    sysfs::text(
        &places
            .system(LOADED_MODULES)
            .join(module)
            .join(MODULE_VERSION),
    )
}

#[must_use]
pub(super) fn modules_alias(places: &Places, release: &str) -> String {
    fs::read_to_string(places.system(MODULES).join(release).join("modules.alias"))
        .unwrap_or_default()
}

impl CpuMaker {
    fn of(cpuinfo: &str) -> CpuMaker {
        let vendor = cpuinfo
            .lines()
            .find_map(|line| line.strip_prefix(VENDOR_FIELD)?.split_once(':'))
            .map(|(_, vendor)| vendor.trim());
        match vendor {
            Some(INTEL) => CpuMaker::Intel,
            Some(AMD) => CpuMaker::Amd,
            _ => CpuMaker::Other,
        }
    }
}

fn kernels(modules: &Path, pacman_local: &Path) -> Vec<Kernel> {
    let Ok(entries) = fs::read_dir(modules) else {
        return Vec::new();
    };
    let mut kernels: Vec<Kernel> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().join(IMAGE).exists())
        .filter_map(|entry| {
            Some(Kernel {
                package: sysfs::text(&entry.path().join(PKGBASE))?,
                release: entry.file_name().to_str()?.to_string(),
            })
        })
        .filter(|kernel| owns_image(pacman_local, kernel))
        .collect();
    kernels
        .sort_by(|one, other| (&one.package, &one.release).cmp(&(&other.package, &other.release)));
    kernels.dedup_by(|one, other| one.package == other.package);
    kernels
}

fn owns_image(pacman_local: &Path, kernel: &Kernel) -> bool {
    let image = format!("usr/lib/modules/{}/{IMAGE}", kernel.release);
    installed_package::folders(pacman_local)
        .filter(|folder| folder.name == kernel.package)
        .any(|folder| {
            fs::read_to_string(folder.path.join(FILES))
                .is_ok_and(|files| files.lines().any(|line| line == image))
        })
}

fn booted_at(stat: &Path) -> Option<i64> {
    fs::read_to_string(stat)
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix(BOOT_TIME)?.trim().parse().ok())
}

fn signed_only(places: &Places) -> bool {
    let locked_down = sysfs::text(&places.system(LOCKDOWN))
        .is_some_and(|modes| modes.contains('[') && !modes.contains(LOCKDOWN_OFF));
    let enforced =
        sysfs::text(&places.system(SIGNATURES_ENFORCED)).is_some_and(|value| value == "Y");
    locked_down || enforced
}
