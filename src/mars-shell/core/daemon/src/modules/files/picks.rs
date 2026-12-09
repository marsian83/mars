use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;
use tokio::time::Instant;

use super::filter::{FilterName, PickFilter, RowFilter};
use super::memory::{AppMemory, Memory};
use crate::hub::{Follower, Hub};
use crate::mailbox::{CmdError, Reply};
use crate::util::file_chooser::{Choice, PICK, PickAnswer, PickMode};
use crate::util::wire_path;

mod answers;
mod request;

use answers::{Asked, Rules};

pub(super) use request::{Request, named, request};

const UI_TOPIC: &str = "ui.shown";

pub(super) struct Pick {
    prompt: String,
    token: Option<String>,
    mode: PickMode,
    memory_key: String,
    multiple: bool,
    filters: Vec<Arc<PickFilter>>,
    filter: Option<usize>,
    names: Vec<String>,
    choices: Vec<Choice>,
    reply: Reply,
}
fn absolute(path: Option<PathBuf>) -> Option<PathBuf> {
    path.filter(|path| path.is_absolute())
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct PickEnd {
    pub id: String,
    #[serde(default, with = "wire_path::many")]
    paths: Vec<PathBuf>,
    filter: Option<usize>,
    #[serde(default, with = "wire_path::maybe")]
    folder: Option<PathBuf>,
    name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    choices: Vec<(String, String)>,
    replace: bool,
}

pub(super) struct Ending {
    pub memory_key: String,
    pub remembered: AppMemory,
    pub answered_in: Option<PathBuf>,
}

fn ending(pick: &Pick, end: &PickEnd, folder: Option<PathBuf>) -> Ending {
    Ending {
        memory_key: pick.memory_key.clone(),
        remembered: AppMemory {
            folder: folder.or_else(|| absolute(end.folder.clone())),
            width: end.width,
            height: end.height,
            used: crate::util::now_ms(),
        },
        answered_in: None,
    }
}

pub(super) struct Picks {
    hub: Hub,
    owner: &'static str,
    no_ui_for: Duration,
    open: Vec<Pick>,
    starting: Vec<Starting>,
    started: u64,
    ui: Option<Follower>,
    give_up_at: Option<Instant>,
}

struct Starting {
    ticket: u64,
    token: Option<String>,
}

impl Picks {
    #[must_use]
    pub(super) fn new(hub: Hub, owner: &'static str, no_ui_for: Duration) -> Picks {
        Picks {
            hub,
            owner,
            no_ui_for,
            open: Vec::new(),
            starting: Vec::new(),
            started: 0,
            ui: None,
            give_up_at: None,
        }
    }

    #[must_use]
    pub(super) fn is_empty(&self) -> bool {
        self.open.is_empty() && self.starting.is_empty()
    }

    pub(super) fn starting(&mut self, token: Option<String>) -> u64 {
        self.started += 1;
        self.starting.push(Starting {
            ticket: self.started,
            token,
        });
        self.started
    }

    pub(super) fn started(&mut self, ticket: u64) -> bool {
        let before = self.starting.len();
        self.starting.retain(|starting| starting.ticket != ticket);
        self.starting.len() < before
    }

    #[must_use]
    pub(super) fn give_up_at(&self) -> Option<Instant> {
        self.give_up_at
    }

    pub(super) async fn ui_changed(&mut self) {
        match &mut self.ui {
            Some(ui) => {
                ui.changed_topics().await;
            }
            None => std::future::pending().await,
        }
    }

    pub(super) fn add(&mut self, request: Request, memory: &Memory, folder: &Path, reply: Reply) {
        let row = request.prompt_row(memory, folder);
        let prompt = self.hub.prompt_add(self.owner, PICK, &row);
        self.open.push(request.into_pick(prompt, reply));
        self.note_ui();
    }

    pub(super) fn note_ui(&mut self) {
        if self.open.is_empty() {
            self.ui = None;
            self.give_up_at = None;
            return;
        }
        if self.ui.is_none() {
            self.ui = Some(self.hub.follow(&[UI_TOPIC]));
        }
        let here = self
            .hub
            .get(UI_TOPIC)
            .and_then(|shown| shown.get("ui").and_then(Value::as_bool))
            .unwrap_or_default();
        if here {
            self.give_up_at = None;
        } else {
            self.give_up_at
                .get_or_insert_with(|| Instant::now() + self.no_ui_for);
        }
    }

    pub(super) fn give_up(&mut self) {
        for pick in self.open.drain(..) {
            self.hub.prompt_remove(&pick.prompt);
            pick.reply.err(CmdError::unavailable(
                "no ui came to show the file picker".into(),
            ));
        }
        self.note_ui();
    }

    #[must_use]
    pub(super) fn row_filter(&self, name: &FilterName) -> RowFilter {
        match name {
            FilterName::All => RowFilter::All,
            FilterName::Folders => RowFilter::Folders,
            FilterName::Pick { pick, index } => self
                .filter(pick, *index)
                .map_or(RowFilter::All, RowFilter::Pick),
        }
    }

    #[must_use]
    fn filter(&self, prompt: &str, index: usize) -> Option<Arc<PickFilter>> {
        let pick = self.open.iter().find(|pick| pick.prompt == prompt)?;
        pick.filters.get(index).map(Arc::clone)
    }

    fn take(&mut self, at: usize) -> Pick {
        let pick = self.open.remove(at);
        self.hub.prompt_remove(&pick.prompt);
        self.note_ui();
        pick
    }

    pub(super) fn cancel_by_token(&mut self, token: &str) {
        self.starting
            .retain(|starting| starting.token.as_deref() != Some(token));
        let Some(at) = self
            .open
            .iter()
            .position(|pick| pick.token.as_deref() == Some(token))
        else {
            return;
        };
        self.take(at)
            .reply
            .err(CmdError::canceled("the app closed its request".into()));
    }

    pub(super) fn cancel(&mut self, end: &PickEnd) -> Result<Ending, CmdError> {
        let at = self.position(&end.id)?;
        let pick = self.take(at);
        let ending = ending(&pick, end, None);
        pick.reply
            .err(CmdError::canceled("nothing was chosen".into()));
        Ok(ending)
    }

    fn position(&self, prompt: &str) -> Result<usize, CmdError> {
        self.open
            .iter()
            .position(|pick| pick.prompt == prompt)
            .ok_or_else(|| CmdError::not_found(format!("no pick {prompt}")))
    }

    pub(super) fn asked(&self, end: &PickEnd) -> Result<Asked, CmdError> {
        let pick = &self.open[self.position(&end.id)?];
        let filter = end
            .filter
            .or(pick.filter)
            .filter(|at| *at < pick.filters.len());
        Ok(Asked {
            rules: Rules {
                mode: pick.mode,
                multiple: pick.multiple,
                filters: pick.filters.clone(),
                names: pick.names.clone(),
            },
            chosen: end.paths.clone(),
            name: end.name.clone(),
            filter,
            replace: end.replace,
        })
    }

    pub(super) fn answer(
        &mut self,
        end: &PickEnd,
        filter: Option<usize>,
        paths: Vec<PathBuf>,
    ) -> Result<Ending, CmdError> {
        let at = self.position(&end.id)?;
        let mode = self.open[at].mode;
        let folder = paths.first().and_then(|path| match mode {
            PickMode::Open | PickMode::Save | PickMode::SaveMany => {
                path.parent().map(Path::to_path_buf)
            }
            PickMode::Folder => Some(path.clone()),
        });
        let answer = PickAnswer {
            paths,
            filter,
            choices: self.open[at]
                .choices
                .iter()
                .map(|choice| choice.answered(&end.choices))
                .collect(),
        };
        let answered = serde_json::to_value(&answer)
            .map_err(|error| CmdError::new("internal", format!("the answer: {error}")))?;
        let pick = self.take(at);
        let mut ending = ending(&pick, end, folder.clone());
        ending.answered_in = folder;
        pick.reply.ok(answered);
        Ok(ending)
    }
}
