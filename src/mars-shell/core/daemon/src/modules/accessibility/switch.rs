use mars_core_proto::Kind;
use serde_json::{Value, json};
use std::io;
use tokio::task::JoinError;
use tokio::time::Instant;

use super::apps::Apps;
use super::change::Change;
use super::flashes::Flashes;
use super::saving;
use crate::args;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::hypr::socket;
use crate::modules::theme::reduced_transparency::{TOLD_TO_APPS, TOLD_TO_WINDOWS};
use crate::modules::theme::settings_file::{
    ACCESSIBILITY_FLASH, ACCESSIBILITY_FLASH_COLOUR, ACCESSIBILITY_REDUCE_MOTION,
    ACCESSIBILITY_REDUCE_TRANSPARENCY, ACCESSIBILITY_SAME_SOUND, ACCESSIBILITY_ZOOM_KEYS,
    AccessibilitySetting, FlashColour,
};
use crate::modules::theme::trial::SettingsFiles;

const TOPIC: &str = "accessibility";
const FLASH_EVENTS: &str = "accessibility.flash";
const MOTION_FILE: &str = "motion.lua";
const ZOOM_KEYS_FILE: &str = "bindings/zoom.lua";

pub(super) struct Switch<'run> {
    ctx: &'run Ctx,
    files: SettingsFiles,
    apps: &'run Apps,
    flashes: Flashes,
}

impl<'run> Switch<'run> {
    pub(super) fn topics() -> Vec<(String, Kind)> {
        vec![
            (TOPIC.into(), Kind::State),
            (FLASH_EVENTS.into(), Kind::Events),
        ]
    }

    pub(super) async fn started(
        ctx: &'run Ctx,
        apps: &'run Apps,
    ) -> Result<Switch<'run>, JoinError> {
        let mut switch = Switch {
            ctx,
            files: SettingsFiles::of(&ctx.opts.dir),
            apps,
            flashes: Flashes::default(),
        };
        match saving::chosen_in(&switch.files).await? {
            Ok(chosen) => {
                switch.publish(chosen);
                if ctx.acting().is_ok() {
                    switch.finish_what_was_cut_short(chosen).await;
                }
            }
            Err(error) => {
                log::warn!("accessibility: {error}");
                switch.publish(AccessibilitySetting::default());
            }
        }
        Ok(switch)
    }

    pub(super) async fn set(&mut self, args: &Value) -> Result<(), CmdError> {
        self.ctx.acting()?;
        let change = Change::asked(args)?;
        let chosen = saving::saved(&self.files, change).await?;
        self.publish(chosen);
        let told = match change {
            Change::ReduceMotion(_) => self.motion_follows(chosen).await,
            Change::ReduceTransparency(_) => {
                let hub = &self.ctx.hub;
                hub.tell("windows", TOLD_TO_WINDOWS, json!({}));
                hub.tell("apps", TOLD_TO_APPS, json!({}));
                Ok(())
            }
            Change::ZoomKeys(_) => socket::config_file_runs_again(ZOOM_KEYS_FILE).await,
            Change::SameSound(_) => {
                self.ctx.hub.tell("audio", "audio.same_sound", json!({}));
                Ok(())
            }
            Change::Flash(_) => Ok(()),
            Change::Colour(_) => {
                let shown = self.flashes.shown(Instant::now());
                self.flashed(shown);
                Ok(())
            }
        };
        told.map_err(|error| CmdError::new("failed", error.to_string()))
    }

    pub(super) fn flash(&mut self) {
        let arrived = self.flashes.arrived(Instant::now());
        self.flashed(arrived);
    }

    pub(super) fn ring(&mut self, args: &Value) -> Result<(), CmdError> {
        let event = args::filled_text(args, "event")?;
        if args["stop"] == true {
            self.flashes.ring_stopped(event);
        } else {
            let rang = self.flashes.ring(event, Instant::now());
            self.flashed(rang);
        }
        Ok(())
    }

    pub(super) fn next_ring(&self) -> Option<Instant> {
        self.flashes.next_ring(Instant::now())
    }

    fn flashed(&self, colour: Option<FlashColour>) {
        if let Some(colour) = colour {
            let flash = json!({ "colour": colour.name() });
            self.ctx.event(FLASH_EVENTS, FLASH_EVENTS, flash);
        }
    }

    async fn motion_follows(&self, chosen: AccessibilitySetting) -> io::Result<()> {
        self.ctx
            .hub
            .tell("portal", "portal.reduce_motion", json!({}));
        let hyprland = socket::config_file_runs_again(MOTION_FILE).await;
        self.apps.follow(chosen);
        hyprland
    }

    fn publish(&mut self, chosen: AccessibilitySetting) {
        self.flashes.follow(chosen);
        self.ctx.state(
            TOPIC,
            json!({
                ACCESSIBILITY_REDUCE_MOTION: chosen.reduce_motion,
                ACCESSIBILITY_REDUCE_TRANSPARENCY: chosen.reduce_transparency,
                ACCESSIBILITY_ZOOM_KEYS: chosen.zoom_keys,
                ACCESSIBILITY_SAME_SOUND: chosen.same_sound,
                ACCESSIBILITY_FLASH: chosen.flash,
                ACCESSIBILITY_FLASH_COLOUR: chosen.flash_colour.name(),
            }),
        );
    }

    async fn finish_what_was_cut_short(&self, chosen: AccessibilitySetting) {
        if (chosen.reduce_motion || self.apps.are_told().await)
            && let Err(error) = socket::config_file_runs_again(MOTION_FILE).await
        {
            log::warn!("accessibility: telling Hyprland: {error}");
        }
        self.apps.follow(chosen);
    }
}
