use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::runtime::Handle;
use tokio::sync::mpsc::UnboundedSender;

use super::super::files::archive::unlocked::Unlocked;
use super::super::files::mime::MimeDb;
#[cfg(test)]
use super::super::files::trash::TrashPlace;
use super::super::files::trash::{self, InfoFileRoom, MountTable, Trashed, Untrashable, Usable};
use super::answered::AnsweredScan;
use super::clash_list::{self, Answers, Clash};
use super::info_ahead::InfoAhead;
use super::job::{
    Answer, ClashAnswer, Halt, ItemError, JobId, LandedAs, Phase, Problem, ProblemCode, Request,
    Settled, SettledClash,
};
use super::journal::{self, Journal};
use super::progress::Progress;
use super::undo::{UndoPlan, Undoable};
use crate::util::fingerprint::Fingerprint;
use crate::util::jobs::{PauseGate, StopFlag};
use crate::util::send_if_listening;
use crate::util::wire_path;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Note {
    Entered(Phase),
    Asking {
        clashes: usize,
        msg: String,
        rows: Vec<Value>,
    },
    Problem(Problem),
    LeftInBoth(#[serde(with = "wire_path::one")] PathBuf),
    Undoable(Undoable),
    Answered(AnsweredScan),
    SettledClash(SettledClash),
    Settled(Settled),
    Password {
        #[serde(with = "wire_path::one")]
        archive: PathBuf,
    },
    PasswordTaken,
    Ended(End),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum End {
    Done,
    Halted(Halt),
}

pub(super) struct Work {
    pub id: JobId,
    pub request: Request,
    pub progress: Arc<Progress>,
    stop: StopFlag,
    pause: PauseGate,
    answers: Receiver<Answer>,
    notes: UnboundedSender<(JobId, Note)>,
    problems: Cell<usize>,
    failures: Cell<usize>,
    journaling: Option<(PathBuf, f64)>,
    journal: RefCell<Option<Journal>>,
    pub undoing: Option<Arc<UndoPlan>>,
    pub runtime: Option<Handle>,
    pub unlocked: Unlocked,
    pub info_files: InfoFileRoom,
    pub info_ahead: InfoAhead,
    mounts: OnceCell<MountTable>,
    chosen: OnceCell<HashMap<PathBuf, Fingerprint>>,
    #[cfg(test)]
    trashes_into: Option<TrashPlaceOf>,
    #[cfg(test)]
    at_trash_step: Option<Box<dyn Fn() + Send>>,
}

#[cfg(test)]
type TrashPlaceOf = Box<dyn Fn(&Path) -> TrashPlace + Send>;

pub(super) struct Controls {
    pub stop: StopFlag,
    pub pause: PauseGate,
    pub answers: Receiver<Answer>,
    pub notes: UnboundedSender<(JobId, Note)>,
}

impl Work {
    #[must_use]
    pub(super) fn new(
        id: JobId,
        request: Request,
        progress: Arc<Progress>,
        controls: Controls,
    ) -> Work {
        Work {
            id,
            request,
            progress,
            stop: controls.stop,
            pause: controls.pause,
            answers: controls.answers,
            notes: controls.notes,
            problems: Cell::new(0),
            failures: Cell::new(0),
            journaling: None,
            journal: RefCell::new(None),
            undoing: None,
            runtime: None,
            unlocked: Unlocked::default(),
            info_files: InfoFileRoom::default(),
            info_ahead: InfoAhead::default(),
            mounts: OnceCell::new(),
            chosen: OnceCell::new(),
            #[cfg(test)]
            trashes_into: None,
            #[cfg(test)]
            at_trash_step: None,
        }
    }

    #[must_use]
    pub(super) fn with_runtime(mut self, runtime: Handle) -> Work {
        self.runtime = Some(runtime);
        self
    }

    #[must_use]
    pub(super) fn unlocking_with(mut self, unlocked: Unlocked) -> Work {
        self.unlocked = unlocked;
        self
    }

    #[must_use]
    pub(super) fn sharing_info_files(mut self, info_files: InfoFileRoom) -> Work {
        self.info_files = info_files;
        self
    }

    #[must_use]
    pub(super) fn for_job(
        mut self,
        journal: Option<(PathBuf, f64)>,
        undoing: Option<Arc<UndoPlan>>,
    ) -> Work {
        self.journaling = journal;
        self.undoing = undoing;
        self
    }

    #[cfg(test)]
    #[must_use]
    pub(super) fn trashing_into(self, place: TrashPlace) -> Work {
        self.trashing_each_into(move |_| place.clone())
    }

    #[cfg(test)]
    #[must_use]
    pub(super) fn trashing_each_into(
        mut self,
        place_of: impl Fn(&Path) -> TrashPlace + Send + 'static,
    ) -> Work {
        self.trashes_into = Some(Box::new(place_of));
        self
    }

    #[cfg(test)]
    #[must_use]
    pub(super) fn with_cached_mounts(self, table: MountTable) -> Work {
        self.mounts.get_or_init(|| table);
        self
    }

    #[cfg(test)]
    #[must_use]
    pub(super) fn calling_at_trash_step(mut self, hook: impl Fn() + Send + 'static) -> Work {
        self.at_trash_step = Some(Box::new(hook));
        self
    }

    #[cfg(test)]
    #[must_use]
    pub(super) fn pause_gate(&self) -> PauseGate {
        self.pause.clone()
    }

    pub(super) fn print_of_chosen(&self, source: &Path) -> Option<&Fingerprint> {
        let chosen = self.chosen.get_or_init(|| {
            let prints = self.request.prints.iter().rev();
            prints
                .map(|chosen| (chosen.source.clone(), chosen.print))
                .collect()
        });
        chosen.get(source)
    }

    pub(super) fn usable_trash(&self, path: &Path) -> Result<Usable, Untrashable> {
        self.usable_trash_in(&fresh_mount_table()?, path)
    }

    #[cfg_attr(
        not(test),
        expect(clippy::unused_self, reason = "tests pin the Trash place on the job")
    )]
    pub(super) fn usable_trash_in(
        &self,
        table: &MountTable,
        path: &Path,
    ) -> Result<Usable, Untrashable> {
        #[cfg(test)]
        if let Some(place_of) = &self.trashes_into {
            return trash::usable_in(place_of(path), path);
        }
        trash::usable_place(path, table)
    }

    #[cfg_attr(
        not(test),
        expect(clippy::unused_self, reason = "tests watch the trash step on the job")
    )]
    pub(super) fn trashed(&self, original: &Path, usable: &Usable) -> io::Result<Trashed> {
        #[cfg(test)]
        if let Some(hook) = &self.at_trash_step {
            hook();
        }
        trash::trashed(original, usable)
    }

    pub(super) fn with_mount_table<T>(&self, reading: impl FnOnce(&MountTable) -> T) -> T {
        match self.mount_table() {
            Ok(table) => reading(table),
            Err(_) => reading(&MountTable::read()),
        }
    }

    fn mount_table(&self) -> io::Result<&MountTable> {
        if let Some(table) = self.mounts.get() {
            return Ok(table);
        }
        let table = fresh_mount_table()?;
        Ok(self.mounts.get_or_init(|| table))
    }

    pub(super) fn begin_journal(&self) {
        let Some((folder, started)) = &self.journaling else {
            return;
        };
        for problem in journal::earlier_run_swept(folder, self.id, self.request.kind) {
            self.send(Note::Problem(problem));
        }
        match Journal::begin(folder, self.id, &self.request, *started) {
            Ok(journal) => *self.journal.borrow_mut() = Some(journal),
            Err(error) => self.journal_failed(&error),
        }
    }

    pub(super) fn journal_finished(&self, source: &Path) {
        self.journal_write(|journal| journal.finished(source));
    }

    pub(super) fn settled(&self, source: &Path, failures_before: usize, landed: Option<LandedAs>) {
        self.settle(source, self.failure_count() != failures_before, landed);
    }

    pub(super) fn landed_then_halted(&self, source: &Path, landed: LandedAs) {
        self.settle(source, true, Some(landed));
    }

    fn settle(&self, source: &Path, troubled: bool, landed: Option<LandedAs>) {
        self.journal_finished(source);
        self.send(Note::Settled(Settled {
            source: source.to_path_buf(),
            troubled,
            landed,
        }));
    }

    pub(super) fn journal_temp_folder(&self, folder: &Path) {
        self.journal_write(|journal| journal.temp_folder(folder));
    }

    pub(super) fn journal_aside_folder(&self, folder: &Path) {
        self.journal_write(|journal| journal.aside_folder(folder));
    }

    pub(super) fn journal_replacing(&self, target: &Path) {
        self.journal_write(|journal| journal.replacing(target));
    }

    pub(super) fn journal_replaced(&self) {
        self.journal_write(Journal::replaced);
    }

    pub(super) fn end_journal(&self) {
        if let Some(journal) = self.journal.borrow_mut().take()
            && let Err(error) = journal.end()
        {
            self.journal_failed(&error);
        }
    }

    fn journal_write(&self, write: impl FnOnce(&mut Journal) -> io::Result<()>) {
        let mut journal = self.journal.borrow_mut();
        let Some(open) = journal.as_mut() else {
            return;
        };
        if let Err(error) = write(open) {
            *journal = None;
            drop(journal);
            self.journal_failed(&error);
        }
    }

    fn journal_failed(&self, error: &io::Error) {
        let folder = self.journaling.as_ref().map(|(folder, _)| folder.as_path());
        self.send(Note::Problem(Problem {
            path: folder.unwrap_or(Path::new("/")).to_path_buf(),
            code: ProblemCode::Failed,
            msg: format!("Its progress can't be kept for a restart: {error}"),
        }));
    }

    pub(super) fn undoable(&self, item: Undoable) {
        self.send(Note::Undoable(item));
    }

    pub(super) fn checkpoint(&self) -> Result<(), Halt> {
        self.info_ahead.give_up_when_old();
        if self.is_held_up() {
            self.info_ahead.let_go();
            self.pause.wait_while_paused(&self.stop);
        }
        if self.stop.is_set() {
            return Err(Halt::Canceled);
        }
        Ok(())
    }

    #[must_use]
    pub(super) fn is_held_up(&self) -> bool {
        self.pause.is_paused() || self.stop.is_set()
    }

    pub(super) fn hold_up(&self) -> impl Fn() -> bool + Sync + use<> {
        let (pause, stop) = (self.pause.clone(), self.stop.clone());
        move || pause.is_paused() || stop.is_set()
    }

    pub(super) fn enter(&self, phase: Phase) {
        self.send(Note::Entered(phase));
    }

    pub(super) fn end(&self, end: End) {
        self.send(Note::Ended(end));
    }

    pub(super) fn answers_to(
        &self,
        about: &Path,
        clashes: &[Clash],
        as_shown: impl Fn(&Clash) -> Clash,
    ) -> Result<Answers, Halt> {
        let earlier = (self.request.answered.iter()).find(|scan| scan.about == about);
        if let Some(earlier) = earlier {
            return Ok(Answers::each(clashes, earlier.ticks_again(clashes)));
        }
        let is_ours = |clash: &Clash| self.request.retrying && clash.landed_already();
        let open: Vec<&Clash> = clashes.iter().filter(|clash| !is_ours(clash)).collect();
        let ticks = match self.request.on_clash {
            Some(answer) => vec![answer; open.len()],
            None if open.is_empty() => Vec::new(),
            None => self.asked(&open.iter().copied().map(as_shown).collect::<Vec<_>>())?,
        };
        let scan = AnsweredScan::new(about, &open, &ticks);
        self.journal_write(|journal| journal.answered(&scan));
        self.send(Note::Answered(scan));
        let mut ticks = ticks.into_iter();
        let all = clashes.iter().map(|clash| {
            if is_ours(clash) {
                Some(ClashAnswer::Skip)
            } else {
                ticks.next()
            }
        });
        Ok(Answers::each(clashes, all))
    }

    pub(super) fn settled_clash(&self, clash: SettledClash) {
        self.journal_write(|journal| journal.settled_clash(&clash));
        self.send(Note::SettledClash(clash));
    }

    fn asked(&self, shown: &[Clash]) -> Result<Vec<ClashAnswer>, Halt> {
        self.send(Note::Asking {
            clashes: shown.len(),
            msg: clash_list::ask_message(shown),
            rows: clash_list::rows(shown, &MimeDb::installed()),
        });
        loop {
            let answer = self.answers.recv().map_err(|_| Halt::Canceled)?;
            self.checkpoint()?;
            match answer {
                Answer::All(answer) => return Ok(vec![answer; shown.len()]),
                Answer::Each(ticks) => return Ok(ticks),
                Answer::Password(_) => {}
            }
        }
    }

    pub(super) fn password(&self, archive: &Path) -> Result<Option<String>, Halt> {
        self.send(Note::Password {
            archive: archive.to_path_buf(),
        });
        loop {
            match self.answers.recv().map_err(|_| Halt::Canceled)? {
                Answer::Password(text) => {
                    self.checkpoint()?;
                    return Ok(text);
                }
                Answer::All(_) | Answer::Each(_) => {}
            }
        }
    }

    pub(super) fn password_taken(&self) {
        self.send(Note::PasswordTaken);
    }

    pub(super) fn problem(&self, path: &Path, code: ProblemCode, msg: String) {
        let problem = Problem {
            path: path.to_path_buf(),
            code,
            msg,
        };
        self.problems.set(self.problems.get() + 1);
        if problem.is_a_failure() {
            self.failures.set(self.failures.get() + 1);
        }
        self.send(Note::Problem(problem));
    }

    pub(super) fn noted(&self, path: &Path, outcome: Result<(), ItemError>) -> Result<(), Halt> {
        match outcome {
            Ok(()) => Ok(()),
            Err(ItemError::Halt(halt)) => Err(halt),
            Err(ItemError::Problem { code, error }) => {
                self.problem(path, code, error.to_string());
                Ok(())
            }
        }
    }

    #[must_use]
    pub(super) fn problem_count(&self) -> usize {
        self.problems.get()
    }

    #[must_use]
    pub(super) fn failure_count(&self) -> usize {
        self.failures.get()
    }

    pub(super) fn left_in_both(&self, path: &Path) {
        self.send(Note::LeftInBoth(path.to_path_buf()));
    }

    fn send(&self, note: Note) {
        send_if_listening(&self.notes, (self.id, note));
    }
}

fn fresh_mount_table() -> io::Result<MountTable> {
    MountTable::try_read()
        .map_err(|error| io::Error::other(format!("its drive can't be looked up ({error})")))
}
