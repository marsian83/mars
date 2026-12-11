use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::sync::Arc;
use std::sync::mpsc as std_mpsc;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use mars_link_proto::PublicKey;
use tokio::sync::mpsc;
use tokio::time;

use crate::layout::Layout;
use crate::layout::Position;
use crate::sending::PROGRESS_GAP;
use crate::sending::PROGRESS_LIMIT;
use crate::transfers::Afterwards;
use crate::transfers::Failure;
use crate::transfers::Outcome;
use crate::transfers::Shared;
use crate::transfers::Sinks;
use crate::transfers::TransferEvent;
use crate::transfers::TransferId;
use crate::wire;
use crate::wire::Chunk;

const ACK_EVERY_BYTES: u64 = 512 * 1024;
const ACK_EVERY: Duration = Duration::from_secs(1);
const RESEND_AGAIN: Duration = Duration::from_secs(1);
const IDLE_TICK: Duration = Duration::from_millis(500);

pub(crate) enum ReceiverInput {
    Chunk(Chunk),
    CancelHere,
    CancelThere(String),
}

pub(crate) struct Incoming {
    pub(crate) transfer: TransferId,
    pub(crate) peer: PublicKey,
    pub(crate) layout: Layout,
    pub(crate) sinks: Box<dyn Sinks>,
}

enum Job {
    Write {
        file: usize,
        offset: u64,
        data: Vec<u8>,
        closes: bool,
    },
    Discard,
}

enum Report {
    Written(Position),
    Saved { index: usize, location: String },
    Failed(io::Error),
}

pub(crate) async fn run(
    shared: Arc<Shared>,
    incoming: Incoming,
    input: mpsc::UnboundedReceiver<ReceiverInput>,
) {
    let (jobs, queued) = std_mpsc::channel();
    let (reports, heard) = mpsc::unbounded_channel();
    let sinks = incoming.sinks;
    let writer = thread::Builder::new()
        .name("mars-link files".to_owned())
        .spawn(move || write_all(sinks, &queued, &reports));
    let transfer = incoming.transfer;
    let peer = incoming.peer;
    if writer.is_err() {
        shared.tell(peer, wire::cancel(transfer, wire::FAILED));
        shared.finish(
            transfer,
            Outcome::Failed(Failure::Write),
            Afterwards::Cancel(wire::FAILED),
        );
        return;
    }
    let mut receiving = Receiving {
        shared: &shared,
        transfer,
        peer,
        layout: incoming.layout,
        input,
        heard,
        jobs,
        expected: Position::default(),
        written: Position::default(),
        acked: Position::default(),
        acked_at: Instant::now(),
        resend_asked: None,
        data_at: Instant::now(),
        told_progress: (Instant::now(), u64::MAX),
    };
    let outcome = receiving.run().await;
    let end = receiving.layout.end();
    let afterwards = match outcome {
        Outcome::Done => Afterwards::Ack(end),
        Outcome::Canceled { here: true } => Afterwards::Cancel(wire::CANCELED),
        _ => Afterwards::Cancel(wire::FAILED),
    };
    receiving.stop_writing(outcome != Outcome::Done).await;
    let reason = match outcome {
        Outcome::Canceled { here: true } => Some(wire::CANCELED),
        Outcome::Failed(Failure::Write | Failure::Garbled) => Some(wire::FAILED),
        Outcome::Failed(Failure::LinkLost) => Some(wire::STALLED),
        _ => None,
    };
    if let Some(reason) = reason {
        shared.tell(peer, wire::cancel(transfer, reason));
    }
    log::info!("receiving ended: {outcome:?}");
    shared.finish(transfer, outcome, afterwards);
}

struct Receiving<'a> {
    shared: &'a Shared,
    transfer: TransferId,
    peer: PublicKey,
    layout: Layout,
    input: mpsc::UnboundedReceiver<ReceiverInput>,
    heard: mpsc::UnboundedReceiver<Report>,
    jobs: std_mpsc::Sender<Job>,
    expected: Position,
    written: Position,
    acked: Position,
    acked_at: Instant,
    resend_asked: Option<(Position, Instant)>,
    data_at: Instant,
    told_progress: (Instant, u64),
}

type Step = Result<(), Outcome>;

impl Receiving<'_> {
    async fn run(&mut self) -> Outcome {
        match self.receive().await {
            Ok(()) => Outcome::Done,
            Err(outcome) => outcome,
        }
    }

    async fn receive(&mut self) -> Step {
        self.say(wire::answer(self.transfer, None)).await?;
        self.tell_progress(true);
        while self.written < self.layout.end() {
            tokio::select! {
                input = self.input.recv() => match input {
                    Some(input) => self.apply(input).await?,
                    None => return Err(Outcome::Canceled { here: true }),
                },
                report = self.heard.recv() => match report {
                    Some(report) => self.on_report(report).await?,
                    None => return Err(Outcome::Failed(Failure::Write)),
                },
                () = time::sleep(IDLE_TICK) => {}
            }
            if self.data_at.elapsed() >= PROGRESS_LIMIT {
                return Err(Outcome::Failed(Failure::LinkLost));
            }
            self.tell_progress(false);
        }
        self.say(wire::ack(self.transfer, self.written, false))
            .await?;
        self.tell_progress(true);
        Ok(())
    }

    async fn apply(&mut self, input: ReceiverInput) -> Step {
        match input {
            ReceiverInput::Chunk(chunk) => self.on_chunk(chunk).await,
            ReceiverInput::CancelHere => Err(Outcome::Canceled { here: true }),
            ReceiverInput::CancelThere(reason) => Err(if reason == wire::CANCELED {
                Outcome::Canceled { here: false }
            } else {
                Outcome::Failed(Failure::LinkLost)
            }),
        }
    }

    async fn on_chunk(&mut self, chunk: Chunk) -> Step {
        let length = chunk.data.len() as u64;
        let at = Position {
            file: chunk.file,
            offset: chunk.offset,
        };
        if !self.layout.holds(chunk.file, chunk.offset, length) {
            return Err(Outcome::Failed(Failure::Garbled));
        }
        if at < self.expected {
            return Ok(());
        }
        if at > self.expected {
            return self.ask_to_resend().await;
        }
        let end_offset = chunk.offset + length;
        let closes = end_offset == self.layout.size(chunk.file);
        if length == 0 && !closes {
            return Ok(());
        }
        self.expected = self.layout.after(chunk.file, end_offset);
        self.data_at = Instant::now();
        let job = Job::Write {
            file: chunk.file,
            offset: chunk.offset,
            data: chunk.data,
            closes,
        };
        self.jobs
            .send(job)
            .map_err(|_| Outcome::Failed(Failure::Write))
    }

    async fn ask_to_resend(&mut self) -> Step {
        let asked_lately = self
            .resend_asked
            .is_some_and(|(at, when)| at == self.expected && when.elapsed() < RESEND_AGAIN);
        if asked_lately {
            return Ok(());
        }
        self.resend_asked = Some((self.expected, Instant::now()));
        self.say(wire::ack(self.transfer, self.expected, true))
            .await
    }

    async fn on_report(&mut self, report: Report) -> Step {
        match report {
            Report::Written(at) => {
                self.written = at;
                let unacked = self.layout.bytes_before(at) - self.layout.bytes_before(self.acked);
                let due = unacked >= ACK_EVERY_BYTES
                    || at.file > self.acked.file
                    || self.acked_at.elapsed() >= ACK_EVERY;
                if due && at < self.layout.end() {
                    self.acked = at;
                    self.acked_at = Instant::now();
                    self.say(wire::ack(self.transfer, at, false)).await?;
                }
                Ok(())
            }
            Report::Saved { index, location } => {
                self.shared.emit(TransferEvent::Saved {
                    transfer: self.transfer,
                    index,
                    location,
                });
                Ok(())
            }
            Report::Failed(error) => {
                log::warn!("saving a received file failed: {}", error.kind());
                Err(Outcome::Failed(Failure::Write))
            }
        }
    }

    async fn say(&self, packet: Vec<u8>) -> Step {
        self.shared
            .node
            .send(self.peer, packet)
            .await
            .map(drop)
            .map_err(|_| Outcome::Failed(Failure::Stopping))
    }

    async fn stop_writing(&mut self, discard: bool) {
        if discard {
            self.jobs.send(Job::Discard).ok();
        }
        let (stop, _) = std_mpsc::channel();
        drop(std::mem::replace(&mut self.jobs, stop));
        while self.heard.recv().await.is_some() {}
    }

    fn tell_progress(&mut self, now: bool) {
        let done = self.layout.bytes_before(self.written);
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

fn write_all(
    mut sinks: Box<dyn Sinks>,
    jobs: &std_mpsc::Receiver<Job>,
    reports: &mpsc::UnboundedSender<Report>,
) {
    let mut open: Option<(usize, File)> = None;
    let mut failed = false;
    while let Ok(job) = jobs.recv() {
        match job {
            Job::Write { .. } if failed => {}
            Job::Write {
                file,
                offset,
                data,
                closes,
            } => match write_one(
                sinks.as_mut(),
                &mut open,
                Piece {
                    file,
                    offset,
                    data: &data,
                    closes,
                },
            ) {
                Ok(reported) => {
                    for report in reported {
                        reports.send(report).ok();
                    }
                }
                Err(error) => {
                    failed = true;
                    reports.send(Report::Failed(error)).ok();
                }
            },
            Job::Discard => {
                if let Some((index, file)) = open.take() {
                    drop(file);
                    sinks.discard(index);
                }
                return;
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Piece<'a> {
    file: usize,
    offset: u64,
    data: &'a [u8],
    closes: bool,
}

fn write_one(
    sinks: &mut dyn Sinks,
    open: &mut Option<(usize, File)>,
    piece: Piece<'_>,
) -> io::Result<Vec<Report>> {
    let Piece {
        file: index,
        offset,
        data,
        closes,
    } = piece;
    if open.as_ref().is_none_or(|(current, _)| *current != index) {
        *open = Some((index, sinks.create(index)?));
    }
    let (_, file) = open.as_ref().expect("the file was just opened");
    file.write_all_at(data, offset)?;
    if !closes {
        return Ok(vec![Report::Written(Position {
            file: index,
            offset: offset + data.len() as u64,
        })]);
    }
    if let Some((_, file)) = open.take() {
        drop(file);
    }
    let location = sinks.keep(index)?;
    Ok(vec![
        Report::Saved { index, location },
        Report::Written(Position::start_of(index + 1)),
    ])
}
