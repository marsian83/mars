use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorAction;
use mars_install_proto::Failure;
use mars_install_proto::Request;
use mars_install_proto::Step;

use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Para;
use crate::draw::Piece;
use crate::draw::Row;
use crate::draw::Tone;
use crate::format;
use crate::input::Key;
use crate::words;
use crate::words::finish;
use crate::words::keys;
use crate::words::repair;

const CHANGES_SHOWN: usize = 4;
const WAIT_BEFORE_SPINNER_TICKS: u64 = 3;
const LABEL_WIDTH: usize = 15;

#[derive(Default)]
pub(crate) struct FinishForm {
    pub(crate) entered_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shows {
    Fail,
    Ready,
    Wait,
}

impl Flow {
    fn shows(&self) -> Shows {
        if self.failed() {
            Shows::Fail
        } else if self.done() {
            Shows::Ready
        } else {
            Shows::Wait
        }
    }

    pub(in crate::app) fn finish_entered(&mut self) {
        self.finish.entered_at = self.ticks;
    }

    pub(in crate::app) fn finish_key(&mut self, key: &Key) {
        if self.log_pick.picking {
            self.pick_log_target(key);
            return;
        }
        if self.shows() != Shows::Fail {
            return;
        }
        let Key::Char(letter) = key else {
            return;
        };
        let offered = self.failure_actions();
        match letter.to_ascii_lowercase() {
            's' if offered.contains(&ErrorAction::SaveLog) => self.start_saving_log(),
            'c' if offered.contains(&ErrorAction::Cancel) => {
                self.send(Request::Cancel, Pending::Cancel);
            }
            'r' if offered.contains(&ErrorAction::Repair) => self.start_repair(),
            _ => {}
        }
    }

    fn failure_actions(&self) -> Vec<ErrorAction> {
        self.engine
            .failure()
            .map(|failure| failure.actions.clone())
            .unwrap_or_default()
    }

    fn only_power_off_left(&self) -> bool {
        !self.failure_actions().iter().any(|action| {
            matches!(
                action,
                ErrorAction::Retry | ErrorAction::Cancel | ErrorAction::Repair
            )
        })
    }

    pub(in crate::app) fn finish_proceed(&mut self) {
        match self.shows() {
            Shows::Ready => {
                self.send(Request::Restart, Pending::Restart);
            }
            Shows::Fail if self.failure_actions().contains(&ErrorAction::Retry) => {
                self.send(Request::Retry, Pending::Retry);
            }
            Shows::Fail if self.only_power_off_left() => {
                self.send(Request::PowerOff, Pending::PowerOff);
            }
            Shows::Fail | Shows::Wait => {}
        }
    }

    #[must_use]
    pub(in crate::app) fn finish_page(&self) -> Page {
        match self.shows() {
            Shows::Fail => self.fail_page(),
            Shows::Ready => self.ready_page(),
            Shows::Wait => {
                let waited = self.ticks.wrapping_sub(self.finish.entered_at);
                let rows = if waited >= WAIT_BEFORE_SPINNER_TICKS {
                    vec![Row::text(
                        &format!("{} {}", self.spinner(), finish::WAITING),
                        Tone::Plain,
                    )]
                } else {
                    Vec::new()
                };
                Page {
                    rows,
                    ..Page::default()
                }
            }
        }
    }

    fn ready_page(&self) -> Page {
        let mut rows = Vec::new();
        if let (Some(locked_at), Some(done_at)) = (self.locked_at, self.done_at) {
            let took = format::duration(done_at.saturating_duration_since(locked_at));
            rows.push(label_row(finish::TOOK, &took));
        }
        rows.push(label_row(finish::CHECKED, finish::CHECKS));
        rows.push(Row::blank());
        rows.push(Row::text(finish::PRIVATE, Tone::Quiet));
        Page {
            title: finish::READY.to_owned(),
            line: finish::ready_line(self.encrypt()).to_owned(),
            rows,
            next: Some(Hint::new(keys::ENTER, finish::RESTART)),
            ..Page::default()
        }
    }

    fn fail_page(&self) -> Page {
        let failure = self.engine.failure();
        let step = failure.and_then(|failure| failure.step);
        let title = if step == Some(Step::WriteImage) {
            finish::FAIL_COPY
        } else {
            finish::FAIL_OTHER
        };
        let rows = if self.log_pick.picking {
            self.log_target_rows()
        } else {
            self.fail_rows()
        };
        let (hints, next) = if self.log_pick.picking {
            (vec![Hint::new(keys::ENTER, finish::SAVE_LOG)], None)
        } else {
            (self.failure_hints(), self.failure_next())
        };
        Page {
            title: title.to_owned(),
            line: failure.map(failure_line).unwrap_or_default(),
            rows,
            hints,
            next,
            ..Page::default()
        }
    }

    fn failure_hints(&self) -> Vec<Hint> {
        self.failure_actions()
            .into_iter()
            .filter_map(|action| match action {
                ErrorAction::SaveLog => Some(Hint::new(keys::SAVE_LOG, finish::SAVE_LOG)),
                ErrorAction::Cancel => Some(Hint::new(keys::CANCEL, finish::CANCEL)),
                ErrorAction::Repair => Some(Hint::new(keys::REPAIR, repair::LINK)),
                ErrorAction::Retry => None,
            })
            .collect()
    }

    fn failure_next(&self) -> Option<Hint> {
        if self.failure_actions().contains(&ErrorAction::Retry) {
            Some(Hint::new(keys::ENTER, finish::RETRY))
        } else if self.only_power_off_left() {
            Some(Hint::new(keys::ENTER, finish::POWER_OFF))
        } else {
            None
        }
    }

    fn fail_rows(&self) -> Vec<Row> {
        let mut rows = vec![label_row(finish::ANSWERS_KEPT, finish::KEPT)];
        let changes = match self.engine.failure().map(|failure| &failure.disk_effect) {
            Some(DiskEffect::ChangedSafely { changes }) => changes.as_slice(),
            _ => &[],
        };
        for change in changes.iter().take(CHANGES_SHOWN) {
            rows.push(Row::text(&words::change(change), Tone::Plain));
        }
        rows.push(Row::blank());
        rows.push(Row::text(finish::HINT, Tone::Quiet));
        rows
    }
}

#[must_use]
pub(super) fn failure_line(failure: &Failure) -> String {
    let mut line = vec![words::error_words(failure.code).to_owned()];
    if let Some(step) = failure.step {
        line.push(words::step_line(step));
    }
    line.push(words::effect_line(&failure.disk_effect).to_owned());
    line.join(" ")
}

#[must_use]
pub(super) fn label_row(label: &str, value: &str) -> Row {
    Row::of(vec![
        Para::of(vec![
            Piece::new(&format!("{label:LABEL_WIDTH$}"), Tone::Strong),
            Piece::new(value, Tone::Plain),
        ])
        .hanging(u16::try_from(LABEL_WIDTH).unwrap_or(0)),
    ])
}
