use serde_json::Value;
use serde_json::json;
use tokio::task;
use tokio::task::JoinError;

use super::choices;
use super::choices::Installed;
use super::focus::Focused;
use super::focus::GameWindow;
use super::open_game::OpenGame;
use super::processes;
use super::processes::Launch;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::theme::settings_file::Entry;
use crate::modules::theme::settings_file::GameModeSetting;
use crate::modules::theme::trial::Mode;
use crate::modules::theme::trial::SettingsFiles;
use crate::util::idle_inhibitor::IdleInhibitor;

pub(super) const ACTIVE_WINDOW: &str = "hypr.active";
const GAME_IS_PLAYED: &str = "A game is being played";

pub(super) struct Edit {
    pub table: String,
    pub entries: Vec<(String, Entry)>,
}

pub(super) struct Playing {
    files: SettingsFiles,
    choices: GameModeSetting,
    focused: Focused,
    game: Option<GameWindow>,
    installed: Installed,
    awake: Option<IdleInhibitor>,
}

impl Playing {
    pub(super) async fn start(ctx: &Ctx) -> Result<Playing, JoinError> {
        let files = SettingsFiles::of(&ctx.opts.dir);
        let read = files.clone();
        let (choices, installed) = task::spawn_blocking(move || {
            (
                read.in_effect_or_default().game_mode,
                Installed::on_this_machine(),
            )
        })
        .await?;
        let mut playing = Playing {
            files,
            choices,
            focused: Focused::default(),
            game: None,
            installed,
            awake: None,
        };
        playing.follow_focus(ctx).await?;
        Ok(playing)
    }

    pub(super) async fn follow_focus(&mut self, ctx: &Ctx) -> Result<(), JoinError> {
        let focused = Focused::of(ctx.hub.get(ACTIVE_WINDOW).as_ref());
        if !focused.is_the_window_of(&self.focused) {
            let window = focused.clone();
            (self.game, self.installed) = task::spawn_blocking(move || {
                (
                    window.game(&processes::proc_folder()),
                    Installed::on_this_machine(),
                )
            })
            .await?;
        }
        self.focused = focused;
        Ok(())
    }

    #[must_use]
    pub(super) fn focused_launch(&self) -> Option<&Launch> {
        self.game.as_ref()?.launch.as_ref()
    }

    #[must_use]
    pub(super) fn focused(&self) -> &Focused {
        &self.focused
    }

    #[must_use]
    pub(super) fn installed(&self) -> Installed {
        self.installed
    }

    #[must_use]
    pub(super) fn settings(&self) -> &GameModeSetting {
        &self.choices
    }

    pub(super) async fn packages_changed(&mut self) -> Result<(), JoinError> {
        self.installed = task::spawn_blocking(Installed::on_this_machine).await?;
        Ok(())
    }

    pub(super) async fn save(&mut self, edit: Edit) -> Result<(), CmdError> {
        let files = self.files.clone();
        let settings = task::spawn_blocking(move || {
            let entries: Vec<(&str, Entry)> = edit
                .entries
                .iter()
                .map(|(key, entry)| (key.as_str(), entry.clone()))
                .collect();
            files.written(Mode::Save, &edit.table, &entries)
        })
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
        self.choices = settings.game_mode;
        Ok(())
    }

    #[must_use]
    pub(super) fn state(&self, open: Option<&OpenGame>) -> Value {
        let game = self.game.as_ref().map(|_| self.focused.title.as_str());
        let mut state = choices::state(&self.choices, game, self.installed);
        state["playing"] = json!(open.map(OpenGame::state));
        state
    }

    pub(super) async fn keep_awake(&mut self, ctx: &Ctx) {
        let wanted = self.game.is_some() && self.choices.keep_awake && ctx.acting().is_ok();
        if !wanted {
            self.awake = None;
            return;
        }
        if self.awake.is_some() {
            return;
        }
        match IdleInhibitor::take(&ctx.hub, GAME_IS_PLAYED).await {
            Ok(inhibitor) => self.awake = Some(inhibitor),
            Err(error) => log::warn!("gamemode: the screen may sleep during the game: {error}"),
        }
    }
}
