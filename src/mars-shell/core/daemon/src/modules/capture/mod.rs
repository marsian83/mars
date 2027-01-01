mod board;
mod event;
mod own;
mod session;
mod shot_notes;
#[cfg(test)]
mod tests;
mod tools;
mod viewer;
mod web_page;

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use mars_core_proto::Kind;
use std::os::fd::OwnedFd;

use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
use serde_json::{Value, json};
use tokio::process::{Child, Command};
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::time::Instant;

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::hypr::socket;
use crate::util::browser_sites::{self, BrowserSites, Device};
use crate::util::process_stat::Ancestor;
use crate::util::sleep_until;
use crate::util::viewers::Moment;
use board::{Board, EntryId};
use event::CaptureEvent;
use own::OwnProcesses;
use session::{Session, SessionId};
use shot_notes::{Shot, ShotNotes, Taken};
use tools::Tool;
use web_page::WebPage;

pub const TOPIC: &str = "capture";
const LIST: &str = "local space = hl.plugin and hl.plugin.mars_capture \
    if space then return space.list() end \
    return 'absent'";
const ABSENT: &str = "absent";
const CORE_ITSELF: u64 = 0;
const ASKED_AGAIN_AFTER: Duration = Duration::from_millis(250);
const ASKED_AGAIN_AFTER_AT_MOST: Duration = Duration::from_secs(30);

pub struct Capture;

impl Module for Capture {
    fn id(&self) -> &'static str {
        "capture"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::State)]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let (sender, mut events) = mpsc::unbounded_channel();
            ctx.spawn(event::watch(sender));
            let (ended, mut endings) = mpsc::unbounded_channel();
            let (taken, mut shots) = mpsc::unbounded_channel();
            let mut watcher = Watcher::new(ended, taken);
            ctx.state(TOPIC, watcher.view());
            loop {
                tokio::select! {
                    Some(event) = events.recv() => watcher.take(event).await,
                    Some(process) = endings.recv() => watcher.ended(process),
                    Some(taken) = shots.recv() => watcher.shot_notes.post(&ctx, taken).await,
                    () = sleep_until(watcher.board.next_deadline()) => {
                        watcher.board.expire(Instant::now());
                    }
                    () = sleep_until(watcher.unanswered.map(|unanswered| unanswered.asked_again_at)) => {
                        watcher.sync_with_plugin().await;
                    }
                    () = watcher.sites.changed() => watcher.name_sites(),
                    cmd = ctx.cmd() => watcher.answer(&ctx, cmd).await,
                }
                watcher.sites.follow(watcher.board.live_askers());
                ctx.state(TOPIC, watcher.view());
            }
        })
    }
}

struct Watcher {
    board: Board,
    sites: BrowserSites,
    named: bool,
    looked: bool,
    unanswered: Option<Unanswered>,
    own: OwnProcesses,
    picker: Option<Picker>,
    shot_notes: ShotNotes,
    ended: UnboundedSender<Ancestor>,
}

#[derive(Clone, Copy)]
struct Unanswered {
    waits: Duration,
    asked_again_at: Instant,
}

impl Unanswered {
    fn after(before: Option<Unanswered>) -> Unanswered {
        let waits = before.map_or(ASKED_AGAIN_AFTER, |before| {
            (2 * before.waits).min(ASKED_AGAIN_AFTER_AT_MOST)
        });
        Unanswered {
            waits,
            asked_again_at: Instant::now() + waits,
        }
    }
}

struct Picker {
    process: Ancestor,
    handle: OwnedFd,
}

impl Watcher {
    fn new(ended: UnboundedSender<Ancestor>, taken: UnboundedSender<Taken>) -> Watcher {
        Watcher {
            board: Board::default(),
            sites: BrowserSites::new(Device::Screen),
            named: false,
            looked: false,
            unanswered: None,
            own: OwnProcesses::default(),
            picker: None,
            shot_notes: ShotNotes::new(taken),
            ended,
        }
    }

    fn view(&self) -> Value {
        self.board.view(self.named, self.looked)
    }

    async fn take(&mut self, event: CaptureEvent) {
        match event {
            CaptureEvent::Connected | CaptureEvent::Reloaded => self.sync_with_plugin().await,
            CaptureEvent::Started(session) => {
                self.plugin_is_here();
                if !self.board.knows(session.id) {
                    self.start(&session).await;
                }
            }
            CaptureEvent::Stopped(id) => self.board.end(id, Moment::now()),
            CaptureEvent::PluginGone => {
                self.named = false;
                self.board.unname_live();
            }
            CaptureEvent::UnnamedStarted(share) if !self.named => {
                self.board.start_unnamed(&share, Moment::now());
            }
            CaptureEvent::UnnamedStopped(share) if !self.named => {
                self.board.end_unnamed(&share, Moment::now());
            }
            CaptureEvent::UnnamedStarted(_) | CaptureEvent::UnnamedStopped(_) => {}
        }
    }

    fn plugin_is_here(&mut self) {
        if !self.named {
            self.named = true;
            self.board.drop_unnamed();
        }
    }

    async fn sync_with_plugin(&mut self) {
        let answer = match socket::lua_returned(LIST).await {
            Ok(answer) => answer,
            Err(error) => {
                log::warn!("capture: asking who captures the screen: {error}");
                self.unanswered = Some(Unanswered::after(self.unanswered));
                return;
            }
        };
        self.unanswered = None;
        self.looked = true;
        if answer == ABSENT {
            if self.named {
                self.named = false;
                self.board.unname_live();
            }
            return;
        }
        self.plugin_is_here();
        let live = event::listed(&answer);
        let ids: Vec<SessionId> = live.iter().map(|session| session.id).collect();
        self.board.end_named_except(&ids, Moment::now());
        let new: Vec<Session> = live
            .into_iter()
            .filter(|session| !self.board.knows(session.id))
            .map(Session::traced)
            .collect();
        for session in &new {
            self.start(session).await;
        }
    }

    async fn start(&mut self, session: &Session) {
        let Some(watching) = viewer::watching(session, &self.own).await else {
            return;
        };
        self.board.start(
            EntryId::Named(session.id),
            &session.share,
            watching,
            Moment::now(),
        );
        self.name_sites();
    }

    fn name_sites(&mut self) {
        self.board.name_sites(&mut self.sites, Moment::now());
    }

    async fn answer(&mut self, ctx: &Ctx, cmd: Cmd) {
        match cmd.verb.as_str() {
            "capture.stop" => self.stop(ctx, cmd).await,
            "capture.shot" => self.shoot(ctx, cmd),
            shot_notes::ANSWERED => {
                self.shot_notes.answered(ctx, &cmd.args);
                cmd.reply.ok(json!({}));
            }
            "capture.whole_page" => {
                let answer = self.whole_page(ctx, &cmd.args).await;
                cmd.reply.send(answer);
            }
            "capture.front" => self.front(ctx, &cmd.args).await,
            "capture.screenshot" | "capture.record" | "capture.pick_color" => {
                let answer = match Tool::asked(&cmd.verb, &cmd.args) {
                    Ok(tool) => self.run(ctx, tool).await.map(|()| json!({})),
                    Err(error) => Err(error),
                };
                cmd.reply.send(answer);
            }
            other => cmd
                .reply
                .err(CmdError::unknown(format!("no command {other}"))),
        }
    }

    async fn whole_page(&self, ctx: &Ctx, args: &Value) -> Result<Value, CmdError> {
        ctx.acting()?;
        let browser = args["browser"]
            .as_u64()
            .and_then(|pid| u32::try_from(pid).ok());
        let (Some(browser), Some(number)) = (browser, args["page"].as_u64()) else {
            return Err(CmdError::bad_request(
                "capture.whole_page needs {browser, page}".into(),
            ));
        };
        let page = WebPage::of(browser, number)
            .await
            .ok_or_else(|| CmdError::not_found(format!("no browser {browser}")))?;
        self.shot_notes.take_page(ctx, page);
        Ok(json!({}))
    }

    async fn front(&mut self, ctx: &Ctx, args: &Value) {
        let words: Vec<&str> = args
            .get("words")
            .and_then(Value::as_array)
            .map(|words| words.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if let Some(shot) = Shot::said(&words) {
            return self.shot_notes.look_into(ctx, shot);
        }
        let Some(tool) = Tool::said(&words) else {
            return log::info!("front door: no capture tool {}", words.join(" "));
        };
        if let Err(error) = self.run(ctx, tool).await {
            log::warn!("front door: {}", error.msg);
        }
    }

    async fn run(&mut self, ctx: &Ctx, tool: Tool) -> Result<(), CmdError> {
        ctx.acting()?;
        if tool == Tool::PickColor
            && let Some(picker) = self.picker.take()
        {
            match pidfd_send_signal(&picker.handle, Signal::TERM) {
                Ok(()) => return Ok(()),
                Err(Errno::SRCH) => {}
                Err(error) => {
                    return Err(CmdError::unavailable(format!(
                        "closing the color picker: {error}"
                    )));
                }
            }
        }
        let child = tools::start(tool).await?;
        let handle = (tool == Tool::PickColor)
            .then(|| child.id().and_then(|pid| Pid::from_raw(pid.cast_signed())))
            .flatten()
            .and_then(|pid| pidfd_open(pid, PidfdFlags::empty()).ok());
        let process = self.watch_over(ctx, child, |_| ());
        if let (Some(process), Some(handle)) = (process, handle) {
            self.picker = Some(Picker { process, handle });
        }
        Ok(())
    }

    fn shoot(&mut self, ctx: &Ctx, cmd: Cmd) {
        if cmd.from.client != CORE_ITSELF {
            return cmd
                .reply
                .err(CmdError::denied("capture.shot is core's own".into()));
        }
        let output = cmd.args.get("output").and_then(Value::as_str);
        let path = cmd.args.get("path").and_then(Value::as_str);
        let (Some(output), Some(path)) = (output, path) else {
            return cmd.reply.err(CmdError::bad_request(
                "capture.shot needs {output, path}".into(),
            ));
        };
        let path_for_grim = match tools::installed_programs_path() {
            Ok(path_for_grim) => path_for_grim,
            Err(error) => return cmd.reply.err(error),
        };
        let grim = Command::new("grim")
            .env("PATH", path_for_grim)
            .args(["-o", output, "-t", "ppm"])
            .arg(PathBuf::from(path))
            .env_remove("LD_PRELOAD")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn();
        let child = match grim {
            Ok(child) => child,
            Err(error) => {
                return cmd
                    .reply
                    .err(CmdError::unavailable(format!("grim: {error}")));
            }
        };
        let reply = cmd.reply;
        self.watch_over(ctx, child, move |finished| {
            reply.send(match finished {
                Ok(output) if output.status.success() => Ok(json!({})),
                Ok(output) => Err(CmdError::new(
                    "failed",
                    String::from_utf8_lossy(&output.stderr).trim().to_string(),
                )),
                Err(error) => Err(CmdError::unavailable(format!("grim: {error}"))),
            });
        });
    }

    fn watch_over(
        &mut self,
        ctx: &Ctx,
        child: Child,
        finished: impl FnOnce(std::io::Result<std::process::Output>) + Send + 'static,
    ) -> Option<Ancestor> {
        let process = child.id().and_then(|pid| self.own.add(pid));
        let ended = self.ended.clone();
        ctx.spawn(async move {
            finished(child.wait_with_output().await);
            if let Some(process) = process {
                ended.send(process).ok();
            }
        });
        process
    }

    fn ended(&mut self, process: Ancestor) {
        self.own.ended(process, Instant::now());
        if self
            .picker
            .as_ref()
            .is_some_and(|picker| picker.process == process)
        {
            self.picker = None;
        }
    }

    async fn stop(&self, ctx: &Ctx, cmd: Cmd) {
        if let Err(error) = ctx.acting() {
            return cmd.reply.err(error);
        }
        let Some(key) = cmd.args.get("key").and_then(|key| key.as_str()) else {
            return cmd
                .reply
                .err(CmdError::bad_request("capture.stop needs {key}".into()));
        };
        let stops = self.board.stops_of(key);
        if stops.sessions.is_empty() && stops.tabs.is_empty() {
            return cmd
                .reply
                .err(CmdError::not_found(format!("nothing of {key} to stop")));
        }
        let mut stopped = 0;
        for id in stops.sessions {
            let code = format!("return hl.plugin.mars_capture.stop({id})");
            if socket::lua_returned(&code)
                .await
                .is_ok_and(|said| said == "true")
            {
                stopped += 1;
            }
        }
        for (browser, tab) in stops.tabs {
            let said: Option<Value> =
                browser_sites::ask(&browser.socket, &format!("stop-screen {tab}")).await;
            if said.is_some_and(|said| said["ok"] == true) {
                stopped += 1;
            }
        }
        cmd.reply.ok(json!({"stopped": stopped}));
    }
}
