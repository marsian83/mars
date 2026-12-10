use jiff::Timestamp;
use mars_install_proto::RepairAction;
use mars_install_proto::Request;
use mars_install_proto::UndoPoint;
use mars_install_proto::UndoWhen;

use super::finish::failure_line;
use super::finish::label_row;
use super::repair::choice_row;
use super::repair::moved_by;
use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::app::step::Step;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Para;
use crate::draw::Row;
use crate::draw::Tone;
use crate::format;
use crate::input::Key;
use crate::words;
use crate::words::finish;
use crate::words::keys;
use crate::words::repair;

const SWITCH_ON: &str = "[x] ";
const SWITCH_OFF: &str = "[ ] ";
const SWITCH_INDENT: u16 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RepairChoice {
    FixStartup,
    Undo,
    Reinstall,
    Terminal,
    SaveLog,
}

impl RepairChoice {
    const ALL: [Self; 5] = [
        Self::FixStartup,
        Self::Undo,
        Self::Reinstall,
        Self::Terminal,
        Self::SaveLog,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::FixStartup => repair::FIX,
            Self::Undo => repair::UNDO,
            Self::Reinstall => repair::REINSTALL,
            Self::Terminal => repair::TERMINAL,
            Self::SaveLog => repair::SAVE_LOG,
        }
    }

    fn sub(self) -> &'static str {
        match self {
            Self::FixStartup => repair::FIX_SUB,
            Self::Undo => repair::UNDO_SUB,
            Self::Reinstall => repair::REINSTALL_SUB,
            Self::Terminal => repair::TERMINAL_SUB,
            Self::SaveLog => repair::SAVE_LOG_SUB,
        }
    }

    fn next(self) -> &'static str {
        match self {
            Self::FixStartup => repair::FIX,
            Self::Undo | Self::Reinstall => words::common::NEXT,
            Self::Terminal => repair::OPEN_TERMINAL,
            Self::SaveLog => repair::SAVE_LOG,
        }
    }

    fn writes(self) -> bool {
        self != Self::SaveLog
    }
}

impl Flow {
    fn hibernated(&self) -> bool {
        self.unlocked_mars().is_some_and(|mars| mars.hibernated)
    }

    fn repair_choices(&self) -> Vec<RepairChoice> {
        let hibernated = self.hibernated();
        RepairChoice::ALL
            .into_iter()
            .filter(|choice| !hibernated || !choice.writes())
            .collect()
    }

    fn repair_choice(&self) -> Option<RepairChoice> {
        let choices = self.repair_choices();
        choices
            .get(self.repair.action_at.min(choices.len().saturating_sub(1)))
            .copied()
    }

    fn undo_points(&self) -> &[UndoPoint] {
        self.unlocked_mars()
            .map_or(&[], |mars| mars.undo_points.as_slice())
    }

    pub(in crate::app) fn repair_actions_key(&mut self, key: &Key) {
        if self.log_pick.picking {
            self.pick_log_target(key);
            return;
        }
        if matches!(key, Key::Char('l' | 'L')) {
            self.leave_repair();
            return;
        }
        let Some(by) = moved_by(key) else {
            return;
        };
        let last = self.repair_choices().len().saturating_sub(1);
        self.repair.action_at = self.repair.action_at.saturating_add_signed(by).min(last);
        self.problem = None;
    }

    pub(in crate::app) fn repair_actions_proceed(&mut self) {
        let Some(choice) = self.repair_choice() else {
            return;
        };
        match choice {
            RepairChoice::FixStartup => self.order_repair(RepairAction::FixStartup),
            RepairChoice::Undo => {
                self.repair.undo_at = 0;
                self.go(Step::RepairUndo);
            }
            RepairChoice::Reinstall => self.go(Step::RepairReinstall),
            RepairChoice::Terminal => {
                let request = Request::Repair {
                    action: RepairAction::OpenTerminal,
                };
                self.send(request, Pending::OpenTerminal);
            }
            RepairChoice::SaveLog => self.start_saving_log(),
        }
    }

    pub(in crate::app) fn order_repair(&mut self, action: RepairAction) {
        self.repair.restarting = matches!(
            action,
            RepairAction::UndoToSnapshot {
                when: UndoWhen::Now,
                ..
            }
        );
        self.send(Request::Repair { action }, Pending::RepairOrder);
    }

    #[must_use]
    pub(in crate::app) fn repair_actions_page(&self) -> Page {
        let chosen = self.repair_choice();
        let rows = if self.log_pick.picking {
            self.log_target_rows()
        } else {
            self.repair_choices()
                .into_iter()
                .map(|choice| choice_row(Some(choice) == chosen, choice.name(), choice.sub()))
                .collect()
        };
        let terminal_failure = self
            .repair_state()
            .and_then(|repair| repair.terminal.as_ref())
            .and_then(|terminal| terminal.failed.as_ref());
        let line = if let Some(failure) = terminal_failure {
            failure_line(failure)
        } else if self.hibernated() {
            repair::HIBERNATED.to_owned()
        } else {
            repair::actions_line(&self.repair_model())
        };
        let (hints, next) = if self.log_pick.picking {
            (vec![Hint::new(keys::ENTER, finish::SAVE_LOG)], None)
        } else {
            (
                vec![
                    Hint::new(keys::ARROWS, keys::PICK),
                    Hint::new(keys::LEAVE, repair::LEAVE),
                ],
                chosen.map(|choice| Hint::new(keys::ENTER, choice.next())),
            )
        };
        Page {
            title: repair::ACTIONS_TITLE.to_owned(),
            line,
            rows,
            hints,
            next,
            ..Page::default()
        }
    }

    pub(in crate::app) fn repair_undo_key(&mut self, key: &Key) {
        if *key == Key::Char(' ') {
            self.repair.undo_at_next_start = !self.repair.undo_at_next_start;
            return;
        }
        let Some(by) = moved_by(key) else {
            return;
        };
        let last = self.undo_points().len().saturating_sub(1);
        self.repair.undo_at = self.repair.undo_at.saturating_add_signed(by).min(last);
    }

    pub(in crate::app) fn repair_undo_proceed(&mut self) {
        let Some(point) = self.undo_points().get(self.repair.undo_at) else {
            return;
        };
        let when = if self.repair.undo_at_next_start {
            UndoWhen::NextStart
        } else {
            UndoWhen::Now
        };
        let action = RepairAction::UndoToSnapshot {
            snapshot: point.number,
            when,
        };
        self.order_repair(action);
    }

    fn undo_point_row(&self, point: &UndoPoint, chosen: bool) -> Row {
        let when = i64::try_from(point.when)
            .ok()
            .and_then(|seconds| Timestamp::from_second(seconds).ok())
            .map(|when| format::long_date_time(when, self.wall, &self.repair_zone()))
            .unwrap_or_default();
        let sub = point
            .kernel
            .as_deref()
            .map(words::kernel_line)
            .unwrap_or_default();
        choice_row(chosen, &words::undo_point_title(point.kind, &when), &sub)
    }

    #[must_use]
    pub(in crate::app) fn repair_undo_page(&self) -> Page {
        let points = self.undo_points();
        let mut rows: Vec<Row> = if points.is_empty() {
            vec![Row::text(repair::NO_POINTS, Tone::Quiet)]
        } else {
            points
                .iter()
                .enumerate()
                .map(|(at, point)| self.undo_point_row(point, at == self.repair.undo_at))
                .collect()
        };
        let restart_now = !self.repair.undo_at_next_start;
        let mark = if restart_now { SWITCH_ON } else { SWITCH_OFF };
        rows.push(Row::blank());
        rows.push(Row::of(vec![
            Para::text(&format!("{mark}{}", repair::RESTART_NOW), Tone::Strong),
            Para::text(repair::RESTART_NOW_SUB, Tone::Quiet).indented(SWITCH_INDENT),
        ]));
        let next = if restart_now {
            repair::UNDO_AND_RESTART
        } else {
            repair::UNDO_NEXT
        };
        Page {
            title: repair::UNDO_TITLE.to_owned(),
            line: repair::UNDO_LINE.to_owned(),
            rows,
            hints: vec![
                Hint::new(keys::ARROWS, keys::PICK),
                Hint::new(keys::SPACE, keys::SWITCH),
            ],
            next: Some(Hint::new(keys::ENTER, next).on_if(!points.is_empty())),
            ..Page::default()
        }
    }

    pub(in crate::app) fn repair_reinstall_proceed(&mut self) {
        self.order_repair(RepairAction::ReinstallKeepFiles);
    }

    #[must_use]
    pub(in crate::app) fn repair_reinstall_page() -> Page {
        Page {
            title: repair::REINSTALL_TITLE.to_owned(),
            line: repair::REINSTALL_LINE.to_owned(),
            rows: vec![
                label_row(repair::STAYS, repair::STAYS_WHAT),
                label_row(repair::REPLACED, repair::REPLACED_WHAT),
                label_row(repair::KEPT_ASIDE, repair::KEPT_ASIDE_WHAT),
            ],
            next: Some(Hint::new(keys::ENTER, repair::REINSTALL_NEXT)),
            ..Page::default()
        }
    }
}
