use std::collections::BinaryHeap;
use std::path::{Path, PathBuf};

use regex::bytes::{Regex, RegexBuilder};

use super::names::{Likelihood, Match, Names};
use crate::util::jobs::StopFlag;

pub(super) const MOST_RESULTS: usize = 1_000;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Closeness {
    Whole,
    Start,
    Inside,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    likelihood: Likelihood,
    closeness: Closeness,
    depth: usize,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Ranked {
    rank: Rank,
    path: PathBuf,
}

pub(super) struct Best {
    query: Regex,
    chunks_read: usize,
    kept: BinaryHeap<Ranked>,
    left_out: bool,
}

#[must_use]
pub(super) fn query_pattern(query: &str) -> Option<Regex> {
    if query.contains('\0') {
        return None;
    }
    RegexBuilder::new(&regex::escape(query))
        .case_insensitive(true)
        .build()
        .ok()
}

fn rank(hit: &Match<'_>, likelihood: Likelihood) -> Rank {
    Rank {
        likelihood,
        closeness: if hit.whole {
            Closeness::Whole
        } else if hit.at_start {
            Closeness::Start
        } else {
            Closeness::Inside
        },
        depth: hit.folder.components().count(),
    }
}

fn keep_closest(kept: &mut BinaryHeap<Ranked>, hit: &Match<'_>, likelihood: Likelihood) -> bool {
    let rank = rank(hit, likelihood);
    let full = kept.len() == MOST_RESULTS;
    if full && kept.peek().is_some_and(|worst| rank >= worst.rank) {
        return true;
    }
    if full {
        kept.pop();
    }
    kept.push(Ranked {
        rank,
        path: hit.folder.join(hit.name),
    });
    full
}

impl Best {
    #[must_use]
    pub(super) fn of(query: Regex) -> Best {
        Best {
            query,
            chunks_read: 0,
            kept: BinaryHeap::new(),
            left_out: false,
        }
    }

    pub(super) fn read_new(&mut self, names: &Names, stop: &StopFlag) {
        let chunks = names.chunks_from(self.chunks_read);
        self.chunks_read += chunks.len();
        for chunk in chunks.iter().take_while(|_| !stop.is_set()) {
            for hit in chunk.matches(&self.query) {
                self.left_out |= keep_closest(&mut self.kept, &hit, chunk.likelihood);
            }
        }
    }

    #[must_use]
    pub(super) fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    #[must_use]
    pub(super) fn left_out_some(&self) -> bool {
        self.left_out
    }

    pub(super) fn paths(&self) -> impl Iterator<Item = (Likelihood, &Path)> {
        self.kept
            .iter()
            .map(|kept| (kept.rank.likelihood, kept.path.as_path()))
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::super::names::Chunk;
    use super::*;

    #[test]
    fn the_closest_names_stay_when_there_are_too_many() {
        let names = Names::of_at_most(usize::MAX);
        let mut unlikely = Chunk::of(Likelihood::Unlikely);
        unlikely.push(Path::new(""), OsStr::new("notes"));
        names.add(unlikely);
        let mut likely = Chunk::of(Likelihood::Likely);
        for at in 0..MOST_RESULTS {
            let name = format!("my notes {at}");
            likely.push(Path::new("a/b"), OsStr::new(&name));
        }
        likely.push(Path::new("a/b/c"), OsStr::new("notes.txt"));
        let mut best = Best::of(query_pattern("notes").unwrap());
        best.read_new(&names, &StopFlag::default());
        assert!(!best.left_out_some());
        names.add(likely);
        best.read_new(&names, &StopFlag::default());
        assert!(best.left_out_some());
        let kept: Vec<_> = best.paths().map(|(_, path)| path).collect();
        assert_eq!(kept.len(), MOST_RESULTS);
        assert!(kept.contains(&Path::new("a/b/c/notes.txt")));
        assert!(!kept.contains(&Path::new("notes")));
    }
}
