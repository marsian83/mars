mod glass;
mod glass_presets;
mod layout;
mod named_app;
mod options;
mod panel_look;
mod plain_choices;
mod reduced_transparency;
mod shake;
mod terminal_glass;

use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::{Value, json};

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::hypr::plugins;
use crate::modules::hypr::socket;
use crate::modules::theme;
use crate::modules::theme::settings_file::{
    GLASS, GLASS_BEND, GLASS_BLUR, GLASS_DARKEN, GLASS_FOCUSED, GLASS_OTHERS, GLASS_RIM, LAYOUT,
    PANEL_BEND, PANEL_DARKEN, PANEL_GLASS, PANEL_GROUND, PANEL_RIM, SCROLLING_FOCUS, SOLID_APPS,
    SPACING, SWITCHER, Settings, THROW_CARRY, TILING_NEW_WINDOW, Update, WINDOWS, WindowsSetting,
};
use crate::modules::theme::trial::{Mode, SettingsFiles};
use crate::util::desktop;
use glass::Look;
use glass_presets::GlassPresets;
use named_app::SolidApps;
use panel_look::{PanelLook, WindowsGlass};
pub use plain_choices::SWITCHERS;
use plain_choices::{CARRIES, SPACINGS, SWITCHES};
use shake::SHAKE;

pub const TOPIC: &str = "windows";
pub const SWITCHER_CHOICE: &str = "switcher";
pub const MODULE: &str = "windows";
pub const HYPRLAND_RELOADED: &str = "windows.hyprland_reloaded";
const CLIENTS_QUERY: &str = "clients";
const CHOICES_FILE: &str = "window-choices.lua";
const EVAL_TIMEOUT: Duration = Duration::from_secs(1);

pub struct Windows;

impl Module for Windows {
    fn id(&self) -> &'static str {
        "windows"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::State)]
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let files = SettingsFiles::of(&ctx.opts.dir);
            let saved = files.clone();
            let (settings, shipped_solid_apps, glass_presets) =
                tokio::task::spawn_blocking(move || {
                    (
                        saved.in_effect_or_default(),
                        glass::shipped_solid_apps(),
                        GlassPresets::shipped(),
                    )
                })
                .await?;
            let mut changes = ctx
                .hub
                .follow(&[plugins::TOPIC, desktop::INSTALLED_APPS_TOPIC]);
            let mut windows = Choices {
                files,
                in_effect: settings.windows_in_effect(),
                transparency_is_reduced: settings.accessibility.reduce_transparency,
                chosen: settings.windows,
                shipped_solid_apps,
                glass_presets,
                plugins: None,
                hyprland_missed_it: false,
            };
            if ctx.acting().is_ok() {
                windows.caught_up_at_start().await;
            }
            windows.plugins_changed(&ctx).await;
            loop {
                tokio::select! {
                    cmd = ctx.cmd() => windows.answer(&ctx, cmd).await,
                    changed = changes.changed_topics() => {
                        if changed.contains(plugins::TOPIC) {
                            windows.plugins_changed(&ctx).await;
                        } else {
                            windows.publish(&ctx).await;
                        }
                    }
                }
            }
        })
    }
}

struct Choices {
    files: SettingsFiles,
    chosen: WindowsSetting,
    in_effect: WindowsSetting,
    transparency_is_reduced: bool,
    shipped_solid_apps: String,
    glass_presets: GlassPresets,
    plugins: Option<Value>,
    hyprland_missed_it: bool,
}

impl Choices {
    async fn answer(&mut self, ctx: &Ctx, cmd: Cmd) {
        match cmd.verb.as_str() {
            "windows.set" => self.set(ctx, cmd).await,
            "windows.open_apps" => cmd.reply.send(self.open_apps().await),
            HYPRLAND_RELOADED if cmd.from.role.is_none() => {
                self.publish(ctx).await;
                cmd.reply.send(Ok(json!({})));
            }
            theme::reduced_transparency::TOLD_TO_WINDOWS if cmd.from.role.is_none() => {
                let done = self.transparency_followed(ctx).await;
                self.publish(ctx).await;
                reduced_transparency::log_if_missed(&done);
                cmd.reply.send(done.map(|()| json!({})));
            }
            verb => cmd
                .reply
                .err(CmdError::unknown(format!("no command {verb}"))),
        }
    }

    fn take(&mut self, settings: Settings) {
        self.in_effect = settings.windows_in_effect();
        self.transparency_is_reduced = settings.accessibility.reduce_transparency;
        self.chosen = settings.windows;
    }

    async fn read_again(&mut self) -> Result<(), CmdError> {
        let files = self.files.clone();
        let settings = tokio::task::spawn_blocking(move || files.read_in_effect())
            .await
            .map_err(|error| CmdError::new("internal", error.to_string()))?
            .map_err(|error| CmdError::new("failed", error.to_string()))?;
        self.take(settings);
        Ok(())
    }

    async fn caught_up_at_start(&self) {
        self.terminal_follows().await;
        if self.transparency_is_reduced {
            reduced_transparency::log_if_missed(&choices_run_again().await);
        }
    }

    async fn transparency_followed(&mut self, ctx: &Ctx) -> Result<(), CmdError> {
        let shown_before = self.in_effect.clone();
        self.read_again().await?;
        let up_to_date = self.in_effect == shown_before && !self.hyprland_missed_it;
        if up_to_date || ctx.acting().is_err() {
            return Ok(());
        }
        self.terminal_follows().await;
        let told = choices_run_again().await;
        self.hyprland_missed_it = told.is_err();
        told
    }

    async fn plugins_changed(&mut self, ctx: &Ctx) {
        let Some(known) = ctx.hub.published(plugins::TOPIC) else {
            return;
        };
        let glass_before = self.plugins.is_some().then(|| self.bend_installed());
        self.plugins = Some(known);
        self.publish(ctx).await;
        if ctx.acting().is_ok() && glass_before != Some(self.bend_installed()) {
            self.edge_caught_up().await;
        }
    }

    fn has(&self, plugin: &str) -> bool {
        self.plugins
            .as_ref()
            .is_some_and(|known| plugins::loaded(known, plugin))
    }

    fn bend_installed(&self) -> bool {
        self.has(plugins::GLASS)
    }

    fn lens_draws(&self) -> bool {
        self.plugins
            .as_ref()
            .is_some_and(|known| plugins::says(known, plugins::GLASS, plugins::GLASS_DRAWING))
    }

    async fn publish(&self, ctx: &Ctx) {
        if self.plugins.is_none() {
            return;
        }
        let (carry_seconds, inner, outer, shake_is_off, solid) = tokio::join!(
            options::carry_seconds(),
            options::inner_gap(),
            options::outer_gap(),
            shake::is_off(),
            SolidApps::named(
                glass::solid_apps_in_effect(&self.chosen, &self.shipped_solid_apps),
                self.shipped_solid_apps.clone()
            )
        );
        let bend_installed = self.bend_installed();
        let presets = &self.glass_presets;
        let mut state = json!({
            "press": {
                "on": self.chosen.press,
                "installed": self.has(plugins::PRESS),
            },
            "throw": {
                "on": self.chosen.throw,
                "installed": self.has(plugins::THROW),
                "carry": CARRIES.in_effect(self.chosen.throw_carry.as_deref()),
                "carry_seconds": carry_seconds,
            },
            "shake": {
                "on": !shake_is_off,
                "installed": self.has(plugins::SHAKE),
            },
            "focus_follows_pointer": self.chosen.focus_follows_pointer,
            SWITCHER_CHOICE: SWITCHERS.in_effect(self.chosen.switcher.as_deref()),
            "layout": layout::published(&self.chosen, self.has(plugins::FLOAT)),
            "spacing": {
                "choice": SPACINGS.in_effect(self.chosen.spacing.as_deref()),
                "inner": inner,
                "outer": outer,
            },
            "glass": Look::in_effect(&self.in_effect, presets)
                .published(&self.in_effect, presets, bend_installed),
            "panel_glass": PanelLook::in_effect(&self.in_effect, presets, bend_installed)
                .published(&self.in_effect, presets, bend_installed),
            "transparency_reduced": self.transparency_is_reduced,
            "lens_draws": self.lens_draws(),
            "solid_apps": solid.chosen,
            "solid_shipped": solid.shipped,
        });
        if self.transparency_is_reduced {
            state["own_glass"] =
                Look::in_effect(&self.chosen, presets).shown(presets, bend_installed);
        }
        ctx.state(TOPIC, state);
    }

    async fn open_apps(&self) -> Result<Value, CmdError> {
        let solid = glass::solid_apps_in_effect(&self.chosen, &self.shipped_solid_apps);
        if solid.len() >= glass::MAX_SOLID_APPS {
            return Ok(json!({ "apps": [], "full": true }));
        }
        let clients = socket::query(CLIENTS_QUERY).await.map_err(|error| {
            CmdError::new(
                "failed",
                format!("asking Hyprland for its windows: {error}"),
            )
        })?;
        let open = tokio::task::spawn_blocking(move || {
            named_app::open_apps(&clients, &solid, &desktop::installed_apps())
        })
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?;
        Ok(json!({ "apps": open, "full": false }))
    }

    async fn set(&mut self, ctx: &Ctx, cmd: Cmd) {
        let done = self.applied(ctx, &cmd.args).await;
        self.publish(ctx).await;
        cmd.reply.send(done.map(|()| json!({})));
    }

    async fn applied(&mut self, ctx: &Ctx, args: &Value) -> Result<(), CmdError> {
        ctx.acting()?;
        let shake = shake::asked(args)?;
        let mut entries = plain_choices::entries(args)?;
        let glass_entries = glass::entries(args, &self.chosen, &self.glass_presets)?;
        let windows_glass = WindowsGlass {
            look: Look::after(&self.chosen, &self.glass_presets, &glass_entries),
            presets: self.glass_presets,
            bend_installed: self.bend_installed(),
        };
        entries.extend(glass_entries);
        entries.extend(panel_look::entries(args, &self.chosen, &windows_glass)?);
        if entries.is_empty() && shake.is_none() {
            return Err(CmdError::bad_request(format!(
                "{}, {SHAKE}, {SPACING}, {THROW_CARRY}, {LAYOUT}, {TILING_NEW_WINDOW}, \
                 {SCROLLING_FOCUS}, {SWITCHER}, {GLASS}, {GLASS_FOCUSED}, {GLASS_OTHERS}, {GLASS_BLUR}, \
                 {GLASS_DARKEN}, {GLASS_BEND}, {GLASS_RIM}, {SOLID_APPS}, \
                 {PANEL_GLASS}, {PANEL_GROUND}, {PANEL_DARKEN}, {PANEL_BEND} or \
                 {PANEL_RIM}",
                SWITCHES.join(", ")
            )));
        }
        if let Some(on) = shake {
            shake::set(on, self.has(plugins::SHAKE)).await?;
        }
        let lets_through = reduced_transparency::lets_through(&entries);
        if self.transparency_is_reduced && !lets_through {
            entries.retain(|(key, _)| !reduced_transparency::is_glass(key));
        }
        if entries.is_empty() {
            return Ok(());
        }
        let files = self.files.clone();
        let settings =
            tokio::task::spawn_blocking(move || files.written(Mode::Save, WINDOWS, &entries))
                .await
                .map_err(|error| CmdError::new("internal", error.to_string()))?
                .map_err(|error| CmdError::new("failed", error.to_string()))?;
        self.take(settings);
        if self.transparency_is_reduced && lets_through {
            theme::reduced_transparency::given_up(ctx).await?;
            self.read_again().await?;
        }
        self.terminal_follows().await;
        choices_run_again().await
    }

    async fn terminal_follows(&self) {
        if let Err(error) = terminal_glass::ghostty_follows(
            &self.in_effect,
            &self.shipped_solid_apps,
            &self.glass_presets,
        )
        .await
        {
            log::warn!("windows: writing the terminal's glass: {error}");
        }
    }

    async fn edge_caught_up(&mut self) {
        let bend_installed = self.bend_installed();
        let presets = self.glass_presets;
        let Some(edge) = panel_look::edge_out_of_step(&self.chosen, &presets, bend_installed)
        else {
            return;
        };
        let files = self.files.clone();
        let written = tokio::task::spawn_blocking(move || {
            files.written_in_effect_if(WINDOWS, &[panel_look::edge_entry(edge)], |now| {
                panel_look::edge_out_of_step(&now.windows, &presets, bend_installed) == Some(edge)
            })
        })
        .await;
        match written {
            Ok(Ok(Update::Written(settings))) => {
                self.take(settings);
                if let Err(error) = choices_run_again().await {
                    log::debug!(
                        "windows: Hyprland takes the panels' edge at its next load: {}",
                        error.msg
                    );
                }
            }
            Ok(Ok(Update::Unchanged(_))) => {}
            Ok(Err(error)) => log::warn!("windows: writing the panels' edge: {error}"),
            Err(error) => log::warn!("windows: writing the panels' edge: {error}"),
        }
    }
}

async fn choices_run_again() -> Result<(), CmdError> {
    socket::config_file_runs_again(CHOICES_FILE)
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))
}

#[cfg(test)]
mod tests;
