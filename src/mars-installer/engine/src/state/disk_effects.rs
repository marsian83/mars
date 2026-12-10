use mars_install_proto::DiskChange;
use mars_install_proto::DiskEffect;
use mars_install_proto::UnfinishedAction;

use super::Confirmed;

pub(super) fn left_unfinished(install: &Confirmed) -> DiskEffect {
    let next_boot_offers = if install.erases_the_disk() {
        vec![UnfinishedAction::InstallAgain, UnfinishedAction::Leave]
    } else {
        vec![
            UnfinishedAction::InstallAgain,
            UnfinishedAction::Remove,
            UnfinishedAction::Leave,
        ]
    };
    DiskEffect::Unfinished { next_boot_offers }
}

pub(super) fn installed(install: &Confirmed) -> DiskEffect {
    let body = &install.plan.body;
    let table = install
        .erases_the_disk()
        .then(|| DiskChange::PartitionTableWritten {
            disk: body.path.clone(),
        });
    let created = body
        .partitions
        .iter()
        .map(|partition| DiskChange::PartitionCreated {
            partuuid: partition.partuuid.clone(),
        });
    DiskEffect::ChangedSafely {
        changes: table.into_iter().chain(created).collect(),
    }
}
