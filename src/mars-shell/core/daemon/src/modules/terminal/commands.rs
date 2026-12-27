use std::fmt::Display;
use std::path::Path;

use serde_json::{Value, json};
use tokio::task::JoinError;

use super::choices::{self, Chosen, WHILE_TYPING};
use super::offered::Offered;
use super::page::Page;
use super::shell::Shell;
use super::{bash_file, fish_files, ghostty_file};
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::modules::theme::ghostty_file::ghostty_file_follows;
use crate::modules::theme::settings_file::{Entry, TERMINAL, TERMINAL_SUGGEST};
use crate::modules::theme::trial::{Mode, SettingsFiles};

impl Page {
    pub(super) async fn answer(&mut self, ctx: &Ctx, cmd: Cmd) -> Result<(), JoinError> {
        let done = match cmd.verb.as_str() {
            "terminal.prompt" => self.pick(ctx, &cmd.args).await,
            "terminal.set" => self.set(ctx, &cmd.args).await,
            verb => Err(CmdError::unknown(format!("no command {verb}"))),
        };
        self.publish_state(ctx).await?;
        cmd.reply.send(done.map(|()| json!({})));
        Ok(())
    }

    async fn pick(&mut self, ctx: &Ctx, args: &Value) -> Result<(), CmdError> {
        ctx.acting()?;
        let id = picked_id(args)?;
        let files = self.files.clone();
        let lists = self.lists().map(Path::to_path_buf);
        let shell = tokio::task::spawn_blocking(move || picked(&files, lists.as_deref(), id))
            .await
            .map_err(internal)??;
        if shell == Shell::Zsh {
            tell_theme(ctx);
        }
        Ok(())
    }

    async fn set(&mut self, ctx: &Ctx, args: &Value) -> Result<(), CmdError> {
        ctx.acting()?;
        let mut entries = choices::entries(args)?;
        let is_while_typing = |(key, _): &(&str, Entry)| WHILE_TYPING.contains(key);
        let zsh_follows = entries.iter().any(is_while_typing);
        if !entries.iter().all(is_while_typing)
            && let Some(own) = self.own_values.current().await
        {
            entries = choices::without_own(entries, &own);
        }
        let files = self.files.clone();
        tokio::task::spawn_blocking(move || choose_rows(&files, &entries))
            .await
            .map_err(internal)??;
        if zsh_follows {
            tell_theme(ctx);
        }
        Ok(())
    }
}

fn tell_theme(ctx: &Ctx) {
    ctx.hub.tell("theme", "theme.apply", json!({}));
}

fn picked(files: &SettingsFiles, lists: Option<&Path>, id: String) -> Result<Shell, CmdError> {
    let shell = Shell::of_login();
    let offered = Offered::read(lists, &shell);
    let Some(key) = shell.prompt_key().filter(|_| offered.offers(&id)) else {
        return Err(CmdError::not_found(format!("no prompt {id}")));
    };
    if shell == Shell::Fish {
        fish_files::prompt_follows(&id, offered.default_id()).map_err(failed)?;
    }
    let setting = files
        .written(Mode::Save, TERMINAL, &[(key, Entry::Text(id))])
        .map_err(failed)?
        .terminal;
    if shell == Shell::Bash {
        bash_file::follows(&setting).map_err(failed)?;
    }
    Ok(shell)
}

fn choose_rows(files: &SettingsFiles, entries: &[(&str, Entry)]) -> Result<(), CmdError> {
    for (key, entry) in entries {
        if *key == TERMINAL_SUGGEST
            && let Entry::Flag(on) = entry
        {
            fish_files::suggestions_follow(*on, &Shell::of_login()).map_err(failed)?;
        }
    }
    let setting = files
        .written(Mode::Save, TERMINAL, entries)
        .map_err(failed)?
        .terminal;
    let text = ghostty_file::text(&Chosen::of(&setting));
    ghostty_file_follows(&ghostty_file::path(), text.as_deref()).map_err(failed)
}

fn picked_id(args: &Value) -> Result<String, CmdError> {
    args.get("id")
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| CmdError::bad_request("id: a prompt's id".into()))
}

fn failed(error: impl Display) -> CmdError {
    CmdError::new("failed", error.to_string())
}

fn internal(error: impl Display) -> CmdError {
    CmdError::new("internal", error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pick_needs_an_id() {
        assert_eq!(picked_id(&json!({"id": "agnoster"})).unwrap(), "agnoster");
        assert_eq!(picked_id(&json!({})).unwrap_err().code, "bad_request");
        assert_eq!(
            picked_id(&json!({"id": 3})).unwrap_err().code,
            "bad_request"
        );
    }
}
