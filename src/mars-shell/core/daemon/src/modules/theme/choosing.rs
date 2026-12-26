use std::fmt::Display;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tokio::task::JoinSet;

use super::applying::Applier;
use super::schemes::SchemeError;
use super::settings_file::{self, Entry, ThemeChoice};
use super::trial::{Mode, SettingsFiles};
use super::{Shown, colors, rendering, schemes};
use crate::args;
use crate::mailbox::{Cmd, CmdError, Reply};
use crate::module::Ctx;
use crate::modules::wallpaper::following;
use crate::util::now_ms;

pub(super) const THEME_TABLE: &str = "theme";

pub(super) fn failed(error: impl Display) -> CmdError {
    CmdError::new("failed", error.to_string())
}

pub(super) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, CmdError> + Send + 'static,
) -> Result<T, CmdError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?
}

fn choice_of(args: &Value) -> Result<ThemeChoice, CmdError> {
    let choice = ThemeChoice {
        scheme: args::optional_text(args, "scheme")?.map(String::from),
        accent: args::optional_text(args, "accent")?.map(String::from),
    };
    if choice.scheme.is_none() && choice.accent.is_none() {
        return Err(CmdError::bad_request("scheme or accent: a string".into()));
    }
    Ok(choice)
}

pub(super) fn entries_for(
    source: &Path,
    file: &Path,
    choice: &ThemeChoice,
) -> Result<Vec<(&'static str, Entry)>, CmdError> {
    let mut theme = settings_file::read_settings(file)
        .map_err(|error| CmdError::new("failed", error.to_string()))?
        .theme;
    let mut entries = Vec::new();
    if let Some(scheme) = &choice.scheme {
        theme.scheme.clone_from(&choice.scheme);
        entries.push(("scheme", Entry::Text(scheme.clone())));
    }
    if choice.accent.is_some() {
        let accent = schemes::shown_accent(choice);
        theme.accent = (!accent.is_empty()).then_some(accent);
        entries.push((
            "accent",
            theme.accent.clone().map_or(Entry::Absent, Entry::Text),
        ));
    }
    match schemes::palette_of(source, &theme) {
        Ok(_) => {}
        Err(SchemeError::UnknownRole(_)) if choice.accent.is_none() => {
            entries.push(("accent", Entry::Absent));
        }
        Err(SchemeError::UnknownRole(role)) => {
            return Err(CmdError::bad_request(format!(
                "accent: {role} isn't a colour of this scheme"
            )));
        }
        Err(SchemeError::NotFound(_)) => {
            let scheme = schemes::chosen_scheme(Some(source), &theme);
            return Err(CmdError::not_found(format!("No scheme {scheme}")));
        }
        Err(error) => return Err(CmdError::new("failed", error.to_string())),
    }
    Ok(entries)
}

async fn written(
    source: &Path,
    files: &SettingsFiles,
    mode: Mode,
    choice: ThemeChoice,
) -> Result<(), CmdError> {
    let source = source.to_path_buf();
    let files = files.clone();
    tokio::task::spawn_blocking(move || {
        let in_effect = files.in_effect();
        let entries = entries_for(&source, in_effect, &choice)?;
        let result = if mode == Mode::Save && in_effect == files.trial {
            let saved = entries_for(&source, &files.saved, &choice)?;
            files.written_separately(mode, THEME_TABLE, &saved, &entries)
        } else {
            files.written(mode, THEME_TABLE, &entries)
        };
        result
            .map(drop)
            .map_err(|error| CmdError::new("failed", error.to_string()))
    })
    .await
    .map_err(|error| CmdError::new("internal", error.to_string()))?
}

pub(super) fn choice_shown(state: &mut Value, source: Option<&Path>, theme: &ThemeChoice) {
    let palette = source.and_then(|source| {
        schemes::palette_of(source, theme)
            .inspect_err(|error| log::warn!("a scheme's palette: {error}"))
            .ok()
    });
    state["scheme"] = json!(schemes::chosen_scheme(source, theme));
    state["accent"] = json!(schemes::shown_accent(theme));
    state["palette"] = json!(palette);
}

pub(super) fn trial_shown(state: &mut Value, source: Option<&Path>, files: &SettingsFiles) {
    let trying = files.trying();
    state["trying"] = json!(trying);
    state["saved"] = match source {
        Some(source) if trying => saved_look(source, files),
        _ => Value::Null,
    };
}

fn saved_look(source: &Path, files: &SettingsFiles) -> Value {
    let saved = settings_file::settings_or_default(&files.saved).theme;
    match rendering::colors_css(source, &saved) {
        Ok(text) => {
            let mut look = colors::colours_shown(&text);
            choice_shown(&mut look, Some(source), &saved);
            look
        }
        Err(error) => {
            log::warn!("the saved colours: {error}");
            Value::Null
        }
    }
}

pub(super) async fn expected_state(source: &Path, files: &SettingsFiles) -> Option<Value> {
    let source = source.to_path_buf();
    let files = files.clone();
    let rendered = tokio::task::spawn_blocking(move || {
        let settings = files.in_effect_or_default();
        let text = rendering::colors_css(&source, &settings.theme)?;
        let mut state = colors::colors_state(&text, now_ms());
        choice_shown(&mut state, Some(&source), &settings.theme);
        trial_shown(&mut state, Some(&source), &files);
        Ok::<Value, SchemeError>(state)
    })
    .await;
    match rendered {
        Ok(Ok(state)) => Some(state),
        Ok(Err(error)) => {
            log::warn!("the new colours wait for mars-theme: {error}");
            None
        }
        Err(error) => {
            log::warn!("rendering the new colours: {error}");
            None
        }
    }
}

pub(super) struct Setting<'run> {
    pub ctx: &'run Ctx,
    pub source: Option<&'run Path>,
    pub files: &'run SettingsFiles,
    pub applier: &'run Applier,
    pub shown: &'run mut Shown,
    pub tasks: &'run mut JoinSet<()>,
}

impl Setting<'_> {
    pub(super) fn the_source(&self) -> Result<&Path, CmdError> {
        self.source
            .ok_or_else(|| CmdError::unavailable("the theme folder isn't there".into()))
    }

    pub(super) async fn shown_now(&mut self) {
        let Some(source) = self.source else { return };
        if let Some(state) = expected_state(source, self.files).await {
            self.shown.publish(self.ctx, state);
        }
    }

    async fn chosen(&mut self, args: &Value, mode: Mode) -> Result<(), CmdError> {
        self.ctx.acting()?;
        let choice = choice_of(args)?;
        written(self.the_source()?, self.files, mode, choice).await?;
        self.shown_now().await;
        Ok(())
    }

    pub(super) async fn set(mut self, cmd: Cmd, mode: Mode) {
        let with_wallpaper = match cmd.args.get("wallpaper") {
            None | Some(Value::Null | Value::Bool(false)) => false,
            Some(Value::Bool(true)) => true,
            Some(_) => {
                let error = CmdError::bad_request("wallpaper: true or false".into());
                return cmd.reply.err(error);
            }
        };
        if let Err(error) = self.chosen(&cmd.args, mode).await {
            return cmd.reply.err(error);
        }
        if !with_wallpaper {
            self.applier.request(None);
            return cmd.reply.ok(json!({}));
        }
        let scheme = self.scheme_in_effect().await;
        let follow = WallpaperFollow {
            ctx: self.ctx.clone(),
            applier: self.applier.clone(),
            files: self.files.clone(),
            scheme,
            mode,
        };
        self.tasks.spawn(follow.picked_then_applied(cmd));
    }

    async fn scheme_in_effect(&self) -> String {
        let files = self.files.clone();
        let source = self.source.map(Path::to_path_buf);
        tokio::task::spawn_blocking(move || {
            schemes::chosen_scheme(source.as_deref(), &files.in_effect_or_default().theme)
        })
        .await
        .unwrap_or_default()
    }
}

struct WallpaperFollow {
    ctx: Ctx,
    applier: Applier,
    files: SettingsFiles,
    scheme: String,
    mode: Mode,
}

impl WallpaperFollow {
    async fn picked_then_applied(self, cmd: Cmd) {
        let asked = json!({"scheme": self.scheme, "try": self.mode == Mode::Try});
        let (outcome, replaced) = match self.ctx.hub.ask("wallpaper.for_scheme", asked).await {
            Ok(Ok(answer)) => (
                answer["wallpaper"].as_str().unwrap_or("kept").to_string(),
                answer["replaced"]
                    .as_array()
                    .map(|files| {
                        files
                            .iter()
                            .filter_map(Value::as_str)
                            .map(PathBuf::from)
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            Ok(Err(error)) => {
                log::info!("no wallpaper for {}: {}", self.scheme, error.msg);
                ("unavailable".to_string(), Vec::new())
            }
            Err(_) => ("unavailable".to_string(), Vec::new()),
        };
        let (reply, applied) = Reply::local();
        self.applier.request(Some(reply));
        cmd.reply.ok(json!({"wallpaper": outcome}));
        if matches!(applied.await, Ok(Ok(_))) {
            for old in replaced {
                following::removed_if_unused(&self.files, &old).await;
            }
        }
        self.ctx
            .hub
            .tell("wallpaper", "wallpaper.reread", json!({}));
    }
}
