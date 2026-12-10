use mars_install_proto::DiskEffect;
use rustix::fs::Stat;

use super::entries;
use super::entries::TargetEntry;
use super::failures;
use super::target_system::TargetSystem;
use crate::steps::StepError;

pub(crate) struct TargetFiles<'step> {
    pub(crate) system: &'step TargetSystem,
    pub(crate) effect: &'step DiskEffect,
}

impl TargetFiles<'_> {
    pub(crate) async fn place(&self, entries: Vec<TargetEntry>) -> Result<(), StepError> {
        self.system
            .place(entries)
            .await
            .map_err(|error| failures::target_file_failed(&error, self.effect))
    }

    pub(crate) async fn read(&self, path: &str) -> Result<Vec<u8>, StepError> {
        self.system
            .read(path)
            .await
            .map_err(|error| failures::target_file_failed(&error, self.effect))
    }

    pub(crate) async fn read_text(&self, path: &str) -> Result<String, StepError> {
        let bytes = self.read(path).await?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub(crate) async fn status(&self, path: &str) -> Result<Option<Stat>, StepError> {
        self.system
            .status(path)
            .await
            .map_err(|error| failures::target_file_failed(&error, self.effect))
    }

    pub(crate) async fn is_regular_file(&self, path: &str) -> Result<bool, StepError> {
        Ok(self
            .status(path)
            .await?
            .as_ref()
            .is_some_and(entries::is_regular_file))
    }

    pub(crate) async fn names_in(&self, path: &str) -> Result<Vec<String>, StepError> {
        self.system
            .names_in(path)
            .await
            .map_err(|error| failures::target_file_failed(&error, self.effect))
    }
}
