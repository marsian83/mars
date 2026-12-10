mod file;
mod plans;
mod repair;
mod steps;

use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use mars_install_proto::UnfinishedInstall;
pub use steps::FixtureSteps;

use crate::answers::AnswerRules;
use crate::answers::utf8_locales;
use file::FixtureFile;
use steps::Timing;

const ZONEINFO_DIR: &str = "/usr/share/zoneinfo";
const KEYMAPS_DIR: &str = "/usr/share/kbd/keymaps";
const SUPPORTED_LOCALES: &str = "/usr/share/i18n/SUPPORTED";
const DEFAULT_THEME: &str = "mars";

pub struct Fixture {
    pub steps: FixtureSteps,
    pub rules: AnswerRules,
    pub unfinished: Option<UnfinishedInstall>,
}

#[derive(Debug, thiserror::Error)]
pub enum FixtureError {
    #[error("reading {}: {source}", path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("{} is not a fixture: {source}", path.display())]
    Unreadable {
        path: PathBuf,
        source: serde_json::Error,
    },
}

impl Fixture {
    pub fn load(path: &Path) -> Result<Self, FixtureError> {
        let read_error = |source| FixtureError::Read {
            path: path.to_owned(),
            source,
        };
        let text = fs::read_to_string(path).map_err(read_error)?;
        let file: FixtureFile =
            serde_json::from_str(&text).map_err(|source| FixtureError::Unreadable {
                path: path.to_owned(),
                source,
            })?;
        let locales = match file.answers.locales {
            Some(locales) => locales,
            None => host_locales()?,
        };
        let rules = AnswerRules {
            zoneinfo_dir: file
                .answers
                .zoneinfo_dir
                .unwrap_or_else(|| ZONEINFO_DIR.into()),
            keymaps_dir: file
                .answers
                .keymaps_dir
                .unwrap_or_else(|| KEYMAPS_DIR.into()),
            locales,
            themes: file
                .answers
                .themes
                .unwrap_or_else(|| vec![DEFAULT_THEME.to_owned()]),
        };
        let steps = FixtureSteps {
            timing: Timing::from(&file.timing),
            machine: file.machine,
            fail: file.fail.map(Into::into),
            recovery_key: file.recovery_key,
            typable_beyond_ascii: file.answers.typable_beyond_ascii,
            repair: file.repair,
        };
        Ok(Self {
            steps,
            rules,
            unfinished: file.unfinished,
        })
    }
}

fn host_locales() -> Result<Vec<String>, FixtureError> {
    let supported = fs::read_to_string(SUPPORTED_LOCALES).map_err(|source| FixtureError::Read {
        path: SUPPORTED_LOCALES.into(),
        source,
    })?;
    Ok(utf8_locales(&supported))
}
