mod bar;
mod device_kind;
pub mod devices;
mod group;
mod info;
mod linking;
mod look;
mod pairing;
mod panel;
mod reach;
mod send;
pub mod service;
mod setup;
mod sound;
mod switches;
mod transfers;

use std::future;
use std::time::Duration;

use anyhow::Context;
use mars_core_proto::Kind;
use serde_json::Value;
use tokio::sync::mpsc;

use crate::hub::Follower;
use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use crate::modules::idle;
use crate::modules::settings::SettingsWindow;
use bar::BAR_TOPIC;
use linking::{Linking, SOUND_TOPIC, TOPIC};
use panel::{DEVICES_TOPIC, LENSES_TOPIC};
use reach::Reach;
use service::{Service, Signals};

const ARRANGEMENT: &str = "arrangement";
const WAITS_ON_A_PERSON: [&str; 1] = ["link.send"];

pub struct Link;

impl Module for Link {
    fn id(&self) -> &'static str {
        "link"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            (TOPIC.into(), Kind::State),
            (SOUND_TOPIC.into(), Kind::State),
            (BAR_TOPIC.into(), Kind::State),
            (DEVICES_TOPIC.into(), Kind::State),
            (LENSES_TOPIC.into(), Kind::State),
        ]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        (!WAITS_ON_A_PERSON.contains(&verb)).then_some(DEFAULT_COMMAND_TIMEOUT)
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let connection = zbus::Connection::session().await?;
            let mut signals = Signals::listen(&connection).await?;
            let service = Service::new(&connection).await?;
            let (came_tx, mut came) = mpsc::unbounded_channel();
            let (reach_tx, mut reach_came) = mpsc::unbounded_channel();
            let owner = service::owner(&connection).await;
            let mut linking = Linking::new(ctx.clone(), service, came_tx, reach_tx, owner);
            let mut shown = ctx.shown();
            let mut arrangement: Option<Follower> = None;
            let mut settings_window = SettingsWindow::followed(&ctx.hub);
            let mut warn_level = idle::ChosenLevel::follow(&ctx, idle::warn_at).await;
            linking.reach().warn_level_changed(warn_level.now());
            linking
                .reach()
                .shown_changed(Reach::surfaces_show_it(&shown.borrow()));
            loop {
                tokio::select! {
                    heard = signals.next() => linking.heard(heard.context("link: the session bus went away")?),
                    Some(came) = came.recv() => linking.came(came),
                    Some(came) = reach_came.recv() => linking.reach().came(came),
                    cmd = ctx.cmd() => linking.command(cmd),
                    () = settings_window.left_over() => linking.drop_left_over_pairing(),
                    changed = shown.changed() => {
                        changed.context("link: the hub went away")?;
                        let showing = Reach::surfaces_show_it(&shown.borrow_and_update());
                        linking.reach().shown_changed(showing);
                    }
                    () = arrangement_changed(arrangement.as_mut()) => linking.reach().arrangement_changed(),
                    Some(warn_at) = warn_level.changed() => linking.reach().warn_level_changed(warn_at),
                }
                let wanted = linking.reach().wants_arrangement();
                if wanted != arrangement.is_some() {
                    arrangement = wanted.then(|| ctx.hub.follow(&[ARRANGEMENT]));
                }
            }
        })
    }
}

async fn arrangement_changed(follower: Option<&mut Follower>) {
    match follower {
        Some(follower) => {
            follower.changed_topics().await;
        }
        None => future::pending().await,
    }
}
