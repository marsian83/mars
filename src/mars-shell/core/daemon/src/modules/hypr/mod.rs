mod bindings;
mod commands;
mod drag;
mod gesture;
#[cfg(test)]
mod goldens;
mod key_combo;
pub(super) mod monitor;
mod overview;
mod pinch;
pub(super) mod plugins;
mod rows;
mod shortcuts;
mod slots;
pub(super) mod socket;
mod swipe;
mod window_opacity;

use std::collections::BTreeSet;
use std::str;
use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::io::BufReader;
use tokio::net::UnixStream;
use tokio::task::JoinSet;

use super::bar;
use super::bar::Numbering;
use super::input;
use super::launch::WindowEvent;
use super::windows;
use crate::hub::Follower;
use crate::mailbox::Cmd;
use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use crate::util::lines::read_line;

use drag::{Drag, DragEvent};
pub(super) use key_combo::KeyCombo;
use pinch::{Pinch, PinchEvent};
use shortcuts::Shortcuts;
use slots::Slots;
pub(super) use socket::query;
use swipe::SwipeEvent;

const RECONNECT_AFTER: Duration = Duration::from_secs(2);
const EVENT_BUFFER_BYTES: usize = 16 * 1024;

const LAYOUT_EVENTS: &[&str] = &[
    "workspace",
    "workspacev2",
    "focusedmon",
    "focusedmonv2",
    "createworkspace",
    "createworkspacev2",
    "destroyworkspace",
    "destroyworkspacev2",
    "moveworkspace",
    "moveworkspacev2",
    "renameworkspace",
    "openwindow",
    "closewindow",
    "movewindow",
    "movewindowv2",
    "monitoradded",
    "monitoraddedv2",
    "monitorremoved",
    "monitorremovedv2",
    CONFIG_RELOADED,
];

const CONFIG_RELOADED: &str = "configreloaded";

const ACTIVE_WINDOW_EVENTS: &[&str] = &[
    "activewindow",
    "activewindowv2",
    "fullscreen",
    "windowtitle",
    "windowtitlev2",
    "closewindow",
    "openwindow",
    "workspace",
    "workspacev2",
    "focusedmon",
    "focusedmonv2",
];

const OPAQUE_TOGGLED: &[u8] = b"custom>>mars-opaque";

pub(super) struct Hypr;

impl Module for Hypr {
    fn id(&self) -> &'static str {
        "hypr"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("hypr.workspaces".into(), Kind::List),
            ("hypr.monitors".into(), Kind::List),
            ("hypr.active".into(), Kind::State),
            ("hypr.bar/*".into(), Kind::List),
            (drag::TOPIC.into(), Kind::State),
            (pinch::TOPIC.into(), Kind::State),
            (plugins::TOPIC.into(), Kind::State),
            (swipe::TOPIC.into(), Kind::Stream),
        ]
    }

    fn latest_key(&self, verb: &str, _args: &Value) -> Option<String> {
        let each_counts = verb == "hypr.move_window" || shortcuts::VERBS.contains(&verb);
        (!each_counts).then(|| verb.to_string())
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut last_error = String::new();
            let mut tasks = JoinSet::new();
            let mut layout = Layout::new(Shortcuts::started(&mut tasks, &ctx));
            let mut bar_changes = ctx.hub.follow(&[bar::TOPIC]);
            loop {
                match socket::events().await {
                    Ok(stream) => {
                        last_error.clear();
                        layout.follow(&ctx, stream, &mut bar_changes).await;
                        log::info!("Hyprland's event socket closed; trying again in 2 s");
                    }
                    Err(error) => {
                        ctx.state(plugins::TOPIC, json!({}));
                        let error = error.to_string();
                        if error != last_error {
                            log::warn!("Hyprland: {error}");
                            last_error = error;
                        }
                    }
                }
                let wait = tokio::time::sleep(RECONNECT_AFTER);
                tokio::pin!(wait);
                loop {
                    tokio::select! {
                        () = &mut wait => break,
                        cmd = ctx.cmd() => layout.command(&ctx, cmd),
                    }
                }
            }
        })
    }
}

#[derive(Debug, Clone, Default)]
struct Changed {
    layout: bool,
    active_window: bool,
    drag_started: Option<DragEvent>,
    drag_moved: Option<DragEvent>,
    drag_ended: bool,
    pinch_events: Vec<PinchEvent>,
    swipe_events: Vec<SwipeEvent>,
    window_events: Vec<WindowEvent>,
    config_loads: usize,
    status_changes: usize,
}

impl Changed {
    const EVERYTHING: Changed = Changed {
        layout: true,
        active_window: true,
        drag_started: None,
        drag_moved: None,
        drag_ended: true,
        pinch_events: Vec::new(),
        swipe_events: Vec::new(),
        window_events: Vec::new(),
        config_loads: 1,
        status_changes: 0,
    };

    fn add_event(&mut self, line: &[u8]) {
        let name = line.split(|&b| b == b'>').next().unwrap_or_default();
        let name = str::from_utf8(name).unwrap_or("");
        self.layout |= LAYOUT_EVENTS.contains(&name);
        self.config_loads += usize::from(name == CONFIG_RELOADED);
        self.status_changes += usize::from(name == plugins::STATUS_CHANGED);
        self.active_window |=
            ACTIVE_WINDOW_EVENTS.contains(&name) || line.trim_ascii_end() == OPAQUE_TOGGLED;
        if let Some(event) = WindowEvent::heard(line) {
            self.layout |= event.changes_slots();
            self.window_events.push(event);
        }
        match DragEvent::heard(line) {
            Some(DragEvent::Ended) => self.drag_ended = true,
            Some(moved @ DragEvent::Moved(_)) => self.drag_moved = Some(moved),
            Some(started) => {
                (self.drag_started, self.drag_moved, self.drag_ended) =
                    (Some(started), None, false);
            }
            None => {}
        }
        if let Some(event) = PinchEvent::heard(line) {
            self.pinch_events.push(event);
        }
        if let Some(event) = SwipeEvent::heard(line) {
            if self
                .swipe_events
                .last()
                .is_some_and(|last| event.replaces(last))
            {
                self.swipe_events.pop();
            }
            self.swipe_events.push(event);
        }
    }
}

struct Layout {
    workspaces: Value,
    monitors: Value,
    bars: BTreeSet<String>,
    drag: Drag,
    pinch: Pinch,
    slots: Slots,
    shortcuts: Shortcuts,
}

impl Layout {
    fn new(shortcuts: Shortcuts) -> Layout {
        Layout {
            workspaces: Value::Null,
            monitors: Value::Null,
            bars: BTreeSet::new(),
            drag: Drag::default(),
            pinch: Pinch::default(),
            slots: Slots::default(),
            shortcuts,
        }
    }

    fn command(&mut self, ctx: &Ctx, cmd: Cmd) {
        let topic = cmd
            .args
            .get("topic")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        match cmd.verb.as_str() {
            "topic.open" => {
                self.bars.insert(topic.clone());
                self.publish_bar(ctx, &topic);
            }
            "topic.close" => {
                self.bars.remove(&topic);
            }
            _ => commands::answer(ctx, cmd, &self.shortcuts),
        }
    }

    fn publish_bar(&self, ctx: &Ctx, topic: &str) {
        let not_read_yet = self.monitors.is_null();
        if not_read_yet {
            return;
        }
        let Some((_, args)) = mars_core_proto::topic::split(topic) else {
            return;
        };
        let numbering = Numbering::of_bar(ctx.hub.get(bar::TOPIC).as_ref());
        let rows =
            rows::bar(&args[0], &self.workspaces, &self.monitors, numbering).unwrap_or_default();
        ctx.list(topic, rows);
    }

    fn publish_bars(&self, ctx: &Ctx) {
        for topic in &self.bars {
            self.publish_bar(ctx, topic);
        }
    }

    async fn follow(&mut self, ctx: &Ctx, stream: UnixStream, bar_changes: &mut Follower) {
        self.refresh(ctx, Changed::EVERYTHING).await;
        let mut events = BufReader::with_capacity(EVENT_BUFFER_BYTES, stream);
        let mut line = Vec::new();
        loop {
            tokio::select! {
                got = read_line(&mut events, &mut line) => {
                    if !matches!(got, Ok(true)) {
                        return;
                    }
                    let changed = take_arrived_events(&mut events, &mut line).await;
                    self.refresh(ctx, changed).await;
                }
                _ = bar_changes.changed_topics() => self.publish_bars(ctx),
                cmd = ctx.cmd() => self.command(ctx, cmd),
            }
        }
    }

    fn hear_pinches(&mut self, ctx: &Ctx, events: Vec<PinchEvent>) {
        let mut moved = false;
        for event in events {
            moved |= self.pinch.follow(event);
        }
        if moved {
            ctx.state(pinch::TOPIC, self.pinch.json());
        }
    }

    async fn refresh(&mut self, ctx: &Ctx, changed: Changed) {
        for event in &changed.window_events {
            event.tell(&ctx.hub);
        }
        if changed.config_loads + changed.status_changes > 0 {
            match plugins::read().await {
                Ok(loaded) => ctx.state(plugins::TOPIC, loaded),
                Err(error) => {
                    log::warn!("Hyprland: {error}");
                    none_known_yet(ctx);
                }
            }
        }
        if changed.config_loads > 0 {
            ctx.hub
                .tell(windows::MODULE, windows::HYPRLAND_RELOADED, json!({}));
            ctx.hub
                .tell(input::MODULE, input::HYPRLAND_RELOADED, json!({}));
        }
        let drag_before = self.drag;
        for event in [changed.drag_started, changed.drag_moved]
            .into_iter()
            .flatten()
        {
            self.drag.follow(event);
        }
        if changed.drag_ended {
            self.drag.follow(DragEvent::Ended);
        }
        if self.drag != drag_before || changed.drag_ended {
            ctx.state(drag::TOPIC, self.drag.json());
        }
        self.hear_pinches(ctx, changed.pinch_events);
        let (swipe_moves, swipe_over_and_after) = swipe::split_at_over(&changed.swipe_events);
        publish_swipes(ctx, swipe_moves);
        if changed.layout {
            match tokio::join!(query("workspaces"), query("monitors")) {
                (Ok(workspaces), Ok(monitors)) => {
                    self.slots.apply(&changed.window_events, &monitors);
                    let workspaces = self.slots.without_slots(workspaces);
                    ctx.list("hypr.workspaces", rows::workspaces(&workspaces));
                    ctx.list("hypr.monitors", rows::monitors(&monitors));
                    self.workspaces = workspaces;
                    self.monitors = monitors;
                    self.publish_bars(ctx);
                }
                (Err(error), _) | (_, Err(error)) => log::warn!("Hyprland: {error}"),
            }
        }
        if changed.active_window {
            match query("activewindow").await {
                Ok(window) => {
                    let props = window_props(&window).await;
                    ctx.state("hypr.active", rows::active(&window, props.as_ref()));
                }
                Err(error) => log::warn!("Hyprland: {error}"),
            }
        }
        publish_swipes(ctx, swipe_over_and_after);
    }
}

fn none_known_yet(ctx: &Ctx) {
    if ctx.hub.published(plugins::TOPIC).is_none() {
        ctx.state(plugins::TOPIC, json!({}));
    }
}

fn publish_swipes(ctx: &Ctx, events: &[SwipeEvent]) {
    for event in events {
        ctx.val(swipe::TOPIC, event.json());
    }
}

async fn window_props(window: &Value) -> Option<Value> {
    let address = window.get("address").and_then(Value::as_str)?;
    query(&format!("getprop address:{address} opaque"))
        .await
        .inspect_err(|error| log::warn!("Hyprland: {error}"))
        .ok()
}

async fn take_arrived_events(events: &mut BufReader<UnixStream>, line: &mut Vec<u8>) -> Changed {
    let mut changed = Changed::default();
    loop {
        changed.add_event(line);
        line.clear();
        let whole_line_waiting = events.buffer().contains(&b'\n');
        if !whole_line_waiting || !matches!(read_line(events, line).await, Ok(true)) {
            return changed;
        }
    }
}
