use std::process::Stdio;

use mars_fetch::stop_with_core;
use tokio::process::Command;

use crate::util;

pub(super) const HOST: &str = "github.com";
const GH: &str = "gh";
const QUIET: [(&str, &str); 3] = [
    ("NO_COLOR", "1"),
    ("GH_PROMPT_DISABLED", "1"),
    ("GH_NO_UPDATE_NOTIFIER", "1"),
];
const TERMINAL_LOOKS: [&str; 2] = ["CLICOLOR_FORCE", "GH_FORCE_TTY"];

#[must_use]
pub(super) fn installed() -> bool {
    util::which(GH).is_some()
}

#[must_use]
pub(super) fn command(args: &[&str]) -> Command {
    let mut command = Command::new(GH);
    command
        .args(args)
        .envs(QUIET)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for name in TERMINAL_LOOKS {
        command.env_remove(name);
    }
    stop_with_core(command.as_std_mut());
    command
}

pub(super) async fn set_up_git() {
    let ran = command(&["auth", "setup-git", "--hostname", HOST])
        .status()
        .await;
    match ran {
        Ok(status) if status.success() => {}
        Ok(status) => log::warn!("github: gh auth setup-git ended with {status}"),
        Err(error) => log::warn!("github: gh auth setup-git: {error}"),
    }
}
