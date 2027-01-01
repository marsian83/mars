use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{oneshot, watch};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::Instant;

use super::super::files::trash::{self, MountTable};
use super::super::files::watching::{Change, Watches};
use super::items::{Depth, Item, Kept, Reader, TrashListing};
use super::mount_notice::MountNotice;
use super::order::TrashOrder;
use super::roots::{self, Root};
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::modules::fileops::mounts::FILE_SYSTEM_LIMIT;
use crate::util::inotify::Event;
use crate::util::sleep_until;
use crate::util::wire_path::wire_path;

const COALESCE: Duration = Duration::from_millis(150);
const WHOLE_SUMMARY: &str = "all";
const TRASH_PARTS: [&str; 2] = ["info", "files"];

#[derive(Default)]
enum Dirty {
    #[default]
    Clean,
    Names(BTreeSet<OsString>),
    Whole,
}

enum Touched {
    Item(OsString),
    Whole,
}

impl Dirty {
    fn note(&mut self, touched: Touched) {
        let Touched::Item(name) = touched else {
            *self = Dirty::Whole;
            return;
        };
        match self {
            Dirty::Whole => {}
            Dirty::Names(names) => {
                names.insert(name);
            }
            Dirty::Clean => *self = Dirty::Names(BTreeSet::from([name])),
        }
    }
}

#[derive(Default)]
struct Shelf {
    listing: TrashListing,
    held: Option<PathBuf>,
    reading: Option<u64>,
    unavailable: bool,
    dirty: Dirty,
}

struct Following {
    epoch: u64,
    depth: Depth,
    reader: Arc<Reader>,
    shelves: BTreeMap<Root, Shelf>,
    watches: Watches,
    mounts: Option<MountNotice>,
    flush_at: Option<Instant>,
}

enum Read {
    Whole(TrashListing),
    Named {
        depth: Depth,
        items: Vec<(OsString, Option<Kept>)>,
    },
}

impl Read {
    fn depth(&self) -> Depth {
        match self {
            Read::Whole(listing) => listing.depth,
            Read::Named { depth, .. } => *depth,
        }
    }

    fn kept_at(self, depth: Depth) -> Option<Read> {
        if self.depth() == depth {
            return Some(self);
        }
        match (self, depth) {
            (_, Depth::Rows) => None,
            (Read::Whole(mut listing), Depth::Count) => {
                listing.forget_rows();
                Some(Read::Whole(listing))
            }
            (Read::Named { items, .. }, Depth::Count) => Some(Read::Named {
                depth,
                items: items
                    .into_iter()
                    .map(|(name, kept)| (name, kept.map(|_| Kept::Counted)))
                    .collect(),
            }),
        }
    }
}

enum Done {
    Mounts {
        epoch: u64,
        table: MountTable,
    },
    Read {
        root: Root,
        ticket: u64,
        read: Option<Read>,
    },
    Hung {
        root: Root,
        ticket: u64,
        still: JoinHandle<Read>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InFlight {
    Answering,
    Hung,
}

pub(super) struct Serving {
    ctx: Ctx,
    lists: HashMap<String, TrashOrder>,
    summaries: HashSet<String>,
    following: Option<Following>,
    epochs: u64,
    jobs: JoinSet<Done>,
    in_flight: BTreeMap<Root, InFlight>,
    tickets: u64,
    news: watch::Receiver<()>,
}

async fn watch_events(following: Option<&Following>) -> io::Result<Vec<Event>> {
    match following {
        Some(following) => following.watches.events().await,
        None => std::future::pending().await,
    }
}

async fn mounts_changed(following: Option<&Following>) -> io::Result<()> {
    match following.and_then(|following| following.mounts.as_ref()) {
        Some(mounts) => mounts.changed().await,
        None => std::future::pending().await,
    }
}

fn hold(watches: &mut Watches, trash: &Path) {
    for part in TRASH_PARTS {
        watches.hold(&trash.join(part));
    }
}

fn release(watches: &mut Watches, trash: &Path) {
    for part in TRASH_PARTS {
        watches.release(&trash.join(part));
    }
}

fn touched(change: &Change) -> Option<Touched> {
    let part = change.path.file_name()?;
    let Some(name) = &change.name else {
        return Some(Touched::Whole);
    };
    if part == "info" {
        let name = trash::trash_name_of_info(name)?;
        return Some(Touched::Item(name.to_os_string()));
    }
    Some(Touched::Item(name.clone()))
}

impl Following {
    fn shelf_of(&mut self, change: &Change) -> Option<&mut Shelf> {
        let trash = change.path.parent()?;
        self.shelves
            .values_mut()
            .find(|shelf| shelf.held.as_deref() == Some(trash))
    }

    fn note_events(&mut self, events: Vec<Event>) {
        for change in self.watches.changes(events) {
            let Some(touched) = touched(&change) else {
                continue;
            };
            if let Some(shelf) = self.shelf_of(&change) {
                shelf.dirty.note(touched);
                self.flush_at
                    .get_or_insert_with(|| Instant::now() + COALESCE);
            }
        }
    }

    fn rows(&self, order: TrashOrder) -> Vec<Value> {
        let mut items: Vec<(&Root, &Path, &Item)> = Vec::new();
        for (root, shelf) in &self.shelves {
            let Some(trash) = shelf.listing.trash.as_deref() else {
                continue;
            };
            items.extend(shelf.listing.rows().map(|item| (root, trash, item)));
        }
        items.sort_by(|(_, _, a), (_, _, b)| order.compare(a, b));
        items
            .into_iter()
            .map(|(root, trash, item)| item.row(trash, root))
            .collect()
    }

    fn home_read_or_unavailable(&self) -> bool {
        self.shelves
            .get(&Root::Home)
            .is_some_and(|shelf| shelf.unavailable || shelf.held.is_some())
    }

    fn rows_ready(&self) -> bool {
        self.shelves
            .values()
            .all(|shelf| shelf.unavailable || shelf.listing.depth == Depth::Rows)
    }

    fn landed(&mut self, root: &Root, ticket: u64, read: Option<Read>) -> bool {
        let awaited = self
            .shelves
            .get_mut(root)
            .filter(|shelf| shelf.reading == Some(ticket));
        let Some(shelf) = awaited else {
            return false;
        };
        shelf.reading = None;
        shelf.unavailable = false;
        match read.and_then(|read| read.kept_at(self.depth)) {
            Some(Read::Whole(listing)) => {
                if shelf.held != listing.waited_for {
                    if let Some(held) = shelf.held.take() {
                        release(&mut self.watches, &held);
                    }
                    if let Some(waited_for) = &listing.waited_for {
                        hold(&mut self.watches, waited_for);
                    }
                    shelf.held.clone_from(&listing.waited_for);
                }
                shelf.listing = listing;
            }
            Some(Read::Named { items, .. }) => {
                for (name, kept) in items {
                    match kept {
                        Some(kept) => shelf.listing.items.insert(name, kept),
                        None => shelf.listing.items.remove(&name),
                    };
                }
            }
            None => shelf.dirty.note(Touched::Whole),
        }
        if !matches!(shelf.dirty, Dirty::Clean) {
            self.flush_at
                .get_or_insert_with(|| Instant::now() + COALESCE);
        }
        true
    }

    fn deepen(&mut self) {
        if self.depth == Depth::Rows {
            return;
        }
        self.depth = Depth::Rows;
        for shelf in self.shelves.values_mut() {
            shelf.dirty.note(Touched::Whole);
        }
        self.flush_at.get_or_insert_with(Instant::now);
    }

    fn forget_rows(&mut self) {
        self.depth = Depth::Count;
        for shelf in self.shelves.values_mut() {
            shelf.listing.forget_rows();
        }
    }

    fn summary(&self) -> Value {
        let mut trashes = Vec::new();
        let mut unavailable = Vec::new();
        let mut truncated = false;
        for (root, shelf) in &self.shelves {
            if shelf.unavailable {
                unavailable.push(root.top().map(wire_path));
            }
            truncated |= shelf.listing.truncated;
            if let Some(trash) = &shelf.listing.trash {
                trashes.push(json!({
                    "top": root.top().map(wire_path),
                    "path": wire_path(trash),
                    "count": shelf.listing.items.len(),
                }));
            }
        }
        let count: usize = self
            .shelves
            .values()
            .map(|shelf| shelf.listing.items.len())
            .sum();
        json!({
            "count": count,
            "empty": count == 0,
            "trashes": trashes,
            "truncated": truncated,
            "unavailable": unavailable,
        })
    }
}

impl Serving {
    pub(super) fn new(ctx: Ctx, news: watch::Receiver<()>) -> Serving {
        Serving {
            ctx,
            lists: HashMap::new(),
            summaries: HashSet::new(),
            following: None,
            epochs: 0,
            jobs: JoinSet::new(),
            in_flight: BTreeMap::new(),
            tickets: 0,
            news,
        }
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        loop {
            let flush_at = self
                .following
                .as_ref()
                .and_then(|following| following.flush_at);
            tokio::select! {
                cmd = self.ctx.cmd() => self.answer(cmd).await,
                events = watch_events(self.following.as_ref()) => {
                    if let Some(following) = &mut self.following {
                        following.note_events(events?);
                    }
                }
                changed = mounts_changed(self.following.as_ref()) => {
                    changed?;
                    self.read_mounts();
                }
                Ok(()) = self.news.changed() => self.reread_leftovers(),
                () = sleep_until(flush_at) => self.flush(),
                Some(done) = self.jobs.join_next(), if !self.jobs.is_empty() => {
                    if let Ok(done) = done {
                        self.finished(done);
                    }
                }
            }
        }
    }

    async fn answer(&mut self, cmd: Cmd) {
        match cmd.verb.as_str() {
            "topic.open" => self.open_topic(&cmd.args).await,
            "topic.close" => self.close_topic(&cmd.args),
            verb => cmd
                .reply
                .err(CmdError::unknown(format!("no command {verb}"))),
        }
    }

    async fn open_topic(&mut self, args: &Value) {
        let topic = args["topic"].as_str().unwrap_or_default().to_string();
        let parts: Vec<&str> = args["args"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let family = topic
            .split_once('/')
            .map_or(topic.as_str(), |(family, _)| family);
        match (family, parts.as_slice()) {
            ("trash.items", [order]) if let Ok(order) = order.parse() => {
                self.lists.insert(topic, order);
            }
            ("trash.summary", [WHOLE_SUMMARY]) => {
                self.summaries.insert(topic);
            }
            ("trash.items", _) => {
                log::info!("trash: {topic} names no order");
                self.ctx.list(&topic, Vec::new());
                return;
            }
            _ => {
                log::info!("trash: {topic} names nothing to show");
                self.ctx.state(&topic, json!({"error": "failed"}));
                return;
            }
        }
        let depth = self.depth_wanted();
        let Some(following) = &mut self.following else {
            self.start_following(depth).await;
            return;
        };
        if depth == Depth::Rows {
            following.deepen();
        }
        self.reread_leftovers();
        self.publish();
    }

    fn depth_wanted(&self) -> Depth {
        if self.lists.is_empty() {
            Depth::Count
        } else {
            Depth::Rows
        }
    }

    fn close_topic(&mut self, args: &Value) {
        let topic = args["topic"].as_str().unwrap_or_default();
        self.lists.remove(topic);
        self.summaries.remove(topic);
        if self.lists.is_empty() && self.summaries.is_empty() {
            self.following = None;
        } else if let Some(following) = &mut self.following
            && self.lists.is_empty()
        {
            following.forget_rows();
        }
    }

    async fn start_following(&mut self, depth: Depth) {
        let Ok(reader) = tokio::task::spawn_blocking(Reader::load).await else {
            log::warn!("trash: the trash reader could not start");
            return;
        };
        let mounts = MountNotice::open()
            .inspect_err(|error| log::warn!("trash: drives coming and going go unseen: {error}"))
            .ok();
        self.epochs += 1;
        self.following = Some(Following {
            epoch: self.epochs,
            depth,
            reader: Arc::new(reader),
            shelves: BTreeMap::new(),
            watches: Watches::default(),
            mounts,
            flush_at: None,
        });
        self.read_mounts();
    }

    fn read_mounts(&mut self) {
        let Some(following) = &self.following else {
            return;
        };
        let epoch = following.epoch;
        self.jobs.spawn_blocking(move || Done::Mounts {
            epoch,
            table: MountTable::read(),
        });
    }

    fn following_in(&mut self, epoch: u64) -> Option<&mut Following> {
        self.following
            .as_mut()
            .filter(|following| following.epoch == epoch)
    }

    fn finished(&mut self, done: Done) {
        match done {
            Done::Mounts { epoch, table } => self.mounts_read(epoch, &table),
            Done::Read { root, ticket, read } => {
                self.in_flight.remove(&root);
                self.trash_read(&root, ticket, read);
            }
            Done::Hung {
                root,
                ticket,
                still,
            } => {
                self.in_flight.insert(root.clone(), InFlight::Hung);
                if let Some(shelf) = self
                    .following
                    .as_mut()
                    .and_then(|following| following.shelves.get_mut(&root))
                {
                    shelf.unavailable = true;
                }
                self.jobs.spawn(async move {
                    Done::Read {
                        root,
                        ticket,
                        read: still.await.ok(),
                    }
                });
                self.publish();
            }
        }
    }

    fn flush_soon(&mut self) {
        if let Some(following) = &mut self.following {
            following
                .flush_at
                .get_or_insert_with(|| Instant::now() + COALESCE);
        }
    }

    fn reread_leftovers(&mut self) {
        let Some(following) = &mut self.following else {
            return;
        };
        for (root, shelf) in &mut following.shelves {
            if !root.watched() {
                shelf.dirty.note(Touched::Whole);
            }
        }
        self.flush_soon();
    }

    fn mounts_read(&mut self, epoch: u64, table: &MountTable) {
        let Some(following) = self.following_in(epoch) else {
            return;
        };
        let wanted = roots::roots(table);
        let gone: Vec<Root> = following
            .shelves
            .keys()
            .filter(|root| !wanted.contains(root))
            .cloned()
            .collect();
        for root in gone {
            if let Some(held) = following.shelves.remove(&root).and_then(|shelf| shelf.held) {
                release(&mut following.watches, &held);
            }
        }
        for root in wanted {
            following.shelves.entry(root).or_insert_with(|| Shelf {
                dirty: Dirty::Whole,
                ..Shelf::default()
            });
        }
        self.flush();
        self.publish();
    }

    fn trash_read(&mut self, root: &Root, ticket: u64, read: Option<Read>) {
        let Some(following) = &mut self.following else {
            return;
        };
        if following.landed(root, ticket, read) {
            self.publish();
        } else {
            self.flush_soon();
        }
    }

    fn flush(&mut self) {
        let Some(following) = &mut self.following else {
            return;
        };
        following.flush_at = None;
        let mut reads = Vec::new();
        for (root, shelf) in &mut following.shelves {
            if matches!(shelf.dirty, Dirty::Clean) {
                continue;
            }
            if let Some(in_flight) = self.in_flight.get(root) {
                shelf.unavailable |= *in_flight == InFlight::Hung;
                continue;
            }
            let read = match (std::mem::take(&mut shelf.dirty), &shelf.listing.trash) {
                (Dirty::Names(names), Some(trash)) => Some(Pending::Named {
                    trash: trash.clone(),
                    names: names.into_iter().collect(),
                }),
                _ => None,
            };
            self.tickets += 1;
            shelf.reading = Some(self.tickets);
            self.in_flight.insert(root.clone(), InFlight::Answering);
            reads.push((root.clone(), self.tickets, read.unwrap_or(Pending::Whole)));
        }
        for (root, ticket, pending) in reads {
            self.spawn_read(root, ticket, pending);
        }
    }

    fn spawn_read(&mut self, root: Root, ticket: u64, pending: Pending) {
        let Some(following) = &self.following else {
            return;
        };
        let reader = Arc::clone(&following.reader);
        let depth = following.depth;
        let read_root = root.clone();
        let (answered, probed) = oneshot::channel();
        let handle = tokio::task::spawn_blocking(move || {
            let answered = || {
                answered.send(()).ok();
            };
            match pending {
                Pending::Whole => Read::Whole(reader.at(depth).whole(&read_root, answered)),
                Pending::Named { trash, names } => Read::Named {
                    depth,
                    items: reader.at(depth).named(&trash, &read_root, &names, answered),
                },
            }
        });
        self.jobs.spawn(async move {
            if tokio::time::timeout(FILE_SYSTEM_LIMIT, probed)
                .await
                .is_err()
            {
                return Done::Hung {
                    root,
                    ticket,
                    still: handle,
                };
            }
            Done::Read {
                root,
                ticket,
                read: handle.await.ok(),
            }
        });
    }

    fn publish(&self) {
        let Some(following) = &self.following else {
            return;
        };
        if !following.home_read_or_unavailable() {
            return;
        }
        if following.rows_ready() {
            for (topic, order) in &self.lists {
                self.ctx.list(topic, following.rows(*order));
            }
        }
        if !self.summaries.is_empty() {
            let summary = following.summary();
            for topic in &self.summaries {
                self.ctx.state(topic, summary.clone());
            }
        }
    }
}

enum Pending {
    Whole,
    Named {
        trash: PathBuf,
        names: Vec<OsString>,
    },
}

#[cfg(test)]
mod tests;
