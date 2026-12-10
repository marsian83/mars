use std::fs::File;
use std::io;
use std::process::Stdio;

use rustix::process::Pid;
use rustix::process::Signal;
use tokio::process::Command;

use super::console;
use super::console::ConsoleSwitch;
use super::live_steps::LiveSteps;
use super::repair_disk::refused;
use super::tools::ARCH_CHROOT;
use crate::state::VtSink;
use crate::steps::StepError;
use crate::steps::StepErrorCode;
use crate::steps::target::TargetSystem;

const FIRST_TERMINAL_VT: u16 = 3;
const SHELL: &str = "/bin/bash";
const SHELL_ENVIRONMENT: [(&str, &str); 4] = [
    ("TERM", "linux"),
    ("HOME", "/root"),
    ("PATH", "/usr/local/sbin:/usr/local/bin:/usr/bin"),
    ("LANG", "C.UTF-8"),
];

struct ShellOnConsole {
    switch: ConsoleSwitch,
    back_to: u16,
    group: Option<Pid>,
}

impl Drop for ShellOnConsole {
    fn drop(&mut self) {
        if let Some(group) = self.group {
            stop_what_is_left_of(group);
        }
        switch_back_if_possible(&self.switch, self.back_to);
    }
}

fn stop_what_is_left_of(group: Pid) {
    rustix::process::kill_process_group(group, Signal::KILL).ok();
}

fn switch_back_if_possible(switch: &ConsoleSwitch, vt: u16) {
    switch.activate(vt).ok();
}

impl LiveSteps {
    pub(super) async fn shell_on_a_free_console(
        &self,
        target: &TargetSystem,
        opened_on: VtSink<'_>,
    ) -> Result<(), StepError> {
        let console_failed = |error: io::Error| {
            refused(
                StepErrorCode::ToolFailed,
                format!("opening a console for the terminal: {error}"),
            )
        };
        let switch = ConsoleSwitch::open().map_err(console_failed)?;
        let consoles = switch.consoles().map_err(console_failed)?;
        let vt = consoles.first_free_from(FIRST_TERMINAL_VT).ok_or_else(|| {
            refused(
                StepErrorCode::ToolFailed,
                "every console is in use".to_owned(),
            )
        })?;
        let screen = u8::try_from(vt).expect("a console number below 16 fits a byte");
        let tty = console::open_vt(vt).map_err(console_failed)?;
        let mut shell = ShellOnConsole {
            switch,
            back_to: consoles.active,
            group: None,
        };
        let mut child = shell_command(target, &tty)
            .and_then(|mut command| command.spawn())
            .map_err(console_failed)?;
        shell.group = child
            .id()
            .and_then(|id| i32::try_from(id).ok())
            .and_then(Pid::from_raw);
        shell.switch.activate(vt).map_err(console_failed)?;
        self.log
            .line(&format!("a root shell in Mars runs on console {vt}"));
        opened_on(screen);
        let exited = child.wait().await;
        drop(shell);
        match exited {
            Ok(status) => {
                self.log
                    .line(&format!("the shell on console {vt} ended: {status}"));
                Ok(())
            }
            Err(error) => Err(refused(
                StepErrorCode::ToolFailed,
                format!("waiting for the shell on console {vt}: {error}"),
            )),
        }
    }
}

fn shell_command(target: &TargetSystem, tty: &File) -> io::Result<Command> {
    let mut command = Command::new(ARCH_CHROOT);
    command
        .args([target.root(), SHELL, "-l"])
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
