use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::sync::Arc;

use mars_efi::DirStore;
use mars_installd::devices::FakeDevices;
use mars_installd::plan::Fingerprint;
use mars_installd::plan::FingerprintError;
use mars_installd::runner::FakeRunner;
use mars_installd::scan::ScannedDisk;
use mars_installd::scan::SystemView;
use mars_installd::steps::DiskReads;
use mars_installd::steps::InhibitRefused;
use mars_installd::steps::Inhibiting;
use mars_installd::steps::Inhibitors;
use mars_installd::steps::StepContext;
use mars_installd::table::PartitionTable;

pub(crate) struct TableOnly(pub(crate) Option<PartitionTable>);

impl DiskReads for TableOnly {
    fn fingerprint(
        &self,
        _disk: &ScannedDisk,
        _system: &SystemView,
    ) -> Result<Fingerprint, FingerprintError> {
        unreachable!("the steps after the image never fingerprint a disk")
    }

    fn table(&self, _path: &str) -> io::Result<PartitionTable> {
        self.0
            .clone()
            .ok_or_else(|| io::Error::other("no table in this test"))
    }
}

pub(crate) struct NoLogind;

impl Inhibitors for NoLogind {
    fn hold_off_sleep_and_shutdown(&self) -> Inhibiting<'_> {
        Box::pin(async { Err(InhibitRefused("no logind in tests".to_owned())) })
    }
}

pub(crate) fn context(
    runner: FakeRunner,
    table: Option<PartitionTable>,
    work_dir: &Path,
) -> StepContext<FakeRunner, FakeDevices> {
    StepContext {
        runner,
        devices: FakeDevices::default(),
        system: SystemView {
            sys: work_dir.join("sys"),
            proc: work_dir.join("proc"),
            root: work_dir.to_owned(),
            power_supplies: work_dir.join("sys/class/power_supply"),
            held_read_only: BTreeSet::new(),
        },
        disks: Arc::new(TableOnly(table)),
        efivars: Arc::new(DirStore::new(work_dir.join("efivars"))),
        logind: Arc::new(NoLogind),
        work_dir: work_dir.to_owned(),
    }
}
