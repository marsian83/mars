mod file_manager1;
mod files_offer;
mod last_folder;
mod request;
mod streams;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use mars_core_proto::Kind;
use serde_json::{Value, json};

use crate::hub::Follower;
use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::settings::window_process::{Window, WindowProcess};
use file_manager1::Served;
use files_offer::{FilesOffer, HandOvers, Types};
use last_folder::LastFolder;
use request::{Front, Request};

const APP: &str = "files";
const DESKTOP_ID: &str = "com.marslinux.files.desktop";
const LOCK_FILE: &str = "files.pid";
const STATE: &str = "explorer";
const EVENTS: &str = "explorer.events";
const SHOW: &str = "explorer.show";
const RAISE: &str = "explorer.raise";
const CLOSE_ALL: &str = "explorer.close_all";
const UI: &str = "ui";
const KEEP_FILES: &str = "ui.keep_files";
const DROP_FILES: &str = "ui.drop_files";
const JOBS: &str = "fileops.jobs";
const WINDOWS_PREFIX: &str = "files-";

const WINDOW: Window = Window {
    label: "explorer",
    app: APP,
    desktop_id: DESKTOP_ID,
    lock_file: LOCK_FILE,
    events: EVENTS,
    show: SHOW,
    close_all: CLOSE_ALL,
};

pub struct Explorer;

impl Module for Explorer {
    fn id(&self) -> &'static str {
        "explorer"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(STATE.into(), Kind::State), (EVENTS.into(), Kind::Events)]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let bus = file_manager1::served(&ctx).await;
            let saved = tokio::task::spawn_blocking(|| last_folder::read(&last_folder::file()))
                .await
                .unwrap_or_default();
            let mut explorer = Process {
                window: WindowProcess::new(&WINDOW),
                bus,
                windows: None,
                last: LastFolder::new(saved),
                pasting: BTreeMap::new(),
                jobs: None,
                hand_overs: HandOvers::default(),
            };
            explorer.publish(&ctx);
            loop {
                tokio::select! {
                    ended = explorer.window.ended(), if explorer.window.is_watching() => {
                        log::info!("explorer ended: {ended}");
                        explorer.gone(&ctx);
                    }
                    () = owner_changed(&mut explorer.bus), if explorer.bus.is_some() => {
                        explorer.publish(&ctx);
                    }
                    () = changed(&mut explorer.jobs), if explorer.jobs.is_some() => {
                        explorer.drop_used_up_cuts(&ctx);
                    }
                    cmd = ctx.cmd() => explorer.handle(&ctx, cmd),
                }
            }
        })
    }
}

async fn owner_changed(bus: &mut Option<Served>) {
    match bus {
        Some(bus) => bus.owner_changed().await,
        None => std::future::pending().await,
    }
}

async fn changed(follower: &mut Option<Follower>) {
    match follower {
        Some(follower) => drop(follower.changed_topics().await),
        None => std::future::pending().await,
    }
}

struct Process {
    window: WindowProcess<Request>,
    bus: Option<Served>,
    windows: Option<String>,
    last: LastFolder,
    pasting: BTreeMap<String, Types>,
    jobs: Option<Follower>,
    hand_overs: HandOvers,
}

impl Process {
    fn leaving(&mut self, ctx: &Ctx, args: &Value) -> Result<(), CmdError> {
        self.window.left();
        self.windows_gone(ctx);
        if let Some(offer) = files_offer::leaving(args)? {
            self.hand_over(ctx, offer);
        }
        Ok(())
    }

    fn hand_over(&self, ctx: &Ctx, offer: FilesOffer) {
        let (hub, hand_overs) = (ctx.hub.clone(), self.hand_overs.clone());
        let turn = hand_overs.next_turn();
        ctx.spawn(async move {
            let offer = hand_overs.with_safe_picture(offer).await;
            let sent = hand_overs.send_unless_overtaken(turn, || {
                hub.emit(UI, KEEP_FILES, json!(offer));
            });
            if !sent {
                log::info!("explorer: a newer copy was handed over first; this one is not kept");
            }
        });
    }

    fn pasting(&mut self, ctx: &Ctx, args: &Value) -> Result<(), CmdError> {
        let files_offer::Pasting { job, types } = files_offer::pasting(args)?;
        self.pasting.insert(job, types);
        self.drop_used_up_cuts(ctx);
        Ok(())
    }

    fn drop_used_up_cuts(&mut self, ctx: &Ctx) {
        if !self.pasting.is_empty() && self.jobs.is_none() {
            self.jobs = Some(ctx.hub.follow(&[JOBS]));
        }
        let jobs = ctx.hub.get(JOBS).unwrap_or_default();
        for types in files_offer::used_up_cuts(&mut self.pasting, &jobs) {
            ctx.event(UI, DROP_FILES, json!({ "types": types }));
        }
        if self.pasting.is_empty() {
            self.jobs = None;
        }
    }

    fn publish(&self, ctx: &Ctx) {
        let (name, owned) = self
            .bus
            .as_ref()
            .map_or(("", false), |bus| (bus.name, bus.owned));
        let mut state = self.window.state();
        state.insert("name".into(), json!(name));
        state.insert("owned".into(), json!(owned));
        ctx.state(STATE, Value::Object(state));
    }

    fn running(&mut self, ctx: &Ctx) -> bool {
        if self.window.dead() {
            self.windows_gone(ctx);
        }
        self.window.running(ctx)
    }

    fn handle(&mut self, ctx: &Ctx, cmd: Cmd) {
        let answer = match cmd.verb.as_str() {
            SHOW => self.asked(ctx, &cmd.args),
            "explorer.front" => self.front(ctx, &cmd.args),
            CLOSE_ALL => {
                self.close_all(ctx);
                Ok(())
            }
            "explorer.ready" => self.announced(ctx, &cmd.args),
            "explorer.leaving" => self.leaving(ctx, &cmd.args),
            "explorer.pasting" => self.pasting(ctx, &cmd.args),
            "explorer.went" => self.went(ctx, &cmd.args),
            verb => Err(CmdError::unknown(format!("no command {verb}"))),
        };
        self.publish(ctx);
        cmd.reply.send(answer.map(|()| json!({})));
    }

    fn announced(&mut self, ctx: &Ctx, args: &Value) -> Result<(), CmdError> {
        let windows = windows_prefix(args)?;
        self.running(ctx);
        if self.windows != windows {
            self.windows_gone(ctx);
        }
        self.windows = windows;
        self.window.announced(ctx);
        Ok(())
    }

    fn windows_gone(&mut self, ctx: &Ctx) {
        if let Some(prefix) = self.windows.take() {
            ctx.hub
                .tell("fileops", "fileops.windows_gone", json!({"prefix": prefix}));
        }
    }

    fn asked(&mut self, ctx: &Ctx, args: &Value) -> Result<(), CmdError> {
        let asked: Request = serde_json::from_value(args.clone())
            .map_err(|error| CmdError::bad_request(format!("{SHOW}: {error}")))?;
        let request = asked.cleaned();
        if request.is_empty() {
            self.at_last_folder(ctx, request.token);
            return Ok(());
        }
        self.show(ctx, request)
    }

    fn front(&mut self, ctx: &Ctx, args: &Value) -> Result<(), CmdError> {
        let words: Vec<&str> = args
            .get("words")
            .and_then(Value::as_array)
            .map(|words| words.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        match request::front(&words) {
            Some(Front::Open(request)) if request.is_empty() => {
                self.at_last_folder(ctx, request.token);
                Ok(())
            }
            Some(Front::Open(request)) => self.open(ctx, request),
            Some(Front::Toggle) if self.running(ctx) && self.window.is_ready() => {
                ctx.event(EVENTS, RAISE, json!({}));
                Ok(())
            }
            Some(Front::Toggle) => {
                self.at_last_folder(ctx, None);
                Ok(())
            }
            Some(Front::Close) => {
                self.close_all(ctx);
                Ok(())
            }
            None => Err(CmdError::bad_request(format!(
                "explorer: no front-door words {}",
                words.join(" ")
            ))),
        }
    }

    fn open(&mut self, ctx: &Ctx, request: Request) -> Result<(), CmdError> {
        if request.folders.is_empty() {
            return self.show(ctx, request);
        }
        ctx.spawn(streams::opened(ctx.hub.clone(), request));
        Ok(())
    }

    fn at_last_folder(&mut self, ctx: &Ctx, token: Option<String>) {
        let look = self.last.look();
        let hub = ctx.hub.clone();
        ctx.spawn(async move {
            let request = Request {
                folders: vec![look.folder().await],
                token,
                ..Request::default()
            };
            hub.tell("explorer", SHOW, json!(request));
        });
    }

    fn show(&mut self, ctx: &Ctx, request: Request) -> Result<(), CmdError> {
        self.running(ctx);
        self.window.show(ctx, request)
    }

    fn close_all(&mut self, ctx: &Ctx) {
        self.running(ctx);
        self.window.close_all(ctx);
    }

    fn went(&mut self, ctx: &Ctx, args: &Value) -> Result<(), CmdError> {
        let folder = args
            .get("folder")
            .and_then(Value::as_str)
            .and_then(request::location)
            .ok_or_else(|| CmdError::bad_request("explorer.went: no folder".into()))?;
        if self.last.saved.as_ref() == Some(&folder) {
            return Ok(());
        }
        self.last.saved = Some(folder.clone());
        ctx.spawn(async move {
            let written = tokio::task::spawn_blocking(move || {
                last_folder::write(&last_folder::file(), &folder)
            })
            .await;
            if let Ok(Err(error)) = written {
                log::warn!("explorer: remembering the last folder: {error}");
            }
        });
        Ok(())
    }

    fn gone(&mut self, ctx: &Ctx) {
        self.windows_gone(ctx);
        self.window.gone(ctx);
        self.publish(ctx);
    }
}

fn windows_prefix(args: &Value) -> Result<Option<String>, CmdError> {
    let Some(prefix) =
        crate::args::optional_text(args, "windows")?.filter(|given| !given.is_empty())
    else {
        return Ok(None);
    };
    if !is_files_pid_dash(prefix) {
        return Err(CmdError::bad_request(format!(
            "explorer.ready: windows {prefix:?} is not {WINDOWS_PREFIX}PID-"
        )));
    }
    Ok(Some(prefix.to_string()))
}

fn is_files_pid_dash(prefix: &str) -> bool {
    prefix
        .strip_prefix(WINDOWS_PREFIX)
        .and_then(|rest| rest.strip_suffix('-'))
        .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|byte| byte.is_ascii_digit()))
}
