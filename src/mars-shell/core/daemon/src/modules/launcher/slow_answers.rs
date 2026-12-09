use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::process::Command;
use tokio::task;
use tokio::time;

use super::calc;
use super::lookup;
use super::query;
use super::row::Row;
use super::runner::Runner;
use super::runner::Selection;
use super::runner::SlowSide;
use crate::util::send_if_listening;

const QALC_TIMEOUT: Duration = Duration::from_secs(2);
const QALC_ANSWERS_KEPT: usize = 64;
const LOOKUPS_KEPT: usize = 64;

pub(super) struct SlowQuery {
    pub(super) generation: i64,
    pub(super) text: String,
}

pub(super) struct QalcAnswer {
    pub(super) query: String,
    pub(super) line: String,
}

pub(super) struct SlowAnswer {
    pub(super) asked: SlowQuery,
    pub(super) qalc: Option<QalcAnswer>,
    pub(super) looked_up: Vec<Row>,
}

pub(super) struct LookedUp {
    pub(super) text: String,
    pub(super) rows: Vec<Row>,
}

impl Runner {
    pub(super) fn ask_slow(&mut self, asked: SlowQuery) {
        if self.slow_busy {
            self.slow_next = Some(asked);
            return;
        }
        if lookup::prefixed(&asked.text) {
            self.look_up(asked);
            return;
        }
        let qalc_query = self.qalc_query_for(&asked.text);
        let (Some(qalc), Some(query)) = (self.qalc.clone(), qalc_query) else {
            self.answer_now(asked, None, vec![]);
            return;
        };
        if let Some(known) = self.qalc_answers.iter().find(|known| known.query == query) {
            let qalc = Some(QalcAnswer {
                query,
                line: known.line.clone(),
            });
            self.answer_now(asked, qalc, vec![]);
            return;
        }
        self.slow_busy = true;
        let answers = self.answers_sender.clone();
        self.ctx.spawn(async move {
            let qalc = last_qalc_line(&qalc, &query)
                .await
                .map(|line| QalcAnswer { query, line });
            send_if_listening(
                &answers,
                SlowAnswer {
                    asked,
                    qalc,
                    looked_up: vec![],
                },
            );
        });
    }

    fn answer_now(&self, asked: SlowQuery, qalc: Option<QalcAnswer>, looked_up: Vec<Row>) {
        let answer = SlowAnswer {
            asked,
            qalc,
            looked_up,
        };
        send_if_listening(&self.answers_sender, answer);
    }

    fn look_up(&mut self, asked: SlowQuery) {
        if let Some(known) = self.looked_up.iter().find(|known| known.text == asked.text) {
            let rows = known.rows.clone();
            self.answer_now(asked, None, rows);
            return;
        }
        self.slow_busy = true;
        let answers = self.answers_sender.clone();
        let http = Arc::clone(&self.http);
        let text = asked.text.clone();
        self.ctx.spawn(async move {
            let looked_up = task::spawn_blocking(move || lookup::rows(http.as_ref(), &text))
                .await
                .unwrap_or_default();
            send_if_listening(
                &answers,
                SlowAnswer {
                    asked,
                    qalc: None,
                    looked_up,
                },
            );
        });
    }

    fn qalc_query_for(&self, text: &str) -> Option<String> {
        let wanted = !lookup::prefixed(text) && calc::wants_qalc(text);
        if !wanted || self.qalc.is_none() {
            return None;
        }
        calc::qalc_query(text)
    }

    pub(super) fn got_slow(
        &mut self,
        SlowAnswer {
            asked,
            qalc,
            looked_up,
        }: SlowAnswer,
    ) {
        self.slow_busy = false;
        let mut found: Vec<Row> = qalc
            .as_ref()
            .and_then(|answer| calc::qalc_answer(&asked.text, &answer.line))
            .map(|answer| vec![query::calc_row(&answer, &asked.text)])
            .unwrap_or_default();
        if let Some(answer) = qalc {
            self.remember(answer);
        }
        if !looked_up.is_empty() {
            self.remember_lookup(&asked.text, &looked_up);
            found = looked_up;
        }
        if let Some(next) = self.slow_next.take()
            && next.generation == self.generation
        {
            self.ask_slow(next);
        }
        if asked.generation != self.generation {
            return;
        }
        let selection = if !found.is_empty() && !lookup::prefixed(&asked.text) {
            Selection::Keep
        } else {
            Selection::Reset
        };
        if !found.is_empty() {
            self.slow_rows = found;
        }
        let slow_side = if self.slow_busy {
            SlowSide::Pending
        } else {
            SlowSide::Settled
        };
        self.publish(slow_side, selection);
    }

    fn remember(&mut self, answer: QalcAnswer) {
        if self
            .qalc_answers
            .iter()
            .any(|known| known.query == answer.query)
        {
            return;
        }
        self.qalc_answers.push_back(answer);
        if self.qalc_answers.len() > QALC_ANSWERS_KEPT {
            self.qalc_answers.pop_front();
        }
    }

    fn remember_lookup(&mut self, text: &str, rows: &[Row]) {
        let failed = rows.iter().any(Row::is_note);
        if failed || self.looked_up.iter().any(|known| known.text == text) {
            return;
        }
        self.looked_up.push_back(LookedUp {
            text: text.to_string(),
            rows: rows.to_vec(),
        });
        if self.looked_up.len() > LOOKUPS_KEPT {
            self.looked_up.pop_front();
        }
    }
}

async fn last_qalc_line(qalc: &Path, query: &str) -> Option<String> {
    let mut command = Command::new(qalc);
    command
        .arg("-t")
        .arg(query)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let output = time::timeout(QALC_TIMEOUT, command.output())
        .await
        .ok()?
        .ok()?;
    let printed = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Some(printed.lines().last().unwrap_or("").trim().to_string())
}
