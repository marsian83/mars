use mars_install_proto::RepairJob;
use mars_install_proto::RepairTask;
use mars_install_proto::RepairTaskStatus;
use mars_install_proto::Request;

use super::finish::failure_line;
use super::repair::Restart;
use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Row;
use crate::draw::Tone;
use crate::input::Key;
use crate::words;
use crate::words::finish;
use crate::words::keys;
use crate::words::progress;
use crate::words::repair;

impl Flow {
    fn repair_task(&self) -> Option<&RepairTask> {
        self.repair_state()?.task.as_ref()
    }

    #[must_use]
    pub(in crate::app) fn repair_task_running(&self) -> bool {
        self.repair_task()
            .is_some_and(|task| matches!(task.status, RepairTaskStatus::Running { .. }))
    }

    fn repair_task_failed(&self) -> bool {
        self.repair_task()
            .is_some_and(|task| matches!(task.status, RepairTaskStatus::Failed { .. }))
    }

    fn repair_task_done(&self) -> bool {
        self.repair_task()
            .is_some_and(|task| task.status == RepairTaskStatus::Done)
    }

    pub(in crate::app) fn restart_after_undo(&mut self) {
        if self.repair_task_done() && self.repair.restart == Restart::WhenDone {
            self.ask_restart();
        }
    }

    pub(in crate::app) fn repair_task_key(&mut self, key: &Key) {
        if self.log_pick.picking {
            self.pick_log_target(key);
            return;
        }
        if matches!(key, Key::Char('s' | 'S')) && self.repair_task_failed() {
            self.start_saving_log();
        }
    }

    pub(in crate::app) fn repair_task_proceed(&mut self) {
        if self.repair_task_done() && self.repair.restart != Restart::Asked {
            self.ask_restart();
        }
    }

    fn ask_restart(&mut self) {
        self.repair.restart = Restart::Asked;
        self.send(Request::Restart, Pending::Restart);
    }

    #[must_use]
    pub(in crate::app) fn repair_task_page(&self) -> Page {
        let Some(task) = self.repair_task() else {
            return Page::default();
        };
        match &task.status {
            RepairTaskStatus::Running { progress: so_far } => {
                let said = so_far.map_or_else(String::new, |done| {
                    format!("  {}", progress::percent(done.done, done.total))
                });
                Page {
                    title: words::job_running(task.job).to_owned(),
                    rows: vec![Row::text(
                        &format!("{} {}{said}", self.spinner(), repair::TASK_WAIT),
                        Tone::Plain,
                    )],
                    ..Page::default()
                }
            }
            RepairTaskStatus::Done => self.repair_done_page(task.job),
            RepairTaskStatus::Failed { failure } => {
                let (rows, hints) = if self.log_pick.picking {
                    (
                        self.log_target_rows(),
                        vec![Hint::new(keys::ENTER, finish::SAVE_LOG)],
                    )
                } else {
                    (
                        Vec::new(),
                        vec![Hint::new(keys::SAVE_LOG, finish::SAVE_LOG)],
                    )
                };
                Page {
                    title: words::job_failed(task.job).to_owned(),
                    line: failure_line(failure),
                    rows,
                    hints,
                    ..Page::default()
                }
            }
        }
    }

    fn repair_done_page(&self, job: RepairJob) -> Page {
        let (line, next) = if self.repair.restart == Restart::Asked {
            (repair::RESTARTING, None)
        } else {
            (
                words::job_done_line(job),
                Some(Hint::new(keys::ENTER, repair::RESTART)),
            )
        };
        Page {
            title: words::job_done(job).to_owned(),
            line: line.to_owned(),
            next,
            ..Page::default()
        }
    }
}
