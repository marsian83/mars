mod glass;
mod glass_presets;
mod layout;
mod named_app;
mod panel_look;
mod terminal_glass;

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::{Value, json};

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::hypr::plugins;
use crate::modules::hypr::socket;
use crate::modules::theme::choice::Choice;
use crate::modules::theme::settings_file::{
    Entry, FLOATING_SNAP, FOCUS_FOLLOWS_POINTER, GLASS, GLASS_BEND, GLASS_BLUR, GLASS_DARKEN,
    GLASS_FOCUSED, GLASS_OTHERS, GLASS_RIM, LAYOUT, PANEL_BEND, PANEL_DARKEN, PANEL_GLASS,
    PANEL_GROUND, PANEL_RIM, PRESS, SCROLLING_FOCUS, SOLID_APPS, SPACING, THROW, THROW_CARRY,
    TILING_NEW_WINDOW, Update, WINDOWS, WindowsSetting,
};
use crate::modules::theme::trial::{Mode, SettingsFiles};
use crate::util::desktop;
use crate::util::xdg;
use glass::Look;
use glass_presets::GlassPresets;
use named_app::NamedApp;
use panel_look::{PanelLook, WindowsGlass};

pub const TOPIC: &str = "windows";
const SWITCHES: [&str; 4] = [PRESS, THROW, FOCUS_FOLLOWS_POINTER, FLOATING_SNAP];
const SPACINGS: Choice = Choice {
    key: SPACING,
    names: &["none", "compact", "roomy"],
    default: "compact",
};
const CARRIES: Choice = Choice {
    key: THROW_CARRY,
    names: &["short", "medium", "far"],
    default: "medium",
};
const SHAKE: &str = "shake";
const SHAKE_OFF_FILE: &str = "mars/shake-off";
const CARRY_OPTION: &str = "getoption plugin:mars_fling2snap:carry";
pub const MODULE: &str = "windows";
pub const HYPRLAND_RELOADED: &str = "windows.hyprland_reloaded";
const INNER_GAP_OPTION: &str = "getoption general:gaps_in";
const OUTER_GAP_OPTION: &str = "getoption general:gaps_out";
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
            let (chosen, shipped_solid_apps, glass_presets) =
                tokio::task::spawn_blocking(move || {
                    (
                        saved.in_effect_or_default().windows,
                        glass::shipped_solid_apps(),
                        GlassPresets::shipped(),
                    )
                })
                .await?;
            let mut plugin_changes = ctx.hub.follow(&[plugins::TOPIC]);
            let mut windows = Choices {
                files,
                chosen,
                shipped_solid_apps,
                glass_presets,
                plugins: None,
            };
            if ctx.acting().is_ok() {
                windows.terminal_follows().await;
            }
            windows.plugins_changed(&ctx).await;
            loop {
                tokio::select! {
                    cmd = ctx.cmd() => windows.answer(&ctx, cmd).await,
                    _ = plugin_changes.changed_topics() => windows.plugins_changed(&ctx).await,
                }
            }
        })
    }
}

struct Choices {
    files: SettingsFiles,
    chosen: WindowsSetting,
    shipped_solid_apps: String,
    glass_presets: GlassPresets,
    plugins: Option<Value>,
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
            verb => cmd
                .reply
                .err(CmdError::unknown(format!("no command {verb}"))),
        }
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
        let (carry_seconds, inner, outer, shake_off, solid_apps) = tokio::join!(
            seconds(CARRY_OPTION),
            gap(INNER_GAP_OPTION),
            gap(OUTER_GAP_OPTION),
            tokio::fs::try_exists(shake_off_file()),
            self.solid_apps()
        );
        let bend_installed = self.bend_installed();
        let presets = &self.glass_presets;
        ctx.state(
            TOPIC,
            json!({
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
                    "on": !shake_off.unwrap_or(false),
                    "installed": self.has(plugins::SHAKE),
                },
                "focus_follows_pointer": self.chosen.focus_follows_pointer,
                "layout": layout::published(&self.chosen, self.has(plugins::FLOAT)),
                "spacing": {
                    "choice": SPACINGS.in_effect(self.chosen.spacing.as_deref()),
                    "inner": inner,
                    "outer": outer,
                },
                "glass": Look::in_effect(&self.chosen, presets)
                    .published(&self.chosen, presets, bend_installed),
                "panel_glass": PanelLook::in_effect(&self.chosen, presets, bend_installed)
                    .published(&self.chosen, presets, bend_installed),
                "lens_draws": self.lens_draws(),
                "solid_apps": solid_apps,
            }),
        );
    }

    async fn solid_apps(&self) -> Vec<NamedApp> {
        let classes = glass::solid_apps_in_effect(&self.chosen, &self.shipped_solid_apps);
        tokio::task::spawn_blocking(move || {
            named_app::named_apps(&classes, &desktop::installed_apps())
        })
        .await
        .unwrap_or_else(|error| {
            log::warn!("naming the always-solid apps: {error}");
            Vec::new()
        })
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
        let shake = shake_asked(args)?;
        let mut entries = entries(args)?;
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
                 {SCROLLING_FOCUS}, {GLASS}, {GLASS_FOCUSED}, {GLASS_OTHERS}, {GLASS_BLUR}, \
                 {GLASS_DARKEN}, {GLASS_BEND}, {GLASS_RIM}, {SOLID_APPS}, \
                 {PANEL_GLASS}, {PANEL_GROUND}, {PANEL_DARKEN}, {PANEL_BEND} or \
                 {PANEL_RIM}",
                SWITCHES.join(", ")
            )));
        }
        if let Some(on) = shake {
            shake_set(on, self.has(plugins::SHAKE)).await?;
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
        self.chosen = settings.windows;
        self.terminal_follows().await;
        choices_run_again().await
    }

    async fn terminal_follows(&self) {
        if let Err(error) = terminal_glass::ghostty_follows(
            &self.chosen,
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
                self.chosen = settings.windows;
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

fn entries(args: &Value) -> Result<Vec<(&'static str, Entry)>, CmdError> {
    let mut entries = Vec::new();
    for key in SWITCHES {
        match args.get(key) {
            None => {}
            Some(Value::Bool(on)) => entries.push((key, Entry::Flag(*on))),
            Some(_) => return Err(CmdError::bad_request(format!("{key}: true or false"))),
        }
    }
    let choices = [SPACINGS, CARRIES].into_iter().chain(layout::CHOICES);
    for choice in choices {
        if let Some(asked) = args.get(choice.key) {
            entries.push((choice.key, choice.entry(asked)?));
        }
    }
    Ok(entries)
}

fn shake_asked(args: &Value) -> Result<Option<bool>, CmdError> {
    match args.get(SHAKE) {
        None => Ok(None),
        Some(Value::Bool(on)) => Ok(Some(*on)),
        Some(_) => Err(CmdError::bad_request(format!("{SHAKE}: true or false"))),
    }
}

async fn shake_set(on: bool, plugin_loaded: bool) -> Result<(), CmdError> {
    let off_file = shake_off_file();
    let kept = if on {
        removed_if_there(&off_file).await
    } else {
        made_if_missing(&off_file).await
    };
    kept.map_err(|error| CmdError::new("failed", format!("{}: {error}", off_file.display())))?;
    if !plugin_loaded {
        return Ok(());
    }
    let code = format!("hl.config({{ plugin = {{ mars_shake = {{ enabled = {on} }} }} }})");
    let answer = socket::eval_within(&code, EVAL_TIMEOUT)
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
    if answer == "ok" {
        Ok(())
    } else {
        Err(CmdError::new("failed", answer))
    }
}

async fn removed_if_there(file: &Path) -> io::Result<()> {
    match tokio::fs::remove_file(file).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

async fn made_if_missing(file: &Path) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        tokio::fs::create_dir_all(folder).await?;
    }
    tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(file)
        .await
        .map(drop)
}

fn shake_off_file() -> PathBuf {
    xdg::user_state().join(SHAKE_OFF_FILE)
}

async fn gap(option: &str) -> Option<i64> {
    let answer = socket::query(option).await.ok()?;
    answer["css"]
        .as_str()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

async fn seconds(option: &str) -> Option<f64> {
    socket::query(option).await.ok()?["float"].as_f64()
}

#[cfg(test)]
mod tests;
