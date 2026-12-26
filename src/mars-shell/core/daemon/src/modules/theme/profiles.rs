mod archive;

use std::fs;
use std::path::Path;
use std::path::PathBuf;

use mars_core_fonts::modules::fonts;
use mars_core_pointer::modules::pointer;
use serde_json::{Value, json};

use super::choosing::{self, Setting, blocking, failed};
use super::schemes;
use super::settings_file::profile::{self, Profile};
use super::settings_file::text_size::TextSize;
use super::settings_file::{self, Entry, FontsSetting, ThemeChoice};
use super::trial::SettingsFiles;
use crate::args;
use crate::mailbox::{Cmd, CmdError};
use crate::modules::wallpaper;
use crate::util::file_chooser::{self, Ask, AskingApp, Filter};
use crate::util::xdg;
use archive::Archive;

fn invalid() -> CmdError {
    CmdError::bad_request("This isn't a supported Mars appearance profile.".into())
}

fn busy() -> CmdError {
    CmdError::new(
        "busy",
        "Finish the current changes in Settings first.".into(),
    )
}

fn capture(files: &SettingsFiles, source: &Path, name: String) -> Result<Archive, CmdError> {
    profile::check_name(&name)?;
    if files.trying() {
        return Err(busy());
    }
    let settings = settings_file::read_settings(&files.saved).map_err(failed)?;
    let wallpaper = settings.wallpaper;
    let picture = wallpaper
        .file
        .as_deref()
        .map(archive::picture)
        .transpose()?
        .unwrap_or_default();
    let profile = Profile {
        name,
        version: 1,
        scheme: schemes::chosen_scheme(Some(source), &settings.theme),
        accent: schemes::shown_accent(&settings.theme),
        pointer: pointer::profile_choice(&settings.pointer),
        text: settings.fonts.text,
        code: settings.fonts.code,
        size: settings.fonts.size.factor(),
        darken: wallpaper.effects.darken,
        blur: wallpaper.effects.blur,
        follow: picture.is_empty() && wallpaper.follow,
        picture_bytes: picture.len() as u64,
    };
    Ok(Archive { profile, picture })
}

struct Choices {
    pointer: Vec<(&'static str, Entry)>,
    fonts: Vec<(&'static str, Entry)>,
}

impl Archive {
    async fn choices(&self) -> Result<Choices, CmdError> {
        let fonts = FontsSetting {
            text: self.profile.text.clone(),
            code: self.profile.code.clone(),
            size: TextSize::from_factor(self.profile.size).ok_or_else(invalid)?,
        };
        Ok(Choices {
            fonts: fonts::profile_entries(&fonts).await?,
            pointer: pointer::profile_entries(&self.profile.pointer).await?,
        })
    }

    fn theme(
        &self,
        source: &Path,
        files: &SettingsFiles,
    ) -> Result<Vec<(&'static str, Entry)>, CmdError> {
        let choice = ThemeChoice {
            scheme: Some(self.profile.scheme.clone()),
            accent: Some(self.profile.accent.clone()),
        };
        choosing::entries_for(source, &files.saved, &choice)
    }

    fn preview(
        self,
        source: &Path,
        files: &SettingsFiles,
        choices: &Choices,
    ) -> Result<(), CmdError> {
        let theme = self.theme(source, files)?;
        let profile = self.profile;
        let mut wallpaper = wallpaper::profile_wallpaper(&self.picture, &profile.name)?;
        wallpaper.entries.extend([
            ("darken", Entry::Integer(profile.darken)),
            ("blur", Entry::Integer(profile.blur)),
            ("follow", Entry::Flag(profile.follow)),
        ]);
        let started = settings_file::start_trial(
            &files.saved,
            &files.trial,
            &[
                (choosing::THEME_TABLE, &theme),
                ("wallpaper", &wallpaper.entries),
                (settings_file::POINTER, &choices.pointer),
                (settings_file::FONTS, &choices.fonts),
            ],
        );
        if !matches!(started, Ok(true))
            && let Some(file) = wallpaper.copy
            && let Err(error) = fs::remove_file(file)
        {
            log::warn!("cleaning up an unused profile picture: {error}");
        }
        if !started.map_err(failed)? {
            return Err(busy());
        }
        Ok(())
    }
}

async fn import(path: PathBuf, source: PathBuf, files: SettingsFiles) -> Result<Value, CmdError> {
    let archive = blocking(move || Archive::read(&path)).await?;
    archive.choices().await?;
    blocking(move || {
        archive.theme(&source, &files)?;
        archive.save()?;
        Ok(json!({"name": archive.profile.name}))
    })
    .await
}

impl Setting<'_> {
    fn idle(&self) -> Result<(), CmdError> {
        let preparing = self
            .ctx
            .hub
            .get("pointer")
            .is_some_and(|s| s["importing"] == true || !s["busy"].is_null())
            || self
                .ctx
                .hub
                .get("fonts")
                .is_some_and(|s| !s["busy"].is_null())
            || self
                .ctx
                .hub
                .get("wallpaper")
                .is_some_and(|s| s["busy"] == true);
        if preparing || self.files.trying() {
            return Err(busy());
        }
        Ok(())
    }

    async fn request_profile(&mut self, verb: &str, args: &Value) -> Result<Value, CmdError> {
        if verb == "theme.profiles" {
            return blocking(profile::list).await;
        }
        self.ctx.acting()?;
        let name = args::text(args, "name")?.to_owned();
        let files = self.files.clone();
        match verb {
            "theme.profile_save" => {
                self.idle()?;
                let source = self.the_source()?.to_path_buf();
                blocking(move || capture(&files, &source, name)?.save()).await?;
            }
            "theme.profile_delete" => {
                blocking(move || fs::remove_file(profile::local(&name)?).map_err(failed)).await?;
            }
            "theme.profile_export" => {
                return blocking(move || Archive::named(&name)?.export()).await;
            }
            "theme.profile_try" => {
                self.idle()?;
                let source = self.the_source()?.to_path_buf();
                let archive = blocking(move || Archive::named(&name)).await?;
                let choices = archive.choices().await?;
                self.idle()?;
                blocking(move || archive.preview(&source, &files, &choices)).await?;
                self.shown_now().await;
                self.ctx
                    .hub
                    .tell("wallpaper", "wallpaper.reread", json!({}));
                self.applier.request(None);
            }
            _ => return Err(CmdError::unknown(verb.into())),
        }
        Ok(json!({}))
    }

    pub(super) async fn profile(mut self, cmd: Cmd) {
        if cmd.verb == "theme.profile_import" {
            if let Err(error) = self.ctx.acting() {
                return cmd.reply.err(error);
            }
            let source = match self.the_source() {
                Ok(source) => source.to_path_buf(),
                Err(error) => return cmd.reply.err(error),
            };
            let files = self.files.clone();
            let hub = self.ctx.hub.clone();
            self.tasks.spawn(async move {
                let downloads = xdg::user_dir_named("DOWNLOAD");
                let ask = Ask {
                    app: AskingApp::settings(),
                    key: "profile",
                    title: "Import appearance profile",
                    filter: Some(Filter::of_globs("Mars profiles", &["*.mars-profile"])),
                    multiple: false,
                    folder: downloads.as_deref(),
                };
                let result = match file_chooser::files_chosen(&hub, &ask).await {
                    Ok(paths) => match paths.into_iter().next() {
                        Some(path) => import(path, source, files).await,
                        None => Ok(json!({})),
                    },
                    Err(error) => Err(error),
                };
                cmd.reply.send(result);
            });
            return;
        }
        let answer = self.request_profile(&cmd.verb, &cmd.args).await;
        cmd.reply.send(answer);
    }
}
