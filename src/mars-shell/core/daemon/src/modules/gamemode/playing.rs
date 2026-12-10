use serde_json::json;
use tokio::task;
use tokio::task::JoinError;

use super::choices;
use super::choices::Installed;
use super::focus::Focused;
use super::processes;
use super::steam_games::Rewritten;
use super::steam_games::SteamGames;
use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::theme::settings_file::GAME_MODE;
use crate::modules::theme::settings_file::GameModeSetting;
use crate::modules::theme::trial::Mode;
use crate::modules::theme::trial::SettingsFiles;
use crate::util::idle_inhibitor::IdleInhibitor;

pub(super) const TOPIC: &str = "gamemode";
pub(super) const ACTIVE_WINDOW: &str = "hypr.active";
const GAME_IS_PLAYED: &str = "A game is being played";

pub(super) struct Playing {
    files: SettingsFiles,
    choices: GameModeSetting,
    focused: Focused,
    a_game_is_focused: bool,
    installed: Installed,
    awake: Option<IdleInhibitor>,
    steam: SteamGames,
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
            a_game_is_focused: false,
            installed,
            awake: None,
            steam: SteamGames::counted().await?,
        };
        playing
            .look_at(Focused::of(ctx.hub.get(ACTIVE_WINDOW).as_ref()))
            .await?;
        playing.take_effect(ctx).await;
        Ok(playing)
    }

    pub(super) async fn follow_focus(&mut self, ctx: &Ctx) -> Result<(), JoinError> {
        let focused = Focused::of(ctx.hub.get(ACTIVE_WINDOW).as_ref());
        if focused.is_the_window_of(&self.focused) {
            self.focused = focused;
        } else {
            self.look_at(focused).await?;
        }
        self.take_effect(ctx).await;
        Ok(())
    }

    async fn look_at(&mut self, focused: Focused) -> Result<(), JoinError> {
        let window = focused.clone();
        let (a_game, installed) = task::spawn_blocking(move || {
            (
                window.started_by_steam(&processes::proc_folder()),
                Installed::on_this_machine(),
            )
        })
        .await?;
        self.focused = focused;
        self.a_game_is_focused = a_game;
        self.installed = installed;
        Ok(())
    }

    #[must_use]
    pub(super) fn installed(&self) -> Installed {
        self.installed
    }

    pub(super) async fn packages_changed(&mut self, ctx: &Ctx) -> Result<(), JoinError> {
        let installed = task::spawn_blocking(Installed::on_this_machine).await?;
        if installed != self.installed {
            self.installed = installed;
            self.take_effect(ctx).await;
        }
        Ok(())
    }

    pub(super) async fn set(&mut self, ctx: &Ctx, cmd: Cmd) {
        let written = self.written(ctx, &cmd).await;
        if written.is_ok() {
            self.take_effect(ctx).await;
        }
        cmd.reply.send(written.map(|()| json!({})));
    }

    async fn written(&mut self, ctx: &Ctx, cmd: &Cmd) -> Result<(), CmdError> {
        ctx.acting()?;
        let entries = choices::entries(&cmd.args)?;
        let files = self.files.clone();
        let settings = task::spawn_blocking(move || files.written(Mode::Save, GAME_MODE, &entries))
            .await
            .map_err(|error| CmdError::new("internal", error.to_string()))?
            .map_err(|error| CmdError::new("failed", error.to_string()))?;
        self.choices = settings.game_mode;
        Ok(())
    }

    async fn take_effect(&mut self, ctx: &Ctx) {
        self.keep_awake(ctx).await;
        let game = self
            .a_game_is_focused
            .then_some(self.focused.title.as_str());
        let mut state = choices::state(&self.choices, game, self.installed);
        state["steam"] = self.steam.state();
        ctx.state(TOPIC, state);
    }

    pub(super) async fn recount(&mut self, ctx: &Ctx, cmd: Cmd) -> Result<(), JoinError> {
        self.steam.recount().await?;
        self.take_effect(ctx).await;
        cmd.reply.ok(json!({}));
        Ok(())
    }

    pub(super) async fn rewrite_launch_options(&mut self, ctx: &Ctx, cmd: Cmd) {
        self.steam.start_rewriting(ctx, cmd);
        self.take_effect(ctx).await;
    }

    pub(super) async fn rewriting_ended(&mut self) -> Option<Result<Rewritten, JoinError>> {
        self.steam.rewriting_ended().await
    }

    pub(super) async fn launch_options_rewritten(
        &mut self,
        ctx: &Ctx,
        ended: Result<Rewritten, JoinError>,
    ) -> Result<(), JoinError> {
        self.steam.recount().await?;
        self.take_effect(ctx).await;
        match ended {
            Ok(rewritten) => rewritten.send(),
            Err(error) => log::warn!("gamemode: changing the launch options: {error}"),
        }
        Ok(())
    }

    async fn keep_awake(&mut self, ctx: &Ctx) {
        let wanted = self.a_game_is_focused && self.choices.keep_awake && ctx.acting().is_ok();
        if !wanted {
            self.awake = None;
            return;
        }
        if self.awake.is_some() {
            return;
        }
        match IdleInhibitor::take(GAME_IS_PLAYED).await {
            Ok(inhibitor) => self.awake = Some(inhibitor),
            Err(error) => log::warn!("gamemode: the screen may sleep during the game: {error}"),
        }
    }
}
