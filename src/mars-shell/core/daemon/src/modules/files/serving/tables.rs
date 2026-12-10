use std::io;
use std::sync::Arc;

use super::Serving;
use crate::modules::files::Done;
use crate::modules::files::memory::{self, Memory};
use crate::modules::files::mime::MimeDb;
use crate::modules::files::special::SpecialDirsCache;

#[derive(Default)]
pub(super) struct MemoryWrites {
    pub(super) writing: bool,
    again: bool,
}

impl Serving {
    pub(super) async fn mime(&mut self) -> Arc<MimeDb> {
        if let Some(mime) = &self.mime {
            return Arc::clone(mime);
        }
        let loaded = Arc::new(
            tokio::task::spawn_blocking(MimeDb::load)
                .await
                .unwrap_or_default(),
        );
        self.mime = Some(Arc::clone(&loaded));
        loaded
    }

    pub(super) async fn memory(&mut self) -> &mut Memory {
        if self.memory.is_none() {
            let read = tokio::task::spawn_blocking(|| Memory::read(&memory::file())).await;
            self.memory = Some(read.unwrap_or_default());
        }
        self.memory.get_or_insert_with(Memory::default)
    }

    pub(super) fn drop_tables(&mut self) {
        self.mime = None;
        self.memory = None;
        self.special_dirs = SpecialDirsCache::default();
        self.drop_tables_at = None;
    }

    pub(super) fn save_memory(&mut self) {
        if self.memory_writes.writing {
            self.memory_writes.again = true;
            return;
        }
        let Some(memory) = &self.memory else {
            return;
        };
        let memory = memory.clone();
        self.memory_writes.writing = true;
        self.jobs.spawn(async move {
            let writing = tokio::task::spawn_blocking(move || memory.write(&memory::file()));
            Done::MemorySaved(
                writing
                    .await
                    .unwrap_or_else(|lost| Err(io::Error::other(lost))),
            )
        });
    }

    pub(super) fn memory_saved(&mut self, written: io::Result<()>) {
        if let Err(error) = written {
            log::warn!(
                "files: couldn't write {}: {error}",
                memory::file().display()
            );
        }
        self.memory_writes.writing = false;
        if std::mem::take(&mut self.memory_writes.again) {
            self.save_memory();
        }
    }
}
