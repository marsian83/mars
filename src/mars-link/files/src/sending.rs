use std::collections::BTreeMap;
use std::collections::VecDeque;
use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use mars_link_core::Lane;
use mars_link_proto::PublicKey;
use tokio::sync::mpsc;
use tokio::time;

use crate::layout::Layout;
use crate::layout::Position;
use crate::transfers::Afterwards;
use crate::transfers::AppUpdate;
use crate::transfers::ClipboardCopy;
use crate::transfers::Failure;
use crate::transfers::FileInfo;
use crate::transfers::Outcome;
use crate::transfers::Refusal;
use crate::transfers::Shared;
use crate::transfers::Sources;
use crate::transfers::TransferEvent;
use crate::transfers::TransferId;
use crate::wire;
use crate::wire::Ack;
use crate::wire::Answer;

pub(crate) const PROGRESS_GAP: Duration = Duration::from_millis(250);
pub(crate) const PROGRESS_LIMIT: Duration = Duration::from_mins(1);
const ANSWER_LIMIT: Duration = Duration::from_mins(1);
const STALL_REWIND: Duration = Duration::from_secs(8);
const LANE_CHECK: Duration = Duration::from_millis(250);
const IDLE_TICK: Duration = Duration::from_millis(250);
const WINDOW_BYTES: u64 = 8 * 1024 * 1024;
const CHUNKS_PER_READ: usize = 16;
const TRICKLE_GAP: Duration = Duration::from_millis(500);

pub(crate) enum SenderInput {
    Answer(Answer),
    Ack(Ack),
    CancelHere,
    CancelThere(String),
}

pub(crate) struct Outgoing {
    pub(crate) transfer: TransferId,
    pub(crate) peer: PublicKey,
    pub(crate) files: Vec<FileInfo>,
    pub(crate) sources: Box<dyn Sources>,
    pub(crate) app: Option<AppUpdate>,
    pub(crate) clipboard: Option<ClipboardCopy>,
}

pub(crate) async fn run(
    shared: Arc<Shared>,
    outgoing: Outgoing,
    input: mpsc::UnboundedReceiver<SenderInput>,
) {
    let transfer = outgoing.transfer;
    let peer = outgoing.peer;
    let count = outgoing.files.len();
    let outcome = match Layout::new(outgoing.files.iter().map(|file| file.size).collect()) {
        Some(layout) => {
            let total = layout.total();
            log::info!("sending {count} files, {total} bytes, to {peer}");
            let started = Instant::now();
            let mut sending = Sending::new(&shared, outgoing, layout, input);
            let outcome = sending.run().await;
            log_speed(&outcome, total, started.elapsed());
            outcome
        }
        None => Outcome::Failed(Failure::Read),
    };
    let reason = match outcome {
        Outcome::Canceled { here: true } => Some(wire::CANCELED),
        Outcome::Failed(Failure::Read | Failure::LinkLost | Failure::NoAnswer) => {
            Some(wire::FAILED)
        }
        _ => None,
    };
    if let Some(reason) = reason {
        shared.tell(peer, wire::cancel(transfer, reason));
    }
    shared.finish(transfer, outcome, Afterwards::Nothing);
}

fn log_speed(outcome: &Outcome, total: u64, took: Duration) {
    if *outcome == Outcome::Done {
        let rate = total as f64 / took.as_secs_f64().max(f64::EPSILON) / 1e6;
        log::info!("sent {total} bytes in {took:.1?}, {rate:.1} MB/s");
    } else {
        log::info!("sending ended: {outcome:?}");
    }
}

struct Prepared {
    message: Vec<u8>,
    after: Position,
}

struct Sending<'a> {
    shared: &'a Shared,
    transfer: TransferId,
    peer: PublicKey,
    files: Vec<FileInfo>,
    app: Option<AppUpdate>,
    clipboard: Option<ClipboardCopy>,
    layout: Layout,
    sources: Box<dyn Sources>,
    opened: BTreeMap<usize, Arc<File>>,
    input: mpsc::UnboundedReceiver<SenderInput>,
    acked: Position,
    sent: Position,
    ready: VecDeque<Prepared>,
    lane: Option<Lane>,
    lane_checked: Instant,
    acked_at: Instant,
    rewound_at: Instant,
    told_progress: (Instant, u64),
    trickled_at: Instant,
}

type Step = Result<(), Outcome>;

impl<'a> Sending<'a> {
    fn new(
        shared: &'a Shared,
        outgoing: Outgoing,
        layout: Layout,
        input: mpsc::UnboundedReceiver<SenderInput>,
    ) -> Self {
        let now = Instant::now();
        Self {
            shared,
            transfer: outgoing.transfer,
            peer: outgoing.peer,
            files: outgoing.files,
            app: outgoing.app,
            clipboard: outgoing.clipboard,
            layout,
            sources: outgoing.sources,
            opened: BTreeMap::new(),
            input,
            acked: Position::default(),
            sent: Position::default(),
            ready: VecDeque::new(),
            lane: None,
            lane_checked: now,
            acked_at: now,
            rewound_at: now,
            told_progress: (now, u64::MAX),
            trickled_at: now,
        }
    }

    async fn run(&mut self) -> Outcome {
        match self.stream().await {
            Ok(()) => Outcome::Done,
            Err(outcome) => outcome,
        }
    }

    async fn stream(&mut self) -> Step {
        self.offer().await?;
        let now = Instant::now();
        self.acked_at = now;
        self.rewound_at = now;
        self.tell_progress(true);
        while self.acked < self.layout.end() {
            while let Ok(input) = self.input.try_recv() {
                self.apply(input)?;
            }
            self.check_timers()?;
            if self.may_send() {
                self.send_next().await?;
            } else {
                self.wait_for_input().await?;
            }
            self.tell_progress(false);
        }
        self.tell_progress(true);
        Ok(())
    }

    async fn offer(&mut self) -> Step {
        let offer = wire::offer(
            self.transfer,
            &self.files,
            self.app.as_ref(),
            self.clipboard,
        );
        let sent = self
            .shared
            .node
            .send(self.peer, offer)
            .await
            .map_err(|_| Outcome::Failed(Failure::Stopping))?;
        if !sent {
            return Err(Outcome::Failed(Failure::NotLinked));
        }
        let deadline = time::Instant::now() + ANSWER_LIMIT;
        loop {
            let input = tokio::select! {
                input = self.input.recv() => input,
                () = time::sleep_until(deadline) => return Err(Outcome::Failed(Failure::NoAnswer)),
            };
            match input {
                Some(SenderInput::Answer(answer)) => return answered(&answer),
                Some(SenderInput::Ack(_)) => {}
                Some(input) => self.apply(input)?,
                None => return Err(Outcome::Canceled { here: true }),
            }
        }
    }

    fn apply(&mut self, input: SenderInput) -> Step {
        match input {
            SenderInput::Answer(_) => Ok(()),
            SenderInput::Ack(ack) => {
                self.acked_up_to(&ack);
                Ok(())
            }
            SenderInput::CancelHere => Err(Outcome::Canceled { here: true }),
            SenderInput::CancelThere(reason) => Err(canceled_there(&reason)),
        }
    }

    fn acked_up_to(&mut self, ack: &Ack) {
        let Ok(file) = usize::try_from(ack.file) else {
            return;
        };
        let at = Position {
            file,
            offset: ack.offset,
        };
        if at > self.layout.end() || at < self.acked {
            return;
        }
        if at > self.acked {
            self.acked = at;
            self.acked_at = Instant::now();
            self.opened = self.opened.split_off(&at.file);
        }
        if (ack.resend && self.sent > at) || self.sent < at {
            self.rewind_to(at);
        }
    }

    fn rewind_to(&mut self, at: Position) {
        self.sent = at;
        self.ready.clear();
        self.rewound_at = Instant::now();
    }

    fn check_timers(&mut self) -> Step {
        if self.acked_at.elapsed() >= PROGRESS_LIMIT {
            return Err(Outcome::Failed(Failure::LinkLost));
        }
        let stalled = self.acked_at.elapsed().min(self.rewound_at.elapsed()) >= STALL_REWIND;
        if self.sent > self.acked && stalled {
            log::debug!("no acknowledgement for {STALL_REWIND:?}: sending again from the last one");
            self.rewind_to(self.acked);
            self.lane = None;
        }
        Ok(())
    }

    fn may_send(&self) -> bool {
        let in_flight = self.layout.bytes_before(self.sent) - self.layout.bytes_before(self.acked);
        self.sent < self.layout.end() && in_flight < WINDOW_BYTES && !self.held_back()
    }

    fn held_back(&self) -> bool {
        self.app.is_some()
            && self.trickled_at.elapsed() < TRICKLE_GAP
            && self.shared.foreground_busy()
    }

    async fn send_next(&mut self) -> Step {
        let Some(lane) = self.current_lane().await? else {
            return self.wait_for_input().await;
        };
        if self.ready.is_empty() {
            self.prepare().await?;
        }
        let input = tokio::select! {
            slot = lane.reserve() => {
                if let Ok(slot) = slot {
                    let prepared = self.ready.pop_front().expect("a chunk was prepared");
                    self.sent = prepared.after;
                    self.trickled_at = Instant::now();
                    slot.send(prepared.message);
                } else {
                    self.lane = None;
                    self.rewind_to(self.acked);
                }
                return Ok(());
            }
            input = self.input.recv() => input,
        };
        match input {
            Some(input) => self.apply(input),
            None => Err(Outcome::Canceled { here: true }),
        }
    }

    async fn current_lane(&mut self) -> Result<Option<Lane>, Outcome> {
        let usable = self.lane.as_ref().is_some_and(|lane| !lane.is_closed());
        if usable && self.lane_checked.elapsed() < LANE_CHECK {
            return Ok(self.lane.clone());
        }
        let fresh = self
            .shared
            .node
            .lane(self.peer)
            .await
            .map_err(|_| Outcome::Failed(Failure::Stopping))?;
        self.lane_checked = Instant::now();
        if let Some(old) = &self.lane {
            if old.is_closed() {
                log::debug!("the {:?} link ended mid-transfer", old.via());
                self.rewind_to(self.acked);
            } else if let Some(new) = fresh.as_ref().filter(|new| !new.same_link(old)) {
                log::debug!(
                    "moving the transfer from {:?} to {:?}",
                    old.via(),
                    new.via()
                );
            }
        }
        self.lane = fresh;
        Ok(self.lane.clone())
    }

    async fn prepare(&mut self) -> Step {
        let start = self.sent;
        let file = self.opened_file(start.file)?;
        let size = self.layout.size(start.file);
        let transfer = self.transfer;
        let read = tokio::task::spawn_blocking(move || {
            read_chunks(&file, transfer, start, size, CHUNKS_PER_READ)
        })
        .await
        .map_err(|_| Outcome::Failed(Failure::Read))?;
        let chunks = read.map_err(|error| {
            log::warn!("reading a file to send failed: {}", error.kind());
            Outcome::Failed(Failure::Read)
        })?;
        self.ready.extend(chunks);
        Ok(())
    }

    fn opened_file(&mut self, index: usize) -> Result<Arc<File>, Outcome> {
        if let Some(file) = self.opened.get(&index) {
            return Ok(Arc::clone(file));
        }
        let file = self.sources.open(index).map_err(|error| {
            log::warn!("opening a file to send failed: {}", error.kind());
            Outcome::Failed(Failure::Read)
        })?;
        let file = Arc::new(file);
        self.opened.insert(index, Arc::clone(&file));
        Ok(file)
    }

    async fn wait_for_input(&mut self) -> Step {
        let input = tokio::select! {
            input = self.input.recv() => input,
            () = time::sleep(IDLE_TICK) => return Ok(()),
        };
        match input {
            Some(input) => self.apply(input),
            None => Err(Outcome::Canceled { here: true }),
        }
    }

    fn tell_progress(&mut self, now: bool) {
        let done = self.layout.bytes_before(self.acked);
        let (told_at, told) = self.told_progress;
        if done == told || (!now && told_at.elapsed() < PROGRESS_GAP) {
            return;
        }
        self.told_progress = (Instant::now(), done);
        self.shared.emit(TransferEvent::Progress {
            transfer: self.transfer,
            done,
            total: self.layout.total(),
        });
    }
}

fn answered(answer: &Answer) -> Step {
    if answer.accepted {
        return Ok(());
    }
    let refusal = match answer.refused.as_deref() {
        Some(wire::REFUSED_SPACE) => Refusal::NoSpace {
            free: answer.free.unwrap_or_default(),
        },
        _ => Refusal::Declined,
    };
    Err(Outcome::Refused(refusal))
}

fn canceled_there(reason: &str) -> Outcome {
    match reason {
        wire::FAILED => Outcome::Failed(Failure::PeerFailed),
        wire::UNKNOWN => Outcome::Failed(Failure::Forgotten),
        wire::STALLED => Outcome::Failed(Failure::LinkLost),
        _ => Outcome::Canceled { here: false },
    }
}

fn read_chunks(
    file: &File,
    transfer: TransferId,
    start: Position,
    size: u64,
    most: usize,
) -> io::Result<Vec<Prepared>> {
    let index = u32::try_from(start.file).map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut offset = start.offset;
    let mut chunks = Vec::with_capacity(most);
    loop {
        let length = (size - offset).min(wire::CHUNK_DATA_BYTES);
        let mut message = wire::chunk_message(
            transfer,
            index,
            offset,
            usize::try_from(length).map_err(|_| io::ErrorKind::InvalidInput)?,
        );
        file.read_exact_at(&mut message[wire::DATA_HEADER_LEN..], offset)?;
        offset += length;
        let after = if offset == size {
            Position::start_of(start.file + 1)
        } else {
            Position {
                file: start.file,
                offset,
            }
        };
        chunks.push(Prepared { message, after });
        if offset == size || chunks.len() == most {
            return Ok(chunks);
        }
    }
}
