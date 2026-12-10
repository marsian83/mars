use std::collections::BTreeSet;

use serde_json::{Value, json};
use tokio::io::BufReader;
use tokio::net::UnixStream;

use super::changed::{Changed, take_arrived_events};
use super::drag::{self, Drag, DragEvent};
use super::pinch::{self, Pinch, PinchEvent};
use super::shortcuts::Shortcuts;
use super::slots::Slots;
use super::socket::query;
use super::swipe::{self, SwipeEvent};
use super::{commands, plugins, rows};
use crate::hub::Follower;
use crate::mailbox::Cmd;
use crate::module::Ctx;
use crate::modules::bar::{self, Numbering};
use crate::modules::input;
use crate::modules::windows;
use crate::util::lines::read_line;

const EVENT_BUFFER_BYTES: usize = 16 * 1024;

pub(super) struct Layout {
    workspaces: Value,
    monitors: Value,
    bars: BTreeSet<String>,
    drag: Drag,
    pinch: Pinch,
    slots: Slots,
    shortcuts: Shortcuts,
}

impl Layout {
    pub(super) fn new(shortcuts: Shortcuts) -> Layout {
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

    pub(super) fn command(&mut self, ctx: &Ctx, cmd: Cmd) {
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

    pub(super) async fn follow(
        &mut self,
        ctx: &Ctx,
        stream: UnixStream,
        bar_changes: &mut Follower,
    ) {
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
