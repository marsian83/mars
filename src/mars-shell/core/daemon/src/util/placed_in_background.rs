use super::user_manager::UserManager;

const BACKGROUND: &str = "background.slice";
const APPS: &str = "app.slice";

pub async fn placed_in_background(unit_prefix: &str, pid: u32) {
    placed_in(BACKGROUND, unit_prefix, pid).await;
}

pub(super) async fn placed_among_apps(unit_prefix: &str, pid: u32) {
    placed_in(APPS, unit_prefix, pid).await;
}

async fn placed_in(slice: &str, unit_prefix: &str, pid: u32) {
    let Ok(manager) = UserManager::shared().await else {
        return;
    };
    let unit = format!("{unit_prefix}-{pid}.scope");
    if let Err(error) = manager.start_scope(&unit, slice, &[pid]).await {
        log::debug!("{unit_prefix} {pid} stays in the core's cgroup: {error}");
    }
}
