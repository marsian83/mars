use std::collections::BTreeSet;

use serde_json::Value;
use serde_json::json;
use tokio::task;

use super::act_runner;
use super::apps;
use super::collected::all_things;
use super::live;
use super::pages;
use super::query;
use super::query::Joined;
use super::runner::Runner;
use super::runner::Selection;
use super::runner::SlowSide;
use super::settings;
use super::settings::Sources;
use super::shown_results::Asked;
use crate::args;
use crate::mailbox::CmdError;
use crate::util;
use crate::util::machine_zone::machine_zone;
use crate::util::xdg;

impl Runner {
    pub(super) fn publish(&mut self, slow_side: SlowSide, selection: Selection) {
        self.slow_side = slow_side;
        let now = util::now_s();
        let joined = Joined {
            slow: &self.slow_rows,
            pages: self.pages.found(),
            tabs: self.tabs.tabs(),
        };
        let tz = machine_zone(&self.ctx.hub);
        let mut rows = query::ranked(&self.text, &self.collected.index, joined, now, &tz);
        rows.truncate(query::SHOWN);
        let first_before = self.results.first_id().map(String::from);
        self.results.show(self.generation, rows);
        let keep = match selection {
            Selection::Keep => true,
            Selection::KeepUnlessNewFirst => self.results.first_id() == first_before.as_deref(),
            Selection::Reset => false,
        };
        let pending = slow_side == SlowSide::Pending
            || self.pages.expects(self.generation)
            || (self.tabs.is_asking() && pages::wanted_for(&self.text));
        let state = json!({
            "gen": self.generation,
            "rev": self.results.rev(),
            "pending": pending,
            "keep": keep,
            "armed": self.results.armed(),
            "rows": self.results.wire(),
        });
        self.ctx.state("launcher.results", state);
    }

    pub(super) fn refresh_things(&mut self, changed_topics: &BTreeSet<String>) {
        let topics = live::Topics::from_hub(&self.ctx.hub);
        let mut stale: Vec<usize> = live::TOPICS
            .iter()
            .filter(|(topic, _)| changed_topics.contains(*topic))
            .map(|(_, source)| *source)
            .collect();
        stale.sort_unstable();
        stale.dedup();
        if stale.is_empty() {
            return;
        }
        let collected = &mut self.collected;
        for source in stale {
            collected.things_by_source[source] = settings::source(source, &topics);
        }
        collected.index.things = all_things(&collected.things_by_source, &collected.timer_things);
        collected.index.phone = topics.phone();
        self.publish(self.slow_side_now(), Selection::Keep);
    }

    fn record_use(&self, app_id: String) {
        let file = apps::uses_file(&xdg::state());
        self.ctx.spawn(async move {
            let now = util::now_s();
            let recorded =
                task::spawn_blocking(move || apps::record_use(&file, &app_id, now)).await;
            match recorded {
                Ok(Ok(())) => {}
                Ok(Err(error)) => log::warn!("launcher: remembering a use: {error}"),
                Err(error) => log::warn!("launcher: remembering a use: {error}"),
            }
        });
    }

    pub(super) fn activate(&mut self, args: &Value) -> Result<Value, CmdError> {
        let id = args
            .get("row")
            .and_then(Value::as_str)
            .ok_or_else(|| CmdError::bad_request("row: a row's id".into()))?;
        let shifted = args.get("alt").and_then(Value::as_bool).unwrap_or(false);
        let token = args::activation_token(args)?;
        let asked = match args.get("rev").and_then(Value::as_i64) {
            Some(rev) => Asked::Rev(rev),
            None => Asked::Generation(
                args.get("gen")
                    .and_then(Value::as_i64)
                    .unwrap_or(self.generation),
            ),
        };
        let found = self.results.find(&asked, id)?;
        let row = found.row;
        if row.is_note() {
            return Ok(json!({"close": false}));
        }
        let armed_now = found.current && self.results.is_armed(&row.key);
        if !row.confirm.is_empty() && !armed_now {
            if found.current {
                self.results.arm(&row.key);
                self.publish(self.slow_side, Selection::Keep);
            }
            return Ok(json!({"close": false, "armed": true, "title": row.confirm}));
        }
        let act = if shifted && row.alt {
            row.alt_act
        } else {
            row.act
        };
        let Some(act) = act else {
            return Err(CmdError::unavailable(format!(
                "activating {id} isn't built yet"
            )));
        };
        self.results.disarm(&row.key);
        if let Some(app_id) = row.app_used {
            self.record_use(app_id);
        }
        act_runner::run_act(&self.ctx, &act, token.as_deref());
        Ok(json!({"close": true, "do": act.wire()}))
    }
}
