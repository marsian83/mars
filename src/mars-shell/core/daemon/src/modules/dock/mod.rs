mod activation;
mod commands;
mod desk;
mod event;
mod floating;
mod lineup;
mod minimized;
mod pins;

use std::io;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::hypr::{plugins, query, socket};
use crate::modules::theme::settings_file::settings_path;
use crate::modules::windows;
use crate::util::desktop;
use desk::Workspace;
use event::DockEvent;
use floating::FloatingWorkspaces;
use lineup::{Arrivals, Desk, DockApp};
use minimized::Minimized;
use pins::Pins;

const TOPIC: &str = "dock";
const MINIMIZED_LIST: &str = "local float = hl.plugin and hl.plugin.mars_float \
    if float then return float.minimized() end \
    return ''";

pub(super) struct Dock;

impl Module for Dock {
    fn id(&self) -> &'static str {
        "dock"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::State)]
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let (sender, mut events) = mpsc::unbounded_channel();
            ctx.spawn(event::watch(sender));
            let mut choices = ctx.hub.follow(&[windows::TOPIC, plugins::TOPIC]);
            let mut row = Row::new(Pins::read(&settings_path()).await);
            row.publish(&ctx);
            loop {
                tokio::select! {
                    Some(event) = events.recv() => {
                        let mut changes = row.hear(event);
                        while let Ok(event) = events.try_recv() {
                            changes = changes.and(row.hear(event));
                        }
                        row.refresh(&ctx, changes).await;
                    }
                    _ = choices.changed_topics() => row.refresh(&ctx, Changes::PLUGIN).await,
                    cmd = ctx.cmd() => row.answer(&ctx, cmd).await,
                }
            }
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Changes {
    plugin: bool,
    place: bool,
    windows: bool,
}

impl Changes {
    const PLUGIN: Changes = Changes {
        plugin: true,
        place: true,
        windows: true,
    };
    const PLACE: Changes = Changes {
        plugin: false,
        place: true,
        windows: false,
    };
    const WINDOWS: Changes = Changes {
        plugin: false,
        place: false,
        windows: true,
    };

    fn and(self, other: Changes) -> Changes {
        Changes {
            plugin: self.plugin || other.plugin,
            place: self.place || other.place,
            windows: self.windows || other.windows,
        }
    }
}

struct Row {
    floating: FloatingWorkspaces,
    minimized: Minimized,
    pins: Pins,
    arrivals: Arrivals,
    shown: bool,
    apps: Vec<DockApp>,
}

impl Row {
    fn new(pins: Pins) -> Row {
        Row {
            floating: FloatingWorkspaces::default(),
            minimized: Minimized::default(),
            pins,
            arrivals: Arrivals::default(),
            shown: false,
            apps: Vec::new(),
        }
    }

    fn hear(&mut self, event: DockEvent) -> Changes {
        match event {
            DockEvent::Connected | DockEvent::Reloaded => Changes::PLUGIN,
            DockEvent::PlaceChanged => Changes::PLACE,
            DockEvent::WindowsChanged => Changes::WINDOWS,
            DockEvent::Closed(address) => {
                self.minimized.set(&address, false);
                Changes::WINDOWS
            }
            DockEvent::Minimized { address, minimized } => {
                self.minimized.set(&address, minimized);
                Changes::WINDOWS
            }
        }
    }

    async fn refresh(&mut self, ctx: &Ctx, changes: Changes) {
        if changes.plugin {
            let (option, listed) = tokio::join!(
                query(floating::OPTION),
                socket::lua_returned(MINIMIZED_LIST)
            );
            self.floating = FloatingWorkspaces::of_answer(option.ok().as_ref());
            self.minimized = listed
                .map(|answer| Minimized::listed(&answer))
                .unwrap_or_default();
        }
        let window_change_seen = changes.windows && self.shown;
        if !(changes.plugin || changes.place || window_change_seen) {
            return;
        }
        match self.read_desk().await {
            Ok(()) => self.publish(ctx),
            Err(error) => log::warn!("dock: Hyprland: {error}"),
        }
    }

    async fn read_desk(&mut self) -> io::Result<()> {
        let monitors = query("monitors").await?;
        let workspace = Workspace::of_focused_monitor(&monitors)
            .filter(|workspace| self.floating.floats(workspace));
        self.shown = workspace.is_some();
        let Some(workspace) = workspace else {
            return Ok(());
        };
        let clients = query("clients").await?;
        let windows = desk::windows_on(&clients, &workspace, &self.minimized);
        let apps = tokio::task::spawn_blocking(desktop::installed_apps)
            .await
            .map_err(io::Error::other)?;
        let desk = Desk {
            workspace: workspace.id,
            windows,
            pins: self.pins.as_slice(),
            apps: &apps,
        };
        self.apps = lineup::lineup(desk, &mut self.arrivals);
        Ok(())
    }

    fn publish(&self, ctx: &Ctx) {
        ctx.state(TOPIC, json!({"shown": self.shown, "apps": self.apps}));
    }
}
