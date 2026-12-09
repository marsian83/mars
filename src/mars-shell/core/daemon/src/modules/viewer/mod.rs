mod request;
#[cfg(test)]
mod tests;

use mars_core_proto::Kind;
use serde_json::{Value, json};

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::settings::window_process::{Window, WindowProcess};
use request::{Front, Request};

const APP: &str = "viewer";
pub(in crate::modules) const DESKTOP_ID: &str = "com.marslinux.viewer.desktop";
const LOCK_FILE: &str = "viewer.pid";
const STATE: &str = "viewer";
const EVENTS: &str = "viewer.events";
const SHOW: &str = "viewer.show";
const CLOSE_ALL: &str = "viewer.close_all";
const EXPLORER: &str = "explorer";

const WINDOW: Window = Window {
    label: "viewer",
    app: APP,
    desktop_id: DESKTOP_ID,
    lock_file: LOCK_FILE,
    events: EVENTS,
    show: SHOW,
    close_all: CLOSE_ALL,
};

pub(super) struct Viewer;

impl Module for Viewer {
    fn id(&self) -> &'static str {
        "viewer"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(STATE.into(), Kind::State), (EVENTS.into(), Kind::Events)]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut explorer = ctx.hub.follow(&[EXPLORER]);
            let mut viewer = Process {
                window: WindowProcess::new(&WINDOW),
                explorer_ready: explorer_ready(&ctx),
            };
            viewer.publish(&ctx);
            loop {
                tokio::select! {
                    ended = viewer.window.ended(), if viewer.window.is_watching() => {
                        log::info!("viewer ended: {ended}");
                        viewer.window.gone(&ctx);
                        viewer.publish(&ctx);
                    }
                    changed = explorer.changed_topics() => {
                        drop(changed);
                        viewer.explorer_changed(&ctx);
                    }
                    cmd = ctx.cmd() => viewer.handle(&ctx, cmd),
                }
            }
        })
    }
}

fn explorer_ready(ctx: &Ctx) -> bool {
    ctx.hub
        .get(EXPLORER)
        .and_then(|state| state.get("ready").and_then(Value::as_bool))
        .unwrap_or(false)
}

struct Process {
    window: WindowProcess<Request>,
    explorer_ready: bool,
}

impl Process {
    fn publish(&self, ctx: &Ctx) {
        ctx.state(STATE, Value::Object(self.window.state()));
    }

    fn explorer_changed(&mut self, ctx: &Ctx) {
        let ready = explorer_ready(ctx);
        let became_ready = ready && !self.explorer_ready;
        self.explorer_ready = ready;
        if became_ready && !self.window.running(ctx) {
            if let Err(error) = self.window.start(ctx, None) {
                log::warn!("viewer: warm start: {}", error.msg);
            }
            self.publish(ctx);
        }
    }

    fn handle(&mut self, ctx: &Ctx, cmd: Cmd) {
        let answer = match cmd.verb.as_str() {
            SHOW => self.asked(ctx, &cmd.args),
            "viewer.front" => self.front(ctx, &cmd.args),
            CLOSE_ALL => {
                self.window.close_all(ctx);
                Ok(())
            }
            "viewer.ready" => {
                self.window.announced(ctx);
                Ok(())
            }
            "viewer.leaving" => {
                self.window.left();
                Ok(())
            }
            verb => Err(CmdError::unknown(format!("no command {verb}"))),
        };
        self.publish(ctx);
        cmd.reply.send(answer.map(|()| json!({})));
    }

    fn asked(&mut self, ctx: &Ctx, args: &Value) -> Result<(), CmdError> {
        let asked: Request = serde_json::from_value(args.clone())
            .map_err(|error| CmdError::bad_request(format!("{SHOW}: {error}")))?;
        self.show(ctx, asked.cleaned())
    }

    fn front(&mut self, ctx: &Ctx, args: &Value) -> Result<(), CmdError> {
        let words: Vec<&str> = args
            .get("words")
            .and_then(Value::as_array)
            .map(|words| words.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        match request::front(&words) {
            Some(Front::Open(request)) => self.show(ctx, request),
            Some(Front::Close) => {
                self.window.close_all(ctx);
                Ok(())
            }
            None => Err(CmdError::bad_request(format!(
                "viewer: no front-door words {}",
                words.join(" ")
            ))),
        }
    }

    fn show(&mut self, ctx: &Ctx, request: Request) -> Result<(), CmdError> {
        if request.is_empty() {
            return Err(CmdError::bad_request(format!("{SHOW}: no usable path")));
        }
        self.window.show(ctx, request)
    }
}
