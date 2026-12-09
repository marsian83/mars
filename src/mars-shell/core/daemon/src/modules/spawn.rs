use std::env;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use rustix::process::Pid;
use serde_json::{Value, json};
use zbus::Connection;

use super::handlers;
use super::handlers::{AppOpening, ChosenTerminal, Opening};
use super::launch::ActivationLaunch;
use crate::args;
use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::options;
use crate::util;
use crate::util::accounts;
use crate::util::activatable_app;
use crate::util::activatable_app::{ActivatableApp, Activation, ActivationError};
use crate::util::app_scope;
use crate::util::app_scope::{APP_SLICE, AppScope, AppStartError, Intent};
use crate::util::desktop;
use crate::util::desktop::{AppIndex, Entry, StartError};
use crate::util::file_manager::{self, ShowError};
use crate::util::user_manager::UserManager;
use crate::util::xdg;

pub(super) struct Spawn;

impl Module for Spawn {
    fn id(&self) -> &'static str {
        "spawn"
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let terminal = Arc::new(Mutex::new(ChosenTerminal::default()));
            loop {
                let cmd = ctx.cmd().await;
                handle(&ctx, cmd, &terminal);
            }
        })
    }
}

const TERMINAL: &str = "xdg-terminal-exec";
const TERMINAL_RUNS: &str = "-e";
const TERMINAL_FOLDER: &str = "--dir=";
const SHELL_VARIABLE: &str = "SHELL";
const SHELL_WITHOUT_ONE: &str = "/bin/sh";
const XDG_OPEN: &str = "xdg-open";
const SHIMS: &str = ".local/share/mars/shims";
const NEW_WINDOW_ACTION_START: &str = "new-";
const NEW_WINDOW_ACTION_END: &str = "window";

#[derive(Debug, Clone, PartialEq)]
enum Asked {
    Start(Request),
    Open { uri: String, token: Option<String> },
    Adopt(Adoption),
}

#[derive(Debug, Clone, PartialEq)]
struct Adoption {
    pid: u32,
    desktop_file: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
enum Program {
    Command {
        argv: Vec<String>,
        started: Started,
    },
    Entry {
        id: String,
        action: Option<String>,
        parameter: Option<String>,
        files: Vec<String>,
    },
    Terminal {
        argv: Vec<String>,
        chosen: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
enum Started {
    InScope { slice: String },
    AsItIs,
}

impl Started {
    fn as_app() -> Started {
        Started::InScope {
            slice: APP_SLICE.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Request {
    program: Program,
    cwd: Option<PathBuf>,
    token: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct ScopeFor {
    app: String,
    slice: String,
    description: String,
    source_path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
struct Launch {
    argv: Vec<String>,
    cwd: Option<PathBuf>,
    token: Option<String>,
    scope: Option<ScopeFor>,
    intent: Option<Intent>,
}

#[derive(Debug, PartialEq)]
struct BusLaunch {
    desktop_id: String,
    app: ActivatableApp,
    activation: Activation,
    intent: Option<Intent>,
}

struct Args<'args>(&'args Value);

impl Args<'_> {
    fn text(&self, key: &str) -> Result<Option<String>, CmdError> {
        Ok(args::optional_text(self.0, key)?.map(String::from))
    }

    fn non_empty_text(&self, key: &str) -> Result<Option<String>, CmdError> {
        Ok(self.text(key)?.filter(|text| !text.is_empty()))
    }

    fn flag(&self, key: &str) -> Result<bool, CmdError> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(flag)) => Ok(*flag),
            Some(_) => Err(CmdError::bad_request(format!("{key}: true or false"))),
        }
    }

    fn strings(&self, key: &str) -> Result<Vec<String>, CmdError> {
        let wrong = || CmdError::bad_request(format!("{key}: a list of strings"));
        let list = self
            .0
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(wrong)?;
        list.iter()
            .map(|item| item.as_str().map(String::from).ok_or_else(wrong))
            .collect()
    }

    fn process_id(&self, key: &str) -> Result<u32, CmdError> {
        self.0
            .get(key)
            .and_then(Value::as_u64)
            .and_then(|pid| u32::try_from(pid).ok())
            .filter(|&pid| pid > 0)
            .ok_or_else(|| CmdError::bad_request(format!("{key}: a process id")))
    }

    fn absolute_path(&self, key: &str) -> Result<PathBuf, CmdError> {
        self.non_empty_text(key)?
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| CmdError::bad_request(format!("{key}: an absolute path")))
    }

    fn absolute_paths(&self, key: &str) -> Result<Vec<String>, CmdError> {
        if matches!(self.0.get(key), None | Some(Value::Null)) {
            return Ok(Vec::new());
        }
        let paths = self.strings(key)?;
        if paths.iter().any(|path| !path.starts_with('/')) {
            return Err(CmdError::bad_request(format!("{key}: absolute paths")));
        }
        Ok(paths)
    }
}

type ShellOf = fn() -> Option<String>;

fn plan(verb: &str, args: &Value, shell: ShellOf) -> Result<Asked, CmdError> {
    let args = Args(args);
    let token = args.non_empty_text("token")?;
    let program = match verb {
        "spawn.cmd" => command_program(&args, shell)?,
        "spawn.open" => {
            let uri = args
                .non_empty_text("uri")?
                .ok_or_else(|| CmdError::bad_request("uri: a string".into()))?;
            return Ok(Asked::Open { uri, token });
        }
        "spawn.adopt" => {
            return Ok(Asked::Adopt(Adoption {
                pid: args.process_id("pid")?,
                desktop_file: args.absolute_path("desktop_file")?,
            }));
        }
        "spawn.app" => {
            let id = args
                .non_empty_text("desktop_id")?
                .ok_or_else(|| CmdError::bad_request("desktop_id: a string".into()))?;
            let action = args.non_empty_text("action")?;
            let parameter = args.text("parameter")?;
            if parameter.is_some() && action.is_none() {
                return Err(CmdError::bad_request(
                    "parameter: only with an action".into(),
                ));
            }
            Program::Entry {
                id,
                action,
                parameter,
                files: args.absolute_paths("files")?,
            }
        }
        other => return Err(CmdError::unknown(format!("no command {other}"))),
    };
    let cwd = match args.text("cwd")? {
        None => None,
        Some(cwd) => {
            let cwd = PathBuf::from(&cwd);
            if !cwd.is_absolute() {
                return Err(CmdError::bad_request("cwd: an absolute path".into()));
            }
            Some(cwd)
        }
    };
    Ok(Asked::Start(Request {
        program,
        cwd,
        token,
    }))
}

fn command_program(args: &Args<'_>, shell: ShellOf) -> Result<Program, CmdError> {
    let argv = args.strings("argv")?;
    let terminal = args.flag("terminal")?;
    if argv.is_empty() && !terminal {
        return Err(CmdError::bad_request("argv: empty".into()));
    }
    let folder = args.text("folder")?;
    if !terminal {
        if folder.is_some() {
            return Err(CmdError::bad_request("folder: only with terminal".into()));
        }
        let slice = args.non_empty_text("slice")?;
        let started = if args.flag("app")? {
            match slice {
                Some(slice) if slice.strip_suffix(".slice").is_some() && !slice.contains('/') => {
                    Started::InScope { slice }
                }
                Some(_) => return Err(CmdError::bad_request("slice: a name ending .slice".into())),
                None => Started::as_app(),
            }
        } else if slice.is_some() {
            return Err(CmdError::bad_request("slice: only with app".into()));
        } else {
            Started::AsItIs
        };
        return Ok(Program::Command { argv, started });
    }
    let mut in_terminal = vec![TERMINAL.to_string()];
    if let Some(folder) = &folder {
        if !folder.starts_with('/') {
            return Err(CmdError::bad_request("folder: an absolute path".into()));
        }
        in_terminal.push(format!("{TERMINAL_FOLDER}{folder}"));
    }
    let argv = if argv.is_empty() && folder.is_some() {
        vec![shell().unwrap_or_else(|| SHELL_WITHOUT_ONE.to_string())]
    } else {
        argv
    };
    if !argv.is_empty() {
        in_terminal.push(TERMINAL_RUNS.into());
    }
    in_terminal.extend(argv);
    Ok(Program::Terminal {
        argv: in_terminal,
        chosen: None,
    })
}

fn launches(request: Request, apps: &AppIndex) -> Result<Vec<Launch>, CmdError> {
    let Request {
        program,
        cwd,
        token,
    } = request;
    let (argv, scope) = match program {
        Program::Command { argv, started } => {
            let scope = match started {
                Started::AsItIs => None,
                Started::InScope { slice } => Some(command_scope(&argv[0], slice)),
            };
            (argv, scope)
        }
        Program::Terminal { argv, chosen } => {
            let scope = terminal_scope(chosen.as_deref(), &argv[0], apps);
            (argv, Some(scope))
        }
        Program::Entry {
            id, action, files, ..
        } => {
            let entry = apps
                .entry(&id)
                .ok_or_else(|| CmdError::not_found(format!("no app {id}")))?;
            return entry_launches(entry, action.as_deref(), &files, cwd, token.as_deref());
        }
    };
    Ok(vec![Launch {
        argv,
        cwd,
        token,
        scope,
        intent: None,
    }])
}

fn entry_launches(
    entry: &Entry,
    action: Option<&str>,
    files: &[String],
    cwd: Option<PathBuf>,
    token: Option<&str>,
) -> Result<Vec<Launch>, CmdError> {
    let lines = entry
        .command_lines(action, files)
        .map_err(|error| match error {
            StartError::NoAction { .. } => CmdError::not_found(error.to_string()),
            StartError::Exec { .. } => CmdError::new("failed", error.to_string()),
        })?;
    let scope = entry_scope(entry);
    let intent = intent_of_action(action);
    let cwd = entry.working_dir.clone().or(cwd);
    Ok(lines
        .into_iter()
        .map(|line| Launch {
            argv: if entry.terminal {
                [TERMINAL.to_string(), TERMINAL_RUNS.to_string()]
                    .into_iter()
                    .chain(line)
                    .collect()
            } else {
                line
            },
            cwd: cwd.clone(),
            token: token.map(str::to_string),
            scope: Some(scope.clone()),
            intent,
        })
        .collect())
}

fn terminal_scope(chosen: Option<&str>, program: &str, apps: &AppIndex) -> ScopeFor {
    chosen.and_then(|id| apps.entry(id)).map_or_else(
        || command_scope(program, APP_SLICE.to_string()),
        entry_scope,
    )
}

fn bus_launch_of(request: &Request, apps: &AppIndex) -> Option<BusLaunch> {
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
    })
}

fn intent_of_action(action: Option<&str>) -> Option<Intent> {
    action
        .is_some_and(opens_a_new_window)
        .then_some(Intent::NewWindow)
}

fn opens_a_new_window(action: &str) -> bool {
    action
        .strip_prefix(NEW_WINDOW_ACTION_START)
        .is_some_and(|rest| rest.ends_with(NEW_WINDOW_ACTION_END))
}

#[must_use]
pub(super) fn new_window_action(entry: &Entry) -> Option<&str> {
    entry
        .actions
        .iter()
        .map(|action| action.id.as_str())
        .find(|action| opens_a_new_window(action))
}

fn users_shell() -> Option<String> {
    env::var(SHELL_VARIABLE)
        .ok()
        .filter(|shell| !shell.is_empty())
        .or_else(|| accounts::login_shell(rustix::process::getuid().as_raw()))
}

fn entry_scope(entry: &Entry) -> ScopeFor {
    ScopeFor {
        app: app_scope::app_of_entry(&entry.id).to_string(),
        slice: APP_SLICE.to_string(),
        description: entry.description(),
        source_path: Some(entry.file.clone()),
    }
}

fn command_scope(program: &str, slice: String) -> ScopeFor {
    let name = Path::new(program).file_name().map_or_else(
        || program.to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    ScopeFor {
        app: name.clone(),
        slice,
        description: name,
        source_path: None,
    }
}

fn handle(ctx: &Ctx, cmd: Cmd, terminal: &Arc<Mutex<ChosenTerminal>>) {
    if !cmd.verb.starts_with("spawn.") {
        let verb = &cmd.verb;
        return cmd
            .reply
            .err(CmdError::unknown(format!("no command {verb}")));
    }
    if let Err(error) = ctx.acting() {
        return cmd.reply.err(error);
    }
    let asked = match plan(&cmd.verb, &cmd.args, users_shell) {
        Ok(asked) => asked,
        Err(error) => return cmd.reply.err(error),
    };
    let hub = ctx.hub.clone();
    let terminal = Arc::clone(terminal);
    ctx.spawn(async move {
        let started = match asked {
            Asked::Start(request) => {
                let request = in_chosen_terminal(request, terminal).await;
                start_all(&hub, request).await
            }
            Asked::Open { uri, token } => open(&hub, uri, token).await,
            Asked::Adopt(adoption) => adopt(adoption).await,
        };
        cmd.reply.send(started.map(|()| json!({})));
    });
}

async fn open(hub: &Hub, uri: String, token: Option<String>) -> Result<(), CmdError> {
    let opening = tokio::task::spawn_blocking(move || handlers::default_opening(&uri))
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))??;
    let program = match opening {
        Opening::App(opening) => app_program(opening),
        Opening::ShowInFolder {
            file,
            opened_as,
            folder,
        } => {
            let shown_by = file_manager::bus_name(hub.profile());
            match file_manager::show_item(shown_by, Path::new(&file), token.as_deref()).await {
                Ok(()) => return Ok(()),
                Err(ShowError::Failed(error)) => return Err(CmdError::from(&error)),
                Err(ShowError::NoFileManager) => {
                    app_program(folder.ok_or_else(|| handlers::no_app_or_file_manager(&opened_as))?)
                }
            }
        }
        Opening::UnhandledLink(link) => link_program(link, real_xdg_open)?,
    };
    let request = Request {
        program,
        cwd: None,
        token,
    };
    start_all(hub, request).await
}

fn real_xdg_open() -> Option<PathBuf> {
    util::which_outside(XDG_OPEN, &xdg::home().join(SHIMS))
}

fn app_program(AppOpening { app, argument }: AppOpening) -> Program {
    Program::Entry {
        id: app,
        action: None,
        parameter: None,
        files: vec![argument],
    }
}

fn link_program(
    link: String,
    xdg_open: impl FnOnce() -> Option<PathBuf>,
) -> Result<Program, CmdError> {
    let xdg_open = xdg_open()
        .ok_or_else(|| CmdError::new("failed", format!("{XDG_OPEN}: No such file or directory")))?;
    Ok(Program::Command {
        argv: vec![xdg_open.to_string_lossy().into_owned(), link],
        started: Started::as_app(),
    })
}

async fn adopt(adoption: Adoption) -> Result<(), CmdError> {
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

async fn installed_apps() -> Result<Arc<AppIndex>, CmdError> {
    tokio::task::spawn_blocking(desktop::installed_apps)
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))
}

async fn in_chosen_terminal(request: Request, terminal: Arc<Mutex<ChosenTerminal>>) -> Request {
    if !matches!(request.program, Program::Terminal { .. }) {
        return request;
    }
    let chosen = tokio::task::spawn_blocking(move || {
        terminal
            .lock()
            .map_or_else(|_| handlers::chosen_terminal(), |mut kept| kept.entry())
    })
    .await
    .ok()
    .flatten();
    with_chosen_terminal(request, chosen)
}

fn with_chosen_terminal(request: Request, chosen: Option<(String, Option<String>)>) -> Request {
    let argv = match &request.program {
        Program::Terminal { argv, .. } => argv.clone(),
        _ => return request,
    };
    let program = match chosen {
        Some((id, action)) if argv.len() == 1 => Program::Entry {
            id,
            action,
            parameter: None,
            files: Vec::new(),
        },
        chosen => Program::Terminal {
            argv,
            chosen: chosen.map(|(id, _)| id),
        },
    };
    Request { program, ..request }
}

async fn start_all(hub: &Hub, request: Request) -> Result<(), CmdError> {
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
        start(launch).await?;
    }
    Ok(())
}

async fn reachable_session(app: &ActivatableApp) -> Option<&'static Connection> {
    let session = match activatable_app::session().await {
        Ok(session) => session,
        Err(error) => {
            log::warn!("no session bus to activate apps on: {error}");
            return None;
        }
    };
    app.is_reachable(session).await.then_some(session)
}

async fn activate(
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
    } = bus_launch;
    log::info!("activating {desktop_id} on the session bus: {activation}");
    let launch = ActivationLaunch::told(hub, desktop_id, *intent);
    let activated = app.activate(session, activation, token).await;
    if activated.is_err()
        && let Some(launch) = launch
    {
        launch.failed();
    }
    activated
}

pub(super) async fn open_as_app(
    hub: &Hub,
    uri: &str,
    token: Option<String>,
) -> Result<(), CmdError> {
    open(hub, uri.to_string(), token).await
}

pub(super) async fn start_app_with_files(
    hub: &Hub,
    desktop_id: &str,
    files: &[String],
    token: Option<&str>,
) -> Result<(), CmdError> {
    let request = Request {
        program: Program::Entry {
            id: desktop_id.to_string(),
            action: None,
            parameter: None,
            files: files.to_vec(),
        },
        cwd: None,
        token: token.map(String::from),
    };
    start_all(hub, request).await
}

pub(super) async fn start_app_action(
    hub: &Hub,
    desktop_id: &str,
    action: Option<&str>,
    token: Option<&str>,
) -> Result<(), CmdError> {
    let request = Request {
        program: Program::Entry {
            id: desktop_id.to_string(),
            action: action.map(String::from),
            parameter: None,
            files: Vec::new(),
        },
        cwd: None,
        token: token.map(String::from),
    };
    start_all(hub, request).await
}

pub(super) async fn start_in_background(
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
    start(&launch).await
}

async fn start(launch: &Launch) -> Result<(), CmdError> {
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
            if let Some(intent) = launch.intent {
                app_scope::set_intent(&app_scope.unit, intent);
            }
            let placed = in_new_scope(command, &app_scope).await;
            if placed.is_err() {
                let _forgotten = app_scope::take_intent(&app_scope.unit);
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

fn app_scope_of(scope: &ScopeFor) -> AppScope {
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
    app_scope::spawn_in_new_scope(command, app_scope, manager).await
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

pub(super) fn child_env(command: &mut Command, token: Option<&str>) {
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

#[cfg(test)]
mod goldens;
