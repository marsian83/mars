use mars_core_proto::Kind;
use serde_json::{Value, json};
use std::io;
use tokio::task::JoinError;

use super::apps::Apps;
use super::change::Change;
use super::saving;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::hypr::socket;
use crate::modules::theme::reduced_transparency::{TOLD_TO_APPS, TOLD_TO_WINDOWS};
use crate::modules::theme::settings_file::{
    ACCESSIBILITY_REDUCE_MOTION, ACCESSIBILITY_REDUCE_TRANSPARENCY, ACCESSIBILITY_SAME_SOUND,
    ACCESSIBILITY_ZOOM_KEYS, AccessibilitySetting,
};
use crate::modules::theme::trial::SettingsFiles;

const TOPIC: &str = "accessibility";
const MOTION_FILE: &str = "motion.lua";
const ZOOM_KEYS_FILE: &str = "bindings/zoom.lua";

pub(super) struct Switch<'run> {
    ctx: &'run Ctx,
    files: SettingsFiles,
    apps: &'run Apps,
}

impl<'run> Switch<'run> {
    pub(super) fn topic() -> (String, Kind) {
        (TOPIC.into(), Kind::State)
    }

    pub(super) async fn started(
        ctx: &'run Ctx,
        apps: &'run Apps,
    ) -> Result<Switch<'run>, JoinError> {
        let switch = Switch {
            ctx,
            files: SettingsFiles::of(&ctx.opts.dir),
            apps,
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

    pub(super) async fn set(&self, args: &Value) -> Result<(), CmdError> {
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
        };
        told.map_err(|error| CmdError::new("failed", error.to_string()))
    }

    async fn motion_follows(&self, chosen: AccessibilitySetting) -> io::Result<()> {
        self.ctx
            .hub
            .tell("portal", "portal.reduce_motion", json!({}));
        let hyprland = socket::config_file_runs_again(MOTION_FILE).await;
        self.apps.follow(chosen);
        hyprland
    }

    fn publish(&self, chosen: AccessibilitySetting) {
        self.ctx.state(
            TOPIC,
            json!({
                ACCESSIBILITY_REDUCE_MOTION: chosen.reduce_motion,
                ACCESSIBILITY_REDUCE_TRANSPARENCY: chosen.reduce_transparency,
                ACCESSIBILITY_ZOOM_KEYS: chosen.zoom_keys,
                ACCESSIBILITY_SAME_SOUND: chosen.same_sound,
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
