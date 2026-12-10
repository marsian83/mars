use std::path::PathBuf;

const MEDIUM_ROOT: &str = "/run/archiso/bootmnt/mars";
const ROOT_IMAGE: &str = "x86_64/airootfs.sfs";
const MEDIUM_RESULT: &str = "/run/mars-install/medium";
const LUKS_RESULT: &str = "/run/mars-install/luks";
const HARDWARE_RESULT: &str = "/run/mars-install/hardware";
const ENGINE_DIR: &str = "/run/mars-install/engine";
const WORK_DIR: &str = "work";
const INSTALL_LOG: &str = "install.log";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LivePaths {
    pub(super) root_image: PathBuf,
    pub(super) medium_result: PathBuf,
    pub(super) luks_result: PathBuf,
    pub(super) hardware_result: PathBuf,
    pub(super) work: PathBuf,
    pub(super) install_log: PathBuf,
}

impl LivePaths {
    pub(super) fn live() -> Self {
        let engine = PathBuf::from(ENGINE_DIR);
        Self {
            root_image: PathBuf::from(MEDIUM_ROOT).join(ROOT_IMAGE),
            medium_result: PathBuf::from(MEDIUM_RESULT),
            luks_result: PathBuf::from(LUKS_RESULT),
            hardware_result: PathBuf::from(HARDWARE_RESULT),
            work: engine.join(WORK_DIR),
            install_log: engine.join(INSTALL_LOG),
        }
    }
}
