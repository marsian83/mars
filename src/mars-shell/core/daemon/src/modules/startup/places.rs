use std::io;
use std::path::PathBuf;

use super::generator_env::generator_env;
use super::would_start::Session;
use crate::util::desktop;

pub(super) const AUTOSTART: &str = "autostart";

#[derive(Debug)]
pub(super) struct Places {
    pub user: PathBuf,
    pub system: Vec<PathBuf>,
    pub desktops: Vec<String>,
    pub generator_path: Vec<PathBuf>,
    pub languages: Vec<String>,
}

impl Places {
    pub(super) fn of_user_manager() -> io::Result<Places> {
        let generator = generator_env()?;
        Ok(Places {
            user: generator.config_home.join(AUTOSTART),
            system: generator
                .config_dirs
                .iter()
                .map(|dir| dir.join(AUTOSTART))
                .collect(),
            desktops: desktop::current_desktops(),
            generator_path: generator.path,
            languages: desktop::languages(),
        })
    }

    #[must_use]
    pub(super) fn session(&self) -> Session<'_> {
        Session {
            desktops: &self.desktops,
            path: &self.generator_path,
        }
    }
}
