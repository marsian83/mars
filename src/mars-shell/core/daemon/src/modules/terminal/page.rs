use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tokio::task::JoinError;

use super::choices::Chosen;
use super::names::Names;
use super::offered::Offered;
use super::own_values::OwnValues;
use super::shell::Shell;
use super::values::Values;
use super::{PROMPTS_TOPIC, TOPIC, at_start, own_prompt};
use crate::module::Ctx;
use crate::modules::theme::ghostty_file::ghostty_reads_its_files;
use crate::modules::theme::schemes;
use crate::modules::theme::settings_file::TerminalSetting;
use crate::modules::theme::trial::SettingsFiles;

const LISTS_FOLDER: &str = "prompts";

pub(super) struct Page {
    pub(super) files: SettingsFiles,
    lists: Option<PathBuf>,
    pub(super) own_values: OwnValues,
    state_is_followed: bool,
    prompts_are_followed: bool,
}

impl Page {
    pub(super) fn new(core_dir: &Path) -> Page {
        Page {
            files: SettingsFiles::of(core_dir),
            lists: schemes::source_dir().map(|theme| theme.join(LISTS_FOLDER)),
            own_values: OwnValues::new(),
            state_is_followed: false,
            prompts_are_followed: false,
        }
    }

    pub(super) fn lists(&self) -> Option<&Path> {
        self.lists.as_deref()
    }

    pub(super) async fn state_followed(
        &mut self,
        ctx: &Ctx,
        followed: bool,
    ) -> Result<(), JoinError> {
        self.state_is_followed = followed;
        self.own_values.follow(followed);
        self.publish_state(ctx).await
    }

    pub(super) async fn ghostty_loads_more(&mut self) -> Result<(), JoinError> {
        tokio::task::spawn_blocking(ghostty_reads_its_files).await?;
        self.own_values.ask_again();
        Ok(())
    }

    pub(super) async fn prompts_followed(
        &mut self,
        ctx: &Ctx,
        followed: bool,
    ) -> Result<(), JoinError> {
        self.prompts_are_followed = followed;
        self.publish_prompts(ctx).await
    }

    pub(super) async fn lists_changed(&mut self, ctx: &Ctx) -> Result<(), JoinError> {
        self.publish_prompts(ctx).await?;
        self.publish_state(ctx).await
    }

    pub(super) async fn publish_state(&self, ctx: &Ctx) -> Result<(), JoinError> {
        if !self.state_is_followed {
            return Ok(());
        }
        let files = self.files.clone();
        let lists = self.lists.clone();
        let (setting, shell, offered) = tokio::task::spawn_blocking(move || {
            let shell = Shell::of_login();
            let offered = Offered::read(lists.as_deref(), &shell);
            (files.in_effect_or_default().terminal, shell, offered)
        })
        .await?;
        let own = self.own_values.last();
        ctx.state(TOPIC, state(&setting, &shell, &offered, own));
        Ok(())
    }

    async fn publish_prompts(&self, ctx: &Ctx) -> Result<(), JoinError> {
        if !self.prompts_are_followed {
            return Ok(());
        }
        let lists = self.lists.clone();
        let prompts = tokio::task::spawn_blocking(move || {
            let shell = Shell::of_login();
            let offered = Offered::read(lists.as_deref(), &shell);
            let own = own_prompt::found(&shell);
            offered.published(&shell, &Names::of_this_machine(), own.as_ref())
        })
        .await?;
        ctx.state(PROMPTS_TOPIC, prompts);
        Ok(())
    }

    pub(super) async fn caught_up_at_start(&self) -> Result<(), JoinError> {
        let files = self.files.clone();
        let lists = self.lists.clone();
        tokio::task::spawn_blocking(move || at_start::files_follow(&files, lists.as_deref())).await
    }
}

fn state(setting: &TerminalSetting, shell: &Shell, offered: &Offered, own: Values) -> Value {
    let values = own.with(&Chosen::of(setting));
    json!({
        "shell": shell.name(),
        "prompt": offered.in_effect(shell.picked(setting)),
        "text_size": values.text_size.name(),
        "cursor": values.cursor.name(),
        "cursor_blink": values.cursor_blink,
        "suggest": setting.suggest.unwrap_or(true),
        "colour": setting.colour.unwrap_or(true),
        "copy_on_select": values.copy_on_select,
        "right_click": values.right_click.name(),
        "notify": values.notify,
        "notify_after": values.notify_after,
        "ask_before_closing": values.ask_before_closing,
    })
}
