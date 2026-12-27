use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::task::JoinError;

use super::apps::Apps;
use super::saving;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::theme::settings_file::{ACCESSIBILITY_REDUCE_MOTION, AccessibilitySetting};
use crate::modules::theme::trial::SettingsFiles;

const TOPIC: &str = "accessibility";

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
                    switch.apps.follow(chosen);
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
        self.apps.follow(chosen);
        Ok(())
    }

    fn publish(&self, chosen: AccessibilitySetting) {
        self.ctx.state(
            TOPIC,
            json!({ ACCESSIBILITY_REDUCE_MOTION: chosen.reduce_motion }),
        );
    }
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
