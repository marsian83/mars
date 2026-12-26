use std::io;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::process::Command as AsyncCommand;
use tokio::task;
use tokio::time;

use super::arranging::{Arranged, Arranging, Lighting, NotApplied};
use super::layout_file::Lid as ShutWithOthers;
use super::machine;
use super::rules::Lid;
use crate::hub::Hub;
use crate::modules::hypr::socket;
use crate::modules::idle::{self, PoweredBy, ShutAlone, ShutLids};
use crate::util::behind::is_behind;
use crate::util::machine_sleep::machine_sleeps;

const ACPI_CATCHES_UP: Duration = Duration::from_millis(200);
const LOGINCTL: &str = "loginctl";
const LOCK_SESSION: &str = "lock-session";
pub(super) const SUPPLY_TOPIC: &str = "power.battery";
const INHIBITORS_TOPIC: &str = "power.inhibitors";
pub(super) const LID_TOPIC: &str = "arrangement.lid";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ShutLid {
    OthersCarryOn,
    KeptAwake,
    Sleep,
    LockAndDark,
    Dark,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Around {
    pub others_lit: bool,
    pub with_others: ShutWithOthers,
    pub alone: ShutAlone,
    pub kept_awake: bool,
}

#[must_use]
pub(super) fn shut_lid_does(around: Around) -> ShutLid {
    if around.others_lit && around.with_others == ShutWithOthers::Keep {
        return ShutLid::OthersCarryOn;
    }
    if around.kept_awake {
        return ShutLid::KeptAwake;
    }
    if around.others_lit {
        return ShutLid::Sleep;
    }
    match around.alone {
        ShutAlone::Sleep => ShutLid::Sleep,
        ShutAlone::Lock => ShutLid::LockAndDark,
        ShutAlone::Nothing => ShutLid::Dark,
    }
}

struct Wishes {
    alone: ShutLids,
    powered_by: PoweredBy,
    lid_held: bool,
}

fn wishes_read(hub: &Hub, core_dir: &Path, root: &Path) -> Wishes {
    let inhibitors = hub.get(INHIBITORS_TOPIC).unwrap_or_default();
    Wishes {
        alone: idle::shut_lids(hub, core_dir),
        powered_by: PoweredBy::now(root),
        lid_held: inhibitors["lid"] == true,
    }
}

fn warned(turned: io::Result<String>) {
    if let Err(error) = turned {
        log::warn!("arrangement: turning the screen off for the lid: {error}");
    }
}

#[must_use]
pub(super) fn unplugged(supply: Option<&Value>) -> bool {
    supply.is_some_and(|supply| supply["ac"] == false)
}

impl Arranging {
    pub(super) async fn lid_now(&self) -> Lid {
        let root = self.root.clone();
        match task::spawn_blocking(move || machine::lid(&root)).await {
            Ok(lid) => lid,
            Err(error) => {
                log::warn!("arrangement: reading the lid: {error}");
                self.lid
            }
        }
    }

    pub(super) async fn lid_moved(&mut self) {
        time::sleep(ACPI_CATCHES_UP).await;
        let lid = self.lid_now().await;
        self.screens_woken_under(lid);
        let Some(connected) = self.read_screens().await else {
            return;
        };
        if self.arrived_with(connected).await == Arranged::AsBefore {
            self.lid_followed().await;
        }
        self.publish();
        if self.lid == Lid::Shut {
            self.lid_shut().await;
        }
    }

    async fn lid_followed(&mut self) {
        let layout = self.in_effect().clone();
        match self
            .applied(&layout, &layout, Lighting::UnderTheLidWillDo)
            .await
        {
            Ok(()) => {}
            Err(NotApplied::WouldGoDark) => {
                log::info!("arrangement: the lid would leave nothing lit; left as it is");
            }
            Err(NotApplied::Failed(text)) => {
                log::warn!("arrangement: following the lid: {text}");
                self.shown_after_a_failure(&layout, false).await;
            }
        }
    }

    async fn wishes(&self) -> Option<Wishes> {
        let hub = self.ctx.hub.clone();
        let core_dir = self.ctx.opts.dir.clone();
        let root = self.root.clone();
        match task::spawn_blocking(move || wishes_read(&hub, &core_dir, &root)).await {
            Ok(wishes) => Some(wishes),
            Err(error) => {
                log::warn!("arrangement: reading what the lid should do: {error}");
                None
            }
        }
    }

    pub(super) async fn lid_shut(&mut self) {
        if !self.acting() || is_behind(&self.ctx.hub) {
            return;
        }
        let Some(wishes) = self.wishes().await else {
            return;
        };
        let around = Around {
            others_lit: self.in_effect().lights_a_screen_besides_the_panel(),
            with_others: self.choices().lid,
            alone: wishes.alone.while_powered_by(wishes.powered_by),
            kept_awake: wishes.lid_held,
        };
        match shut_lid_does(around) {
            ShutLid::OthersCarryOn => {}
            ShutLid::KeptAwake => {
                self.locked().await;
                warned(socket::darken_screens().await);
                let told = self.ctx.hub.ask("power.lid_shut_held", json!({})).await;
                if !matches!(told, Ok(Ok(_))) {
                    log::info!("arrangement: power didn't take the held shut lid; sleeping");
                    self.slept();
                }
            }
            ShutLid::Sleep => self.slept(),
            ShutLid::LockAndDark => {
                self.locked().await;
                warned(socket::darken_screens().await);
            }
            ShutLid::Dark => warned(socket::darken_screens().await),
        }
    }

    pub(super) async fn supply_moved(&mut self) {
        let unplugged = unplugged(self.ctx.hub.get(SUPPLY_TOPIC).as_ref());
        let just_unplugged = unplugged && !self.unplugged;
        self.unplugged = unplugged;
        if just_unplugged && self.lid == Lid::Shut {
            self.lid_shut().await;
        }
    }

    fn reaches_the_session(&self) -> bool {
        if self.ctx.reaches_the_session() {
            return true;
        }
        log::info!("arrangement: a dev or test core leaves locking and sleeping to the live one");
        false
    }

    async fn locked(&self) {
        if !self.reaches_the_session() {
            return;
        }
        let status = AsyncCommand::new(LOGINCTL).arg(LOCK_SESSION).status().await;
        match status {
            Ok(status) if status.success() => {}
            Ok(status) => log::warn!("arrangement: {LOGINCTL} {LOCK_SESSION}: {status}"),
            Err(error) => log::warn!("arrangement: {LOGINCTL} {LOCK_SESSION}: {error}"),
        }
    }

    fn slept(&self) {
        if !self.reaches_the_session() {
            return;
        }
        machine_sleeps("arrangement");
    }
}
