use std::fs;
use std::path::{Path, PathBuf};

use mars_core_proto::Kind;
use serde::Deserialize;
use serde_json::{Value, json};
use thiserror::Error;
use tokio::task::JoinError;

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::theme::schemes;
use crate::modules::theme::settings_file::{Entry, PROMPT, TERMINAL};
use crate::modules::theme::trial::{Mode, SettingsFiles, TRIAL_FILE};
use crate::util::inotify::{Inotify, dir_changes};

const TOPIC: &str = "terminal";
const PROMPTS_TOPIC: &str = "terminal.prompts";
const PROMPTS_FOLDER: &str = "prompts";
const PROMPTS_FILE: &str = "prompts.json";
const HOSTNAME_FILE: &str = "/proc/sys/kernel/hostname";
const RECORDED_USER: &str = "alice";
const RECORDED_HOST: &str = "laptop";
const NAME_CELLS: usize = 16;
const CUT_MARK: char = '\u{2026}';

pub(super) struct Terminal;

impl Module for Terminal {
    fn id(&self) -> &'static str {
        "terminal"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            (TOPIC.into(), Kind::State),
            (PROMPTS_TOPIC.into(), Kind::State),
        ]
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let folder = schemes::source_dir().map(|theme| theme.join(PROMPTS_FOLDER));
            let inotify = Inotify::new()?;
            if let Some(folder) = &folder
                && let Err(error) = inotify.add(folder, dir_changes())
            {
                log::warn!("{}: {error}", folder.display());
            }
            let trial_watch = inotify.add(&ctx.opts.dir, dir_changes())?;
            let mut prompts = Prompts {
                files: SettingsFiles::of(&ctx.opts.dir),
                folder,
                offered: None,
            };
            prompts.reread(&ctx).await?;
            loop {
                tokio::select! {
                    events = inotify.events() => {
                        let events = events?;
                        if events.iter().any(|event| event.wd != trial_watch) {
                            prompts.reread(&ctx).await?;
                        } else if events.iter().any(|event| event.name_text() == Some(TRIAL_FILE)) {
                            prompts.publish_picked(&ctx).await?;
                        }
                    }
                    cmd = ctx.cmd() => match cmd.verb.as_str() {
                        "terminal.prompt" => prompts.pick(&ctx, cmd).await,
                        verb => cmd
                            .reply
                            .err(CmdError::unknown(format!("no command {verb}"))),
                    }
                }
            }
        })
    }
}

#[derive(Debug, Error)]
enum OfferedError {
    #[error("{}: {source}", path.display())]
    Unreadable {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{}: {source}", path.display())]
    Malformed {
        path: PathBuf,
        source: serde_json::Error,
    },
}

#[derive(Deserialize)]
struct Listing {
    default: String,
    prompts: Vec<Listed>,
}

#[derive(Deserialize)]
struct Listed {
    id: String,
}

#[derive(Debug, PartialEq)]
struct Offered {
    whole: Value,
    ids: Vec<String>,
    default: String,
}

impl Offered {
    fn parsed(whole: Value) -> Result<Offered, serde_json::Error> {
        let listing = Listing::deserialize(&whole)?;
        Ok(Offered {
            ids: listing
                .prompts
                .into_iter()
                .map(|listed| listed.id)
                .collect(),
            default: listing.default,
            whole,
        })
    }

    fn read(folder: &Path) -> Result<Offered, OfferedError> {
        let path = folder.join(PROMPTS_FILE);
        let malformed = |source| OfferedError::Malformed {
            path: path.clone(),
            source,
        };
        let text = fs::read_to_string(&path).map_err(|source| OfferedError::Unreadable {
            path: path.clone(),
            source,
        })?;
        let whole: Value = serde_json::from_str(&text).map_err(malformed)?;
        Offered::parsed(whole).map_err(malformed)
    }

    fn offers(&self, id: &str) -> bool {
        self.ids.iter().any(|offered| offered == id)
    }

    #[must_use]
    fn in_effect<'offered>(&'offered self, picked: Option<&'offered str>) -> &'offered str {
        picked.filter(|id| self.offers(id)).unwrap_or(&self.default)
    }
}

struct Prompts {
    files: SettingsFiles,
    folder: Option<PathBuf>,
    offered: Option<Offered>,
}

impl Prompts {
    async fn reread(&mut self, ctx: &Ctx) -> Result<(), JoinError> {
        let folder = self.folder.clone();
        let (offered, names) = tokio::task::spawn_blocking(move || {
            let offered = folder
                .as_deref()
                .map(Offered::read)
                .and_then(|read| read.inspect_err(|error| log::warn!("{error}")).ok());
            (offered, Names::of_this_machine())
        })
        .await?;
        let listed = offered.as_ref().map_or_else(
            || json!({"prompts": []}),
            |offered| names.swapped_into(offered.whole.clone()),
        );
        ctx.state(PROMPTS_TOPIC, listed);
        self.offered = offered;
        self.publish_picked(ctx).await
    }

    async fn publish_picked(&self, ctx: &Ctx) -> Result<(), JoinError> {
        let files = self.files.clone();
        let picked = tokio::task::spawn_blocking(move || files.in_effect_or_default().terminal)
            .await?
            .prompt;
        ctx.state(TOPIC, self.state(picked.as_deref()));
        Ok(())
    }

    fn state(&self, picked: Option<&str>) -> Value {
        match &self.offered {
            Some(offered) => json!({"prompt": offered.in_effect(picked)}),
            None => json!({}),
        }
    }

    async fn pick(&self, ctx: &Ctx, cmd: Cmd) {
        let written = self.written(ctx, &cmd.args).await;
        if written.is_ok() {
            ctx.hub.tell("theme", "theme.apply", json!({}));
        }
        cmd.reply.send(written.map(|()| json!({})));
    }

    async fn written(&self, ctx: &Ctx, args: &Value) -> Result<(), CmdError> {
        ctx.acting()?;
        let id = picked_id(args)?;
        let mode = if args.get("try").and_then(Value::as_bool) == Some(true) {
            Mode::Try
        } else {
            Mode::Save
        };
        if !self
            .offered
            .as_ref()
            .is_some_and(|offered| offered.offers(&id))
        {
            return Err(CmdError::not_found(format!("no prompt {id}")));
        }
        let files = self.files.clone();
        let settings = tokio::task::spawn_blocking(move || {
            files.written(mode, TERMINAL, &[(PROMPT, Entry::Text(id))])
        })
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
        ctx.state(TOPIC, self.state(settings.terminal.prompt.as_deref()));
        Ok(())
    }
}

struct Names {
    user: String,
    host: String,
}

impl Names {
    fn of_this_machine() -> Names {
        let user = std::env::var("USER").unwrap_or_default();
        let host = fs::read_to_string(HOSTNAME_FILE).unwrap_or_default();
        let short_host = host.trim().split('.').next().unwrap_or_default();
        Names::from_raw(&user, short_host)
    }

    fn from_raw(user: &str, host: &str) -> Names {
        Names {
            user: fitted(user, RECORDED_USER),
            host: fitted(host, RECORDED_HOST),
        }
    }

    fn swapped_into(&self, mut whole: Value) -> Value {
        let lines = whole
            .get_mut("prompts")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
            .filter_map(|prompt| prompt.get_mut("lines").and_then(Value::as_array_mut))
            .flatten()
            .filter_map(Value::as_array_mut);
        for runs in lines {
            self.swap_in_line(runs);
        }
        whole
    }

    fn swap_in_line(&self, runs: &mut [Value]) {
        let last_inked = runs.iter().rposition(|run| !is_blank(run_text(run)));
        let mut growth = 0isize;
        for (index, run) in runs.iter_mut().enumerate() {
            let Some(text) = run.get_mut(0) else {
                continue;
            };
            let recorded = text.as_str().unwrap_or_default().to_owned();
            let cells = cells_of(&recorded);
            let before_right_part = last_inked.is_some_and(|last| index < last);
            if is_blank(&recorded) && growth != 0 && before_right_part {
                let kept = (cells - growth).max(1);
                growth -= cells - kept;
                *text = Value::String(" ".repeat(kept.unsigned_abs()));
                continue;
            }
            let swapped = recorded
                .replace(RECORDED_USER, &self.user)
                .replace(RECORDED_HOST, &self.host);
            growth += cells_of(&swapped) - cells;
            *text = Value::String(swapped);
        }
    }
}

fn fitted(name: &str, recorded: &str) -> String {
    if name.is_empty() {
        return recorded.to_owned();
    }
    if name.chars().count() <= NAME_CELLS {
        return name.to_owned();
    }
    name.chars()
        .take(NAME_CELLS - 1)
        .chain(std::iter::once(CUT_MARK))
        .collect()
}

fn cells_of(text: &str) -> isize {
    isize::try_from(text.chars().count()).unwrap_or(isize::MAX)
}

fn run_text(run: &Value) -> &str {
    run.get(0).and_then(Value::as_str).unwrap_or_default()
}

fn is_blank(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|cell| cell == ' ')
}

fn picked_id(args: &Value) -> Result<String, CmdError> {
    args.get("id")
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| CmdError::bad_request("id: a prompt's id".into()))
}

#[cfg(test)]
mod tests;
