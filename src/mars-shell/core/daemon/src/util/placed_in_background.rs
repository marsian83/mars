use super::user_manager::UserManager;

const SLICE: &str = "background.slice";

pub async fn placed_in_background(unit_prefix: &str, pid: u32) {
    let Ok(manager) = UserManager::shared().await else {
        return;
    };
    let unit = format!("{unit_prefix}-{pid}.scope");
    if let Err(error) = manager.start_scope(&unit, SLICE, &[pid]).await {
        log::debug!("{unit_prefix} {pid} stays in the core's cgroup: {error}");
    }
}
