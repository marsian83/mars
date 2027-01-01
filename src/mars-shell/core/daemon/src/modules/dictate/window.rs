use std::fmt::Display;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Zoned;
use serde_json::{Value, json};
use tokio::task;
use tokio::time::Instant;

use super::settings::SettingError;
use super::store::is_one_plain_line;
use super::{history, settings, snippets, view, words};
use crate::args;
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::util::clipboard;
use crate::util::desktop;
use crate::util::inotify::{self, Event, Inotify};
use crate::util::now_s;

const SETTLE: Duration = Duration::from_millis(120);

pub(super) const VERBS: [&str; 8] = [
    "dictate.setting",
    "dictate.word_add",
    "dictate.word_remove",
    "dictate.snippet_add",
    "dictate.snippet_remove",
    "dictate.forget",
    "dictate.history_clear",
    "dictate.copy",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Topic {
    History,
    Words,
    Snippets,
    Settings,
}

struct Watch {
    inotify: Inotify,
    dir: i32,
}

pub(super) struct Window {
    ctx: Ctx,
    dir: PathBuf,
    watch: Option<Watch>,
    changed: Vec<Topic>,
    settle_at: Option<Instant>,
}

fn failed(what: &str, error: impl Display) -> CmdError {
    CmdError::new("failed", format!("{what}: {error}"))
}

fn one_line(name: &str, text: &str) -> Result<(), CmdError> {
    if is_one_plain_line(text) {
        Ok(())
    } else {
        Err(CmdError::bad_request(format!("{name}: one line, no tabs")))
    }
}

impl Window {
    pub(super) fn new(ctx: Ctx, dir: PathBuf) -> Window {
        let watch = watch_dir(&dir);
        Window {
            ctx,
            dir,
            watch,
            changed: Vec::new(),
            settle_at: None,
        }
    }

    pub(super) fn dir(&self) -> &Path {
        &self.dir
    }

    pub(super) fn is_watching(&self) -> bool {
        self.watch.is_some()
    }

    pub(super) fn settles_at(&self) -> Option<Instant> {
        self.settle_at
    }

    pub(super) fn publish_all(&mut self) {
        self.publish_history();
        self.publish_words();
        self.publish_snippets();
        self.publish_settings();
    }

    pub(super) fn publish_words(&self) {
        self.ctx.list("dictate.words", words::rows(&self.dir));
    }

    fn publish_snippets(&self) {
        self.ctx.list("dictate.snippets", snippets::rows(&self.dir));
    }

    fn publish_settings(&self) {
        self.ctx
            .state("dictate.settings", settings::values(&self.dir));
    }

    pub(super) fn publish_history(&mut self) {
        let now = Zoned::now();
        let dictations = history::recent(&self.dir, now_s());
        let apps = desktop::installed_apps();
        self.ctx
            .list("dictate.history", view::rows(&dictations, &apps, &now));
    }

    pub(super) async fn events(&self) -> io::Result<Vec<Event>> {
        match &self.watch {
            Some(watch) => watch.inotify.events().await,
            None => std::future::pending().await,
        }
    }

    pub(super) fn files_changed(&mut self, events: &[Event]) {
        let Some(watch) = &self.watch else { return };
        for event in events.iter().filter(|event| event.wd == watch.dir) {
            let topic = match event.name_text() {
                Some(history::FILE_NAME) => Topic::History,
                Some(words::FILE_NAME) => Topic::Words,
                Some(snippets::FILE_NAME) => Topic::Snippets,
                Some(settings::FILE_NAME) => Topic::Settings,
                _ => continue,
            };
            if !self.changed.contains(&topic) {
                self.changed.push(topic);
            }
            self.settle_at = Some(Instant::now() + SETTLE);
        }
    }

    pub(super) fn saw_file(&self, events: &[Event], name: &str) -> bool {
        let Some(watch) = &self.watch else {
            return false;
        };
        events
            .iter()
            .any(|event| event.wd == watch.dir && event.name_text() == Some(name))
    }

    pub(super) fn settled(&mut self) {
        self.settle_at = None;
        for topic in std::mem::take(&mut self.changed) {
            match topic {
                Topic::History => self.publish_history(),
                Topic::Words => self.publish_words(),
                Topic::Snippets => self.publish_snippets(),
                Topic::Settings => self.publish_settings(),
            }
        }
    }

    pub(super) async fn command(&mut self, cmd: Cmd) {
        let answer = self.run(&cmd.verb, &cmd.args).await;
        match answer {
            Ok(data) => cmd.reply.ok(data),
            Err(error) => cmd.reply.err(error),
        }
    }

    async fn run(&mut self, verb: &str, args: &Value) -> Result<Value, CmdError> {
        match verb {
            "dictate.setting" => self.setting(args),
            "dictate.word_add" => self.word_add(args),
            "dictate.word_remove" => self.word_remove(args),
            "dictate.snippet_add" => self.snippet_add(args),
            "dictate.snippet_remove" => self.snippet_remove(args),
            "dictate.forget" => self.forget(args).await,
            "dictate.history_clear" => self.history_clear().await,
            "dictate.copy" => self.copy(args).await,
            other => Err(CmdError::unknown(format!("no command {other}"))),
        }
    }

    fn setting(&mut self, args: &Value) -> Result<Value, CmdError> {
        let key = args::text(args, "key")?;
        let value = args
            .get("value")
            .ok_or_else(|| CmdError::bad_request("value: required".into()))?;
        self.ctx.acting()?;
        settings::set(&self.dir, key, value).map_err(|error| match error {
            SettingError::Write(_) => failed("setting", error),
            SettingError::Unknown(_) | SettingError::WrongKind(_) => {
                CmdError::bad_request(error.to_string())
            }
        })?;
        self.publish_settings();
        Ok(json!({}))
    }

    fn word_add(&mut self, args: &Value) -> Result<Value, CmdError> {
        let heard = args::filled_text(args, "heard")?;
        let meant = args::filled_text(args, "meant")?;
        one_line("heard", heard)?;
        one_line("meant", meant)?;
        if words::key_without_comment_mark(heard).is_empty() {
            return Err(CmdError::bad_request("heard: needs a word".into()));
        }
        self.ctx.acting()?;
        words::add(&self.dir, heard, meant).map_err(|e| failed("words.tsv", e))?;
        self.publish_words();
        Ok(json!({}))
    }

    fn word_remove(&mut self, args: &Value) -> Result<Value, CmdError> {
        let heard = args::text(args, "heard")?;
        self.ctx.acting()?;
        let removed = words::forget(&self.dir, heard).map_err(|e| failed("words.tsv", e))?;
        self.publish_words();
        Ok(json!({"removed": removed}))
    }

    fn snippet_add(&mut self, args: &Value) -> Result<Value, CmdError> {
        let phrase = args::filled_text(args, "phrase")?;
        let text = args::filled_text(args, "text")?;
        one_line("phrase", phrase)?;
        one_line("text", &text.replace('\n', "\\n"))?;
        if snippets::phrase_key(phrase).is_empty() {
            return Err(CmdError::bad_request("phrase: needs a word".into()));
        }
        self.ctx.acting()?;
        snippets::add(&self.dir, phrase, text).map_err(|e| failed("snippets.tsv", e))?;
        self.publish_snippets();
        Ok(json!({}))
    }

    fn snippet_remove(&mut self, args: &Value) -> Result<Value, CmdError> {
        let phrase = args::text(args, "phrase")?;
        self.ctx.acting()?;
        let removed = snippets::forget(&self.dir, phrase).map_err(|e| failed("snippets.tsv", e))?;
        self.publish_snippets();
        Ok(json!({"removed": removed}))
    }

    async fn forget(&mut self, args: &Value) -> Result<Value, CmdError> {
        let t = args
            .get("t")
            .and_then(Value::as_f64)
            .ok_or_else(|| CmdError::bad_request("t: a number".into()))?;
        self.ctx.acting()?;
        let dir = self.dir.clone();
        self.rewrite_history(move || history::forget(&dir, t)).await
    }

    async fn history_clear(&mut self) -> Result<Value, CmdError> {
        self.ctx.acting()?;
        let dir = self.dir.clone();
        self.rewrite_history(move || history::clear(&dir)).await
    }

    async fn rewrite_history(
        &mut self,
        rewrite: impl FnOnce() -> io::Result<()> + Send + 'static,
    ) -> Result<Value, CmdError> {
        task::spawn_blocking(rewrite)
            .await
            .map_err(|e| failed("history", e))?
            .map_err(|e| failed("history.jsonl", e))?;
        self.publish_history();
        Ok(json!({}))
    }

    async fn copy(&self, args: &Value) -> Result<Value, CmdError> {
        let text = args::text(args, "text")?;
        self.ctx.acting()?;
        clipboard::copy_text(text)
            .await
            .map_err(|e| failed("wl-copy", e))?;
        Ok(json!({}))
    }
}

fn watch_dir(dir: &Path) -> Option<Watch> {
    std::fs::create_dir_all(dir).ok()?;
    let inotify = Inotify::new().ok()?;
    let dir = inotify.add(dir, inotify::dir_changes()).ok()?;
    Some(Watch { inotify, dir })
}
