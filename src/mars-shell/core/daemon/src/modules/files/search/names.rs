use std::ffi::OsStr;
use std::mem;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use regex::bytes::Regex;
use tokio::sync::watch;

use crate::util::heap;

const BYTES_WORTH_A_TRIM: usize = 4 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    Whole,
    Capped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Likelihood {
    Likely,
    Unlikely,
}

struct FolderEnd {
    folder: PathBuf,
    names_end: usize,
}

pub(super) struct Chunk {
    pub likelihood: Likelihood,
    folders: Vec<FolderEnd>,
    names: Vec<u8>,
    count: usize,
}

pub(super) struct Match<'chunk> {
    pub folder: &'chunk Path,
    pub name: &'chunk OsStr,
    pub at_start: bool,
    pub whole: bool,
}

impl Chunk {
    #[must_use]
    pub(super) fn of(likelihood: Likelihood) -> Chunk {
        Chunk {
            likelihood,
            folders: Vec::new(),
            names: Vec::new(),
            count: 0,
        }
    }

    pub(super) fn push(&mut self, folder: &Path, name: &OsStr) {
        self.names.extend(name.as_bytes());
        self.names.push(0);
        self.count += 1;
        match self.folders.last_mut() {
            Some(last) if last.folder == folder => last.names_end = self.names.len(),
            _ => self.folders.push(FolderEnd {
                folder: folder.to_path_buf(),
                names_end: self.names.len(),
            }),
        }
    }

    #[must_use]
    pub(super) fn len(&self) -> usize {
        self.count
    }

    fn fit(&mut self) {
        self.names.shrink_to_fit();
        self.folders.shrink_to_fit();
    }

    fn bytes(&self) -> usize {
        let paths: usize = self
            .folders
            .iter()
            .map(|folder| folder.folder.capacity())
            .sum();
        self.names.capacity() + self.folders.capacity() * size_of::<FolderEnd>() + paths
    }

    pub(super) fn matches(&self, query: &Regex) -> impl Iterator<Item = Match<'_>> {
        let mut from = 0;
        std::iter::from_fn(move || {
            let hit = query.find_at(&self.names, from)?;
            let start = self.names[..hit.start()]
                .iter()
                .rposition(|byte| *byte == 0)
                .map_or(0, |end| end + 1);
            let end = hit.end() + self.names[hit.end()..].iter().position(|byte| *byte == 0)?;
            from = end + 1;
            Some(Match {
                folder: self.folder_at(start),
                name: OsStr::from_bytes(&self.names[start..end]),
                at_start: hit.start() == start,
                whole: hit.range() == (start..end),
            })
        })
    }

    fn folder_at(&self, name_start: usize) -> &Path {
        let at = self
            .folders
            .partition_point(|folder| folder.names_end <= name_start);
        &self.folders[at].folder
    }
}

#[derive(Default)]
struct Collected {
    chunks: Vec<Arc<Chunk>>,
    bytes: usize,
}

pub(super) struct Names {
    collected: Mutex<Collected>,
    most_bytes: usize,
    reach: watch::Sender<Option<Reach>>,
}

impl Names {
    #[must_use]
    pub(super) fn of_at_most(most_bytes: usize) -> Names {
        Names {
            collected: Mutex::default(),
            most_bytes,
            reach: watch::Sender::new(None),
        }
    }

    fn collected(&self) -> MutexGuard<'_, Collected> {
        self.collected
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn reach_at(&self, bytes: usize) -> Reach {
        if bytes < self.most_bytes {
            Reach::Whole
        } else {
            Reach::Capped
        }
    }

    pub(super) fn add(&self, mut chunk: Chunk) -> Reach {
        chunk.fit();
        let mut collected = self.collected();
        if chunk.len() > 0 {
            collected.bytes += chunk.bytes();
            collected.chunks.push(Arc::new(chunk));
        }
        self.reach_at(collected.bytes)
    }

    #[must_use]
    pub(super) fn chunks_from(&self, at: usize) -> Vec<Arc<Chunk>> {
        self.collected().chunks[at..].to_vec()
    }

    pub(super) fn finish(&self) {
        let reach = self.reach_at(self.collected().bytes);
        self.reach.send_replace(Some(reach));
    }

    #[must_use]
    pub(super) fn reach(&self) -> watch::Receiver<Option<Reach>> {
        self.reach.subscribe()
    }
}

impl Drop for Names {
    fn drop(&mut self) {
        let collected = mem::take(&mut *self.collected());
        if collected.bytes >= BYTES_WORTH_A_TRIM {
            thread::spawn(move || {
                drop(collected);
                heap::give_back_free_memory();
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::best::query_pattern;
    use super::*;

    fn chunk(names: &[(&str, &[u8])]) -> Chunk {
        let mut chunk = Chunk::of(Likelihood::Likely);
        for (folder, name) in names {
            chunk.push(Path::new(folder), OsStr::from_bytes(name));
        }
        chunk
    }

    fn found(chunk: &Chunk, query: &str) -> Vec<PathBuf> {
        chunk
            .matches(&query_pattern(query).unwrap())
            .map(|hit| hit.folder.join(hit.name))
            .collect()
    }

    #[test]
    fn a_match_gives_the_name_and_its_folder() {
        let chunk = chunk(&[
            ("", b"report.txt"),
            ("a", b"other"),
            ("a", b"My REPORT reports"),
            ("", b"last-report"),
        ]);
        let all = ["report.txt", "a/My REPORT reports", "last-report"];
        assert_eq!(found(&chunk, "Report"), all.map(PathBuf::from));
        assert_eq!(found(&chunk, "a/other"), [] as [PathBuf; 0]);
    }

    #[test]
    fn the_names_are_capped_by_the_memory_they_take() {
        let names = Names::of_at_most(2_000);
        assert_eq!(names.add(chunk(&[("a", b"short")])), Reach::Whole);
        assert_eq!(names.add(chunk(&[("a", &[b'x'; 2_000])])), Reach::Capped);
    }

    #[test]
    fn the_query_is_plain_text_in_any_script() {
        let chunk = chunk(&[("", "ÜBER (1).pdf".as_bytes()), ("", b"caf\xe9.txt")]);
        assert_eq!(found(&chunk, "über (1)").len(), 1);
        assert_eq!(found(&chunk, ".*"), [] as [PathBuf; 0]);
        assert!(query_pattern("pdf\0caf").is_none());
        assert_eq!(
            found(&chunk, "txt"),
            [PathBuf::from(OsStr::from_bytes(b"caf\xe9.txt"))]
        );
    }
}
