use std::env;
use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;

use super::activation::{activate, bus_launch_of, reachable_session};
use super::launches::{command_scope, launches};
use super::request::{Launch, Program, Request, ScopeFor};
use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::options;
use crate::util;
use crate::util::activatable_app::ActivationError;
use crate::util::app_scope::{self, APP_SLICE, AppScope, AppStartError, Intent, UnitLaunch};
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
    let apps = if matches!(
        request.program,
        Program::Entry { .. } | Program::Terminal { .. }
    ) {
        installed_apps().await?
    } else {
        Arc::default()
    };
    if let Some(bus_launch) = bus_launch_of(&request, &apps)
        && let Some(session) = reachable_session(&bus_launch.app).await
    {
        let desktop_id = &bus_launch.desktop_id;
        match activate(hub, session, &bus_launch, request.token.as_deref()).await {
            Ok(()) => return Ok(()),
            Err(ActivationError::NotOnTheBus(error)) => {
                log::info!("{desktop_id}: {error}; starting its Exec line instead");
            }
            Err(ActivationError::Failed(error)) => {
                log::warn!("{desktop_id}: {error}");
                return Err(CmdError::new("failed", format!("{desktop_id}: {error}")));
            }
        }
    }
    let from = request.from;
    let launches = launches(request, &apps)?;
    if let Some(cwd) = launches.iter().find_map(|launch| launch.cwd.as_ref())
        && !cwd.is_dir()
    {
        return Err(CmdError::bad_request(format!(
            "cwd: {} isn't a folder",
            cwd.display()
        )));
    }
    for launch in &launches {
        log::info!("starting {:?}", launch.argv);
        start(launch, from).await?;
    }
    Ok(())
}

pub(crate) async fn start_in_background(
    argv: &[&str],
    slice: Option<&str>,
) -> Result<(), CmdError> {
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
    };
    start(&launch, None).await
}

async fn start(launch: &Launch, from: Option<IconRect>) -> Result<(), CmdError> {
    let mut command = Command::new(&launch.argv[0]);
    command
        .args(&launch.argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    child_env(&mut command, launch.token.as_deref());
    if let Some(dir) = launch.cwd.clone().or_else(home_dir) {
        command.current_dir(dir);
    }
    let started = match launch.scope.as_ref().map(app_scope_of) {
        None => util::spawn_detached(command).map_err(AppStartError::from),
        Some(app_scope) => {
            let noted = UnitLaunch {
                intent: launch.intent,
                from,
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

pub(crate) fn child_env(command: &mut Command, token: Option<&str>) {
    for var in [
        "LD_PRELOAD",
        "PYTHONPATH",
        "XDG_ACTIVATION_TOKEN",
        "DESKTOP_STARTUP_ID",
    ] {
        command.env_remove(var);
    }
    for var in ["XDG_STATE_HOME", "XDG_CACHE_HOME"] {
        let marker = format!("MARS_CORE_USER_{var}");
        if env::var_os(&marker).is_some() {
            match options::user_dir(var) {
                Some(value) => command.env(var, value),
                None => command.env_remove(var),
            };
            command.env_remove(marker);
        }
    }
    if let Some(token) = token {
        command.env("XDG_ACTIVATION_TOKEN", token);
    }
}
