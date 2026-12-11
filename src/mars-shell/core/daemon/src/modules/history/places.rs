use std::path::PathBuf;

use crate::util;
use crate::util::installed_package;

const BOOT_STATE: &str = "var/lib/mars-boot";
const RUN_STATE: &str = "run/mars-undo";
const EFIVARS: &str = "sys/firmware/efi/efivars";
const KERNEL_MODULES: &str = "usr/lib/modules";
const KERNEL_RELEASE: &str = "proc/sys/kernel/osrelease";
const UNDO_POLICY: &str = "usr/share/polkit-1/actions/com.marslinux.undo.policy";

#[derive(Clone, Debug)]
pub(super) struct Places {
    root: PathBuf,
}

impl Places {
    #[must_use]
    pub(super) fn of_system() -> Places {
        Places::under(util::system_root())
    }

    #[must_use]
    pub(super) fn under(root: PathBuf) -> Places {
        Places { root }
    }

    #[must_use]
    pub(super) fn boot_state(&self) -> PathBuf {
        self.root.join(BOOT_STATE)
    }

    #[must_use]
    pub(super) fn run_state(&self) -> PathBuf {
        self.root.join(RUN_STATE)
    }

    #[must_use]
    pub(super) fn pacman_db(&self) -> PathBuf {
        installed_package::pacman_database(&self.root)
    }

    #[must_use]
    pub(super) fn efivar(&self, name: &str) -> PathBuf {
        self.root.join(EFIVARS).join(name)
    }

    #[must_use]
    pub(super) fn kernel_modules(&self) -> PathBuf {
        self.root.join(KERNEL_MODULES)
    }

    #[must_use]
    pub(super) fn kernel_release(&self) -> PathBuf {
        self.root.join(KERNEL_RELEASE)
    }

    #[must_use]
    pub(super) fn undo_policy(&self) -> PathBuf {
        self.root.join(UNDO_POLICY)
    }
}
