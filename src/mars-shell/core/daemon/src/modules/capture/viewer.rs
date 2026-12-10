use zbus::fdo::DBusProxy;
use zbus::names::BusName;

use super::board::Route;
use super::own::OwnProcesses;
use super::session::Session;
use crate::util::activatable_app;
use crate::util::process_stat;
use crate::util::viewers::pipewire_readers::Source;
use crate::util::viewers::{self, Viewer};

const PORTAL_NAME: &str = "org.freedesktop.impl.portal.desktop.hyprland";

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
    if viewers::shell_pid().await == Some(session.pid) {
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
        viewers: vec![
            Viewer::of_process(session.pid)
                .await
                .unwrap_or_else(Viewer::unknown),
        ],
    })
}

async fn reading_the_portal(portal_pid: u32) -> Vec<Viewer> {
    let mut viewers = Viewer::all_reading(&Source::Client(portal_pid)).await;
    if viewers.is_empty() {
        viewers.push(Viewer::unknown());
    }
    viewers
}

fn still_the_client(session: &Session) -> bool {
    session.pid != 0
        && process_stat::of(session.pid).is_some_and(|stat| stat.started == session.started)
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
