use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::end_note;
use super::job::{JobId, JobKind, Phase, Problem, Request, Settled, ShownPhase};
use super::job_life::Control;
use super::lane::Lane;
use super::progress::{Progress, Rate, Snapshot};
use super::summary::Active;
use super::undo::{UndoPlan, Undoable};
use crate::util::arrivals::Arrival;
use crate::util::wire_path::wire_path;

const PICKER_WINDOWS: &str = "picker-";
const SHOWN_SOURCES: usize = 3;
const SHOWN_PROBLEMS: usize = 50;
const SHOWN_LEFT_IN_BOTH: usize = 50;
const STALLED_AFTER: Duration = Duration::from_secs(15);
const SWEEPING: &str = "Its unfinished pieces are still being removed";
const REWRITTEN: &str = "The archive was already rewritten, so it isn't tried again";
const ALREADY_MADE: &str = "The archive was already made, so it isn't made again";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asks {
    Window,
    Nobody,
}

pub(super) struct Job {
    pub id: JobId,
    pub request: Request,
    pub lane: Option<Lane>,
    pub phase: Phase,
    pub paused: bool,
    pub forced: bool,
    pub waits_for: Option<JobId>,
    pub progress: Arc<Progress>,
    pub shown: Snapshot,
    pub scanned: bool,
    pub rate: Option<Rate>,
    pub clashes: usize,
    pub clash_msg: String,
    pub clash_rows: Vec<Value>,
    pub password_prompt: Option<(String, u64)>,
    pub asks: Asks,
    pub problems: Vec<Problem>,
    pub left_in_both: Vec<PathBuf>,
    pub started: f64,
    pub ended: Option<f64>,
    pub ended_at: Option<Instant>,
    pub control: Option<Control>,
    pub place: Option<PathBuf>,
    pub undoable: Vec<Undoable>,
    pub undoing: Option<Arc<UndoPlan>>,
    pub settled: HashMap<PathBuf, Settled>,
    pub unswept: Vec<PathBuf>,
}

impl Job {
    #[must_use]
    pub(super) fn new(id: JobId, request: Request, lane: Option<Lane>, started: f64) -> Job {
        Job {
            id,
            request,
            lane,
            phase: Phase::Queued,
            paused: false,
            forced: false,
            waits_for: None,
            progress: Arc::default(),
            shown: Snapshot::default(),
            scanned: false,
            rate: None,
            clashes: 0,
            clash_msg: String::new(),
            clash_rows: Vec::new(),
            password_prompt: None,
            asks: Asks::Window,
            problems: Vec::new(),
            left_in_both: Vec::new(),
            started,
            ended: None,
            ended_at: None,
            control: None,
            place: None,
            undoable: Vec::new(),
            undoing: None,
            settled: HashMap::new(),
            unswept: Vec::new(),
        }
    }

    #[must_use]
    pub(super) fn kept_until_dismissed(&self) -> bool {
        !self.shown_by_its_picker() && (!self.problems.is_empty() || !self.left_in_both.is_empty())
    }

    #[must_use]
    pub(super) fn shown_by_its_picker(&self) -> bool {
        self.request
            .window
            .as_deref()
            .is_some_and(|window| window.starts_with(PICKER_WINDOWS))
    }

    #[must_use]
    pub(super) fn can_retry(&self) -> bool {
        self.request.kind.reruns_after_a_failure()
            && self.phase.is_over()
            && self.phase != Phase::Interrupted
            && (self.phase == Phase::Failed || self.problems.iter().any(Problem::is_a_failure))
            && self.has_something_to_rerun()
    }

    #[must_use]
    pub(super) fn sweeping(&self) -> bool {
        !self.unswept.is_empty()
    }

    #[must_use]
    pub(super) fn can_continue(&self) -> bool {
        self.phase == Phase::Interrupted
            && self.request.kind.continues_after_a_restart()
            && !self.sweeping()
            && self.has_something_to_rerun()
    }

    #[must_use]
    pub(super) fn rerun(&self) -> Request {
        let sources: Vec<PathBuf> = self
            .request
            .sources
            .iter()
            .filter(|source| !self.finished(source))
            .cloned()
            .collect();
        let mut partly_landed: Vec<Settled> = self
            .settled
            .values()
            .filter(|settled| settled.troubled && settled.landed.is_some())
            .cloned()
            .collect();
        partly_landed.extend(
            self.request
                .partly_landed
                .iter()
                .filter(|earlier| !self.settled.contains_key(&earlier.source))
                .cloned(),
        );
        Request {
            sources,
            partly_landed,
            retrying: true,
            ..self.request.clone()
        }
    }

    fn finished(&self, source: &Path) -> bool {
        self.settled
            .get(source)
            .is_some_and(|settled| !settled.troubled)
    }

    fn has_something_to_rerun(&self) -> bool {
        if self.wrote_an_archive() {
            return false;
        }
        self.request.sources.is_empty()
            || self
                .request
                .sources
                .iter()
                .any(|source| !self.finished(source))
    }

    fn wrote_an_archive(&self) -> bool {
        matches!(self.request.kind, JobKind::ArchiveEdit | JobKind::Compress)
            && self
                .settled
                .values()
                .any(|settled| settled.landed.is_some())
    }

    #[must_use]
    pub(super) fn why_it_waits(&self) -> Option<&'static str> {
        if self.sweeping() {
            return Some(SWEEPING);
        }
        let failed = self.problems.iter().any(Problem::is_a_failure);
        (failed && self.wrote_an_archive()).then_some(match self.request.kind {
            JobKind::Compress => ALREADY_MADE,
            _ => REWRITTEN,
        })
    }

    fn actions(&self, shown: ShownPhase) -> &'static [&'static str] {
        match shown {
            ShownPhase::Queued if self.waits_for.is_some() => &["start_now", "cancel"],
            ShownPhase::Running => &["pause", "cancel"],
            ShownPhase::Paused => &["resume", "cancel"],
            ShownPhase::Interrupted if self.sweeping() => &[],
            ShownPhase::Interrupted if self.can_continue() => &["continue", "discard"],
            ShownPhase::Interrupted if self.request.kind.continues_after_a_restart() => {
                &["discard"]
            }
            _ if self.can_retry() => &["retry", "dismiss"],
            _ if self.phase.is_over() => &["dismiss"],
            _ => &["cancel"],
        }
    }

    #[must_use]
    pub(super) fn waits_for_the_user(&self) -> bool {
        self.phase.is_over() && (self.kept_until_dismissed() || self.phase == Phase::Interrupted)
    }

    #[must_use]
    pub(super) fn active(&self, now: Instant) -> Option<Active> {
        if self.phase.is_over() {
            return None;
        }
        let rate = self
            .rate
            .as_ref()
            .filter(|_| self.shown_phase(now) == ShownPhase::Running);
        Some(Active {
            into: self.into()?,
            place: self.place.clone(),
            bytes_done: self.shown.bytes_done,
            bytes_total: self.shown.totals.map(|totals| totals.bytes),
            fraction: self.shown.fraction(),
            rate: rate.and_then(Rate::bytes_per_second),
            asking: self.phase == Phase::Asking,
        })
    }

    #[must_use]
    pub(super) fn arrival(&self) -> Option<Arrival> {
        self.control.as_ref()?;
        let (arriving, fraction) = self.progress.arriving()?;
        Some(Arrival {
            folder: arriving.folder,
            name: arriving.name,
            job: self.id.to_string(),
            fraction: (fraction * 100.0).round() / 100.0,
            total: arriving.total,
            merging: arriving.merging,
        })
    }

    #[must_use]
    pub(super) fn shown_phase(&self, now: Instant) -> ShownPhase {
        match self.phase {
            Phase::Scanning | Phase::Running | Phase::Flushing if self.paused => ShownPhase::Paused,
            Phase::Running if self.is_stalled(now) => ShownPhase::Stalled,
            phase => ShownPhase::from(phase),
        }
    }

    fn is_stalled(&self, now: Instant) -> bool {
        self.rate
            .as_ref()
            .is_some_and(|rate| rate.idle_for(now) >= STALLED_AFTER)
    }

    pub(super) fn refresh(&mut self, now: Instant) {
        self.shown = self.progress.snapshot(self.scanned);
        if self.phase != Phase::Running || self.paused {
            return;
        }
        let bytes = self.shown.bytes_done;
        self.rate
            .get_or_insert_with(|| Rate::starting(now, bytes))
            .note(bytes, now);
    }

    #[must_use]
    pub(super) fn row(
        &self,
        now: Instant,
        undo: Option<&str>,
        forever: Option<(&str, usize)>,
    ) -> Value {
        let phase = self.shown_phase(now);
        let totals = self.shown.totals;
        let moving = phase == ShownPhase::Running;
        let rate = self.rate.as_ref().filter(|_| moving);
        let eta = rate.zip(totals).and_then(|(rate, totals)| {
            rate.eta(totals.bytes.saturating_sub(self.shown.bytes_done), now)
        });
        let ask = (phase == ShownPhase::Asking)
            .then(|| json!({"kind": "clashes", "count": self.clashes, "msg": self.clash_msg}));
        json!({
            "id": self.id.to_string(),
            "kind": self.request.kind,
            "phase": phase,
            "window": self.request.window,
            "from": self.request.sources.first().and_then(|source| source.parent()).map(wire_path),
            "into": self.into().map(|into| wire_path(&into).into_owned()),
            "sources": self.request.sources.iter().take(SHOWN_SOURCES).map(|source| wire_path(source)).collect::<Vec<_>>(),
            "source_count": self.request.sources.len(),
            "current": self.shown.current.as_ref().filter(|_| !self.phase.is_over()),
            "items_done": self.shown.items_done,
            "items_total": totals.map(|totals| totals.items),
            "bytes_done": self.shown.bytes_done,
            "bytes_total": totals.map(|totals| totals.bytes),
            "fraction": self.shown.fraction(),
            "rate": rate.and_then(Rate::bytes_per_second).map(f64::round),
            "eta": eta.map(|eta| eta.as_secs_f64().round()),
            "waits_for": self.waits_for.filter(|_| phase == ShownPhase::Queued).map(|job| job.to_string()),
            "ask": ask,
            "actions": self.actions(phase),
            "outcome": end_note::outcome(self),
            "problems": &self.problems[..self.problems.len().min(SHOWN_PROBLEMS)],
            "problems_more": self.problems.len().saturating_sub(SHOWN_PROBLEMS),
            "trashless": forever.map_or(0, |(_, count)| count),
            "left_in_both": self.left_in_both.iter().take(SHOWN_LEFT_IN_BOTH).map(|path| wire_path(path)).collect::<Vec<_>>(),
            "undo": undo,
            "forever": forever.map(|(token, _)| token),
            "started": self.started,
            "ended": self.ended,
        })
    }

    fn into(&self) -> Option<PathBuf> {
        self.request
            .into
            .clone()
            .or_else(|| self.restoring_into())
            .or_else(|| {
                self.request
                    .sources
                    .first()
                    .and_then(|source| source.parent())
                    .map(PathBuf::from)
            })
    }

    fn restoring_into(&self) -> Option<PathBuf> {
        if self.request.kind != JobKind::Restore {
            return None;
        }
        self.clash_rows
            .iter()
            .filter_map(|row| row["into_path"].as_str())
            .filter_map(|path| Path::new(path).parent())
            .map(Path::to_path_buf)
            .reduce(|shared, folder| common_ancestor(&shared, &folder))
    }
}

fn common_ancestor(a: &Path, b: &Path) -> PathBuf {
    a.components()
        .zip(b.components())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x)
        .collect()
}
