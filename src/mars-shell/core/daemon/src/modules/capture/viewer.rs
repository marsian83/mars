use zbus::fdo::DBusProxy;
use zbus::names::BusName;

use super::board::Route;
use super::own::OwnProcesses;
use super::portal_readers::{self, Reader};
use super::session::Session;
use crate::util::activatable_app;
use crate::util::desktop;
use crate::util::process_stat;
use crate::util::requester::Requester;
use crate::util::user_manager::UserManager;

const SHELL_UNIT: &str = "mars-ui.service";
const PORTAL_NAME: &str = "org.freedesktop.impl.portal.desktop.hyprland";
const UNKNOWN_KEY: &str = "unknown";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Viewer {
    pub key: String,
    pub name: Option<String>,
    pub icon: Option<String>,
}

impl Viewer {
    pub(super) fn unknown() -> Viewer {
        Viewer {
            key: UNKNOWN_KEY.to_string(),
            name: None,
            icon: None,
        }
    }

    fn sandboxed(app_id: &str) -> Viewer {
        let app = desktop::installed_apps().app_for(app_id);
        let name = app
            .as_ref()
            .map_or_else(|| app_id.to_string(), |app| app.name.clone());
        Viewer {
            key: name.to_lowercase(),
            name: Some(name),
            icon: app.and_then(|app| app.icon),
        }
    }

    fn of(requester: Requester) -> Viewer {
        let name = requester.app.unwrap_or(requester.process);
        Viewer {
            key: name.to_lowercase(),
            name: Some(name),
            icon: requester.icon,
        }
    }
}

pub(super) struct Watching {
    pub route: Route,
    pub viewers: Vec<Viewer>,
}

pub(super) async fn watching(session: &Session, own: &OwnProcesses) -> Option<Watching> {
    if own.include(&session.lineage) {
        return None;
    }
    if !still_the_client(session) {
        return Some(Watching {
            route: Route::Direct,
            viewers: vec![Viewer::unknown()],
        });
    }
    if is_the_shell(session.pid).await {
        return None;
    }
    if is_the_portal(session.pid).await {
        return Some(Watching {
            route: Route::Portal,
            viewers: reading_the_portal(session.pid).await,
        });
    }
    Some(Watching {
        route: Route::Direct,
        viewers: vec![named(session.pid).await],
    })
}

async fn reading_the_portal(portal_pid: u32) -> Vec<Viewer> {
    let mut viewers = Vec::new();
    for reader in portal_readers::reading_from(portal_pid).await {
        viewers.push(match reader {
            Reader::Process(pid) => named(pid).await,
            Reader::Sandboxed(app_id) => Viewer::sandboxed(&app_id),
        });
    }
    if viewers.is_empty() {
        viewers.push(Viewer::unknown());
    }
    viewers
}

fn still_the_client(session: &Session) -> bool {
    session.pid != 0
        && process_stat::of(session.pid).is_some_and(|stat| stat.started == session.started)
}

async fn named(pid: u32) -> Viewer {
    Requester::of(pid)
        .await
        .map_or_else(Viewer::unknown, Viewer::of)
}

async fn is_the_shell(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let Ok(manager) = UserManager::shared().await else {
        return false;
    };
    manager
        .main_pid(SHELL_UNIT)
        .await
        .is_ok_and(|shell| shell == pid)
}

async fn is_the_portal(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let Ok(bus) = activatable_app::session().await else {
        return false;
    };
    let (Ok(proxy), Ok(name)) = (DBusProxy::new(bus).await, BusName::try_from(PORTAL_NAME)) else {
        return false;
    };
    proxy
        .get_connection_unix_process_id(name)
        .await
        .is_ok_and(|portal| portal == pid)
}
