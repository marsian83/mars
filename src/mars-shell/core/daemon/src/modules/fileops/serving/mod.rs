mod admitting;
mod making;
mod prompts;
mod rerunning;
mod undo_jobs;
mod verbs;

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::super::files::archive::unlocked::Unlocked;
use super::super::files::renaming::ShownPlans;
use super::super::files::trash::InfoFileRoom;
use super::admission::{Admission, Hung, StuckTops};
use super::clash_list::TOPIC_FAMILY;
use super::commands;
use super::end_note;
use super::helped_job;
use super::job::{JobId, Phase, Problem, Request};
use super::job_life::Starting;
use super::job_row::{Asks, Job};
use super::journal;
use super::lane::{self, Waiting};
use super::summary;
use super::undo::{UndoBook, Undoable};
use super::work::{End, Note};
use super::{FileOps, SUMMARY, TOPIC};
use crate::mailbox::{CmdError, Reply};
use crate::module::Ctx;
use crate::util::arrivals::ArrivalBoard;
use crate::util::news::News;
use crate::util::sleep_until;
use crate::util::wire_path::wire_path;
use making::Making;

const TICK: Duration = Duration::from_millis(250);
const FORGET_AFTER: Duration = Duration::from_mins(10);

enum Finished {
    Admitted {
        reply: Reply,
        admitted: Box<Admission>,
        reused: Option<JobId>,
    },
    Answered,
    Unstuck(Vec<PathBuf>),
    Swept {
        id: JobId,
        problems: Vec<Problem>,
    },
    Edit {
        reply: Reply,
        request: Box<Request>,
    },
    Made {
        reply: Reply,
        made: Result<Box<commands::Made>, CmdError>,
        hung: Option<Box<Hung<Making>>>,
    },
}

pub(super) struct Serving {
    ctx: Ctx,
    jobs: Vec<Job>,
    last_id: u64,
    notes: UnboundedSender<(JobId, Note)>,
    noted: UnboundedReceiver<(JobId, Note)>,
    pending: JoinSet<Finished>,
    tick_at: Option<Instant>,
    arrivals: ArrivalBoard,
    trash_news: News,
    job_news: News,
    shown_plans: ShownPlans,
    unlocked: Unlocked,
    info_files: InfoFileRoom,
    undo: UndoBook,
    stuck: StuckTops,
    journal_folder: PathBuf,
    readmitting: HashSet<JobId>,
    clash_lists: HashSet<String>,
}

impl Serving {
    #[must_use]
    pub(super) fn new(ctx: Ctx, shared: FileOps) -> Serving {
        let FileOps {
            arrivals,
            unlocked,
            trash_news,
            job_news,
            shown_plans,
        } = shared;
        let (notes, noted) = tokio::sync::mpsc::unbounded_channel();
        Serving {
            ctx,
            jobs: Vec::new(),
            last_id: 0,
            notes,
            noted,
            pending: JoinSet::new(),
            tick_at: None,
            arrivals,
            unlocked,
            info_files: InfoFileRoom::default(),
            trash_news,
            job_news,
            shown_plans,
            undo: UndoBook::default(),
            stuck: StuckTops::default(),
            journal_folder: journal::folder(),
            readmitting: HashSet::new(),
            clash_lists: HashSet::new(),
        }
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let folder = self.journal_folder.clone();
        let cut_off = tokio::task::spawn_blocking(move || journal::cut_off_jobs(&folder)).await?;
        for cut in &cut_off {
            let folders = cut.parts_on_mounts.clone();
            if !folders.is_empty() {
                let (id, journal) = (cut.id, cut.journal.clone());
                self.pending.spawn(async move {
                    let sweep = helped_job::remove_parts(id, folders.clone());
                    let swept = helped_job::swept_safely(folders, sweep).await;
                    if swept.answered {
                        tokio::fs::remove_file(journal).await.ok();
                    }
                    Finished::Swept {
                        id,
                        problems: swept.problems,
                    }
                });
            }
        }
        self.interrupted(cut_off);
        self.publish();
        loop {
            let forget_at = self.forget_at();
            let shown_on_the_tick = tokio::select! {
                cmd = self.ctx.cmd() => {
                    self.answer(cmd);
                    false
                }
                Some((job, note)) = self.noted.recv() => self.note(job, note),
                Some(done) = self.pending.join_next(), if !self.pending.is_empty() => {
                    match done {
                        Ok(finished) => self.finished(finished),
                        Err(error) => log::error!("a fileops task ended early: {error}"),
                    }
                    false
                }
                () = sleep_until(self.tick_at) => {
                    self.tick();
                    false
                }
                () = sleep_until(forget_at) => {
                    self.forget();
                    false
                }
            };
            if shown_on_the_tick && self.tick_at.is_some() {
                continue;
            }
            self.start_ready();
            self.keep_undo();
            self.publish();
            self.settle_tick();
        }
    }

    fn finished(&mut self, finished: Finished) {
        match finished {
            Finished::Admitted {
                reply,
                admitted,
                reused,
            } => self.admitted(reply, *admitted, reused),
            Finished::Answered => {}
            Finished::Unstuck(tops) => self.stuck.answered(&tops),
            Finished::Swept { id, problems } => {
                if let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) {
                    job.unswept.clear();
                    job.problems.extend(problems);
                }
            }
            Finished::Edit { reply, request } => self.check(*request, reply, None),
            Finished::Made { reply, made, hung } => {
                if let Some(hung) = hung {
                    self.held_until_answered(*hung);
                }
                self.answer_made(reply, made.map(|made| *made));
            }
        }
    }

    fn note(&mut self, id: JobId, note: Note) -> bool {
        let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) else {
            return true;
        };
        if job.asks == Asks::Nobody && matches!(note, Note::Asking { .. } | Note::Password { .. }) {
            job.cancel();
            return false;
        }
        let shown_on_the_tick = matches!(
            note,
            Note::Problem(_)
                | Note::LeftInBoth(_)
                | Note::Undoable(_)
                | Note::Answered(_)
                | Note::SettledClash(_)
        );
        let lists_change = matches!(note, Note::Asking { .. } | Note::Ended(_));
        match note {
            Note::Entered(phase) => job.enter(phase),
            Note::Asking { clashes, msg, rows } => job.ask(clashes, msg, rows),
            Note::Problem(problem) => job.problems.push(problem),
            Note::LeftInBoth(path) => job.left_in_both.push(path),
            Note::Undoable(item) => job.undoable.push(item),
            Note::Answered(scan) => job.request.answered.push(scan),
            Note::SettledClash(clash) => job.request.settled_clashes.push(clash),
            Note::Settled(settled) => {
                job.settled.insert(settled.source.clone(), settled);
            }
            Note::Password { archive } => {
                prompts::ask_password(job, &prompts::prompter(&self.ctx), &archive);
            }
            Note::PasswordTaken => prompts::close_prompt(job, &prompts::prompter(&self.ctx)),
            Note::Ended(end) => self.job_ended(id, end),
        }
        if lists_change {
            self.publish_clashes(id);
        }
        shown_on_the_tick
    }

    fn job_ended(&mut self, id: JobId, end: End) {
        let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) else {
            return;
        };
        prompts::close_prompt(job, &prompts::prompter(&self.ctx));
        if job.request.kind.reaches_into_trashes() {
            self.trash_news.tell();
        }
        self.job_news.tell();
        let placed = placed_by(job);
        job.end(end);
        let revealed = job.request.reveal && job.phase == Phase::Done && !placed.is_empty();
        let note = end_note::note_of(job);
        self.post_end_note(note);
        if revealed {
            let items = json!({"items": placed, "in_open_window": true});
            self.ctx.hub.tell("explorer", "explorer.show", items);
        }
    }

    fn follow_clashes(&mut self, verb: &str, args: &Value) {
        let topic = args["topic"].as_str().unwrap_or_default();
        let Some(id) = topic.strip_prefix(TOPIC_FAMILY) else {
            return;
        };
        if verb == "topic.close" {
            self.clash_lists.remove(topic);
            return;
        }
        self.clash_lists.insert(topic.to_string());
        match id.parse() {
            Ok(id) => self.publish_clashes(id),
            Err(_) => self.ctx.list(topic, Vec::new()),
        }
    }

    fn publish_clashes(&self, id: JobId) {
        let topic = format!("{TOPIC_FAMILY}{id}");
        if !self.clash_lists.contains(&topic) {
            return;
        }
        let rows = self
            .jobs
            .iter()
            .find(|job| job.id == id && job.phase == Phase::Asking)
            .map(|job| job.clash_rows.clone())
            .unwrap_or_default();
        self.ctx.list(&topic, rows);
    }

    fn tick(&mut self) {
        let now = Instant::now().into_std();
        for job in self.jobs.iter_mut().filter(|job| job.control.is_some()) {
            job.refresh(now);
        }
    }

    fn settle_tick(&mut self) {
        let ticking = self
            .jobs
            .iter()
            .any(|job| job.control.is_some() && !job.paused && job.phase != Phase::Asking);
        self.tick_at = match (ticking, self.tick_at) {
            (false, _) => None,
            (true, Some(at)) if at > Instant::now() => Some(at),
            (true, _) => Some(Instant::now() + TICK),
        };
    }

    fn forget_at(&self) -> Option<Instant> {
        let rows = self
            .jobs
            .iter()
            .filter(|job| !job.kept_until_dismissed())
            .filter_map(|job| job.ended_at)
            .min()
            .map(|ended| Instant::from_std(ended) + FORGET_AFTER);
        rows.into_iter().chain(self.undo.next_expiry()).min()
    }

    fn forget(&mut self) {
        self.undo.forget_expired(Instant::now());
        let now = Instant::now().into_std();
        self.jobs.retain(|job| {
            job.kept_until_dismissed()
                || job.sweeping()
                || job.ended_at.is_none_or(|ended| now < ended + FORGET_AFTER)
        });
    }

    fn start_ready(&mut self) {
        let waiting: Vec<Waiting> = self
            .jobs
            .iter()
            .map(|job| Waiting {
                id: job.id,
                lane: job.lane,
                phase: job.phase,
                forced: job.forced,
            })
            .collect();
        let decision = lane::decide(&waiting);
        for (id, holder) in decision.waits {
            if let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) {
                job.waits_for = Some(holder);
            }
        }
        let starting = Starting {
            notes: &self.notes,
            journal_folder: &self.journal_folder,
            unlocked: &self.unlocked,
            info_files: &self.info_files,
        };
        let mut ended_at_start = Vec::new();
        for id in decision.start {
            if let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) {
                job.start(&starting);
                ended_at_start.push(end_note::note_of(job));
            }
        }
        for note in ended_at_start {
            self.post_end_note(note);
        }
    }

    fn post_end_note(&self, note: Option<Value>) {
        if let Some(note) = note {
            self.ctx.hub.tell("notify", "notify.post", note);
        }
    }

    fn withdraw_end_note(&self, id: JobId) {
        let key = end_note::key_of(id);
        self.ctx
            .hub
            .tell("notify", "notify.withdraw", json!({ "key": key }));
    }

    fn end_note_answered(&self, args: &Value) {
        if end_note::asks_to_show(args) {
            self.ctx
                .event("ui", "ui.open", json!({ "panel": "fileops", "args": [] }));
        }
    }

    fn publish(&self) {
        let at = Instant::now();
        let now = at.into_std();
        let rows = self
            .jobs
            .iter()
            .rev()
            .map(|job| {
                let forever = self.undo.forever_of(job.id, at);
                job.row(now, self.undo.token_of(job.id, at), forever)
            })
            .collect();
        self.ctx.list(TOPIC, rows);
        let active: Vec<_> = self.jobs.iter().filter_map(|job| job.active(now)).collect();
        let troubled = self
            .jobs
            .iter()
            .filter(|job| job.waits_for_the_user())
            .count();
        self.ctx.state(SUMMARY, summary::summary(&active, troubled));
        self.arrivals
            .set(self.jobs.iter().filter_map(Job::arrival).collect());
    }
}

fn placed_by(job: &Job) -> Vec<String> {
    job.undoable
        .iter()
        .filter_map(|item| match item {
            Undoable::Placed { now_at, .. } => Some(wire_path(now_at).into_owned()),
            _ => None,
        })
        .collect()
}
