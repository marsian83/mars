use serde_json::Value;

use crate::modules::hypr;
use crate::util::user_manager::{Stopped, UserManager};

const UNIFIED_HIERARCHY: &str = "0::";

pub(super) async fn stop_unless_it_has_a_window(unit: &str) {
    let clients = match hypr::socket::query("clients").await {
        Ok(clients) => clients,
        Err(error) => {
            log::warn!("{unit} not stopped: no windows to check against ({error})");
            return;
        }
    };
    for pid in window_pids(&clients) {
        let Ok(cgroup) = tokio::fs::read_to_string(format!("/proc/{pid}/cgroup")).await else {
            continue;
        };
        if in_scope(&cgroup, unit) {
            log::info!("{unit} not stopped: window process {pid} is in it");
            return;
        }
    }
    let stopped = match UserManager::shared().await {
        Ok(manager) => manager.stop(unit).await,
        Err(error) => Err(error),
    };
    match stopped {
        Ok(Stopped::Now) => log::info!("stopped {unit}: its launch was cancelled"),
        Ok(Stopped::AlreadyGone) => {}
        Err(error) => log::warn!("{unit} not stopped: {error}"),
    }
}

fn window_pids(clients: &Value) -> Vec<u32> {
    clients
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|client| client.get("pid")?.as_u64())
        .filter_map(|pid| u32::try_from(pid).ok())
        .filter(|pid| *pid > 0)
        .collect()
}

fn in_scope(cgroup_file: &str, unit: &str) -> bool {
    cgroup_file
        .lines()
        .filter_map(|line| line.strip_prefix(UNIFIED_HIERARCHY))
        .any(|path| path.split('/').any(|name| name == unit))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const SCOPE: &str = "app-Hyprland-zen-0b70bbdd.scope";

    #[test]
    fn a_process_is_in_the_scope_its_unified_cgroup_names() {
        let path = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-graphical.slice";
        assert!(in_scope(&format!("{path}/{SCOPE}\n"), SCOPE));
        assert!(!in_scope(
            &format!("{path}/app-Hyprland-zen-11111111.scope\n"),
            SCOPE
        ));
        assert!(!in_scope(&format!("{path}/{SCOPE}-work\n"), SCOPE));
        assert!(!in_scope(&format!("1:name=systemd:/{SCOPE}\n"), SCOPE));
    }

    #[test]
    fn window_pids_skip_clients_without_a_process() {
        let clients = json!([{"pid": 41}, {"pid": -1}, {"pid": 0}, {"class": "x"}, {"pid": 42}]);
        assert_eq!(window_pids(&clients), [41, 42]);
        assert!(window_pids(&Value::Null).is_empty());
    }
}
