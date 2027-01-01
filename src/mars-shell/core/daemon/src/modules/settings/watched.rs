use std::fs::{self, File};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rustix::fs::FlockOperation;
use rustix::process::{Pid, PidfdFlags};
use serde_json::Value;
use tokio::io::unix::AsyncFd;
use tokio::process::Child;

use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::options::Profile;
use crate::util::app_scope;
use crate::util::app_scope::{AppScope, Intent, UnitLaunch};
use crate::util::child_env::child_env;
use crate::util::user_manager::{JobError, UserManager};
use crate::util::{self, xdg};

const PROGRAM: &str = "mars-ui";
const WINDOW_SLICE: &str = "app.slice";

pub enum Watched {
    Child(Child),
    Adopted { pid: i32, exited: AsyncFd<OwnedFd> },
}

fn held_by_another(lock: &File) -> bool {
    rustix::fs::flock(lock, FlockOperation::NonBlockingLockShared).is_err()
}

#[must_use]
pub fn lock_path(ctx: &Ctx, lock_file: &str) -> PathBuf {
    let folder = ctx.opts.socket.parent().unwrap_or(&ctx.opts.dir);
    folder.join(lock_file)
}

#[must_use]
pub fn window_program(profile: Profile) -> PathBuf {
    match profile {
        Profile::Live => mars_prefix::bin().join(PROGRAM),
        Profile::Dev | Profile::Test => {
            util::which(PROGRAM).unwrap_or_else(|| PathBuf::from(PROGRAM))
        }
    }
}

#[must_use]
pub fn is_focused(ctx: &Ctx, app_id: &str) -> bool {
    ctx.hub
        .get("hypr.active")
        .is_some_and(|active| active.get("class").and_then(Value::as_str) == Some(app_id))
}

impl Watched {
    pub fn started(
        ctx: &Ctx,
        app: &str,
        desktop_id: &str,
        token: Option<&str>,
    ) -> Result<Watched, CmdError> {
        Self::spawned(ctx, app, token, window_scope(desktop_id))
    }

    pub fn started_hidden(ctx: &Ctx, app: &str, desktop_id: &str) -> Result<Watched, CmdError> {
        Self::spawned(ctx, app, None, hidden_scope(desktop_id))
    }

    fn spawned(
        ctx: &Ctx,
        app: &str,
        token: Option<&str>,
        scope: AppScope,
    ) -> Result<Watched, CmdError> {
        let profile = match ctx.opts.profile {
            Profile::Live => "live",
            Profile::Dev | Profile::Test => "dev",
        };
        let mut command = Command::new(window_program(ctx.opts.profile));
        command
            .args(["--app", app, "--profile", profile, "--socket"])
            .arg(&ctx.opts.socket)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .current_dir(xdg::home());
        child_env(&mut command, token);
        let child = util::spawn_in_own_session(command).map_err(|error| {
            let _forgotten = app_scope::take_launch(&scope.unit);
            log::warn!("{PROGRAM}: {error}");
            CmdError::new("failed", format!("{PROGRAM}: {error}"))
        })?;
        log::info!("{app} started (pid {:?})", child.id());
        if let Some(pid) = child.id() {
            ctx.spawn(into_app_scope(scope, pid));
        }
        Ok(Watched::Child(child))
    }

    #[must_use]
    pub fn adopted(lock_path: &Path) -> Option<Watched> {
        let lock = File::open(lock_path).ok()?;
        if !held_by_another(&lock) {
            return None;
        }
        let pid: i32 = fs::read_to_string(lock_path).ok()?.trim().parse().ok()?;
        let exited = rustix::process::pidfd_open(Pid::from_raw(pid)?, PidfdFlags::NONBLOCK)
            .inspect_err(|error| {
                log::info!("{} (pid {pid}) went away: {error}", lock_path.display());
            })
            .ok()?;
        let exited = util::readable_fd(exited)
            .inspect_err(|error| {
                log::warn!("watching {} (pid {pid}): {error}", lock_path.display());
            })
            .ok()?;
        log::info!(
            "watching {} started before this core (pid {pid})",
            lock_path.display()
        );
        Some(Watched::Adopted { pid, exited })
    }

    #[must_use]
    pub fn started_pid(&self) -> Option<u32> {
        match self {
            Watched::Child(child) => child.id(),
            Watched::Adopted { .. } => None,
        }
    }

    pub fn alive(&mut self) -> bool {
        match self {
            Watched::Child(child) => matches!(child.try_wait(), Ok(None)),
            Watched::Adopted { pid, .. } => Pid::from_raw(*pid)
                .is_some_and(|pid| rustix::process::test_kill_process(pid).is_ok()),
        }
    }

    pub async fn ended(&mut self) -> String {
        match self {
            Watched::Child(child) => match child.wait().await {
                Ok(status) => status.to_string(),
                Err(error) => format!("lost track: {error}"),
            },
            Watched::Adopted { pid, exited } => match exited.readable().await {
                Ok(_) => format!("pid {pid} exited"),
                Err(error) => format!("pid {pid}: lost track: {error}"),
            },
        }
    }
}

fn window_scope(desktop_id: &str) -> AppScope {
    let app = app_scope::app_of_entry(desktop_id);
    AppScope {
        unit: app_scope::fresh_unit_name(app),
        slice: WINDOW_SLICE.to_string(),
        description: app.to_string(),
        source_path: None,
    }
}

fn hidden_scope(desktop_id: &str) -> AppScope {
    let scope = window_scope(desktop_id);
    let hidden = UnitLaunch {
        intent: Some(Intent::NoWindow),
        from: None,
        place: None,
    };
    app_scope::set_launch(&scope.unit, hidden);
    scope
}

async fn into_app_scope(scope: AppScope, pid: u32) {
    let moved = match UserManager::shared().await {
        Ok(manager) => {
            manager
                .started_scope(&scope.unit, scope.properties(pid))
                .await
        }
        Err(error) => Err(JobError::from(error)),
    };
    if let Err(error) = moved {
        let _forgotten = app_scope::take_launch(&scope.unit);
        log::warn!("pid {pid} not moved to {}: {error}", scope.unit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_hidden_start_says_that_no_window_is_coming() {
        let desktop_id = "com.marslinux.viewer.desktop";
        let shown = window_scope(desktop_id);
        assert_eq!(app_scope::take_launch(&shown.unit), None);
        let hidden = hidden_scope(desktop_id);
        assert_eq!(
            app_scope::take_launch(&hidden.unit).and_then(|launch| launch.intent),
            Some(Intent::NoWindow)
        );
    }
}
