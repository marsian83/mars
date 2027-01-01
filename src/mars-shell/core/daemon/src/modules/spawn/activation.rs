use zbus::Connection;

use super::launches::intent_of_action;
use super::request::{BusLaunch, Program, Request};
use crate::hub::Hub;
use crate::modules::launch::ActivationLaunch;
use crate::util::activatable_app::{self, ActivatableApp, Activation, ActivationError};
use crate::util::desktop::AppIndex;

pub(super) fn bus_launch_of(request: &Request, apps: &AppIndex) -> Option<BusLaunch> {
    let Program::Entry {
        id,
        action,
        parameter,
        files,
    } = &request.program
    else {
        return None;
    };
    let entry = apps.entry(id)?;
    let app = ActivatableApp::of(entry)?;
    if let Some(action) = action
        && !entry.actions.iter().any(|listed| &listed.id == action)
    {
        return None;
    }
    Some(BusLaunch {
        desktop_id: id.clone(),
        app,
        activation: Activation::of(action.as_deref(), parameter.as_deref(), files)?,
        intent: intent_of_action(action.as_deref()),
        from: request.from,
        place: request.place.clone(),
    })
}

pub(super) async fn reachable_session(app: &ActivatableApp) -> Option<&'static Connection> {
    let session = match activatable_app::session().await {
        Ok(session) => session,
        Err(error) => {
            log::warn!("no session bus to activate apps on: {error}");
            return None;
        }
    };
    app.is_reachable(session).await.then_some(session)
}

pub(super) async fn activate(
    hub: &Hub,
    session: &Connection,
    bus_launch: &BusLaunch,
    token: Option<&str>,
) -> Result<(), ActivationError> {
    let BusLaunch {
        desktop_id,
        app,
        activation,
        intent,
        from,
        place,
    } = bus_launch;
    log::info!("activating {desktop_id} on the session bus: {activation}");
    let launch = ActivationLaunch::told(hub, desktop_id, *intent, *from, place.clone());
    let activated = app.activate(session, activation, token).await;
    if activated.is_err()
        && let Some(launch) = launch
    {
        launch.failed();
    }
    activated
}
