use mars_install_proto::Contents;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorAction;
use mars_install_proto::Request;
use mars_install_proto::Step;
use mars_install_proto::Transport;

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
const LOG_FILESYSTEMS: [&str; 3] = ["vfat", "exfat", "ext4"];
const LABEL_WIDTH: usize = 15;

#[derive(Default)]
pub(crate) struct FinishForm {
    pub(crate) entered_at: u64,
    pub(crate) picking: bool,
    pub(crate) at: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LogTarget {
    pub(crate) path: String,
    pub(crate) name: String,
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
        self.finish.picking = false;
    }

    fn log_targets(&self) -> Vec<LogTarget> {
        let mut found = Vec::new();
        for disk in self.disks() {
            if !disk.removable && disk.transport != Transport::Usb {
                continue;
            }
            for part in &disk.partitions {
                let Contents::Filesystem { fs, label } = &part.contents else {
                    continue;
                };
                if !LOG_FILESYSTEMS.contains(&fs.as_str()) {
                    continue;
                }
                let name = match label {
                    Some(label) if !label.is_empty() => format!("{label} ({})", disk.model),
                    _ => format!("{} · {}", disk.model, part.path),
                };
                found.push(LogTarget {
                    path: part.path.clone(),
                    name,
                });
            }
        }
        found
    }

    #[must_use]
    pub(in crate::app) fn finish_takes_keys(&self) -> bool {
        self.finish.picking
    }

    pub(in crate::app) fn finish_key(&mut self, key: &Key) {
        if self.finish.picking {
            self.pick_log_target(key);
            return;
        }
        if !matches!(key, Key::Char('s' | 'S')) || self.shows() != Shows::Fail {
            return;
        }
        if self.log_targets().is_empty() {
            self.problem = Some(finish::NO_STICK.to_owned());
            self.send(Request::Rescan, Pending::Rescan);
            return;
        }
        self.problem = None;
        self.finish.picking = true;
        self.finish.at = 0;
    }

    fn pick_log_target(&mut self, key: &Key) {
        let targets = self.log_targets();
        match key {
            Key::Up | Key::BackTab => self.finish.at = self.finish.at.saturating_sub(1),
            Key::Down | Key::Tab => {
                self.finish.at = (self.finish.at + 1).min(targets.len().saturating_sub(1));
            }
            Key::Escape => self.finish.picking = false,
            Key::Enter => {
                self.finish.picking = false;
                if let Some(target) = targets.into_iter().nth(self.finish.at) {
                    let request = Request::SaveLog { to: target.path };
                    self.send(request, Pending::SaveLog { name: target.name });
                }
            }
            _ => {}
        }
    }

    pub(in crate::app) fn finish_proceed(&mut self) {
        match self.shows() {
            Shows::Ready => {
                self.send(Request::Restart, Pending::Restart);
            }
            Shows::Fail if self.retry_offered() => {
                self.send(Request::Retry, Pending::Retry);
            }
            Shows::Fail | Shows::Wait => {}
        }
    }

    fn retry_offered(&self) -> bool {
        self.engine
            .failure
            .as_ref()
            .is_some_and(|failure| failure.actions.contains(&ErrorAction::Retry))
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
        let failure = self.engine.failure.as_ref();
        let step = failure.and_then(|failure| failure.step);
        let title = if step == Some(Step::WriteImage) {
            finish::FAIL_COPY
        } else {
            finish::FAIL_OTHER
        };
        let mut line = Vec::new();
        if let Some(failure) = failure {
            line.push(words::error_words(failure.code).to_owned());
            if let Some(step) = step {
                line.push(words::step_line(step));
            }
            line.push(words::effect_line(&failure.disk_effect).to_owned());
        }
        let rows = if self.finish.picking {
            self.log_target_rows()
        } else {
            self.fail_rows()
        };
        let hints = if self.finish.picking {
            vec![Hint::new(keys::ENTER, finish::SAVE_LOG)]
        } else {
            vec![Hint::new(keys::SAVE_LOG, finish::SAVE_LOG)]
        };
        let next = (self.retry_offered() && !self.finish.picking)
            .then(|| Hint::new(keys::ENTER, finish::RETRY));
        Page {
            title: title.to_owned(),
            line: line.join(" "),
            rows,
            hints,
            next,
            ..Page::default()
        }
    }

    fn fail_rows(&self) -> Vec<Row> {
        let mut rows = vec![label_row(finish::ANSWERS_KEPT, finish::KEPT)];
        let changes = match self
            .engine
            .failure
            .as_ref()
            .map(|failure| &failure.disk_effect)
        {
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

    fn log_target_rows(&self) -> Vec<Row> {
        let mut rows = vec![Row::text(finish::SAVE_TO, Tone::Strong)];
        for (at, target) in self.log_targets().into_iter().enumerate() {
            let chosen = at == self.finish.at;
            let mark = if chosen { "(*) " } else { "( ) " };
            rows.push(Row::text(&format!("{mark}{}", target.name), Tone::Plain).focused_if(chosen));
        }
        rows
    }
}

fn label_row(label: &str, value: &str) -> Row {
    Row::of(vec![
        Para::of(vec![
            Piece::new(&format!("{label:LABEL_WIDTH$}"), Tone::Strong),
            Piece::new(value, Tone::Plain),
        ])
        .hanging(u16::try_from(LABEL_WIDTH).unwrap_or(0)),
    ])
}
