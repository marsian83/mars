use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::settings_file::{
    self, Edit, Entry, Settings, SettingsError, Update, WhenMissing, locked_folder,
};

pub const TRIAL_FILE: &str = "trial-settings.toml";
const SAVED_TABLES: [&str; 5] = ["theme", "wallpaper", "terminal", "pointer", "fonts"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Try,
    Save,
}

#[derive(Clone, Debug)]
pub struct SettingsFiles {
    pub saved: PathBuf,
    pub trial: PathBuf,
}

impl SettingsFiles {
    #[must_use]
    pub fn of(core_dir: &Path) -> SettingsFiles {
        SettingsFiles {
            saved: settings_file::settings_path(),
            trial: core_dir.join(TRIAL_FILE),
        }
    }

    #[must_use]
    pub fn trying(&self) -> bool {
        self.trial.exists()
    }

    #[must_use]
    pub fn in_effect(&self) -> &Path {
        if self.trying() {
            &self.trial
        } else {
            &self.saved
        }
    }

    pub fn read_in_effect(&self) -> Result<Settings, SettingsError> {
        settings_file::read_settings(self.in_effect())
    }

    #[must_use]
    pub fn in_effect_or_default(&self) -> Settings {
        settings_file::settings_or_default(self.in_effect())
    }

    pub fn written(
        &self,
        mode: Mode,
        table_name: &str,
        entries: &[(&str, Entry)],
    ) -> Result<Settings, SettingsError> {
        self.written_separately(mode, table_name, entries, entries)
    }

    pub fn written_separately(
        &self,
        mode: Mode,
        table_name: &str,
        saved: &[(&str, Entry)],
        trial: &[(&str, Entry)],
    ) -> Result<Settings, SettingsError> {
        let trial = Edit {
            path: &self.trial,
            when_missing: match mode {
                Mode::Try => WhenMissing::StartFrom(&self.saved),
                Mode::Save => WhenMissing::Leave,
            },
            table_name,
            entries: trial,
        };
        if mode == Mode::Save {
            settings_file::update_table(&self.saved, table_name, saved)?;
        }
        settings_file::edited(&trial, |_| true)?;
        self.read_in_effect()
    }

    pub fn written_in_effect_if(
        &self,
        table_name: &str,
        entries: &[(&str, Entry)],
        still_wanted: impl FnOnce(&Settings) -> bool,
    ) -> Result<Update, SettingsError> {
        if !self.trying() {
            return settings_file::update_table_if(&self.saved, table_name, entries, still_wanted);
        }
        let trial = Edit {
            path: &self.trial,
            when_missing: WhenMissing::Leave,
            table_name,
            entries,
        };
        settings_file::edited(&trial, still_wanted)
    }

    pub fn saved_from_trial(&self) -> Result<(), SettingsError> {
        settings_file::copied_tables(&self.saved, &self.trial, &SAVED_TABLES)
    }

    pub fn trial_ended(&self) -> Result<Option<Settings>, SettingsError> {
        let folder_lock = locked_folder(&self.trial)?;
        if !self.trial.exists() {
            return Ok(None);
        }
        let tried = settings_file::read_settings(&self.trial)?;
        match fs::remove_file(&self.trial) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(SettingsError::Io {
                    path: self.trial.clone(),
                    source: error,
                });
            }
        }
        drop(folder_lock);
        Ok(Some(tried))
    }

    #[must_use]
    pub fn uses(&self, file: &Path) -> bool {
        let references = |settings: Settings| {
            settings.wallpaper.file.as_deref() == Some(file)
                || settings.wallpaper.original.as_deref() == Some(file)
        };
        let saved = settings_file::read_settings(&self.saved).map_or(true, references);
        let tried =
            self.trying() && settings_file::read_settings(&self.trial).map_or(true, references);
        saved || tried
    }
}
