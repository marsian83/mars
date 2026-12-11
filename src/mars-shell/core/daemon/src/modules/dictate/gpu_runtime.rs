use std::collections::HashSet;
use std::path::Path;

use crate::util::installed_package;
use crate::util::pci;
use crate::util::pci::PciId;

pub(super) const PACKAGES: [&str; 2] = ["intel-compute-runtime", "ocl-icd"];
const INTEL: u16 = 0x8086;
const NEWER_INTEL_DRIVER: &str = "xe";
const GEN12_OR_NEWER: [u16; 138] = [
    0x4626, 0x4628, 0x462a, 0x4680, 0x4682, 0x4688, 0x468a, 0x468b, 0x4690, 0x4692, 0x4693, 0x46a0,
    0x46a1, 0x46a2, 0x46a3, 0x46a6, 0x46a8, 0x46aa, 0x46b0, 0x46b1, 0x46b2, 0x46b3, 0x46c0, 0x46c1,
    0x46c2, 0x46c3, 0x46d0, 0x46d1, 0x46d2, 0x46d3, 0x46d4, 0x4905, 0x4906, 0x4907, 0x4908, 0x4909,
    0x4c80, 0x4c8a, 0x4c8b, 0x4c8c, 0x4c90, 0x4c9a, 0x5690, 0x5691, 0x5692, 0x5693, 0x5694, 0x5695,
    0x5696, 0x5697, 0x56a0, 0x56a1, 0x56a2, 0x56a3, 0x56a4, 0x56a5, 0x56a6, 0x56b0, 0x56b1, 0x56b2,
    0x56b3, 0x56ba, 0x56bb, 0x56bc, 0x56bd, 0x56be, 0x56bf, 0x56c0, 0x56c1, 0x56c2, 0x6420, 0x64a0,
    0x64b0, 0x7d40, 0x7d41, 0x7d45, 0x7d51, 0x7d55, 0x7d60, 0x7d67, 0x7dd1, 0x7dd5, 0x9a40, 0x9a49,
    0x9a59, 0x9a60, 0x9a68, 0x9a70, 0x9a78, 0x9ac0, 0x9ac9, 0x9ad9, 0x9af8, 0xa720, 0xa721, 0xa780,
    0xa781, 0xa782, 0xa783, 0xa788, 0xa789, 0xa78a, 0xa78b, 0xa7a0, 0xa7a1, 0xa7a8, 0xa7a9, 0xa7aa,
    0xa7ab, 0xa7ac, 0xa7ad, 0xb080, 0xb081, 0xb082, 0xb083, 0xb084, 0xb085, 0xb086, 0xb087, 0xb08f,
    0xb090, 0xb0a0, 0xb0a1, 0xb0b0, 0xb640, 0xe202, 0xe209, 0xe20b, 0xe20c, 0xe20d, 0xe210, 0xe211,
    0xe212, 0xe216, 0xe220, 0xe221, 0xe222, 0xe223,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GpuRuntime {
    NotOffered,
    Missing,
    SettingUp,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SetUp {
    Allowed,
    NotAllowed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RunEnd {
    Done,
    Failed,
}

impl GpuRuntime {
    #[must_use]
    pub(super) fn read(system_root: &Path, local_database: &Path) -> GpuRuntime {
        if has_gpu_it_serves(system_root) && !is_installed(local_database) {
            GpuRuntime::Missing
        } else {
            GpuRuntime::NotOffered
        }
    }

    #[must_use]
    pub(super) fn after_reading(self, found: GpuRuntime, set_up: SetUp) -> GpuRuntime {
        match (self, found) {
            (GpuRuntime::SettingUp, _) => GpuRuntime::SettingUp,
            (GpuRuntime::Missing, GpuRuntime::NotOffered) if set_up == SetUp::Allowed => {
                GpuRuntime::SettingUp
            }
            (GpuRuntime::Failed, GpuRuntime::NotOffered) => GpuRuntime::Failed,
            (_, found) => found,
        }
    }

    #[must_use]
    pub(super) fn after_run(self, ended: RunEnd) -> GpuRuntime {
        match (self, ended) {
            (GpuRuntime::SettingUp, RunEnd::Done) => GpuRuntime::NotOffered,
            (GpuRuntime::SettingUp, RunEnd::Failed) => GpuRuntime::Failed,
            (unchanged, _) => unchanged,
        }
    }

    #[must_use]
    pub(super) fn after_switch(self) -> GpuRuntime {
        match self {
            GpuRuntime::Failed => GpuRuntime::NotOffered,
            unchanged => unchanged,
        }
    }

    #[must_use]
    pub(super) fn shown(self) -> Option<&'static str> {
        match self {
            GpuRuntime::NotOffered => None,
            GpuRuntime::Missing => Some("missing"),
            GpuRuntime::SettingUp => Some("setting_up"),
            GpuRuntime::Failed => Some("failed"),
        }
    }
}

fn is_installed(local_database: &Path) -> bool {
    let installed: HashSet<String> = installed_package::folders(local_database)
        .map(|folder| folder.name)
        .collect();
    PACKAGES.iter().all(|package| installed.contains(*package))
}

fn has_gpu_it_serves(system_root: &Path) -> bool {
    pci::devices(system_root, pci::GRAPHICS)
        .iter()
        .any(|device| is_gen12_or_newer_intel(device))
}

fn is_gen12_or_newer_intel(device: &Path) -> bool {
    if pci::bound_driver(device).as_deref() == Some(NEWER_INTEL_DRIVER) {
        return true;
    }
    PciId::read(device).is_some_and(|id| id.vendor == INTEL && GEN12_OR_NEWER.contains(&id.device))
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;
    use std::process;

    use super::*;

    const PACKAGE_VERSION: &str = "26.40.40196.8-1";

    struct Machine {
        root: PathBuf,
    }

    impl Machine {
        fn new(name: &str) -> Machine {
            let root = env::temp_dir().join(format!("dictate-gpu-{}-{name}", process::id()));
            if root.exists() {
                fs::remove_dir_all(&root).unwrap();
            }
            let machine = Machine { root };
            fs::create_dir_all(machine.local_database()).unwrap();
            machine
        }

        fn card(self, number: u8, vendor: &str, device: &str) -> Machine {
            let folder = self.card_folder(number);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("vendor"), format!("{vendor}\n")).unwrap();
            fs::write(folder.join("device"), format!("{device}\n")).unwrap();
            self
        }

        fn bound_to(self, number: u8, driver: &str) -> Machine {
            let target = self.root.join("sys/bus/pci/drivers").join(driver);
            fs::create_dir_all(&target).unwrap();
            symlink(&target, self.card_folder(number).join("driver")).unwrap();
            self
        }

        fn card_folder(&self, number: u8) -> PathBuf {
            self.root.join(format!("sys/class/drm/card{number}/device"))
        }

        fn local_database(&self) -> PathBuf {
            installed_package::local_database(&self.root.join(installed_package::PACMAN_DATABASE))
        }

        fn with_package(self, name: &str) -> Machine {
            let folder = format!("{name}-{PACKAGE_VERSION}");
            fs::create_dir_all(self.local_database().join(folder)).unwrap();
            self
        }

        fn with_runtime(self) -> Machine {
            PACKAGES
                .iter()
                .fold(self, |machine, package| machine.with_package(package))
        }

        fn runtime(&self) -> GpuRuntime {
            GpuRuntime::read(&self.root, &self.local_database())
        }
    }

    impl Drop for Machine {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.root).unwrap();
        }
    }

    #[test]
    fn graphics_on_the_newer_intel_driver_want_the_runtime_whatever_their_id() {
        let unknown = Machine::new("xe")
            .card(0, "0x8086", "0xfff0")
            .bound_to(0, "xe");
        assert_eq!(unknown.runtime(), GpuRuntime::Missing);
    }

    #[test]
    fn listed_gen12_and_newer_ids_want_the_runtime() {
        let meteor_lake = Machine::new("meteor")
            .card(0, "0x8086", "0x7d55")
            .bound_to(0, "i915");
        assert_eq!(meteor_lake.runtime(), GpuRuntime::Missing);
        let lunar_lake = Machine::new("lunar").card(1, "0x8086", "0x64a0");
        assert_eq!(lunar_lake.runtime(), GpuRuntime::Missing);
    }

    #[test]
    fn older_intel_graphics_never_want_it() {
        let comet_lake = Machine::new("comet")
            .card(0, "0x8086", "0x9bc4")
            .bound_to(0, "i915");
        assert_eq!(comet_lake.runtime(), GpuRuntime::NotOffered);
        let kaby_lake = Machine::new("kaby").card(0, "0x8086", "0x5916");
        assert_eq!(kaby_lake.runtime(), GpuRuntime::NotOffered);
    }

    #[test]
    fn a_machine_without_intel_graphics_never_wants_it() {
        let amd = Machine::new("amd")
            .card(0, "0x1002", "0x15bf")
            .bound_to(0, "amdgpu");
        assert_eq!(amd.runtime(), GpuRuntime::NotOffered);
        assert_eq!(Machine::new("headless").runtime(), GpuRuntime::NotOffered);
    }

    #[test]
    fn an_installed_runtime_is_not_offered() {
        let installed = Machine::new("installed")
            .card(0, "0x8086", "0x64a0")
            .with_runtime();
        assert_eq!(installed.runtime(), GpuRuntime::NotOffered);
    }

    #[test]
    fn the_runtime_without_its_opencl_loader_is_still_missing() {
        let half = Machine::new("half")
            .card(0, "0x8086", "0x64a0")
            .with_package("intel-compute-runtime");
        assert_eq!(half.runtime(), GpuRuntime::Missing);
    }

    #[test]
    fn one_new_intel_card_beside_others_is_enough() {
        let hybrid = Machine::new("hybrid")
            .card(0, "0x10de", "0x28e0")
            .card(1, "0x8086", "0x7d55");
        assert_eq!(hybrid.runtime(), GpuRuntime::Missing);
    }

    #[test]
    fn a_runtime_that_arrives_sets_up_only_where_it_may() {
        let arrived = GpuRuntime::Missing;
        assert_eq!(
            arrived.after_reading(GpuRuntime::NotOffered, SetUp::Allowed),
            GpuRuntime::SettingUp
        );
        assert_eq!(
            arrived.after_reading(GpuRuntime::NotOffered, SetUp::NotAllowed),
            GpuRuntime::NotOffered
        );
        assert_eq!(
            GpuRuntime::NotOffered.after_reading(GpuRuntime::NotOffered, SetUp::Allowed),
            GpuRuntime::NotOffered
        );
        assert_eq!(
            GpuRuntime::Missing.after_reading(GpuRuntime::Missing, SetUp::Allowed),
            GpuRuntime::Missing
        );
    }

    #[test]
    fn only_the_run_ends_setting_up() {
        let setting_up = GpuRuntime::SettingUp;
        assert_eq!(
            setting_up.after_reading(GpuRuntime::NotOffered, SetUp::Allowed),
            GpuRuntime::SettingUp
        );
        assert_eq!(setting_up.after_run(RunEnd::Done), GpuRuntime::NotOffered);
        assert_eq!(setting_up.after_run(RunEnd::Failed), GpuRuntime::Failed);
        assert_eq!(
            GpuRuntime::Missing.after_run(RunEnd::Done),
            GpuRuntime::Missing
        );
    }

    #[test]
    fn a_failure_stays_until_the_runtime_goes_or_the_switch_moves() {
        let failed = GpuRuntime::Failed;
        assert_eq!(failed.shown(), Some("failed"));
        assert_eq!(
            failed.after_reading(GpuRuntime::NotOffered, SetUp::Allowed),
            GpuRuntime::Failed
        );
        assert_eq!(
            failed.after_reading(GpuRuntime::Missing, SetUp::Allowed),
            GpuRuntime::Missing
        );
        assert_eq!(failed.after_switch(), GpuRuntime::NotOffered);
        assert_eq!(GpuRuntime::SettingUp.after_switch(), GpuRuntime::SettingUp);
    }
}
