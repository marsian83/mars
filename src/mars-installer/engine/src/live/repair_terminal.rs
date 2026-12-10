use std::fs::File;
use std::io;
use std::process::ExitStatus;
use std::process::Stdio;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use tokio::process::Child;
use tokio::process::Command;
use tokio::time;

use super::console;
use super::console::ConsoleSwitch;
use super::live_steps::LiveSteps;
use super::repair_disk::refused;
use super::repair_disk::untouched;
use super::tools::ARCH_CHROOT;
use super::tools::QUICK;
use super::tools::SYSTEMCTL;
use super::tools::SYSTEMD_RUN;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::state::TerminalClose;
use crate::state::VtSink;
use crate::steps::StepError;
use crate::steps::target::TargetSystem;
use crate::steps::tool;
use mars_install_proto::ErrorCode;

const FIRST_TERMINAL_VT: u16 = 3;
const SHELL: &str = "/bin/bash";
const SCOPE_PREFIX: &str = "mars-repair-terminal";
const SCOPE_PROPERTIES: [&str; 2] = [
    "--property=KillSignal=SIGKILL",
    "--property=TimeoutStopSec=10s",
];
const UNIT_NOT_LOADED: i32 = 5;
const REAP_TIMEOUT: Duration = Duration::from_secs(15);
const SHELL_ENVIRONMENT: [(&str, &str); 4] = [
    ("TERM", "linux"),
    ("HOME", "/root"),
    ("PATH", "/usr/local/sbin:/usr/local/bin:/usr/bin"),
    ("LANG", "C.UTF-8"),
];

struct ConsoleShown {
    switch: ConsoleSwitch,
    back_to: u16,
}

impl Drop for ConsoleShown {
    fn drop(&mut self) {
        switch_back_if_possible(&self.switch, self.back_to);
    }
}

fn switch_back_if_possible(switch: &ConsoleSwitch, vt: u16) {
    switch.activate(vt).ok();
}

enum ShellEnd {
    Exited(io::Result<ExitStatus>),
    Closed,
    NotShown(io::Error),
}

enum ScopeStop {
    Stopped,
    NotLoaded,
}

impl LiveSteps {
    pub(super) async fn shell_on_a_free_console(
        &self,
        target: &TargetSystem,
        opened_on: VtSink<'_>,
        close: TerminalClose,
    ) -> Result<(), StepError> {
        let switch = ConsoleSwitch::open().map_err(|error| console_failed(&error))?;
        let consoles = switch.consoles().map_err(|error| console_failed(&error))?;
        let vt = consoles
            .first_free_from(FIRST_TERMINAL_VT)
            .ok_or_else(|| refused(ErrorCode::ToolFailed, "every console is in use".to_owned()))?;
        let screen = u8::try_from(vt).expect("a console number below 16 fits a byte");
        let tty = console::open_vt(vt).map_err(|error| console_failed(&error))?;
        let shown = ConsoleShown {
            switch,
            back_to: consoles.active,
        };
        let scope = scope_name(vt);
        let mut child = shell_command(target, &tty, &scope)
            .and_then(|mut command| command.spawn())
            .map_err(|error| console_failed(&error))?;
        let end = match shown.switch.activate(vt) {
            Ok(()) => {
                self.log.line(&format!(
                    "a root shell in Mars runs on console {vt} ({scope})"
                ));
                opened_on(screen);
                tokio::select! {
                    exited = child.wait() => ShellEnd::Exited(exited),
                    _ = close => ShellEnd::Closed,
                }
            }
            Err(error) => ShellEnd::NotShown(error),
        };
        let reaped = end_shell(&self.ctx.runner, &mut child, &scope, vt, REAP_TIMEOUT).await;
        drop(shown);
        let ended = match end {
            ShellEnd::Exited(Ok(status)) => {
                self.log
                    .line(&format!("the shell on console {vt} ended: {status}"));
                Ok(())
            }
            ShellEnd::Closed => {
                if let Ok(status) = &reaped {
                    self.log
                        .line(&format!("the shell on console {vt} was closed: {status}"));
                }
                Ok(())
            }
            ShellEnd::Exited(Err(error)) => Err(refused(
                ErrorCode::ToolFailed,
                format!("waiting for the shell on console {vt}: {error}"),
            )),
            ShellEnd::NotShown(error) => Err(console_failed(&error)),
        };
        ended.and(reaped.map(|_| ()))
    }
}

async fn end_shell<R: Runner>(
    runner: &R,
    child: &mut Child,
    scope: &str,
    vt: u16,
    reap_timeout: Duration,
) -> Result<ExitStatus, StepError> {
    let first_stop = stop_scope(runner, scope).await;
    let stopped_cleanly = matches!(first_stop, Ok(ScopeStop::Stopped));
    if !stopped_cleanly {
        kill_if_running(child);
        kill_scope_if_there(runner, scope).await;
    }
    let status = match time::timeout(reap_timeout, child.wait()).await {
        Ok(Ok(status)) => status,
        Ok(Err(error)) => {
            return Err(refused(
                ErrorCode::ToolFailed,
                format!("waiting for the shell on console {vt}: {error}"),
            ));
        }
        Err(_) => {
            return Err(refused(
                ErrorCode::ToolFailed,
                format!("the shell on console {vt} did not end"),
            ));
        }
    };
    if !stopped_cleanly {
        stop_scope(runner, scope).await?;
    }
    Ok(status)
}

async fn stop_scope<R: Runner>(runner: &R, scope: &str) -> Result<ScopeStop, StepError> {
    let unit = format!("{scope}.scope");
    let stop = ToolCall::write(SYSTEMCTL, &["stop", &unit], QUICK);
    let output = tool::finished(runner, &stop, &untouched()).await?;
    if output.succeeded() {
        Ok(ScopeStop::Stopped)
    } else if output.exit_code == UNIT_NOT_LOADED {
        Ok(ScopeStop::NotLoaded)
    } else {
        Err(StepError::tool_failed(&stop, &output, untouched()))
    }
}

fn kill_if_running(child: &mut Child) {
    child.start_kill().ok();
}

async fn kill_scope_if_there<R: Runner>(runner: &R, scope: &str) {
    let unit = format!("{scope}.scope");
    let kill = ToolCall::write(SYSTEMCTL, &["kill", "--signal=KILL", &unit], QUICK);
    tool::finished(runner, &kill, &untouched()).await.ok();
}

fn console_failed(error: &io::Error) -> StepError {
    refused(
        ErrorCode::ToolFailed,
        format!("opening a console for the terminal: {error}"),
    )
}

fn scope_name(vt: u16) -> String {
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("{SCOPE_PREFIX}-{vt}-{started}")
}

fn shell_command(target: &TargetSystem, tty: &File, scope: &str) -> io::Result<Command> {
    let unit = format!("--unit={scope}");
    let mut command = Command::new(SYSTEMD_RUN);
    command
        .args(["--scope", "--quiet", "--collect", unit.as_str()])
        .args(SCOPE_PROPERTIES)
        .args(["--", ARCH_CHROOT, target.root(), SHELL, "-l"])
        .env_clear()
        .envs(SHELL_ENVIRONMENT)
        .current_dir("/")
        .stdin(Stdio::from(tty.try_clone()?))
        .stdout(Stdio::from(tty.try_clone()?))
        .stderr(Stdio::from(tty.try_clone()?))
        .kill_on_drop(true);
    console::make_stdin_the_controlling_terminal(&mut command);
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::FakeRunner;

    const SCOPE: &str = "mars-repair-terminal-3-1";
    const STOP: &str = "/usr/bin/systemctl stop mars-repair-terminal-3-1.scope";
    const KILL: &str = "/usr/bin/systemctl kill --signal=KILL mars-repair-terminal-3-1.scope";

    fn spawned(program: &str, args: &[&str]) -> Child {
        Command::new(program)
            .args(args)
            .kill_on_drop(true)
            .spawn()
            .unwrap()
    }

    #[tokio::test]
    async fn a_scope_that_would_not_stop_is_killed_and_checked_gone() {
        let mut runner = FakeRunner::default();
        runner.reply_then(STOP, 1, "");
        runner.reply_then(STOP, UNIT_NOT_LOADED, "");
        runner.reply(KILL, 0, "");
        let mut child = spawned("sleep", &["30"]);
        let status = end_shell(&runner, &mut child, SCOPE, 3, Duration::from_secs(5))
            .await
            .unwrap();
        assert!(!status.success());
        assert_eq!(runner.command_lines(), [STOP, KILL, STOP]);
    }

    #[tokio::test]
    async fn a_scope_not_registered_yet_has_its_shell_killed() {
        let mut runner = FakeRunner::default();
        runner.reply(STOP, UNIT_NOT_LOADED, "");
        runner.reply(KILL, 1, "");
        let mut child = spawned("sleep", &["30"]);
        end_shell(&runner, &mut child, SCOPE, 3, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(runner.command_lines(), [STOP, KILL, STOP]);
    }

    #[tokio::test]
    async fn a_scope_still_there_after_the_kill_is_a_failure() {
        let mut runner = FakeRunner::default();
        runner.reply(STOP, 1, "");
        runner.reply(KILL, 0, "");
        let mut child = spawned("sleep", &["30"]);
        assert!(
            end_shell(&runner, &mut child, SCOPE, 3, Duration::from_secs(5))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn a_shell_that_outlives_its_stopped_scope_fails_at_the_deadline() {
        let mut runner = FakeRunner::default();
        runner.reply(STOP, 0, "");
        let mut child = spawned("sleep", &["30"]);
        assert!(
            end_shell(&runner, &mut child, SCOPE, 3, Duration::from_millis(50))
                .await
                .is_err()
        );
        assert_eq!(runner.command_lines(), [STOP]);
    }

    #[tokio::test]
    async fn a_cleanly_stopped_scope_needs_nothing_more() {
        let mut runner = FakeRunner::default();
        runner.reply(STOP, 0, "");
        let mut child = spawned("true", &[]);
        let status = end_shell(&runner, &mut child, SCOPE, 3, Duration::from_secs(5))
            .await
            .unwrap();
        assert!(status.success());
        assert_eq!(runner.command_lines(), [STOP]);
    }
}
