use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use mars_core_proto::FromCore;
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::net::unix::OwnedWriteHalf;
use tokio::sync::Notify;

use super::client::ClientId;
use super::hub_handle::Hub;
use super::line::Line;
use super::outgoing::{ListSnapshot, Outgoing, Part};

const HIGH: usize = 4 * 1024 * 1024;
const LOW: usize = 1024 * 1024;
const MAX: usize = 32 * 1024 * 1024;
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const BYE_TIMEOUT: Duration = Duration::from_secs(1);
const BATCH: usize = 64 * 1024;

enum Item {
    Line(Line),
    Val(String),
    List { snapshot: ListSnapshot, sent: usize },
}

enum Piece {
    Bytes(Vec<u8>),
    Line(Line),
    List(ListSnapshot, usize),
    Nothing,
}

#[derive(Default)]
struct State {
    queue: VecDeque<Item>,
    bytes: usize,
    lists: usize,
    dirty: BTreeSet<String>,
    vals: HashMap<String, Value>,
    close: Option<String>,
}

pub struct Outbox {
    pub id: ClientId,
    st: Mutex<State>,
    wake: Notify,
    closing: Notify,
    gone: AtomicBool,
}

impl Outbox {
    #[must_use]
    pub(super) fn new(id: ClientId) -> Arc<Outbox> {
        Arc::new(Outbox {
            id,
            st: Mutex::new(State::default()),
            wake: Notify::new(),
            closing: Notify::new(),
            gone: AtomicBool::new(false),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        crate::util::held_or_restart(&self.st, "an outbox")
    }

    pub fn push(&self, line: Line) {
        self.push_outgoing(Outgoing::Line(line));
    }

    fn push_outgoing(&self, outgoing: Outgoing) {
        let mut st = self.lock();
        if st.close.is_some() {
            return;
        }
        match outgoing {
            Outgoing::Line(line) => {
                st.bytes += line.len();
                st.queue.push_back(Item::Line(line));
            }
            Outgoing::List(snapshot) => {
                st.lists += 1;
                st.queue.push_back(Item::List { snapshot, sent: 0 });
            }
        }
        if st.bytes > MAX {
            drop(st);
            self.close("lagging");
            return;
        }
        drop(st);
        self.wake.notify_one();
    }

    pub(super) fn push_snap(&self, topic: &str, snap: Outgoing) {
        self.lock().dirty.remove(topic);
        self.push_outgoing(snap);
    }

    pub(super) fn push_change(&self, topic: &str, change: Outgoing) {
        let mut st = self.lock();
        if st.close.is_some() {
            return;
        }
        let list_behind_list = matches!(change, Outgoing::List(_)) && st.lists > 0;
        if st.bytes > HIGH || list_behind_list || st.dirty.contains(topic) {
            st.dirty.insert(topic.to_string());
            return;
        }
        drop(st);
        self.push_outgoing(change);
    }

    pub(super) fn push_val(&self, topic: &str, value: Value) {
        let mut st = self.lock();
        if st.close.is_some() {
            return;
        }
        if st.vals.insert(topic.to_string(), value).is_none() {
            st.queue.push_back(Item::Val(topic.to_string()));
        }
        drop(st);
        self.wake.notify_one();
    }

    pub(super) fn forget(&self, topic: &str) {
        let mut st = self.lock();
        st.dirty.remove(topic);
        st.vals.remove(topic);
        st.queue
            .retain(|item| !matches!(item, Item::List { snapshot, .. } if snapshot.is_of(topic)));
        st.lists = st
            .queue
            .iter()
            .filter(|item| matches!(item, Item::List { .. }))
            .count();
    }

    pub fn close(&self, why: &str) {
        let mut st = self.lock();
        if st.close.is_none() {
            st.close = Some(why.to_string());
            st.queue.clear();
            st.vals.clear();
            st.bytes = 0;
            st.lists = 0;
        }
        drop(st);
        self.wake.notify_one();
        self.closing.notify_waiters();
    }

    fn is_closing(&self) -> bool {
        self.lock().close.is_some() || self.gone.load(Ordering::Relaxed)
    }

    pub async fn closed(&self) {
        loop {
            let note = self.closing.notified();
            if self.is_closing() {
                return;
            }
            note.await;
        }
    }

    pub(super) fn take_dirty_if_drained(&self) -> BTreeSet<String> {
        let mut st = self.lock();
        if st.bytes < LOW && st.lists == 0 && st.close.is_none() {
            std::mem::take(&mut st.dirty)
        } else {
            BTreeSet::new()
        }
    }

    fn has_dirty(&self) -> bool {
        !self.lock().dirty.is_empty()
    }

    fn fill(&self, batch: &mut Vec<u8>) -> Option<String> {
        while batch.len() < BATCH {
            match self.next_piece() {
                Piece::Bytes(bytes) => batch.extend_from_slice(&bytes),
                Piece::Line(line) => batch.extend_from_slice(&line),
                Piece::List(snapshot, sent) => {
                    let part = snapshot.part_after(sent);
                    if self.mark_sent(&snapshot, sent, &part) {
                        batch.extend_from_slice(&part.line);
                    }
                }
                Piece::Nothing => break,
            }
        }
        if batch.is_empty() {
            self.lock().close.clone()
        } else {
            None
        }
    }

    fn next_piece(&self) -> Piece {
        let mut st = self.lock();
        if let Some(Item::List { snapshot, sent }) = st.queue.front() {
            return Piece::List(snapshot.clone(), *sent);
        }
        match st.queue.pop_front() {
            Some(Item::Line(line)) => {
                st.bytes -= line.len();
                Piece::Line(line)
            }
            Some(Item::Val(topic)) => {
                st.vals
                    .remove(&topic)
                    .map_or(Piece::Bytes(Vec::new()), |value| {
                        Piece::Bytes(
                            FromCore::Val {
                                topic: topic.as_str().into(),
                                data: Cow::Owned(value),
                            }
                            .to_line(),
                        )
                    })
            }
            Some(Item::List { .. }) | None => Piece::Nothing,
        }
    }

    fn mark_sent(&self, cut_from: &ListSnapshot, was_sent: usize, part: &Part) -> bool {
        let mut st = self.lock();
        let Some(Item::List { snapshot, sent }) = st.queue.front_mut() else {
            return false;
        };
        if *sent != was_sent || !snapshot.is_same(cut_from) {
            return false;
        }
        *sent = part.sent;
        if part.last {
            st.queue.pop_front();
            st.lists -= 1;
        }
        true
    }
}

pub async fn write_loop(out: Arc<Outbox>, hub: Hub, mut writer: OwnedWriteHalf) {
    let mut batch = Vec::with_capacity(BATCH);
    loop {
        let close = out.fill(&mut batch);
        if !batch.is_empty() {
            match tokio::time::timeout(WRITE_TIMEOUT, writer.write_all(&batch)).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => break,
                Err(_) => {
                    log::warn!(
                        "client {}: a write blocked for {} s: closing it",
                        out.id,
                        WRITE_TIMEOUT.as_secs()
                    );
                    break;
                }
            }
            batch.clear();
            if out.has_dirty() {
                hub.resnap_if_drained(&out);
            }
            continue;
        }
        if let Some(why) = close {
            if !why.is_empty() {
                say_bye_if_listening(&mut writer, &why).await;
            }
            break;
        }
        out.wake.notified().await;
    }
    shut_down_if_open(&mut writer).await;
    out.gone.store(true, Ordering::Relaxed);
    out.closing.notify_waiters();
}

async fn say_bye_if_listening(writer: &mut OwnedWriteHalf, why: &str) {
    let bye = FromCore::Bye {
        why: why.into(),
        proto: None,
    }
    .to_line();
    if let Ok(Err(error)) = tokio::time::timeout(BYE_TIMEOUT, writer.write_all(&bye)).await {
        log::debug!("bye {why} not sent: {error}");
    }
}

async fn shut_down_if_open(writer: &mut OwnedWriteHalf) {
    if let Err(error) = writer.shutdown().await {
        log::debug!("closing a client's socket: {error}");
    }
}
