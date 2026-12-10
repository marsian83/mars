mod file;
mod plans;
mod repair;
mod steps;

use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use mars_install_proto::CatalogTheme;
use mars_install_proto::UnfinishedInstall;
pub use steps::FixtureSteps;

use crate::answers::AnswerRules;
use crate::catalog::CatalogError;
use crate::catalog::CatalogSources;
use crate::catalog::WALLPAPERS;
use crate::catalog::read_themes;
use file::AnswersFile;
use file::FixtureFile;
use steps::Timing;

const DEFAULT_THEME: &str = "mars";
const DEFAULT_THEME_NAME: &str = "Mars";
const DEFAULT_COLORS: [(&str, &str); 3] =
    [("bg", "#121212"), ("fg", "#E0E0E0"), ("accent", "#FF8A4C")];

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
    #[error("reading the themes in {}: {source}", path.display())]
    Themes { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Catalog(#[from] CatalogError),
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
        let rules = answer_rules(&file.answers)?;
        let steps = FixtureSteps {
            timing: Timing::from(&file.timing),
            machine: file.machine,
            fail: file.fail.map(Into::into),
            medium_fault: file.medium_fault,
            recovery_key: file.recovery_key,
            typable_beyond_ascii: file.answers.typable_beyond_ascii,
            repair: file.repair,
            connected_wifi: file.network.connected_wifi,
        };
        Ok(Self {
            steps,
            rules,
            unfinished: file.unfinished,
        })
    }
}

fn answer_rules(answers: &AnswersFile) -> Result<AnswerRules, FixtureError> {
    let defaults = CatalogSources::default();
    let sources = CatalogSources {
        xkb_rules: answers.xkb_rules.clone().unwrap_or(defaults.xkb_rules),
        kbd_model_map: answers
            .kbd_model_map
            .clone()
            .unwrap_or(defaults.kbd_model_map),
        keymaps_dir: answers.keymaps_dir.clone().unwrap_or(defaults.keymaps_dir),
        zoneinfo_dir: answers
            .zoneinfo_dir
            .clone()
            .unwrap_or(defaults.zoneinfo_dir),
        supported_locales: defaults.supported_locales,
    };
    let themes = match &answers.schemes_dir {
        Some(schemes) => {
            let wallpapers = answers
                .wallpapers_dir
                .as_deref()
                .unwrap_or(Path::new(WALLPAPERS));
            read_themes(schemes, wallpapers).map_err(|source| FixtureError::Themes {
                path: schemes.clone(),
                source,
            })?
        }
        None => vec![default_theme()],
    };
    let mut rules = sources.answer_rules(themes)?;
    if let Some(locales) = &answers.locales {
        rules.locales.clone_from(locales);
    }
    Ok(rules)
}

fn default_theme() -> CatalogTheme {
    CatalogTheme {
        id: DEFAULT_THEME.to_owned(),
        name: DEFAULT_THEME_NAME.to_owned(),
        dark: true,
        colors: DEFAULT_COLORS
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect(),
        wallpaper: None,
    }
}
