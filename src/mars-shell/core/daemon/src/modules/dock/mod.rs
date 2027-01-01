mod activation;
mod commands;
mod desk;
mod event;
mod floating;
mod lineup;
mod minimize_targets;
mod minimized;
mod named;
mod pace;
mod pins;
mod published;
mod pulled_out;
mod steam_games;

use std::collections::HashSet;
use std::future;
use std::io;
use std::mem;
use std::time::Instant;

use mars_core_proto::Kind;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time;

use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::hypr::plugins;
use crate::modules::hypr::socket::{self, query};
use crate::modules::theme::settings_file::settings_path;
use crate::modules::windows;
use crate::util::desktop;
pub(crate) use desk::DeskWindow;
use desk::Workspace;
use event::DockEvent;
pub(crate) use event::follow;
use floating::FloatingWorkspaces;
use lineup::{Arrivals, Desk, DockApp};
use minimize_targets::{IconSlots, MinimizeTargets, targets_text};
use minimized::Minimized;
pub(crate) use named::Named;
use pace::Pace;
use pins::Pins;
use published::Published;
pub(crate) use steam_games::SteamGames;

const TOPIC: &str = "dock";
const EVENTS: &str = "dock.events";
const DRAG_CALLED_OFF: &str = "dock.drag_called_off";
const MINIMIZED_LIST: &str = "local float = hl.plugin and hl.plugin.mars_float \
    if float then return float.minimized() end \
    return ''";

pub struct Dock;

impl Module for Dock {
    fn id(&self) -> &'static str {
        "dock"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::State), (EVENTS.into(), Kind::Events)]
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
            let mut pending = Changes::NONE;
            let mut pace = Pace::default();
            loop {
                let due = pending
                    .worth_publishing(row.shown)
                    .then(|| pace.next_read(Instant::now()));
                tokio::select! {
                    biased;
                    Some(event) = events.recv() => if event == DockEvent::DragCalledOff {
                        ctx.event(EVENTS, DRAG_CALLED_OFF, Value::Null);
                    } else {
                        pending = pending.and(row.hear(event));
                    },
                    _ = choices.changed_topics() => pending = pending.and(Changes::PLUGIN),
                    () = reached(due) => {
                        pace.read_at(Instant::now());
                        row.refresh(&ctx, mem::take(&mut pending)).await;
                    }
                    cmd = ctx.cmd() => row.answer(&ctx, cmd).await,
                }
            }
        })
    }
}

async fn reached(due: Option<Instant>) {
    match due {
        Some(at) => time::sleep_until(at.into()).await,
        None => future::pending().await,
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent change flags that a burst of events merges"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Changes {
    plugin: bool,
    place: bool,
    windows: bool,
    titles: bool,
}

impl Changes {
    const NONE: Changes = Changes {
        plugin: false,
        place: false,
        windows: false,
        titles: false,
    };
    const PLUGIN: Changes = Changes {
        plugin: true,
        place: true,
        windows: true,
        titles: false,
    };
    const PLACE: Changes = Changes {
        place: true,
        ..Changes::NONE
    };
    const WINDOWS: Changes = Changes {
        windows: true,
        ..Changes::NONE
    };
    const TITLES: Changes = Changes {
        titles: true,
        ..Changes::NONE
    };

    fn and(self, other: Changes) -> Changes {
        Changes {
            plugin: self.plugin || other.plugin,
            place: self.place || other.place,
            windows: self.windows || other.windows,
            titles: self.titles || other.titles,
        }
    }

    fn worth_reading(self, shown: bool) -> bool {
        self.plugin || self.place || (self.windows && shown)
    }

    fn worth_publishing(self, shown: bool) -> bool {
        self.worth_reading(shown) || (self.titles && shown)
    }
}

struct Row {
    floating: FloatingWorkspaces,
    minimized: Minimized,
    waiting: HashSet<String>,
    pins: Pins,
    arrivals: Arrivals,
    steam_games: SteamGames,
    shown: bool,
    apps: Vec<DockApp>,
    published: Published,
    slots: IconSlots,
    targets: MinimizeTargets,
}

impl Row {
    fn new(pins: Pins) -> Row {
        Row {
            floating: FloatingWorkspaces::default(),
            minimized: Minimized::default(),
            waiting: HashSet::new(),
            pins,
            arrivals: Arrivals::default(),
            steam_games: SteamGames::default(),
            shown: false,
            apps: Vec::new(),
            published: Published::default(),
            slots: IconSlots::new(),
            targets: MinimizeTargets::default(),
        }
    }

    fn hear(&mut self, event: DockEvent) -> Changes {
        match event {
            DockEvent::Connected | DockEvent::Reloaded => Changes::PLUGIN,
            DockEvent::PlaceChanged => Changes::PLACE,
            DockEvent::WindowsChanged => Changes::WINDOWS,
            DockEvent::DragCalledOff => Changes::NONE,
            DockEvent::Titled { address, title } => self.retitled(&address, title),
            DockEvent::Closed(address) => {
                self.minimized.set(&address, false);
                self.waiting.remove(&address);
                Changes::WINDOWS
            }
            DockEvent::Focused(address) => {
                self.waiting.remove(&address);
                Changes::WINDOWS
            }
            DockEvent::Waiting(address) => {
                self.waiting.insert(address);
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
            self.targets.forget_sent();
        }
        if changes.worth_reading(self.shown)
            && let Err(error) = self.read_desk().await
        {
            log::warn!("dock: Hyprland: {error}");
            return;
        }
        self.publish(ctx);
        self.aim_minimizing(ctx).await;
    }

    fn retitled(&mut self, address: &str, title: String) -> Changes {
        let window = self
            .apps
            .iter_mut()
            .flat_map(|app| &mut app.windows)
            .find(|window| window.address == address);
        match window {
            Some(window) if window.title != title => {
                window.title = title;
                Changes::TITLES
            }
            _ => Changes::NONE,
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
        let mut windows = desk::windows_on(&clients, &workspace);
        for window in &mut windows {
            if self.minimized.recency(&window.address).is_some() {
                window.minimized = true;
                window.focused = false;
            }
            window.waiting = self.waiting.contains(&window.address);
        }
        windows.retain(DeskWindow::has_a_place_in_the_dock);
        let apps = tokio::task::spawn_blocking(desktop::installed_apps)
            .await
            .map_err(io::Error::other)?;
        self.steam_games.look_up_new(&windows, &apps).await;
        let desk = Desk {
            workspace: workspace.id,
            windows,
            pins: self.pins.as_slice(),
            apps: &apps,
            steam_games: &self.steam_games,
        };
        self.apps = lineup::lineup(desk, &mut self.arrivals);
        Ok(())
    }

    fn publish(&mut self, ctx: &Ctx) {
        if let Some(dock) = self
            .published
            .new_state(self.shown, &self.apps, self.pins.as_slice())
        {
            ctx.state(TOPIC, dock);
        }
    }

    async fn aim_minimizing(&mut self, ctx: &Ctx) {
        if ctx.acting().is_err() {
            return;
        }
        let targets = targets_text(self.shown, &self.apps, &self.slots);
        self.targets.send_if_new(targets).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_and_title_changes_wait_while_the_dock_is_hidden() {
        assert!(!Changes::WINDOWS.worth_publishing(false));
        assert!(!Changes::TITLES.worth_publishing(false));
        assert!(Changes::WINDOWS.worth_reading(true));
        assert!(Changes::PLACE.worth_reading(false));
        assert!(Changes::PLUGIN.worth_reading(false));
        assert!(!Changes::NONE.worth_publishing(true));
    }

    #[test]
    fn a_window_waits_until_it_has_the_focus_or_closes() {
        let mut row = Row::new(Pins::default());
        let address = || "0x55d0c1a0".to_string();
        for over in [DockEvent::Focused(address()), DockEvent::Closed(address())] {
            row.hear(DockEvent::Waiting(address()));
            row.hear(DockEvent::Focused("0x1".into()));
            assert!(row.waiting.contains(&address()));
            row.hear(over);
            assert!(row.waiting.is_empty());
        }
    }

    #[test]
    fn a_title_alone_is_published_without_reading_hyprland_again() {
        assert!(!Changes::TITLES.worth_reading(true));
        assert!(Changes::TITLES.worth_publishing(true));
        assert!(Changes::TITLES.and(Changes::WINDOWS).worth_reading(true));
    }
}
