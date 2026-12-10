use std::fs::File;
use std::io;
use std::process::ExitStatus;
use std::process::Stdio;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use tokio::process::Command;

use super::console;
use super::console::ConsoleSwitch;
use super::live_steps::LiveSteps;
use super::repair_disk::refused;
use super::repair_disk::untouched;
use super::tools::ARCH_CHROOT;
use super::tools::QUICK;
use super::tools::SYSTEMCTL;
use super::tools::SYSTEMD_RUN;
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
        let stopped = self.stop_scope(&scope).await;
        let reaped = child.wait().await;
        drop(shown);
        let ended = match end {
            ShellEnd::Exited(Ok(status)) => {
                self.log
                    .line(&format!("the shell on console {vt} ended: {status}"));
                Ok(())
            }
            ShellEnd::Closed => {
                let how =
                    reaped.map_or_else(|error| error.to_string(), |status| status.to_string());
                self.log
                    .line(&format!("the shell on console {vt} was closed: {how}"));
                Ok(())
            }
            ShellEnd::Exited(Err(error)) => Err(refused(
                ErrorCode::ToolFailed,
                format!("waiting for the shell on console {vt}: {error}"),
            )),
            ShellEnd::NotShown(error) => Err(console_failed(&error)),
        };
        ended.and(stopped)
    }

    async fn stop_scope(&self, scope: &str) -> Result<(), StepError> {
        let unit = format!("{scope}.scope");
        let stop = ToolCall::write(SYSTEMCTL, &["stop", &unit], QUICK);
        let output = tool::finished(&self.ctx.runner, &stop, &untouched()).await?;
        if output.succeeded() || output.exit_code == UNIT_NOT_LOADED {
            Ok(())
        } else {
            Err(StepError::tool_failed(&stop, &output, untouched()))
        }
    }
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
