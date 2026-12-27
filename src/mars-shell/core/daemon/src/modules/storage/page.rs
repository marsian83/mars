use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::Instant;

use super::counting::{Kind, ROWS, Row, RowCount};
use super::telling::Told;
use super::warnings::is_low;
use crate::module::Ctx;
use crate::util::disk_space::DiskSpace;
use crate::util::helper::{Call, Helper, Program, Reply};
use crate::util::sleep_until;

pub(super) const DISK: &str = "storage.disk";
pub(super) const ROW_LIST: &str = "storage.rows";
pub(super) const INSIDE: &str = "storage.inside";
pub(super) const COUNT_OP: &str = "storage.count";
const FRESH_FOR: Duration = Duration::from_mins(2);

pub(super) struct Page {
    ctx: Ctx,
    is_open: bool,
    open_rows: BTreeSet<String>,
    counting: Option<Call>,
    shown: Option<Told>,
    fresh_until: Option<Instant>,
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
            ctx,
            is_open: false,
            open_rows: BTreeSet::new(),
            counting: None,
            shown: None,
            fresh_until: None,
        }
    }

    pub(super) fn is_followed(&mut self, is_open: bool) {
        if is_open == self.is_open {
            return;
        }
        self.is_open = is_open;
        if !is_open {
            self.stop_counting();
            if self.fresh_until.is_none() {
                self.forget();
            }
        } else if self.fresh_until.is_some() {
            self.publish();
        } else {
            self.start_counting();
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
            () = sleep_until(self.fresh_until) => {
                self.is_no_longer_fresh();
                return;
            }
        };
        match reply {
            Reply::Note(count) => self.counted(count),
            Reply::Done(_) => {
                self.counting = None;
                self.fresh_until = Some(Instant::now() + FRESH_FOR);
            }
            Reply::Failed(failure) => self.gave_up(&failure.msg),
            Reply::Gone => self.gave_up("its helper stopped"),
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

    fn start_counting(&mut self) {
        let started = Helper::spawn(Program::Core, Duration::ZERO)
            .and_then(|helper| helper.call(COUNT_OP, json!({})));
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
        self.counting = None;
        self.ctx.state(DISK, json!({"failed": true}));
    }

    fn is_no_longer_fresh(&mut self) {
        self.fresh_until = None;
        if !self.is_open {
            self.forget();
        }
    }

    fn forget(&mut self) {
        self.shown = None;
        self.ctx.state(DISK, json!({"counting": true}));
        self.ctx.list(ROW_LIST, Vec::new());
    }

    fn counted(&mut self, told: Value) {
        match serde_json::from_value(told) {
            Ok(told) => {
                self.shown = Some(told);
                self.publish();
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
        let rows = ROWS.iter().filter_map(|(row, id, kind)| {
            let counted = count.rows.iter().find(|counted| counted.id == *id);
            let before = before
                .as_ref()
                .and_then(|before| before.rows.get(*id))
                .copied();
            on_the_wire(*row, *kind, counted, before)
        });
        self.ctx.list(ROW_LIST, rows.collect());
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
                "safe_bytes": count.rows.iter().map(|row| row.safe_bytes).sum::<u64>(),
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

async fn next_reply(counting: Option<&mut Call>) -> Reply {
    match counting {
        Some(call) => call.next().await,
        None => std::future::pending().await,
    }
}

fn on_the_wire(
    row: Row,
    kind: Kind,
    counted: Option<&RowCount>,
    before: Option<u64>,
) -> Option<Value> {
    let none = RowCount::default();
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
        })
    })
}
