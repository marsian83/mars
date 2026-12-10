use std::path::Path;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;

use super::StepContext;
use super::StepError;
use super::disk_reads;
use super::failure::complete_but_not_started;
use super::target::InstalledDisk;
use super::target::Released;
use super::target::TargetSystem;
use super::target::failures;
use super::target::planned_table;
use super::target::release_target;
use super::target::system_files;
use super::tool;
use crate::devices::Devices;
use crate::journal::DiskJournal;
use crate::journal::JournalError;
use crate::journal::NvramRecord;
use crate::journal::Phase;
use crate::journal::RootName;
use crate::journal::Unreadable;
use crate::runner::Runner;

const INSTALL_LOG: &str = "/var/log/mars-install.log";
const RENAME: &str = "rename the root partition";

pub async fn finalize<R: Runner, D: Devices>(
    context: &StepContext<R, D>,
    target: &TargetSystem,
    disk: &InstalledDisk,
    install_log: &Path,
    mut journal: DiskJournal,
) -> Result<Released, StepError> {
    let effect = complete_but_not_started();
    rename_root(context, disk, &effect).await?;
    journal
        .set_phase(Phase::Done)
        .await
        .map_err(|error| journal_failed(&error, &effect))?;
    let install_id = journal.record().install_id.clone();
    NvramRecord::forget(context.efivars.as_ref(), &install_id, Unreadable::Keep)
        .map_err(|error| journal_failed(&error, &effect))?;
    let log = tokio::fs::read(install_log).await.map_err(|error| {
        failures::host_file_failed(&install_log.display().to_string(), &error, &effect)
    })?;
    target
        .files(&effect)
        .place(vec![system_files::secret_file(INSTALL_LOG, log)])
        .await?;
    journal
        .remove()
        .await
        .map_err(|error| journal_failed(&error, &effect))?;
    release_target(context, disk, &effect).await
}

async fn rename_root<R: Runner, D: Devices>(
    context: &StepContext<R, D>,
    disk: &InstalledDisk,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let rename = RootName::Finished.relabel(&disk.disk_path, disk.root.number);
    tool::succeeded(&context.runner, &rename, effect).await?;
    let table = disk_reads::table_now(&context.disks, &disk.disk_path, effect).await?;
    if planned_table::root_is_named(&table, disk, RootName::Finished.as_str()) {
        Ok(())
    } else {
        Err(failures::not_as_planned(
            RENAME,
            &format!(
                "it is not named {} on the disk",
                RootName::Finished.as_str()
            ),
            effect,
        ))
    }
}

fn journal_failed(error: &JournalError, effect: &DiskEffect) -> StepError {
    StepError::new(ErrorCode::ToolFailed, effect.clone()).with_line(error.to_string())
}
