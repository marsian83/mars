use std::mem;
use std::time::Duration;

use tokio::task::JoinSet;
use tokio::time;
use tokio::time::Instant;

use super::arranging::Arranging;
use super::rules::Lid;
use crate::hub::Hub;
use crate::modules::hypr::socket;
use crate::util::behind::is_behind;

pub(super) const SESSION_TOPIC: &str = "session";
const KEEPS_TRYING: Duration = Duration::from_secs(10);
const TRIES_AGAIN_AFTER: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Sleep {
    pub asleep: bool,
    pub resumed_at_ms: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Turn {
    FellAsleep,
    Woke,
    Neither,
}

impl Sleep {
    #[must_use]
    pub(super) fn now(hub: &Hub) -> Sleep {
        let session = hub.get(SESSION_TOPIC).unwrap_or_default();
        Sleep {
            asleep: session["sleeping"] == true,
            resumed_at_ms: session["resumed"].as_i64(),
        }
    }

    #[must_use]
    pub(super) fn turned_since(self, before: Sleep) -> Turn {
        if self.asleep {
            Turn::FellAsleep
        } else if self.resumed_at_ms.is_some() && self.resumed_at_ms != before.resumed_at_ms {
            Turn::Woke
        } else {
            Turn::Neither
        }
    }
}

#[derive(Default)]
pub(super) struct ScreensWaking(JoinSet<()>);

impl ScreensWaking {
    pub(super) fn start(&mut self) {
        self.0 = JoinSet::new();
        self.0.spawn(woken());
    }

    pub(super) fn give_up(&mut self) {
        self.0 = JoinSet::new();
    }
}

async fn woken() {
    let give_up_at = Instant::now() + KEEPS_TRYING;
    while let Err(error) = socket::wake_screens().await {
        if Instant::now() >= give_up_at {
            log::warn!("arrangement: turning the screens on and redrawing them: {error}");
            return;
        }
        log::info!("arrangement: the screens aren't on yet: {error}");
        time::sleep(TRIES_AGAIN_AFTER).await;
    }
}

impl Arranging {
    pub(super) async fn session_moved(&mut self) {
        let was_behind = mem::replace(&mut self.behind, is_behind(&self.ctx.hub));
        let before = mem::replace(&mut self.sleep, Sleep::now(&self.ctx.hub));
        let turn = self.sleep.turned_since(before);
        if self.behind || turn == Turn::FellAsleep {
            self.screens_waking.give_up();
            return;
        }
        if !was_behind && turn == Turn::Neither {
            return;
        }
        let lid = self.lid_now().await;
        if was_behind && lid != self.lid {
            self.lid_moved().await;
        } else {
            self.screens_woken_under(lid);
        }
    }

    pub(super) fn screens_woken_under(&mut self, lid: Lid) {
        if !self.acting() {
            return;
        }
        match lid {
            Lid::Open => self.screens_waking.start(),
            Lid::Shut if self.in_effect().lights_a_screen_besides_the_panel() => {
                self.screens_waking.start();
            }
            Lid::Shut => self.screens_waking.give_up(),
        }
    }
}
