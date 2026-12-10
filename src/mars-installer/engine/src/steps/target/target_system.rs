use std::path::PathBuf;
use std::time::Duration;

use mars_install_proto::DiskEffect;
use rustix::fs::Stat;
use tokio::task;

use super::entries;
use super::entries::EntryError;
use super::entries::TargetEntry;
use super::target_files::TargetFiles;
use crate::runner::ToolCall;

const ARCH_CHROOT: &str = "/usr/bin/arch-chroot";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetSystem {
    root: String,
}

impl TargetSystem {
    #[must_use]
    pub fn new(root: String) -> Self {
        Self { root }
    }

    #[must_use]
    pub fn root(&self) -> &str {
        &self.root
    }

    #[must_use]
    pub fn host_path(&self, path_inside: &str) -> String {
        format!("{}{path_inside}", self.root)
    }

    #[must_use]
    pub fn chrooted<'secret>(
        &self,
        program: &str,
        args: &[&str],
        timeout: Duration,
    ) -> ToolCall<'secret> {
        ToolCall::new(ARCH_CHROOT, &self.chroot_args(program, args), timeout)
    }

    #[must_use]
    pub fn chrooted_write<'secret>(
        &self,
        program: &str,
        args: &[&str],
        timeout: Duration,
    ) -> ToolCall<'secret> {
        ToolCall::write(ARCH_CHROOT, &self.chroot_args(program, args), timeout)
    }

    fn chroot_args<'call>(
        &'call self,
        program: &'call str,
        args: &[&'call str],
    ) -> Vec<&'call str> {
        let mut chroot_args = vec![self.root.as_str(), program];
        chroot_args.extend_from_slice(args);
        chroot_args
    }

    pub(crate) fn files<'step>(&'step self, effect: &'step DiskEffect) -> TargetFiles<'step> {
        TargetFiles {
            system: self,
            effect,
        }
    }

    pub async fn place(&self, entries: Vec<TargetEntry>) -> Result<(), EntryError> {
        let root = PathBuf::from(&self.root);
        blocking(move || entries::place_all(&root, &entries)).await
    }

    pub async fn read(&self, path: &str) -> Result<Vec<u8>, EntryError> {
        let root = PathBuf::from(&self.root);
        let path = path.to_owned();
        blocking(move || entries::read(&root, &path)).await
    }

    pub async fn status(&self, path: &str) -> Result<Option<Stat>, EntryError> {
        let root = PathBuf::from(&self.root);
        let path = path.to_owned();
        blocking(move || entries::status(&root, &path)).await
    }

    pub async fn names_in(&self, path: &str) -> Result<Vec<String>, EntryError> {
        let root = PathBuf::from(&self.root);
        let path = path.to_owned();
        blocking(move || entries::names_in(&root, &path)).await
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, EntryError> + Send + 'static,
) -> Result<T, EntryError> {
    task::spawn_blocking(work)
        .await
        .expect("file work in the target has no panicking path")
}
