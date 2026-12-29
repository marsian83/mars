use std::collections::HashMap;
use std::collections::HashSet;
use std::path::PathBuf;

use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::history::{self, LoadError};
use super::items::Item;
use super::output;
use super::thumbnail;
use crate::hub::RowEdit;
use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::util::inotify::Inotify;
use crate::util::inotify::Watch;
use crate::util::xdg;

const SHOWN_SURFACE: &str = "clipboard";
const HISTORY_FILE: &str = "db";

enum Step {
    Loaded(Result<History, LoadError>),
    Thumbnail { id: String, path: String },
    ReadDone,
    HistoryChanged,
}

struct History {
    items: Vec<Item>,
    cached: Vec<(String, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HistoryState {
    Off,
    Loading,
    Ready,
    Error,
}

impl HistoryState {
    fn name(self) -> &'static str {
        match self {
            HistoryState::Off => "off",
            HistoryState::Loading => "loading",
            HistoryState::Ready => "ready",
            HistoryState::Error => "error",
        }
    }
}

pub(super) struct Picker {
    ctx: Ctx,
    open: bool,
    items: Vec<Item>,
    thumbnails: HashMap<String, String>,
    reading: Option<JoinHandle<()>>,
    reread_wanted: bool,
    watching: Option<JoinHandle<()>>,
    steps_tx: mpsc::UnboundedSender<Step>,
    steps_rx: mpsc::UnboundedReceiver<Step>,
}

fn send_if_open(steps: &mpsc::UnboundedSender<Step>, step: Step) {
    steps.send(step).ok();
}

fn history_dir() -> PathBuf {
    xdg::user_cache().join("cliphist")
}

async fn watch_history(steps: mpsc::UnboundedSender<Step>) {
    let dir = history_dir();
    let watcher = match Inotify::new() {
        Ok(watcher) => watcher,
        Err(error) => {
            log::warn!("clipboard: no live history, inotify failed: {error}");
            return;
        }
    };
    if let Err(error) = watcher.add(&dir, Watch::CLOSE_WRITE | Watch::MOVED_TO) {
        log::warn!(
            "clipboard: no live history, can't watch {}: {error}",
            dir.display()
        );
        return;
    }
    while let Ok(events) = watcher.events().await {
        if events.iter().any(|e| e.name_text() == Some(HISTORY_FILE)) {
            steps.send(Step::HistoryChanged).ok();
        }
    }
}

async fn read_history(steps: mpsc::UnboundedSender<Step>, drawn: HashSet<String>) {
    let items = match history::load().await {
        Ok(items) => items,
        Err(error) => {
            send_if_open(&steps, Step::Loaded(Err(error)));
            send_if_open(&steps, Step::ReadDone);
            return;
        }
    };
    let undrawn = items
        .iter()
        .filter(|i| i.has_visual() && !drawn.contains(&i.id))
        .cloned()
        .collect();
    let lookup = thumbnail::cached(undrawn).await;
    let history = History {
        items,
        cached: lookup.found,
    };
    send_if_open(&steps, Step::Loaded(Ok(history)));
    for item in lookup.missing {
        let Some(made) = thumbnail::made(&item).await else {
            continue;
        };
        let path = made.to_string_lossy().into_owned();
        send_if_open(&steps, Step::Thumbnail { id: item.id, path });
    }
    send_if_open(&steps, Step::ReadDone);
}

impl Picker {
    pub(super) fn new(ctx: Ctx) -> Picker {
        let (steps_tx, steps_rx) = mpsc::unbounded_channel();
        Picker {
            ctx,
            open: false,
            items: Vec::new(),
            thumbnails: HashMap::new(),
            reading: None,
            reread_wanted: false,
            watching: None,
            steps_tx,
            steps_rx,
        }
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let mut shown_rx = self.ctx.shown();
        self.publish_state(HistoryState::Off, None);
        self.ctx.list("clipboard.items", Vec::new());
        loop {
            tokio::select! {
                changed = shown_rx.changed() => {
                    changed?;
                    let open = shown_rx.borrow().contains(SHOWN_SURFACE);
                    self.set_open(open);
                }
                Some(step) = self.steps_rx.recv() => self.take_step(step),
                cmd = self.ctx.cmd() => self.command(cmd).await,
            }
        }
    }

    fn publish_state(&self, state: HistoryState, error: Option<&str>) {
        let total = if state == HistoryState::Ready {
            self.items.len()
        } else {
            0
        };
        self.ctx.state(
            "clipboard",
            json!({"state": state.name(), "error": error, "total": total}),
        );
    }

    fn row(&self, item: &Item, home: &str) -> Value {
        item.json(home, self.thumbnails.get(&item.id).map(String::as_str))
    }

    fn publish_items(&self) {
        let home = xdg::home().to_string_lossy().into_owned();
        let rows = self
            .items
            .iter()
            .map(|item| self.row(item, &home))
            .collect();
        self.ctx.list("clipboard.items", rows);
    }

    fn show_thumbnail(&mut self, id: String, path: String) {
        let Some(at) = self.items.iter().position(|item| item.id == id) else {
            return;
        };
        self.thumbnails.insert(id, path);
        let home = xdg::home().to_string_lossy().into_owned();
        let row = self.row(&self.items[at], &home);
        self.ctx
            .edit_list("clipboard.items", vec![RowEdit::Replace { at, row }]);
    }

    fn set_open(&mut self, open: bool) {
        if open == self.open {
            return;
        }
        self.open = open;
        if let Some(reading) = self.reading.take() {
            reading.abort();
        }
        if let Some(watching) = self.watching.take() {
            watching.abort();
        }
        self.reread_wanted = false;
        while self.steps_rx.try_recv().is_ok() {}
        self.thumbnails.clear();
        self.ctx.list("clipboard.items", Vec::new());
        if !open {
            self.publish_state(HistoryState::Off, None);
            return;
        }
        self.items.clear();
        self.publish_state(HistoryState::Loading, None);
        self.watching = Some(self.ctx.spawn(watch_history(self.steps_tx.clone())));
        self.start_read();
    }

    fn start_read(&mut self) {
        let drawn = self.thumbnails.keys().cloned().collect();
        let steps = self.steps_tx.clone();
        self.reading = Some(self.ctx.spawn(read_history(steps, drawn)));
    }

    fn take_step(&mut self, step: Step) {
        if !self.open {
            return;
        }
        match step {
            Step::Loaded(Ok(history)) => {
                self.items = history.items;
                let kept: HashSet<&str> = self.items.iter().map(|i| i.id.as_str()).collect();
                self.thumbnails.retain(|id, _| kept.contains(id.as_str()));
                self.thumbnails.extend(history.cached);
                self.publish_items();
                self.publish_state(HistoryState::Ready, None);
            }
            Step::Loaded(Err(error)) => {
                self.publish_state(HistoryState::Error, Some(&error.to_string()));
            }
            Step::Thumbnail { id, path } => self.show_thumbnail(id, path),
            Step::ReadDone => {
                self.reading = None;
                if std::mem::take(&mut self.reread_wanted) {
                    self.start_read();
                }
            }
            Step::HistoryChanged if self.reading.is_some() => self.reread_wanted = true,
            Step::HistoryChanged => self.start_read(),
        }
    }

    async fn command(&mut self, cmd: Cmd) {
        let reply = match cmd.verb.as_str() {
            verb @ ("clipboard.paste" | "clipboard.copy" | "clipboard.delete") => {
                match self.ctx.acting() {
                    Ok(()) => self.act(verb, &cmd.args).await,
                    Err(denied) => Err(denied),
                }
            }
            other => Err(CmdError::unknown(format!("no command {other}"))),
        };
        cmd.reply.send(reply);
    }

    async fn act(&mut self, verb: &str, args: &Value) -> Result<Value, CmdError> {
        let copied_text = args.get("text").and_then(Value::as_str);
        let sensitive = args.get("sensitive").and_then(Value::as_bool) == Some(true);
        let done = match (verb, copied_text) {
            ("clipboard.copy", Some(text)) if sensitive => output::copy_secret(text).await,
            ("clipboard.copy", Some(text)) => output::copy_text(text).await,
            ("clipboard.paste", _) => output::paste(self.item(args)?).await,
            ("clipboard.copy", None) => output::copy(self.item(args)?).await,
            _ => {
                let id = self.item(args)?.id.clone();
                self.delete(&id).await
            }
        };
        done.map_err(|e| CmdError::new("failed", e.to_string()))?;
        Ok(json!({}))
    }

    fn item(&self, args: &Value) -> Result<&Item, CmdError> {
        let id = args.get("id").and_then(Value::as_str).ok_or_else(|| {
            CmdError::bad_request("id: an item's id (or text: what to copy)".into())
        })?;
        self.items
            .iter()
            .find(|item| item.id == id)
            .ok_or_else(|| CmdError::not_found(format!("no item {id} in the last list")))
    }

    async fn delete(&mut self, id: &str) -> Result<(), output::OutputError> {
        if let Some(item) = self.items.iter().find(|item| item.id == id) {
            output::delete(item).await?;
        }
        self.items.retain(|kept| kept.id != id);
        self.thumbnails.remove(id);
        if self.open {
            self.publish_items();
            self.publish_state(HistoryState::Ready, None);
        }
        Ok(())
    }
}
