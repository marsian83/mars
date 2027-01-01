use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::Instant;

use super::counting::{Count, Row, RowCount, Space};
use super::last_counts::{Growth, LastCounts, Saved, big_growth};
use super::removing::{Ended, Removing};
use super::row_order::{RowOrder, counted, whole_bytes};
use super::telling::{KNOWN_FREE, Told, WAITED_FOR};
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
const FRESH_FOR: Duration = Duration::from_mins(2);

pub(super) struct Page {
    ctx: Ctx,
    is_open: bool,
    open_rows: BTreeSet<String>,
    counting: Option<Call>,
    is_outdated: bool,
    shown: Option<Told>,
    order: RowOrder,
    grew: Grew,
    fresh_until: Option<Instant>,
    removing: Removing,
}

#[derive(Clone, Copy)]
enum Wanted {
    BySomebodyWaiting,
    InTheBackground { known_free: Option<u64> },
}

#[derive(Default)]
enum Grew {
    #[default]
    NotAskedYet,
    Told {
        growth: Growth,
        used_then: u64,
    },
    Nothing,
}

impl Grew {
    fn at_first(growth: Option<Growth>, used: u64) -> Grew {
        growth.map_or(Grew::Nothing, |growth| Grew::Told {
            used_then: used.saturating_sub(growth.bytes),
            growth,
        })
    }

    fn follow(&mut self, found: Option<Growth>, space: &Space) {
        match self {
            Grew::NotAskedYet => *self = Grew::at_first(found, space.used),
            Grew::Told { growth, used_then } => {
                if let Some(found) = found.filter(|found| found.since == growth.since) {
                    *growth = found;
                    return;
                }
                growth.bytes = space.used.saturating_sub(*used_then);
                if growth.bytes < big_growth(space.total) {
                    *self = Grew::Nothing;
                }
            }
            Grew::Nothing => {}
        }
    }

    fn told(&self) -> Option<&Growth> {
        match self {
            Grew::Told { growth, .. } => Some(growth),
            Grew::NotAskedYet | Grew::Nothing => None,
        }
    }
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
            is_outdated: false,
            shown: None,
            order: RowOrder::default(),
            grew: Grew::default(),
            fresh_until: None,
        }
    }

    pub(super) fn count_again(&mut self) {
        self.stop_counting();
        self.forget();
        if self.is_open {
            self.starts_from_the_last_count();
            self.start_counting(Wanted::BySomebodyWaiting);
        }
    }

    pub(super) fn count_quietly(&mut self) {
        if !self.is_open {
            self.stop_counting();
            self.is_outdated = true;
        } else if self.shows_a_whole_count() {
            self.stop_counting();
            self.start_counting(Wanted::InTheBackground { known_free: None });
        } else if self.counting.is_some() {
            self.is_outdated = true;
        } else {
            self.start_counting(Wanted::BySomebodyWaiting);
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
            let is_waited_for = self.shown.is_none();
            self.starts_from_the_last_count();
            if is_waited_for {
                self.start_counting(Wanted::BySomebodyWaiting);
            } else {
                self.keeps_counting();
            }
            return;
        }
        self.removing.forget_what_stayed();
        if self.shows_a_whole_count() && !self.removing.is_busy() {
            self.fresh_until = Some(Instant::now() + FRESH_FOR);
        } else {
            self.forget();
        }
    }

    fn starts_from_the_last_count(&mut self) {
        self.order = RowOrder::default();
        if let Some(shown) = &self.shown {
            self.order.follow(&shown.count, None);
            self.publish();
            return;
        }
        let Ok(space) = DiskSpace::of(&xdg::home()) else {
            return;
        };
        let last = LastCounts::read();
        self.grew = Grew::at_first(
            last.growth_until_now(space.used(), space.total),
            space.used(),
        );
        let told = Told {
            count: Count::not_begun(Space::from(space)),
            before: last.newest().cloned(),
            growth: None,
        };
        self.order.follow(&told.count, told.before.as_ref());
        self.shown = Some(told);
        self.publish();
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
            Reply::Done(_) if self.shows_a_whole_count() => self.keeps_counting(),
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
            self.order.follow(&shown.count, None);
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

    fn keeps_counting(&mut self) {
        let shown = self.shown.as_ref().filter(|_| !self.is_outdated);
        let known_free = shown.map(|shown| shown.count.space.free);
        self.stop_counting();
        self.start_counting(Wanted::InTheBackground { known_free });
    }

    fn start_counting(&mut self, wanted: Wanted) {
        self.is_outdated = false;
        if self.removing.is_busy() {
            return;
        }
        let (helper, args) = match wanted {
            Wanted::BySomebodyWaiting => (
                Helper::spawn_waited_for(Program::Core, Duration::ZERO),
                json!({WAITED_FOR: true}),
            ),
            Wanted::InTheBackground { known_free } => (
                Helper::spawn(Program::Core, Duration::ZERO),
                json!({KNOWN_FREE: known_free}),
            ),
        };
        let started = helper.and_then(|helper| helper.call(COUNT_OP, args));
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
        self.order = RowOrder::default();
        self.grew = Grew::default();
        self.ctx.state(DISK, json!({"counting": true}));
        self.ctx.list(ROW_LIST, Vec::new());
    }

    fn counted(&mut self, told: Value) {
        match serde_json::from_value::<Told>(told) {
            Ok(told) if !told.count.is_done && self.shows_a_whole_count() => {}
            Ok(told) => {
                let is_whole = told.count.is_done;
                self.order.follow(&told.count, told.before.as_ref());
                if is_whole {
                    self.grew.follow(told.growth.clone(), &told.count.space);
                }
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
        let Some(Told { count, before, .. }) = &self.shown else {
            return;
        };
        let rows = rows_on_the_wire(count, before.as_ref(), self.order.rows());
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
                "counted_bytes": count.counted_bytes(),
                "counted_at": before.as_ref().map(|before| before.at),
                "safe_bytes": safe,
                "may_free_less": count.may_free_less,
                "grew": self.grew.told(),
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

fn rows_on_the_wire(count: &Count, before: Option<&Saved>, order: &[Row]) -> Vec<Value> {
    let rows = order.iter();
    rows.map(|row| on_the_wire(count, *row, before)).collect()
}

fn on_the_wire(count: &Count, row: Row, before: Option<&Saved>) -> Value {
    let none = RowCount::default();
    let counted = counted(count, row).unwrap_or(&none);
    let known_before = before.filter(|before| before.rows.contains_key(row.id()));
    let (known, bytes, safe_bytes, items) = match known_before {
        _ if counted.is_counted || count.is_done => {
            let bytes = whole_bytes(count, counted);
            ("now", bytes, counted.safe_bytes, counted.items)
        }
        Some(before) => (
            "before",
            before.rows[row.id()],
            before.safe_bytes(row),
            before.items.get(row.id()).copied().unwrap_or_default(),
        ),
        None => ("not_yet", counted.bytes, 0, 0),
    };
    json!({
        "id": row.id(),
        "kind": row.kind().as_str(),
        "bytes": bytes,
        "safe_bytes": safe_bytes,
        "known": known,
        "used_by": counted.used_by,
        "items": items,
        "names": counted.names,
        "folder": count.folders.get(row.id()),
        "asks_first": counted.asks_first,
        "asked_about": counted.asks_first.then(|| count.asked_about(row)),
        "asked_names": counted.asks_first.then(|| count.asked_names(row, &xdg::home())),
        "removable": row.is_removed_by_storage() || row.is_removed_by_root(),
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
    fn a_row_says_what_it_was_until_it_is_counted_and_keeps_its_place() {
        let mut count = Count {
            rows: vec![
                counted(Row::Trash, 2, 2, true),
                counted(Row::BrowserCaches, 9, 1, false),
                counted(Row::Videos, 5, 0, false),
                counted(Row::Games, 1, 0, false),
            ],
            folders: BTreeMap::from([("videos".to_string(), "/home/alice/Films".to_string())]),
            ..Count::default()
        };
        let saved = |row: Row, bytes: u64| (row.id().to_string(), bytes * GB);
        let before = Saved {
            rows: BTreeMap::from([
                saved(Row::BrowserCaches, 8),
                saved(Row::Trash, 7),
                saved(Row::Games, 6),
            ]),
            safe: BTreeMap::from([saved(Row::BrowserCaches, 3), saved(Row::Trash, 7)]),
            items: BTreeMap::from([(Row::BrowserCaches.id().to_string(), 4)]),
            ..Saved::default()
        };
        let order = [Row::BrowserCaches, Row::Videos, Row::Trash, Row::Games];
        let told = |count: &Count| -> Vec<Value> {
            let rows = rows_on_the_wire(count, Some(&before), &order);
            let rows = rows.iter();
            rows.map(|row| {
                json!([
                    row["id"],
                    row["known"],
                    row["bytes"],
                    row["safe_bytes"],
                    row["items"]
                ])
            })
            .collect()
        };
        assert_eq!(
            told(&count),
            [
                json!(["browser_caches", "before", 8 * GB, 3 * GB, 4]),
                json!(["videos", "not_yet", 5 * GB, 0, 0]),
                json!(["trash", "now", 2 * GB, 2 * GB, 0]),
                json!(["games", "before", 6 * GB, 0, 0]),
            ]
        );
        count.is_done = true;
        assert_eq!(
            told(&count),
            [
                json!(["browser_caches", "now", 9 * GB, GB, 0]),
                json!(["videos", "now", 5 * GB, 0, 0]),
                json!(["trash", "now", 2 * GB, 2 * GB, 0]),
                json!(["games", "now", GB, 0, 0]),
            ]
        );
        let rows = rows_on_the_wire(&count, Some(&before), &order);
        assert_eq!(rows[1]["folder"], "/home/alice/Films");
        assert_eq!(rows[0]["folder"], Value::Null);
    }

    #[test]
    fn rows_too_small_to_show_are_in_the_rest() {
        let mut small = counted(Row::Logs, 0, 0, true);
        small.bytes = 400_000;
        let count = Count {
            rows: vec![small, counted(Row::Rest, 0, 0, true)],
            is_done: true,
            ..Count::default()
        };
        let mut order = RowOrder::default();
        order.follow(&count, None);
        let rows = rows_on_the_wire(&count, None, order.rows());
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (&rows[0]["id"], &rows[0]["bytes"]),
            (&json!("rest"), &json!(400_000))
        );
    }

    #[test]
    fn what_grew_comes_with_the_page_or_not_at_all() {
        let growth = |bytes: u64, since| {
            Some(Growth {
                bytes: bytes * GB,
                since,
                rows: Vec::new(),
            })
        };
        let used = |used: u64| Space {
            used: used * GB,
            total: 1000 * GB,
            ..Space::default()
        };
        let told = |grew: &Grew| {
            let growth = grew.told()?;
            Some((growth.bytes / GB, growth.since))
        };
        let mut grew = Grew::at_first(None, 100 * GB);
        grew.follow(growth(9, 1), &used(109));
        assert_eq!(told(&grew), None);
        let mut grew = Grew::at_first(growth(9, 1), 109 * GB);
        grew.follow(growth(10, 1), &used(110));
        assert_eq!(told(&grew), Some((10, 1)));
        for another_or_none in [growth(30, 0), None] {
            grew.follow(another_or_none, &used(111));
            assert_eq!(told(&grew), Some((11, 1)), "it keeps what it compares with");
        }
        grew.follow(None, &used(102));
        assert_eq!(told(&grew), None);
    }
}
