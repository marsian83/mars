use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tokio::fs;
use tokio::task;

use super::commands;
use crate::args;
use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::util::accounts;
use crate::util::atomic_file::{Link, write_atomically};
use crate::util::xdg;
use crate::util::zsh_setup::{Loads, loads_our_setup};

const ZSH: &str = "zsh";
const ENV: &str = "/usr/bin/env";
const TYPED_FILE_VARIABLE: &str = "MARS_TYPED_COMMAND_FILE";

pub(super) async fn zsh_with_our_setup() -> Option<String> {
    let shell = accounts::users_shell().filter(|shell| is_zsh(shell))?;
    let loads = task::spawn_blocking(|| loads_our_setup(&xdg::home()))
        .await
        .expect("reading a file doesn't panic");
    (loads == Loads::Yes).then_some(shell)
}

fn is_zsh(shell: &str) -> bool {
    Path::new(shell).file_name().is_some_and(|name| name == ZSH)
}

pub(super) async fn type_in_a_terminal(
    hub: &Hub,
    folder: &Path,
    args: &Value,
) -> Result<Value, CmdError> {
    let name = args::text(args, "command")?;
    let usage = args
        .get("usage")
        .and_then(Value::as_u64)
        .and_then(|usage| usize::try_from(usage).ok())
        .ok_or_else(|| CmdError::bad_request("usage: a position in the command's usages".into()))?;
    let shell = zsh_with_our_setup().await.ok_or_else(|| {
        CmdError::unavailable("only a zsh with Mars's setup can be given a command to type".into())
    })?;
    let typed = commands::read()
        .await?
        .typed(name, usage)
        .ok_or_else(|| CmdError::bad_request(format!("{name} has no example {usage}")))?;
    let waiting = folder.join(format!("typed-{name}-{usage}"));
    leave(waiting.clone(), typed)
        .await
        .map_err(|error| CmdError::new("failed", format!("{}: {error}", waiting.display())))?;
    let started = hub
        .ask("spawn.cmd", terminal_reading(&waiting, &shell, args))
        .await
        .unwrap_or_else(|_| Err(CmdError::unavailable("no terminal was started".into())));
    if started.is_err() {
        fs::remove_file(&waiting).await.ok();
    }
    started
}

async fn leave(waiting: PathBuf, typed: String) -> io::Result<()> {
    task::spawn_blocking(move || write_atomically(&waiting, typed.as_bytes(), Link::Replace))
        .await
        .expect("writing a file doesn't panic")
}

fn terminal_reading(waiting: &Path, shell: &str, asked: &Value) -> Value {
    let variable = format!("{TYPED_FILE_VARIABLE}={}", waiting.display());
    let mut spawned = json!({ "terminal": true, "argv": [ENV, variable, shell] });
    if let Some(token) = asked.get("token") {
        spawned["token"] = token.clone();
    }
    spawned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_zsh_is_zsh() {
        assert!(is_zsh("/usr/bin/zsh"));
        assert!(!is_zsh("/usr/bin/bash"));
        assert!(!is_zsh("/opt/zsh/bin/fish"));
    }

    #[test]
    fn the_terminal_is_told_where_the_text_waits_and_never_the_text() {
        let asked = json!({ "command": "ls", "usage": 0, "argv": ["rm"], "token": "t" });
        assert_eq!(
            terminal_reading(Path::new("/run/mars/typed-ls-0"), "/usr/bin/zsh", &asked),
            json!({
                "terminal": true,
                "argv": [
                    "/usr/bin/env",
                    "MARS_TYPED_COMMAND_FILE=/run/mars/typed-ls-0",
                    "/usr/bin/zsh"
                ],
                "token": "t"
            })
        );
    }
}
