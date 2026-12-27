use std::path::Path;

use super::choices::Chosen;
use super::fish_files::{self, FishFileError};
use super::offered::Offered;
use super::shell::Shell;
use super::{bash_file, ghostty_file};
use crate::modules::theme::ghostty_file::ghostty_file_follows;
use crate::modules::theme::settings_file::TerminalSetting;
use crate::modules::theme::trial::SettingsFiles;

pub(super) fn files_follow(files: &SettingsFiles, lists: Option<&Path>) {
    let setting = match files.read_in_effect() {
        Ok(settings) => settings.terminal,
        Err(error) => {
            log::warn!("{error}");
            return;
        }
    };
    let ghostty = ghostty_file::text(&Chosen::of(&setting));
    if let Err(error) = ghostty_file_follows(&ghostty_file::path(), ghostty.as_deref()) {
        log::warn!("terminal: writing Ghostty's settings: {error}");
    }
    if let Err(error) = bash_file::follows(&setting) {
        log::warn!("terminal: writing bash's prompt: {error}");
    }
    fish_files_follow(&setting, lists);
}

fn fish_files_follow(setting: &TerminalSetting, lists: Option<&Path>) {
    let login = Shell::of_login();
    let suggestions = fish_files::suggestions_follow(setting.suggest.unwrap_or(true), &login);
    warn_unless_done(suggestions);
    let offered = Offered::read(lists, &login);
    let prompt = offered.in_effect(setting.prompt_fish.as_deref());
    if login == Shell::Fish && offered.offers(prompt) {
        warn_unless_done(fish_files::prompt_follows(prompt, offered.default_id()));
    }
}

fn warn_unless_done(followed: Result<(), FishFileError>) {
    match followed {
        Ok(()) => {}
        Err(error @ FishFileError::NotOurs(_)) => log::debug!("terminal: {error}"),
        Err(error) => log::warn!("terminal: {error}"),
    }
}
