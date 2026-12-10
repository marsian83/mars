use std::path::PathBuf;
use std::sync::Arc;

use mars_efi::VariableStore;

use super::DiskReads;
use super::Inhibitors;
use crate::devices::Devices;
use crate::devices::RealDevices;
use crate::runner::Runner;
use crate::scan::SystemView;

pub struct StepContext<R: Runner, D: Devices = RealDevices> {
    pub runner: R,
    pub devices: D,
    pub system: SystemView,
    pub disks: Arc<dyn DiskReads>,
    pub efivars: Arc<dyn VariableStore>,
    pub logind: Arc<dyn Inhibitors>,
    pub work_dir: PathBuf,
}
