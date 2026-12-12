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
        if matches!(key, Key::Char('s' | 'S'))
            && self.failure_actions().contains(&ErrorAction::SaveLog)
        {
            self.start_saving_log();
        }
    }

    #[must_use]
    pub(in crate::app) fn enter_cancels(&self) -> bool {
        let offered = self.failure_actions();
        self.step == crate::app::step::Step::Finish
            && self.shows() == Shows::Fail
            && !self.log_pick.picking
            && !offered.contains(&ErrorAction::Retry)
            && offered.contains(&ErrorAction::Cancel)
    }

    pub(in crate::app) fn failure_actions(&self) -> Vec<ErrorAction> {
        self.engine
            .failure()
            .map(|failure| failure.actions.clone())
            .unwrap_or_default()
    }

    pub(in crate::app) fn finish_proceed(&mut self) {
        match self.shows() {
            Shows::Ready => {
                self.send(Request::Restart, Pending::Restart);
            }
            Shows::Fail if self.failure_actions().contains(&ErrorAction::Retry) => {
                self.send(Request::Retry, Pending::Retry);
            }
            Shows::Fail if self.failure_actions().contains(&ErrorAction::Cancel) => {
                self.send(Request::Cancel, Pending::Cancel);
            }
            Shows::Fail => {
                self.send(Request::PowerOff, Pending::PowerOff);
            }
            Shows::Wait => {}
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
        if self.secure_boot_on() {
            rows.push(Row::text(finish::SECURE_BOOT, Tone::Strong));
            rows.push(Row::blank());
        }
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
            (self.failure_hints(), Some(self.failure_next()))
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
                ErrorAction::Cancel | ErrorAction::Retry => None,
            })
            .collect()
    }

    fn failure_next(&self) -> Hint {
        let offered = self.failure_actions();
        let word = if offered.contains(&ErrorAction::Retry) {
            finish::RETRY
        } else if offered.contains(&ErrorAction::Cancel) {
            finish::CANCEL
        } else {
            finish::POWER_OFF
        };
        Hint::new(keys::ENTER, word)
    }

    fn fail_rows(&self) -> Vec<Row> {
        let mut rows = vec![label_row(finish::ANSWERS_KEPT, finish::KEPT)];
        let changes = self
            .engine
            .failure()
            .map_or(&[][..], |failure| failure.disk_effect.changes());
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
