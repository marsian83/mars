use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::PoisonError;

use mars_install_proto::ShrinkFs;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckedShrink {
    pub(crate) superblock: String,
    pub(crate) floor_bytes: u64,
    pub(crate) fs: ShrinkFs,
}

#[derive(Debug, Default)]
pub struct BesideState {
    nvram_writable: OnceLock<bool>,
    checks: Mutex<HashMap<(String, u32), CheckedShrink>>,
}

impl BesideState {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn nvram_known(&self) -> Option<bool> {
        self.nvram_writable.get().copied()
    }

    pub(crate) fn nvram_learned(&self, writable: bool) -> bool {
        *self.nvram_writable.get_or_init(|| writable)
    }

    pub(crate) fn remember(&self, disk: &str, partition: u32, checked: CheckedShrink) {
        self.checks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((disk.to_owned(), partition), checked);
    }

    pub(crate) fn recall(&self, disk: &str, partition: u32) -> Option<CheckedShrink> {
        self.checks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(disk.to_owned(), partition))
            .cloned()
    }
}
