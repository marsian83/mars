use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::Instant;

use super::counting::{Count, Kind, ROWS, Row, RowCount};
use super::last_counts::Saved;
use super::removing::{Ended, Removing};
use super::telling::{KNOWN_FREE, Told};
use super::warnings::is_low;
use crate::args;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::util::disk_space::DiskSpace;
use crate::util::helper::{Call, Helper, Program, Reply};
use crate::util::sleep_until;
use crate::util::xdg;

pub(super) const DISK: &str = "storage.disk";
pub(super) const ROW_LIST: &str = "storage.rows";
pub(super) const INSIDE: &str = "storage.inside";
pub(super) const COUNT_OP: &str = "storage.count";
const CONFIRMED: &str = "confirmed";
const SMALLEST_SHOWN: u64 = 1_000_000;
const FRESH_FOR: Duration = Duration::from_mins(2);

pub(super) struct Page {
    ctx: Ctx,
    is_open: bool,
    open_rows: BTreeSet<String>,
    counting: Option<Call>,
    shown: Option<Told>,
    fresh_until: Option<Instant>,
    removing: Removing,
}

impl Drop for Page {
    fn drop(&mut self) {
        self.stop_counting();
    }
}

impl Page {
    #[must_use]
    pub(super) fn new(ctx: Ctx) -> Page {
        Page {
            removing: Removing::new(ctx.clone()),
            ctx,
            is_open: false,
            open_rows: BTreeSet::new(),
            counting: None,
            shown: None,
            fresh_until: None,
        }
    }

    pub(super) fn count_again(&mut self) {
        self.stop_counting();
        self.forget();
        if self.is_open {
            self.start_counting(None);
        }
    }

    pub(super) fn count_quietly(&mut self) {
        self.stop_counting();
        if self.is_open {
            self.start_counting(None);
        }
    }

    pub(super) fn removes(&mut self, args: &Value) -> Result<Value, CmdError> {
        self.ctx.acting()?;
        let id = args::filled_text(args, "row")?;
        let row =
            Row::named(id).filter(|row| row.is_removed_by_storage() || row.is_removed_by_root());
        let row = row.ok_or_else(|| CmdError::bad_request(format!("{id} isn't removed here")))?;
        let whole = self.shown.as_ref().filter(|shown| shown.count.is_done);
        let whole = whole.ok_or_else(|| CmdError::unavailable("Still counting".to_string()))?;
        if !whole.count.has_something_safe(row) {
            return Err(CmdError::unavailable("Nothing to remove here".to_string()));
        }
        if lacks_a_yes(&whole.count, row, args) {
            let words = "This changed while the question was open. Try again.";
            return Err(CmdError::unavailable(words.to_string()));
        }
        let seen = whole.count.removable.get(id).cloned().unwrap_or_default();
        self.removing.add(row, seen);
        if self.removing.is_busy() {
            self.stop_counting();
        }
        Ok(json!({}))
    }

    pub(super) fn is_followed(&mut self, is_open: bool) {
        if is_open == self.is_open {
            return;
        }
        self.is_open = is_open;
        self.stop_counting();
        self.fresh_until = None;
        if is_open {
            self.publish();
            let free = self.shown.as_ref().map(|shown| shown.count.space.free);
            self.start_counting(free);
            return;
        }
        self.removing.forget_what_stayed();
        if self.shows_a_whole_count() && !self.removing.is_busy() {
            self.fresh_until = Some(Instant::now() + FRESH_FOR);
        } else {
            self.forget();
        }
    }

    pub(super) fn row_is_open(&mut self, topic: &str, is_open: bool) {
        let named = mars_core_proto::topic::split(topic);
        let Some(row) = named.and_then(|(_, parts)| parts.into_iter().next()) else {
            return;
        };
        if is_open {
            self.open_rows.insert(row);
            self.publish_inside();
        } else {
            self.open_rows.remove(&row);
        }
    }

    pub(super) async fn next(&mut self) {
        let reply = tokio::select! {
            reply = next_reply(self.counting.as_mut()) => reply,
            taken = self.removing.next() => {
                self.took(taken);
                return;
            }
            () = sleep_until(self.fresh_until) => {
                self.fresh_until = None;
                self.forget();
                return;
            }
        };
        match reply {
            Reply::Note(count) => self.counted(count),
            Reply::Failed(failure) => self.gave_up(&failure.msg),
            Reply::Done(_) | Reply::Gone => self.gave_up("its helper stopped"),
        }
    }

    pub(super) async fn keeps_up_during<T>(
        &mut self,
        followed: &mut watch::Receiver<bool>,
        work: impl Future<Output = T>,
    ) -> T {
        let mut work = std::pin::pin!(work);
        loop {
            tokio::select! {
                done = &mut work => return done,
                Ok(()) = followed.changed() => self.is_followed(*followed.borrow_and_update()),
                () = self.next() => {}
            }
        }
    }

    fn shows_a_whole_count(&self) -> bool {
        self.shown.as_ref().is_some_and(|shown| shown.count.is_done)
    }

    fn took(&mut self, ended: Ended) {
        let Ended {
            row,
            taken,
            is_as_it_was,
        } = ended;
        let is_clean = taken.is_some_and(|taken| taken.took_everything());
        if let Some(shown) = self.shown.as_mut().filter(|_| is_clean) {
            shown.count.is_rid_of(row, DiskSpace::of(&xdg::home()).ok());
            self.publish();
        }
        if self.is_open && is_as_it_was {
            return;
        }
        if self.is_open {
            self.count_quietly();
        } else if !self.removing.is_busy() {
            self.forget();
        }
    }

    fn start_counting(&mut self, known_free: Option<u64>) {
        if self.removing.is_busy() {
            return;
        }
        let started = Helper::spawn(Program::Core, Duration::ZERO)
            .and_then(|helper| helper.call(COUNT_OP, json!({KNOWN_FREE: known_free})));
        match started {
            Ok(call) => self.counting = Some(call),
            Err(error) => self.gave_up(&error.to_string()),
        }
    }

    fn stop_counting(&mut self) {
        if let Some(call) = self.counting.take() {
            call.helper().kill();
        }
    }

    fn gave_up(&mut self, why: &str) {
        log::warn!("storage: the count ended early: {why}");
        self.stop_counting();
        self.forget();
        self.ctx.state(DISK, json!({"failed": true}));
    }

    fn forget(&mut self) {
        self.shown = None;
        self.ctx.state(DISK, json!({"counting": true}));
        self.ctx.list(ROW_LIST, Vec::new());
    }

    fn counted(&mut self, told: Value) {
        match serde_json::from_value::<Told>(told) {
            Ok(told) if !told.count.is_done && self.shows_a_whole_count() => {}
            Ok(told) => {
                let is_whole = told.count.is_done;
                self.shown = Some(told);
                self.publish();
                if is_whole {
                    self.removing.numbers_are_new();
                }
            }
            Err(error) => log::warn!("storage: a count nobody can read: {error}"),
        }
    }

    fn publish(&self) {
        let Some(Told {
            count,
            before,
            growth,
        }) = &self.shown
        else {
            return;
        };
        let rows = rows_on_the_wire(count, before.as_ref());
        let safe: u64 = rows
            .iter()
            .filter_map(|row| row["safe_bytes"].as_u64())
            .sum();
        self.ctx.list(ROW_LIST, rows);
        self.publish_inside();
        let space = &count.space;
        let low = is_low(DiskSpace {
            total: space.total,
            free: space.free,
        });
        self.ctx.state(
            DISK,
            json!({
                "total": space.total,
                "used": space.used,
                "free": space.free,
                "low": low,
                "counting": !count.is_done,
                "counted_at": before.as_ref().map(|before| before.at),
                "safe_bytes": safe,
                "may_free_less": count.may_free_less,
                "grew": growth,
            }),
        );
    }

    fn publish_inside(&self) {
        let Some(Told { count, .. }) = &self.shown else {
            return;
        };
        for row in &self.open_rows {
            let items = count.inside.get(row).cloned().unwrap_or_default();
            let topic = mars_core_proto::topic::join(INSIDE, &[row]);
            self.ctx
                .list(&topic, items.into_iter().map(|item| json!(item)).collect());
        }
    }
}

fn lacks_a_yes(count: &Count, row: Row, args: &Value) -> bool {
    let agreed = args.get(CONFIRMED).and_then(Value::as_str);
    count.asks_first(row) && agreed != Some(count.asked_about(row).as_str())
}

async fn next_reply(counting: Option<&mut Call>) -> Reply {
    match counting {
        Some(call) => call.next().await,
        None => std::future::pending().await,
    }
}

fn rows_on_the_wire(count: &Count, before: Option<&Saved>) -> Vec<Value> {
    let mut too_small = 0;
    let shown = ROWS.iter().filter_map(|(row, id, kind)| {
        let before = before.and_then(|before| before.rows.get(*id)).copied();
        let mut wire = on_the_wire(count, *row, *kind, before)?;
        let bytes = wire["bytes"].as_u64().unwrap_or_default();
        if *row == Row::Rest {
            wire["bytes"] = json!(bytes + too_small);
        } else if bytes < SMALLEST_SHOWN && wire["known"] != "not_yet" {
            too_small += bytes;
            return None;
        }
        let size = if *kind == Kind::Safe && wire["known"] == "now" {
            wire["safe_bytes"].as_u64()
        } else {
            wire["bytes"].as_u64()
        };
        wire["folder"] = json!(count.folders.get(*id));
        let is_unknown = wire["known"] == "not_yet";
        let place = (is_unknown, Reverse(size.filter(|_| !is_unknown)));
        Some((place, wire))
    });
    let mut shown: Vec<_> = shown.collect();
    shown.sort_by_key(|(place, _)| *place);
    shown.into_iter().map(|(_, wire)| wire).collect()
}

fn on_the_wire(count: &Count, row: Row, kind: Kind, before: Option<u64>) -> Option<Value> {
    let none = RowCount::default();
    let counted = count.rows.iter().find(|counted| counted.id == row.id());
    let counted = counted.unwrap_or(&none);
    let (bytes, known) = match before {
        _ if counted.is_counted => (counted.bytes, "now"),
        Some(before) => (before, "before"),
        None => (counted.bytes, "not_yet"),
    };
    (bytes > 0).then(|| {
        json!({
            "id": row.id(),
            "kind": kind.as_str(),
            "bytes": bytes,
            "safe_bytes": counted.safe_bytes,
            "known": known,
            "used_by": counted.used_by,
            "items": counted.items,
            "names": counted.names,
            "asks_first": counted.asks_first,
            "asked_about": counted.asks_first.then(|| count.asked_about(row)),
            "asked_names": counted.asks_first.then(|| count.asked_names(row, &xdg::home())),
            "removable": row.is_removed_by_storage() || row.is_removed_by_root(),
        })
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::counting::Removable;
    use super::*;

    const GB: u64 = 1_000_000_000;

    fn counted(row: Row, bytes: u64, safe_bytes: u64, is_counted: bool) -> RowCount {
        RowCount {
            id: row.id().to_string(),
            bytes: bytes * GB,
            safe_bytes: safe_bytes * GB,
            is_counted,
            ..RowCount::default()
        }
    }

    #[test]
    fn a_row_that_asks_goes_only_with_a_yes() {
        let mut count = Count {
            rows: vec![counted(Row::OldBuilds, 2, 2, true)],
            ..Count::default()
        };
        assert!(!lacks_a_yes(&count, Row::OldBuilds, &json!({})));
        count.rows[0].asks_first = true;
        assert!(!lacks_a_yes(&count, Row::Shaders, &json!({})));
        for no in [
            json!({}),
            json!({"confirmed": true}),
            json!({"confirmed": "yes"}),
        ] {
            assert!(lacks_a_yes(&count, Row::OldBuilds, &no), "{no}");
        }
        let yes = json!({"confirmed": count.asked_about(Row::OldBuilds)});
        assert!(!lacks_a_yes(&count, Row::OldBuilds, &yes));
        for folder in [std::env::temp_dir(), "/".into()] {
            let yes = json!({"confirmed": count.asked_about(Row::OldBuilds)});
            let another = Removable::seen(&folder, None).unwrap();
            let builds = Row::OldBuilds.id().to_string();
            count.removable.insert(builds, vec![another]);
            assert!(lacks_a_yes(&count, Row::OldBuilds, &yes), "{folder:?}");
        }
    }

    #[test]
    fn the_biggest_come_first_and_what_nobody_knows_yet_stays_last() {
        let count = Count {
            rows: vec![
                counted(Row::Trash, 2, 2, true),
                counted(Row::BrowserCaches, 9, 1, true),
                counted(Row::Shaders, 3, 3, true),
                counted(Row::Games, 50, 0, false),
                counted(Row::Apps, 20, 0, false),
                counted(Row::Videos, 5, 0, true),
            ],
            folders: BTreeMap::from([("videos".to_string(), "/home/alice/Films".to_string())]),
            ..Count::default()
        };
        let before = Saved {
            at: 1,
            used: 90 * GB,
            rows: BTreeMap::from([("projects".to_string(), 7 * GB)]),
        };
        let rows = rows_on_the_wire(&count, Some(&before));
        let ids: Vec<&str> = rows.iter().filter_map(|row| row["id"].as_str()).collect();
        assert_eq!(
            ids,
            [
                "projects",
                "videos",
                "shaders",
                "trash",
                "browser_caches",
                "games",
                "apps"
            ]
        );
        assert_eq!(rows[1]["folder"], "/home/alice/Films");
        assert_eq!(rows[0]["folder"], Value::Null);
    }
}
