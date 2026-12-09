use rustix::process::Pid;

use super::launches::entry_scope;
use super::request::Adoption;
use super::starting::{app_scope_of, installed_apps};
use crate::mailbox::CmdError;
use crate::util::user_manager::UserManager;

pub(super) async fn adopt(adoption: Adoption) -> Result<(), CmdError> {
    let Adoption { pid, desktop_file } = adoption;
    let apps = installed_apps().await?;
    let entry = apps
        .entries()
        .iter()
        .find(|entry| entry.file == desktop_file)
        .ok_or_else(|| CmdError::not_found(format!("no app in {}", desktop_file.display())))?;
    let alive = Pid::from_raw(pid.cast_signed())
        .is_some_and(|pid| rustix::process::test_kill_process(pid).is_ok());
    if !alive {
        return Err(CmdError::new("failed", format!("process {pid} is gone")));
    }
    let app_scope = app_scope_of(&entry_scope(entry));
    let manager = UserManager::shared()
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
    manager
        .started_scope(&app_scope.unit, app_scope.properties(pid))
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
    log::info!("{} adopted process {pid} in {}", entry.id, app_scope.unit);
    Ok(())
}
