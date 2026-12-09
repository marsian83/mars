use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};

use crate::util::now_ms;

pub(in crate::modules) type Row = (u64, String, bool, String, u64, u64, String);

const SERVICE_STOPPED: &str = "mars-link stopped";
const NO_PROGRESS: f64 = -1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Sending,
    Receiving,
    Done,
    Canceled,
    Refused,
    Failed,
}

impl Stage {
    fn of(word: &str) -> Stage {
        match word {
            "sending" => Stage::Sending,
            "receiving" => Stage::Receiving,
            "done" => Stage::Done,
            "canceled" => Stage::Canceled,
            "refused" => Stage::Refused,
            _ => Stage::Failed,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Stage::Sending => "sending",
            Stage::Receiving => "receiving",
            Stage::Done => "done",
            Stage::Canceled => "canceled",
            Stage::Refused => "refused",
            Stage::Failed => "failed",
        }
    }

    fn is_running(self) -> bool {
        matches!(self, Stage::Sending | Stage::Receiving)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Transfer {
    id: u64,
    key: String,
    sending: bool,
    stage: Stage,
    done: u64,
    total: u64,
    detail: String,
    name: String,
    ended_at: Option<i64>,
}

impl Transfer {
    fn from_row((id, key, sending, state, done, total, detail): Row) -> Transfer {
        Transfer {
            id,
            key,
            sending,
            stage: Stage::of(&state),
            done,
            total,
            detail,
            name: String::new(),
            ended_at: None,
        }
    }

    fn ended_at(&self, before: Option<i64>) -> Option<i64> {
        before.or_else(|| (!self.stage.is_running()).then(now_ms))
    }

    fn saved_file(&self) -> Option<&Path> {
        (!self.sending && self.stage == Stage::Done && !self.detail.is_empty())
            .then(|| Path::new(&self.detail))
    }

    fn shown_name(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        self.saved_file()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    fn shows_size(&self) -> bool {
        self.total > 0
            && match self.stage {
                Stage::Refused => false,
                Stage::Failed => self.detail.is_empty(),
                _ => true,
            }
    }

    fn line(&self, device: &str) -> String {
        let toward = if self.sending {
            format!("To {device}")
        } else {
            format!("From {device}")
        };
        match self.stage {
            Stage::Sending | Stage::Receiving => toward,
            Stage::Done => String::new(),
            Stage::Canceled => "Cancelled".to_string(),
            Stage::Refused => format!("{device} said no"),
            Stage::Failed if self.detail.is_empty() => "Failed".to_string(),
            Stage::Failed => format!("Failed · {}", self.detail),
        }
    }

    fn json(&self, device: &str) -> Value {
        json!({
            "id": self.id,
            "key": self.key,
            "device": device,
            "sending": self.sending,
            "state": self.stage.word(),
            "done": self.done,
            "total": self.total,
            "name": self.shown_name(),
            "detail": self.line(device),
            "sized": self.shows_size(),
            "path": self.saved_file(),
            "ended": self.ended_at,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Arrival {
    New,
    Known,
}

#[derive(Debug, Default)]
pub(super) struct Transfers {
    newest_first: Vec<Transfer>,
    names_before_rows: BTreeMap<u64, String>,
    finished: u64,
}

impl Transfers {
    pub(super) fn merge(&mut self, row: Row) -> Arrival {
        let mut came = Transfer::from_row(row);
        let Some(held) = self.newest_first.iter_mut().find(|held| held.id == came.id) else {
            came.name = self.names_before_rows.remove(&came.id).unwrap_or_default();
            came.ended_at = came.ended_at(None);
            if came.stage == Stage::Done {
                self.finished += 1;
            }
            self.newest_first.insert(0, came);
            return Arrival::New;
        };
        if came.stage == Stage::Done && held.stage != Stage::Done {
            self.finished += 1;
        }
        came.name = std::mem::take(&mut held.name);
        came.ended_at = came.ended_at(held.ended_at);
        *held = came;
        Arrival::Known
    }

    pub(super) fn running_now(&mut self, rows: Vec<Row>) -> Vec<String> {
        for held in &mut self.newest_first {
            if held.stage.is_running() && !rows.iter().any(|row| row.0 == held.id) {
                held.stage = Stage::Failed;
                held.detail = SERVICE_STOPPED.to_string();
                held.ended_at = Some(now_ms());
            }
        }
        rows.into_iter()
            .filter_map(|row| {
                let key = row.1.clone();
                (self.merge(row) == Arrival::New).then_some(key)
            })
            .collect()
    }

    pub(super) fn name(&mut self, id: u64, name: String) {
        match self.newest_first.iter_mut().find(|held| held.id == id) {
            Some(held) => held.name = name,
            None => {
                self.names_before_rows.insert(id, name);
            }
        }
    }

    pub(super) fn clear_finished(&mut self) {
        self.newest_first.retain(|held| held.stage.is_running());
    }

    #[must_use]
    pub(super) fn is_running(&self, id: u64) -> bool {
        self.newest_first
            .iter()
            .any(|held| held.id == id && held.stage.is_running())
    }

    #[must_use]
    pub(super) fn saved_file(&self, id: u64) -> Option<&Path> {
        self.newest_first
            .iter()
            .find(|held| held.id == id)
            .and_then(Transfer::saved_file)
    }

    #[must_use]
    pub(super) fn finished(&self) -> u64 {
        self.finished
    }

    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "a fraction for a progress ring: bytes past 2^52 lose nothing visible"
    )]
    pub(super) fn progress(&self) -> f64 {
        let (done, total) = self
            .newest_first
            .iter()
            .filter(|held| held.stage.is_running() && held.total > 0)
            .fold((0_u64, 0_u64), |(done, total), held| {
                (done + held.done.min(held.total), total + held.total)
            });
        if total == 0 {
            return NO_PROGRESS;
        }
        done as f64 / total as f64
    }

    #[must_use]
    pub(super) fn json(&self, device_name: &dyn Fn(&str) -> String) -> Vec<Value> {
        self.newest_first
            .iter()
            .map(|held| held.json(&device_name(&held.key)))
            .collect()
    }
}

#[cfg(test)]
mod tests;
