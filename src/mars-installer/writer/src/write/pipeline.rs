// Copyright (c) 2026 Anton Hvornum
// SPDX-License-Identifier: MIT

use std::fs::File;
use std::io;
use std::num::NonZeroU64;
use std::num::NonZeroUsize;
use std::os::unix::fs::FileExt;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::Sender;
use std::sync::mpsc::SyncSender;
use std::thread;

use rustix::fs::Advice;

use super::WriteError;
use super::frame_writer::FrameWriter;
use super::frame_writer::ReadFrame;
use super::written::WrittenFrame;
use crate::image::Frame;
use crate::image::SealedImage;
use crate::progress::ProgressReport;

const FEWEST_WORKERS: usize = 4;
const MOST_WORKERS: usize = 16;
const FORGET_READ_PAGES_EVERY: u64 = 16 << 20;

struct Shared<'run> {
    image: &'run SealedImage,
    target: &'run File,
    cancel: &'run AtomicBool,
    failed: AtomicBool,
    failure: Mutex<Option<WriteError>>,
}

impl Shared<'_> {
    fn fail(&self, error: WriteError) {
        let mut failure = self.failure.lock().unwrap_or_else(PoisonError::into_inner);
        if failure.is_none() {
            *failure = Some(error);
        }
        self.failed.store(true, Ordering::Relaxed);
    }

    fn should_stop(&self) -> bool {
        self.failed.load(Ordering::Relaxed) || self.cancel.load(Ordering::Relaxed)
    }
}

pub(super) fn write_frames(
    image: &SealedImage,
    target: &File,
    cancel: &AtomicBool,
    report: &mut ProgressReport<'_>,
) -> Result<Vec<WrittenFrame>, WriteError> {
    let shared = Shared {
        image,
        target,
        cancel,
        failed: AtomicBool::new(false),
        failure: Mutex::new(None),
    };
    let worker_count = worker_count();
    let (read_tx, read_rx) = mpsc::sync_channel(worker_count);
    let read_rx = Mutex::new(read_rx);
    let (written_tx, written_rx) = mpsc::channel();
    let mut written = Vec::with_capacity(image.frames().len());
    let started: Result<(), WriteError> = thread::scope(|scope| {
        for _ in 0..worker_count {
            let frame_writer = FrameWriter::new(image).map_err(WriteError::Resources)?;
            let written_tx = written_tx.clone();
            let (shared, read_rx) = (&shared, &read_rx);
            thread::Builder::new()
                .name("image-writer".to_owned())
                .spawn_scoped(scope, move || {
                    write_received_frames(shared, read_rx, frame_writer, &written_tx);
                })
                .map_err(WriteError::Resources)?;
        }
        let shared = &shared;
        thread::Builder::new()
            .name("image-reader".to_owned())
            .spawn_scoped(scope, move || read_frames(shared, &read_tx))
            .map_err(WriteError::Resources)?;
        drop(written_tx);
        for frame in &written_rx {
            report.advance(frame.length as u64);
            written.push(frame);
        }
        Ok(())
    });
    let failure = shared
        .failure
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(failure) = failure {
        return Err(failure);
    }
    started?;
    if cancel.load(Ordering::Relaxed) {
        return Err(WriteError::Cancelled);
    }
    written.sort_unstable_by_key(|frame| frame.offset);
    Ok(written)
}

fn worker_count() -> usize {
    thread::available_parallelism()
        .map_or(FEWEST_WORKERS, NonZeroUsize::get)
        .clamp(FEWEST_WORKERS, MOST_WORKERS)
}

fn read_frames(shared: &Shared<'_>, read_tx: &SyncSender<ReadFrame>) {
    let source = shared.image.file();
    let mut forgotten_up_to = 0;
    for frame in shared.image.frames() {
        if shared.should_stop() {
            return;
        }
        let mut stored = vec![0; frame.source_bytes];
        if let Err(error) = source.read_exact_at(&mut stored, frame.source_offset) {
            shared.fail(medium_error(frame, error));
            return;
        }
        if read_tx
            .send(ReadFrame {
                frame: *frame,
                stored,
            })
            .is_err()
        {
            return;
        }
        let read_up_to = frame.source_offset + frame.source_bytes as u64;
        if read_up_to - forgotten_up_to >= FORGET_READ_PAGES_EVERY {
            if let Err(error) = forget_pages(source, forgotten_up_to, read_up_to) {
                shared.fail(medium_error(frame, error));
                return;
            }
            forgotten_up_to = read_up_to;
        }
    }
}

fn forget_pages(source: &File, from: u64, to: u64) -> io::Result<()> {
    rustix::fs::fadvise(source, from, NonZeroU64::new(to - from), Advice::DontNeed)?;
    Ok(())
}

fn medium_error(frame: &Frame, source: io::Error) -> WriteError {
    WriteError::MediumRead {
        frame: frame.index,
        offset: frame.source_offset,
        source,
    }
}

fn write_received_frames(
    shared: &Shared<'_>,
    read_rx: &Mutex<Receiver<ReadFrame>>,
    mut frame_writer: FrameWriter,
    written_tx: &Sender<WrittenFrame>,
) {
    while let Some(read) = next_read_frame(read_rx) {
        if shared.should_stop() {
            continue;
        }
        match frame_writer.write(&read, shared.image, shared.target) {
            Ok(written) => {
                if written_tx.send(written).is_err() {
                    return;
                }
            }
            Err(error) => shared.fail(error),
        }
    }
}

fn next_read_frame(read_rx: &Mutex<Receiver<ReadFrame>>) -> Option<ReadFrame> {
    read_rx
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .recv()
        .ok()
}
