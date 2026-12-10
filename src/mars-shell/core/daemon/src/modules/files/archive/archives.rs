use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::task::JoinSet;

use super::super::Done;
use super::super::listing::Listing;
use super::super::mime::MimeDb;
use super::opened::{Opened, State, place_of};
use super::password::{self, Lock, Prompter, Waiting};
use super::path::Inside;
use super::reading::{Reading, Step, StopsOnDrop, next_step, unreadable};
use super::rebuild;
use super::unlocked::Unlocked;
use super::unpack::{Copied, CopyRoots};
use crate::mailbox::Reply as CmdReply;
use crate::modules::helper_ops;
use crate::util::fingerprint::Fingerprint;
use crate::util::helper::Helper;
use crate::util::inotify::Happened;
use crate::util::wire_path::wire_path;

const EXITS_WITH_THE_CALL: Duration = Duration::ZERO;
const ENCRYPTED: &str = "encrypted";

pub(in super::super) struct Archives {
    pub(super) open: HashMap<PathBuf, Opened>,
    generations: u64,
    prompter: Prompter,
    copies: CopyRoots,
    pub(super) made: HashMap<PathBuf, HashSet<PathBuf>>,
    stale: Vec<PathBuf>,
    unlocked: Unlocked,
}

pub(in super::super) struct Shown {
    pub listing: Option<io::Result<Listing>>,
    pub place: Value,
}

fn retire_other_versions(
    made: &mut HashMap<PathBuf, HashSet<PathBuf>>,
    stale: &mut Vec<PathBuf>,
    archive: &Path,
    identity: Fingerprint,
) {
    let current = identity.to_string();
    if let Some(folders) = made.get_mut(archive) {
        let (kept, other): (HashSet<_>, HashSet<_>) = folders
            .drain()
            .partition(|folder| folder.file_name().is_some_and(|name| *name == *current));
        *folders = kept;
        stale.extend(other);
    }
}

fn rewrites(happened: Happened) -> bool {
    !happened.difference(Happened::ATTRIB).is_empty()
}

impl Archives {
    #[must_use]
    pub(in super::super) fn new(
        prompter: Prompter,
        copies: CopyRoots,
        unlocked: Unlocked,
    ) -> Archives {
        copies.sweep_earlier_runs();
        Archives {
            open: HashMap::new(),
            generations: 0,
            prompter,
            copies,
            made: HashMap::new(),
            stale: Vec::new(),
            unlocked,
        }
    }

    #[must_use]
    pub(in super::super) fn declared_size(&self, path: &Path) -> Option<u64> {
        self.open.iter().find_map(|(archive, opened)| {
            let inner = path.strip_prefix(archive).ok()?.to_str()?;
            match &opened.state {
                State::Loading { index, .. } | State::Ready(index) => index.node(inner)?.size,
                State::Failed(_) => None,
            }
        })
    }

    #[must_use]
    pub(in super::super) fn copies(&self) -> CopyRoots {
        self.copies.clone()
    }

    #[must_use]
    pub(in super::super) fn take_stale_copies(&mut self) -> Vec<PathBuf> {
        let open = &self.open;
        self.made.retain(|archive, folders| {
            if open.contains_key(archive) {
                return true;
            }
            self.stale.extend(folders.drain());
            false
        });
        std::mem::take(&mut self.stale)
    }

    #[must_use]
    pub(in super::super) fn password_for(&self, path: &Path) -> Option<String> {
        self.open
            .iter()
            .find(|(archive, _)| path.starts_with(archive))
            .and_then(|(_, opened)| opened.lock.password.clone())
    }

    pub(in super::super) fn wait_for_password(&mut self, path: PathBuf, reply: CmdReply) {
        let prompter = &self.prompter;
        let Some((archive, opened)) = self
            .open
            .iter_mut()
            .find(|(archive, _)| path.starts_with(archive))
        else {
            return reply.err(password::locked("The archive needs its password"));
        };
        opened
            .lock
            .ask(prompter, archive, Some(Waiting { path, reply }));
    }

    pub(in super::super) fn unpacked(&mut self, path: &Path, copied: Copied) {
        self.made
            .entry(copied.archive)
            .or_default()
            .insert(copied.folder);
        let prompter = &self.prompter;
        if let Some(opened) = self
            .open
            .iter_mut()
            .find(|(archive, _)| path.starts_with(archive))
            .map(|(_, opened)| opened)
            .filter(|opened| !matches!(opened.state, State::Failed(_)))
        {
            opened.lock.unlocked(prompter);
            opened.remember_password(&self.unlocked);
        }
    }

    #[must_use]
    pub(in super::super) fn asks_in(&self, prompt: &str) -> bool {
        self.open.values().any(|opened| opened.lock.asks_in(prompt))
    }

    pub(in super::super) fn answered(
        &mut self,
        prompt: &str,
        text: String,
        jobs: &mut JoinSet<Done>,
    ) -> Vec<Waiting> {
        let Some((archive, opened)) = self
            .open
            .iter_mut()
            .find(|(_, opened)| opened.lock.asks_in(prompt))
        else {
            return Vec::new();
        };
        let archive = archive.clone();
        let waiting = opened.lock.answered(&self.prompter, text);
        if matches!(&opened.state, State::Failed(failure) if failure.code == ENCRYPTED) {
            self.read(&archive, jobs);
        }
        waiting
    }

    pub(in super::super) fn canceled(&mut self, prompt: &str) {
        let prompter = &self.prompter;
        if let Some(opened) = self
            .open
            .values_mut()
            .find(|opened| opened.lock.asks_in(prompt))
        {
            opened.lock.give_up(prompter, "No password was given");
        }
    }

    pub(in super::super) fn follow(
        &mut self,
        folder: PathBuf,
        generation: u64,
        inside: Inside,
        jobs: &mut JoinSet<Done>,
    ) {
        for opened in self.open.values_mut() {
            opened.folders.remove(&folder);
        }
        let fresh = !self.open.contains_key(&inside.archive);
        let opened = self
            .open
            .entry(inside.archive.clone())
            .or_insert_with(|| Opened {
                state: State::loading(),
                generation: 0,
                reading: None,
                folders: HashMap::new(),
                lock: Lock::default(),
                identity: None,
            });
        opened.folders.insert(folder, (inside.inner, generation));
        if fresh {
            self.read(&inside.archive, jobs);
        }
    }

    pub(in super::super) fn reread(
        &mut self,
        archive: &Path,
        happened: Happened,
        jobs: &mut JoinSet<Done>,
    ) {
        if !self.open.contains_key(archive) {
            return;
        }
        if rewrites(happened) {
            self.stale
                .extend(self.made.remove(archive).into_iter().flatten());
        }
        self.read(archive, jobs);
    }

    fn read(&mut self, archive: &Path, jobs: &mut JoinSet<Done>) {
        self.generations += 1;
        let generation = self.generations;
        let Some(opened) = self.open.get_mut(archive) else {
            return;
        };
        opened.generation = generation;
        opened.state = State::loading();
        opened.forget_password(&self.unlocked);
        let args = json!({"archive": wire_path(archive), "password": opened.lock.password});
        let called = Helper::spawn(helper_ops::program(), EXITS_WITH_THE_CALL)
            .and_then(|helper| helper.call("archives.list", args));
        let archive = archive.to_path_buf();
        opened.reading = Some(match called {
            Ok(call) => Reading {
                _reader: Some(StopsOnDrop(call.helper().clone())),
                step: jobs.spawn(next_step(archive, generation, call)),
            },
            Err(error) => Reading {
                _reader: None,
                step: jobs.spawn(async move {
                    Done::ArchiveStep {
                        archive,
                        generation,
                        step: Step::Listed(Err(unreadable(&error))),
                    }
                }),
            },
        });
    }

    pub(in super::super) fn stepped(
        &mut self,
        archive: PathBuf,
        generation: u64,
        step: Step,
        jobs: &mut JoinSet<Done>,
    ) -> bool {
        let Some(opened) = self
            .open
            .get_mut(&archive)
            .filter(|opened| opened.generation == generation)
        else {
            return false;
        };
        let state = std::mem::replace(&mut opened.state, State::loading());
        opened.state = match (state, step) {
            (
                State::Loading { mut index, .. },
                Step::Read {
                    format,
                    entries,
                    fraction,
                    call,
                },
            ) => {
                if index.format.is_empty() {
                    index.format = format;
                }
                index.add_all(&entries);
                let step = jobs.spawn(next_step(archive, generation, *call));
                if let Some(reading) = &mut opened.reading {
                    reading.step = step;
                }
                State::Loading { fraction, index }
            }
            (State::Loading { mut index, .. }, Step::Listed(Ok(mut done))) => {
                opened.reading = None;
                index.tool = rebuild::Tool::listed_in(&done);
                opened.identity = serde_json::from_value(done["identity"].take()).ok();
                if let Some(identity) = opened.identity {
                    retire_other_versions(&mut self.made, &mut self.stale, &archive, identity);
                }
                opened.lock.unlocked(&self.prompter);
                opened.remember_password(&self.unlocked);
                State::Ready(index)
            }
            (_, Step::Listed(Err(failure))) => {
                opened.reading = None;
                if failure.code == ENCRYPTED {
                    opened.lock.ask(&self.prompter, &archive, None);
                }
                State::Failed(failure)
            }
            (state, _) => state,
        };
        true
    }

    #[must_use]
    pub(in super::super) fn shown(
        &self,
        archive: &Path,
        mime: &MimeDb,
    ) -> Vec<(PathBuf, u64, Shown)> {
        let Some(opened) = self.open.get(archive) else {
            return Vec::new();
        };
        opened
            .folders
            .iter()
            .map(|(folder, (inner, generation))| {
                let listing = match &opened.state {
                    State::Loading { index, .. } => index.listing(inner, mime).map(Ok),
                    State::Ready(index) => Some(
                        index
                            .listing(inner, mime)
                            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound)),
                    ),
                    State::Failed(failure) => Some(Err(io::Error::other(failure.msg.clone()))),
                };
                let shown = Shown {
                    listing,
                    place: place_of(archive, &opened.state),
                };
                (folder.clone(), *generation, shown)
            })
            .collect()
    }

    pub(in super::super) fn keep_only(
        &mut self,
        still_open: impl Fn(&Path) -> bool,
    ) -> Vec<PathBuf> {
        let mut dropped = Vec::new();
        self.open.retain(|archive, opened| {
            opened.folders.retain(|folder, _| still_open(folder));
            if !opened.folders.is_empty() {
                return true;
            }
            opened
                .lock
                .give_up(&self.prompter, "The archive was closed");
            opened.forget_password(&self.unlocked);
            dropped.push(archive.clone());
            false
        });
        dropped
    }

    #[must_use]
    pub(in super::super) fn archives(&self) -> Vec<PathBuf> {
        self.open.keys().cloned().collect()
    }
}
