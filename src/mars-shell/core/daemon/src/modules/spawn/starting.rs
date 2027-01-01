use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;

use super::activation::{activate, bus_launch_of, reachable_session};
use super::launches::{command_scope, launches};
use super::opening::SHIM_GUARD;
use super::request::{BusLaunch, Launch, Program, Request, ScopeFor};
use super::running_terminal::running_terminal_launches;
use super::terminal_folder::check_opens;
use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::modules::launch;
use crate::util;
use crate::util::activatable_app::ActivationError;
use crate::util::app_scope::{self, APP_SLICE, AppScope, AppStartError, Intent, UnitLaunch};
use crate::util::child_env::child_env;
use crate::util::desktop::{self, AppIndex};
use crate::util::icon_rect::IconRect;
use crate::util::user_manager::UserManager;
use crate::util::xdg;

pub(super) async fn installed_apps() -> Result<Arc<AppIndex>, CmdError> {
    tokio::task::spawn_blocking(desktop::installed_apps)
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))
}

pub(super) async fn start_all(hub: &Hub, request: Request) -> Result<(), CmdError> {
    if let Some(desktop_id) = request.plain_app()
        && launch::bring_back_minimized(hub, desktop_id).await
    {
        return Ok(());
    }
    let terminal_folder = match &request.program {
        Program::Terminal { folder, .. } => folder.clone(),
        _ => None,
    };
    let folder_checked = terminal_folder.is_some();
    if let Some(folder) = terminal_folder {
        check_opens(folder).await?;
    }
    let apps = if matches!(
        request.program,
        Program::Entry { .. } | Program::Terminal { .. }
    ) {
        installed_apps().await?
    } else {
        Arc::default()
    };
    let token = request.token.as_deref();
    if let Some(bus_launch) = bus_launch_of(&request, &apps)
        && started_on_the_bus(hub, &[bus_launch], token).await?
    {
        return Ok(());
    }
    if let Some(bus_launches) = running_terminal_launches(&request, &apps).await
        && started_on_the_bus(hub, &bus_launches, token).await?
    {
        return Ok(());
    }
    let drawn = Drawn {
        from: request.from,
        place: request.place.clone(),
    };
    let launches = launches(request, &apps)?;
    if !folder_checked
        && let Some(cwd) = launches.iter().find_map(|launch| launch.cwd.as_ref())
        && !cwd.is_dir()
    {
        return Err(CmdError::bad_request(format!(
            "cwd: {} isn't a folder",
            cwd.display()
        )));
    }
    for launch in &launches {
        log::info!("starting {:?}", launch.argv);
        start(launch, drawn.clone()).await?;
    }
    Ok(())
}

async fn started_on_the_bus(
    hub: &Hub,
    bus_launches: &[BusLaunch],
    token: Option<&str>,
) -> Result<bool, CmdError> {
    let Some(first) = bus_launches.first() else {
        return Ok(false);
    };
    let Some(session) = reachable_session(&first.app).await else {
        return Ok(false);
    };
    for bus_launch in bus_launches {
        let desktop_id = &bus_launch.desktop_id;
        match activate(hub, session, bus_launch, token).await {
            Ok(()) => {}
            Err(ActivationError::NotOnTheBus(error) | ActivationError::NoSuchAction(error)) => {
                log::info!("{desktop_id}: {error}; starting its Exec line instead");
                return Ok(false);
            }
            Err(ActivationError::Failed(error)) => {
                log::warn!("{desktop_id}: {error}");
                return Err(CmdError::new("failed", format!("{desktop_id}: {error}")));
            }
        }
    }
    Ok(true)
}

pub async fn start_in_background(argv: &[&str], slice: Option<&str>) -> Result<(), CmdError> {
    let argv: Vec<String> = argv.iter().map(ToString::to_string).collect();
    let launch = Launch {
        scope: Some(command_scope(
            &argv[0],
            slice.unwrap_or(APP_SLICE).to_string(),
        )),
        argv,
        cwd: None,
        token: None,
        intent: Some(Intent::NoWindow),
        past_shims: false,
    };
    start(&launch, Drawn::default()).await
}

#[derive(Clone, Default)]
struct Drawn {
    from: Option<IconRect>,
    place: Option<String>,
}

async fn start(launch: &Launch, drawn: Drawn) -> Result<(), CmdError> {
    let mut command = Command::new(&launch.argv[0]);
    command
        .args(&launch.argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    child_env(&mut command, launch.token.as_deref());
    if launch.past_shims {
        command.env(SHIM_GUARD, launch.argv[1..].join(" "));
    }
    if let Some(dir) = launch.cwd.clone().or_else(home_dir) {
        command.current_dir(dir);
    }
    let started = match launch.scope.as_ref().map(app_scope_of) {
        None => util::spawn_detached(command).map_err(AppStartError::from),
        Some(app_scope) => {
            let noted = UnitLaunch {
                intent: launch.intent,
                from: drawn.from,
                place: drawn.place,
            };
            if noted != UnitLaunch::default() {
                app_scope::set_launch(&app_scope.unit, noted);
            }
            let placed = in_new_scope(command, &app_scope).await;
            if placed.is_err() {
                let _forgotten = app_scope::take_launch(&app_scope.unit);
            }
            placed
        }
    };
    started.map_err(|error| {
        let name = &launch.argv[0];
        log::warn!("{name}: {error}");
        let reason = match &error {
            AppStartError::Start(error) => io_text(error),
            AppStartError::Scope(error) => error.to_string(),
        };
        CmdError::new("failed", format!("{name}: {reason}"))
    })
}

pub(super) fn app_scope_of(scope: &ScopeFor) -> AppScope {
    AppScope {
        unit: app_scope::fresh_unit_name(&scope.app),
        slice: scope.slice.clone(),
        description: scope.description.clone(),
        source_path: scope.source_path.clone(),
    }
}

async fn in_new_scope(command: Command, app_scope: &AppScope) -> Result<(), AppStartError> {
    let manager = UserManager::shared()
        .await
        .map_err(|error| AppStartError::Scope(error.into()))?;
    let child = app_scope::spawn_in_new_scope(command, app_scope, manager).await?;
    util::reaped_when_done(child);
    Ok(())
}

fn home_dir() -> Option<PathBuf> {
    Some(xdg::home())
        .filter(|home| !home.as_os_str().is_empty())
        .filter(|home| home.is_dir())
}

fn io_text(error: &io::Error) -> String {
    let text = error.to_string();
    match text.find(" (os error") {
        Some(errno_at) => text[..errno_at].to_string(),
        None => text,
    }
}
