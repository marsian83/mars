use mars_core_proto::Kind;
use serde_json::{Value, json};
use std::io;
use tokio::task::JoinError;

use super::apps::Apps;
use super::saving;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::hypr::socket;
use crate::modules::theme::settings_file::{ACCESSIBILITY_REDUCE_MOTION, AccessibilitySetting};
use crate::modules::theme::trial::SettingsFiles;

const TOPIC: &str = "accessibility";
const MOTION_FILE: &str = "motion.lua";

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
        let chosen = saving::saved(&self.files, asked(args)?).await?;
        self.publish(chosen);
        self.ctx
            .hub
            .tell("portal", "portal.reduce_motion", json!({}));
        let hyprland = hyprland_reads_it().await;
        self.apps.follow(chosen);
        hyprland.map_err(|error| CmdError::new("failed", error.to_string()))
    }

    fn publish(&self, chosen: AccessibilitySetting) {
        self.ctx.state(
            TOPIC,
            json!({ ACCESSIBILITY_REDUCE_MOTION: chosen.reduce_motion }),
        );
    }

    async fn finish_what_was_cut_short(&self, chosen: AccessibilitySetting) {
        if (chosen.reduce_motion || self.apps.are_told().await)
            && let Err(error) = hyprland_reads_it().await
        {
            log::warn!("accessibility: telling Hyprland: {error}");
        }
        self.apps.follow(chosen);
    }
}

async fn hyprland_reads_it() -> io::Result<()> {
    socket::config_file_runs_again(MOTION_FILE).await
}

fn asked(args: &Value) -> Result<AccessibilitySetting, CmdError> {
    match args.get(ACCESSIBILITY_REDUCE_MOTION) {
        Some(Value::Bool(reduce_motion)) => Ok(AccessibilitySetting {
            reduce_motion: *reduce_motion,
        }),
        _ => Err(CmdError::bad_request(format!(
            "{ACCESSIBILITY_REDUCE_MOTION}: true or false"
        ))),
    }
}
