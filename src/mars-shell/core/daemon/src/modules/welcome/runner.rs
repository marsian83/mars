use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{Value, json};

use super::followed::Followed;
use super::note;
use super::progress::{Greeting, Progress, Stage};
use super::rows::{self, Found, Row, RowId};
use super::secure_boot_asks::SecureBootAsks;
use super::showing::{self, Showing};
use super::trying::{self, TryKey, Trying};
use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::modules::input::CopilotKey;
use crate::util;
use crate::util::xdg;

pub(super) const TOPIC: &str = "welcome";
const PROGRESS_FILE: &str = "mars/welcome.json";
const PICTURES_FOLDER: &str = "welcome";
const GREETED_MARK: &str = "welcome-greeted";
const OPEN: &str = "welcome.open";
const CLOSE: &str = "welcome.close";
const TOGGLE: &str = "welcome.toggle";
const HIDE: &str = "welcome.hide";
const UNHIDE: &str = "welcome.unhide";
const TRY: &str = "welcome.try";
const UI_OPEN: &str = "ui.open";
const UI_CLOSE: &str = "ui.close";
const SECURE_BOOT_READ: &str = "secureboot.read";

pub(super) struct Runner {
    progress: Progress,
    saved: Progress,
    file: PathBuf,
    greeting_due: bool,
    asked_open: bool,
    trying: Option<Trying>,
    showing: Showing,
    showing_topics: Followed,
    copilot_key: Option<CopilotKey>,
    found: Vec<Found>,
    rows: Vec<Row>,
    row_topics: Followed,
    secure_boot_asks: SecureBootAsks,
    pictures: Option<PathBuf>,
}

enum Heard {
    Command(Cmd),
    Showing,
    Rows,
}

impl Runner {
    pub(super) async fn start(ctx: &Ctx) -> Runner {
        let file = xdg::state().join(PROGRESS_FILE);
        let progress = Progress::load(&file).await;
        let mut runner = Runner {
            copilot_key: CopilotKey::recorded().await,
            pictures: pictures_folder().await,
            ..Runner::new(progress, file)
        };
        runner.follow_what_matters(&ctx.hub);
        runner.settle(ctx).await;
        runner
    }

    fn new(progress: Progress, file: PathBuf) -> Runner {
        Runner {
            greeting_due: progress.stage != Stage::Finished,
            saved: progress.clone(),
            progress,
            file,
            asked_open: false,
            trying: None,
            showing: Showing::default(),
            showing_topics: Followed::idle(&showing::TOPICS),
            copilot_key: None,
            found: Vec::new(),
            rows: Vec::new(),
            row_topics: Followed::idle(&rows::TOPICS),
            secure_boot_asks: SecureBootAsks::default(),
            pictures: None,
        }
    }

    pub(super) async fn next(&mut self, ctx: &Ctx) {
        let heard = tokio::select! {
            cmd = ctx.cmd() => Heard::Command(cmd),
            () = self.showing_topics.changed() => Heard::Showing,
            () = self.row_topics.changed() => Heard::Rows,
        };
        match heard {
            Heard::Command(cmd) => self.answer(ctx, cmd).await,
            Heard::Showing => {
                self.showing_changed(ctx);
                self.settle(ctx).await;
            }
            Heard::Rows => {
                self.read_rows(&ctx.hub);
                self.settle(ctx).await;
            }
        }
    }

    async fn answer(&mut self, ctx: &Ctx, cmd: Cmd) {
        match cmd.verb.as_str() {
            CLOSE => self.close_welcome(ctx),
            TOGGLE if self.asked_open || self.showing.welcome_shows() => self.close_welcome(ctx),
            OPEN | TOGGLE | note::ANSWERED => self.open_welcome(ctx),
            HIDE | UNHIDE => {
                let row = match row_of(&cmd.args) {
                    Ok(row) => row,
                    Err(error) => return cmd.reply.err(error),
                };
                if cmd.verb == HIDE {
                    self.progress.hidden.insert(row);
                } else {
                    self.progress.hidden.remove(&row);
                }
                self.list_rows();
            }
            TRY => match key_of(&cmd.args) {
                Ok(key) => self.start_try(key),
                Err(error) => return cmd.reply.err(error),
            },
            verb => {
                return cmd
                    .reply
                    .err(CmdError::unknown(format!("no command {verb}")));
            }
        }
        self.settle(ctx).await;
        cmd.reply.ok(json!({}));
    }

    fn open_welcome(&mut self, ctx: &Ctx) {
        self.asked_open = true;
        tell_the_panel(ctx, UI_OPEN);
    }

    fn close_welcome(&mut self, ctx: &Ctx) {
        self.asked_open = false;
        self.trying = None;
        self.progress.closed(rows::left(&self.rows));
        tell_the_panel(ctx, UI_CLOSE);
    }

    fn start_try(&mut self, key: Option<TryKey>) {
        self.trying = key.map(|key| Trying::asked(key, &self.showing));
        if let Some(Trying { key, opened: true }) = self.trying {
            self.progress.tried.insert(key);
        }
    }

    fn showing_changed(&mut self, ctx: &Ctx) {
        let now = Showing::of(&ctx.hub);
        let change = self.showing.change_to(&now);
        let step = trying::after_change(self.trying, now.welcome_shows(), &change);
        self.trying = step.trying;
        if let Some(key) = step.tried {
            self.progress.tried.insert(key);
        }
        let ui_came = now.ui_connected() && !self.showing.ui_connected();
        let ui_left = self.showing.ui_connected() && !now.ui_connected();
        if ui_left {
            self.trying = None;
            self.asked_open |= self.showing.welcome_shows();
        }
        if ui_came && self.asked_open {
            tell_the_panel(ctx, UI_OPEN);
        }
        self.see(now);
        if self.showing.welcome_shows() {
            self.ask_secure_boot(&ctx.hub);
        }
    }

    fn see(&mut self, showing: Showing) {
        if showing.welcome_shows() {
            self.asked_open = false;
            if !self.showing.welcome_shows() {
                self.secure_boot_asks.welcome_opened();
            }
        }
        self.showing = showing;
    }

    fn ask_secure_boot(&mut self, hub: &Hub) {
        if self
            .secure_boot_asks
            .read_now(hub.get(rows::SECURE_BOOT).as_ref())
        {
            hub.tell(rows::SECURE_BOOT, SECURE_BOOT_READ, json!({}));
        }
    }

    fn read_rows(&mut self, hub: &Hub) {
        self.ask_secure_boot(hub);
        self.found = rows::found_in(hub, self.copilot_key.as_ref());
        for row in rows::done_now(&self.found) {
            self.progress.remember_done(row);
        }
        self.list_rows();
    }

    fn list_rows(&mut self) {
        self.rows = rows::rows(&self.found, &self.progress.hidden, &self.progress.done);
    }

    fn follow_what_matters(&mut self, hub: &Hub) {
        let welcome_wanted = self.asked_open || self.showing.welcome_shows();
        let showing_wanted = self.greeting_due
            || self.progress.stage == Stage::First
            || self.trying.is_some()
            || welcome_wanted;
        if self.showing_topics.newly_followed(hub, showing_wanted) {
            self.see(Showing::of(hub));
        }
        let rows_wanted = self.progress.stage != Stage::Finished || welcome_wanted;
        if self.row_topics.newly_followed(hub, rows_wanted) {
            self.read_rows(hub);
        }
    }

    async fn settle(&mut self, ctx: &Ctx) {
        if self.greeting_due && self.showing.ui_connected() {
            self.greet(ctx).await;
        }
        self.follow_what_matters(&ctx.hub);
        self.save_if_changed().await;
        self.publish(ctx);
    }

    async fn greet(&mut self, ctx: &Ctx) {
        self.greeting_due = false;
        if !util::first_this_login(&ctx.opts.dir, GREETED_MARK).await {
            return;
        }
        match self.progress.greeting(rows::left(&self.rows)) {
            Greeting::OpenWelcome => self.open_welcome(ctx),
            Greeting::Note { left } => self.post_note(&ctx.hub, left),
            Greeting::Quiet => {}
        }
    }

    fn post_note(&mut self, hub: &Hub, left: usize) {
        if hub.tell("notify", "notify.post", note::finish_setting_up(left)) {
            self.progress.notes += 1;
        } else {
            log::info!("welcome: {left} left to set up, and notify isn't running");
        }
    }

    async fn save_if_changed(&mut self) {
        if self.progress == self.saved {
            return;
        }
        match self.progress.save(&self.file).await {
            Ok(()) => self.saved = self.progress.clone(),
            Err(error) => log::warn!("welcome: saving {}: {error}", self.file.display()),
        }
    }

    fn publish(&self, ctx: &Ctx) {
        let mut state = json!({
            "stage": self.progress.stage,
            "open": self.showing.welcome_shows(),
            "trying": self.trying.map(|trying| trying.key),
            "tried": self.progress.tried,
            "rows": self.rows,
            "left": rows::left(&self.rows),
        });
        if let Some(pictures) = &self.pictures {
            state["pictures"] = json!(pictures);
        }
        ctx.state(TOPIC, state);
    }
}

async fn pictures_folder() -> Option<PathBuf> {
    let folder = mars_prefix::share().join(PICTURES_FOLDER);
    let is_folder = tokio::fs::metadata(&folder)
        .await
        .is_ok_and(|meta| meta.is_dir());
    is_folder.then_some(folder)
}

fn tell_the_panel(ctx: &Ctx, verb: &str) {
    ctx.event("ui", verb, json!({"panel": showing::PANEL, "args": []}));
}

fn row_of(args: &Value) -> Result<RowId, CmdError> {
    RowId::deserialize(args.get("row").unwrap_or(&Value::Null)).map_err(|_| {
        CmdError::bad_request("row: secureboot, github, dictation, phone or fingerprint".into())
    })
}

fn key_of(args: &Value) -> Result<Option<TryKey>, CmdError> {
    Option::<TryKey>::deserialize(args.get("key").unwrap_or(&Value::Null)).map_err(|_| {
        CmdError::bad_request("key: launcher, overview, lens, shortcuts or null".into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::hub_declaring;

    #[test]
    fn a_note_counts_only_when_notify_took_it_also_before_its_first_run() {
        let (hub, notify) = hub_declaring("notify");
        let mut runner = Runner::new(Progress::finished(), PathBuf::new());
        runner.post_note(&hub, 2);
        assert_eq!(notify.drain().len(), 1);
        assert_eq!(runner.progress.notes, 1);

        notify.close();
        runner.post_note(&hub, 2);
        assert_eq!(runner.progress.notes, 1);
    }
}
