use std::time::Instant;

use serde_json::Value;

use super::center::Asking;
use super::holds::{Game, Screens};
use super::runner::Runner;
use crate::hub::Hub;

const GAMEMODE_TOPIC: &str = "gamemode";
const ARRANGEMENT_TOPIC: &str = "arrangement";
const CAPTURE_TOPIC: &str = "capture";
const RECORD_TOPIC: &str = "record";
const REGION_TOPIC: &str = "region";
const SESSION_TOPIC: &str = "session";
pub(super) const TOPICS: [&str; 6] = [
    GAMEMODE_TOPIC,
    ARRANGEMENT_TOPIC,
    CAPTURE_TOPIC,
    RECORD_TOPIC,
    REGION_TOPIC,
    SESSION_TOPIC,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DesktopNow {
    locked: bool,
    game: Game,
    screens: Screens,
    screens_known: bool,
    time_zone: Option<String>,
}

impl DesktopNow {
    #[must_use]
    pub(super) fn read(hub: &Hub) -> DesktopNow {
        let topic = |name: &str| hub.get(name);
        let said = |name: &str| hub.get(name).is_none() || hub.published(name).is_some();
        let capture = topic(CAPTURE_TOPIC);
        let looked = capture
            .as_ref()
            .is_none_or(|capture| capture["looked"] == true && said(CAPTURE_TOPIC));
        DesktopNow {
            locked: topic(SESSION_TOPIC)
                .is_some_and(|session| session["compositor_locked"] == true),
            game: Game::from_topic(topic(GAMEMODE_TOPIC).as_ref()),
            screens: Screens::from_topics(
                capture.as_ref(),
                topic(RECORD_TOPIC).as_ref(),
                topic(ARRANGEMENT_TOPIC).as_ref(),
            ),
            screens_known: looked && said(RECORD_TOPIC) && said(ARRANGEMENT_TOPIC),
            time_zone: topic(REGION_TOPIC)
                .and_then(|region: Value| region["time_zone"].as_str().map(String::from)),
        }
    }
}

impl Runner {
    pub(super) fn desktop_is_as_before(&self) -> bool {
        self.desktop.as_ref() == Some(&DesktopNow::read(&self.ctx.hub))
    }

    pub(super) async fn follow_the_desktop(&mut self) {
        let now = Instant::now();
        let desktop = DesktopNow::read(&self.ctx.hub);
        self.first_look.saw(desktop.screens_known, now);
        let known = self.first_look.is_over();
        self.center.set_locked(desktop.locked);
        let screens = desktop.screens.clone().known(known);
        let out = self.center.follow(screens, desktop.game.clone(), now);
        self.desktop = Some(desktop);
        self.apply(out).await;
        if known {
            for note in self.first_look.waited() {
                if self.center.ids.is_live(note.id) {
                    self.notify(note, Asking::First, now).await;
                }
            }
        }
    }
}
