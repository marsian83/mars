use std::path::PathBuf;

use serde_json::json;

use super::choosing::Setting;
use super::settings_file::{self, Settings};
use crate::mailbox::{Cmd, CmdError, Reply};
use crate::modules::wallpaper::following;

fn wallpaper_files(settings: Settings) -> Vec<PathBuf> {
    [settings.wallpaper.file, settings.wallpaper.original]
        .into_iter()
        .flatten()
        .collect()
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, settings_file::SettingsError> + Send + 'static,
) -> Result<T, CmdError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?
        .map_err(|error| CmdError::new("failed", error.to_string()))
}

impl Setting<'_> {
    async fn saved(&mut self) -> Result<(), CmdError> {
        self.ctx.acting()?;
        let files = self.files.clone();
        let replaced = blocking(move || {
            if !files.trying() {
                return Ok(None);
            }
            let before = settings_file::read_settings(&files.saved)?;
            files.saved_from_trial()?;
            Ok(Some(before))
        })
        .await?;
        let Some(before) = replaced else {
            return Ok(());
        };
        for old in wallpaper_files(before) {
            following::removed_if_unused(self.files, &old).await;
        }
        let files = self.files.clone();
        blocking(move || files.trial_ended()).await?;
        if self.rescheduled().await {
            self.applier.request(None);
        }
        self.shown_now().await;
        self.ctx
            .hub
            .tell("wallpaper", "wallpaper.reread", json!({}));
        Ok(())
    }

    pub(super) async fn reverted(&mut self) -> Result<(), CmdError> {
        self.ctx.acting()?;
        if let Ok(Err(error)) = self.ctx.hub.ask("pointer.cancel", json!({})).await
            && error.code != "unknown"
        {
            log::warn!("cancelling a pending pointer choice: {}", error.msg);
        }
        let files = self.files.clone();
        let Some(tried) = blocking(move || files.trial_ended()).await? else {
            return Ok(());
        };
        self.rescheduled().await;
        self.shown_now().await;
        let (reply, applied) = Reply::local();
        self.applier.request(Some(reply));
        let files = self.files.clone();
        let hub = self.ctx.hub.clone();
        self.tasks.spawn(async move {
            if let Ok(Err(error)) = applied.await {
                log::warn!("putting the saved theme back: {}", error.msg);
            }
            for file in wallpaper_files(tried) {
                following::removed_if_unused(&files, &file).await;
            }
            hub.tell("wallpaper", "wallpaper.reread", json!({}));
        });
        Ok(())
    }

    pub(super) async fn drop_left_over_trial(&mut self) {
        let preparing = self
            .ctx
            .hub
            .get("pointer")
            .is_some_and(|state| state["importing"] == true || !state["busy"].is_null());
        if !preparing && !self.files.trying() {
            return;
        }
        log::info!(
            "a Settings window came or went while a choice is tried: the saved one comes back"
        );
        if let Err(error) = self.reverted().await {
            log::warn!("putting the saved choice back: {}", error.msg);
        }
    }

    pub(super) async fn save(mut self, cmd: Cmd) {
        let answer = self.saved().await;
        cmd.reply.send(answer.map(|()| json!({})));
    }

    pub(super) async fn revert(mut self, cmd: Cmd) {
        let answer = self.reverted().await;
        cmd.reply.send(answer.map(|()| json!({})));
    }
}
