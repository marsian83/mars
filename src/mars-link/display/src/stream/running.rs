use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;
use std::time::Instant;

use rustix::event::PollFd;
use rustix::event::PollFlags;
use wayland_client::Proxy;
use wayland_client::QueueHandle;
use wayland_client::protocol::wl_output::WlOutput;
use wayland_protocols::ext::image_copy_capture::v1::client::ext_image_copy_capture_frame_v1::ExtImageCopyCaptureFrameV1;
use wayland_protocols::ext::image_copy_capture::v1::client::ext_image_copy_capture_manager_v1::Options;
use wayland_protocols::ext::image_copy_capture::v1::client::ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1;

use super::Command;
use super::FrameSink;
use super::StreamConfig;
use super::StreamError;
use super::encoder::Encoder;
use super::pointing::Pointing;
use super::stylus::Stylus;
use super::wayland::Capturing;
use super::wayland::Failure;
use super::wayland::Outcome;
use crate::pump::Ask;
use crate::pump::Pump;
use crate::touch::Gestures;
use buffers::CaptureSlot;
use buffers::buffers;
use clock::monotonic_ms;
use clock::monotonic_us;
use link::Globals;
use link::Link;
use link::bind_globals;
use link::find_output;
use link::wait_for_constraints;
use link::wayland_error;

mod buffers;
mod clock;
mod link;

const TICK: Duration = Duration::from_millis(50);

pub(super) struct Parts {
    pub(super) config: StreamConfig,
    pub(super) commands: mpsc::Receiver<Command>,
    pub(super) waker: Arc<OwnedFd>,
    pub(super) stop: Arc<AtomicBool>,
}

struct Running<'a, S: FrameSink> {
    parts: Parts,
    sink: &'a S,
    link: Link,
    session: ExtImageCopyCaptureSessionV1,
    size: (u32, u32),
    slots: Vec<CaptureSlot>,
    encoder: Encoder,
    pump: Pump,
    pending: Option<(ExtImageCopyCaptureFrameV1, usize)>,
    pointing: Option<Pointing>,
    stylus: Option<Stylus>,
    gestures: Gestures,
}

pub(super) fn run(parts: Parts, sink: &impl FrameSink) -> Result<(), StreamError> {
    let mut link = Link::open()?;
    let globals = bind_globals(&link.list, &link.qh)?;
    let output = find_output(&mut link, &parts.config.output)?;
    let source = globals.sources.create_source(&output, &link.qh, ());
    let session = globals
        .copies
        .create_session(&source, Options::PaintCursors, &link.qh, ());
    let constraints = wait_for_constraints(&mut link)?;
    let size = constraints
        .size
        .ok_or(StreamError::Missing("a buffer size"))?;
    let (slots, encoder) = buffers(&mut link, &globals, &constraints, size, &parts.waker)?;
    let pointing = virtual_pointer(&globals, &output, &link.qh, &parts.config, size);
    let stylus = Stylus::new(&parts.config.output, size, parts.config.mode.scale())
        .inspect_err(|error| log::warn!("no pen for {}: {error}", parts.config.output))
        .ok();
    let pump = pump_for(&parts.config, size)?;
    log::info!("capturing {} at {}x{}", parts.config.output, size.0, size.1);
    let mut running = Running {
        parts,
        sink,
        link,
        session,
        size,
        slots,
        encoder,
        pump,
        pending: None,
        pointing,
        stylus,
        gestures: Gestures::default(),
    };
    let ended = running.run();
    if let Some(stylus) = &mut running.stylus {
        stylus.leave();
    }
    if let Some(pointing) = &running.pointing {
        pointing.play(&running.gestures.stop(), monotonic_ms());
    }
    running.session.destroy();
    source.destroy();
    running.link.connection.flush().ok();
    ended
}

fn pump_for(config: &StreamConfig, (width, height): (u32, u32)) -> Result<Pump, StreamError> {
    Ok(Pump::new(
        config.stream,
        u16::try_from(width).map_err(|_| StreamError::Resized)?,
        u16::try_from(height).map_err(|_| StreamError::Resized)?,
        config.shown,
        Instant::now(),
    ))
}

fn virtual_pointer(
    globals: &Globals,
    output: &WlOutput,
    qh: &QueueHandle<Capturing>,
    config: &StreamConfig,
    extent: (u32, u32),
) -> Option<Pointing> {
    let Some(manager) = &globals.pointers else {
        log::warn!("Hyprland offers no virtual pointer: touches won't reach the laptop");
        return None;
    };
    let pointer = if manager.version() >= 2 {
        manager.create_virtual_pointer_with_output(globals.seat.as_ref(), Some(output), qh, ())
    } else {
        manager.create_virtual_pointer(globals.seat.as_ref(), qh, ())
    };
    Some(Pointing {
        pointer,
        extent,
        logical: config.mode.logical_size(),
    })
}

impl<S: FrameSink> Running<'_, S> {
    fn run(&mut self) -> Result<(), StreamError> {
        loop {
            if self.parts.stop.load(Ordering::Acquire) {
                return Ok(());
            }
            self.obey();
            self.pass_on_encoded()?;
            self.follow_capture()?;
            self.ask()?;
            self.wait()?;
        }
    }

    fn obey(&mut self) {
        while let Ok(command) = self.parts.commands.try_recv() {
            let now = Instant::now();
            match command {
                Command::Ready => self.pump.ready(now),
                Command::Ack { stream, frame } => self.pump.acked(stream, frame, now),
                Command::Input(input) => {
                    if let Some(sample) = &input.pen
                        && let Some(stylus) = &mut self.stylus
                    {
                        stylus.play(sample);
                        let let_go = self.gestures.stop();
                        if let Some(pointing) = &self.pointing {
                            pointing.play(&let_go, monotonic_ms());
                        }
                        continue;
                    }
                    let acts = self.gestures.act(input, now);
                    if let Some(pointing) = &self.pointing {
                        pointing.play(&acts, monotonic_ms());
                    }
                }
            }
        }
    }

    fn pass_on_encoded(&mut self) -> Result<(), StreamError> {
        while let Some(frame) = self.encoder.take()? {
            if let Err(dropped) = self
                .pump
                .encoded(&frame, Instant::now(), |message| self.sink.send(message))
            {
                log::debug!("a display frame was dropped: {dropped:?}");
            }
        }
        Ok(())
    }

    fn follow_capture(&mut self) -> Result<(), StreamError> {
        if self.link.state.stopped {
            return Err(StreamError::Gone);
        }
        if self.link.state.constraint_rounds > 1
            && self
                .link
                .state
                .constraints
                .as_ref()
                .and_then(|constraints| constraints.size)
                != Some(self.size)
        {
            return Err(StreamError::Resized);
        }
        let Some(outcome) = self.link.state.outcome.take() else {
            return Ok(());
        };
        let Some((frame, slot)) = self.pending.take() else {
            return Ok(());
        };
        frame.destroy();
        match outcome {
            Outcome::Ready => {
                let ask = self.pump.captured(slot, Instant::now());
                self.act_on(ask)?;
            }
            Outcome::Failed(Failure::Stopped) => return Err(StreamError::Gone),
            Outcome::Failed(Failure::BufferConstraints) => return Err(StreamError::Resized),
            Outcome::Failed(Failure::Unknown) => self.pump.capture_abandoned(),
        }
        Ok(())
    }

    fn ask(&mut self) -> Result<(), StreamError> {
        while let Some(ask) = self.pump.next(Instant::now()) {
            if !self.act_on(ask)? {
                break;
            }
        }
        Ok(())
    }

    fn act_on(&mut self, ask: Ask) -> Result<bool, StreamError> {
        match ask {
            Ask::Capture => Ok(self.capture()),
            Ask::Encode { slot, keyframe } => {
                let buffer = self.slots[slot].slot.gst_buffer()?;
                self.encoder.encode(buffer, monotonic_us(), keyframe)?;
                Ok(true)
            }
        }
    }

    fn capture(&mut self) -> bool {
        let last = self.pump.last_slot();
        let free = self
            .slots
            .iter()
            .enumerate()
            .position(|(index, slot)| Some(index) != last && !slot.slot.busy());
        let Some(index) = free else {
            self.pump.capture_abandoned();
            return false;
        };
        let qh = self.link.queue.handle();
        let frame = self.session.create_frame(&qh, ());
        let (width, height) = self.size;
        frame.attach_buffer(&self.slots[index].buffer);
        frame.damage_buffer(
            0,
            0,
            i32::try_from(width).unwrap_or(i32::MAX),
            i32::try_from(height).unwrap_or(i32::MAX),
        );
        frame.capture();
        self.pending = Some((frame, index));
        true
    }

    fn wait(&mut self) -> Result<(), StreamError> {
        self.link.queue.flush().map_err(wayland_error)?;
        self.link
            .queue
            .dispatch_pending(&mut self.link.state)
            .map_err(wayland_error)?;
        let Some(guard) = self.link.queue.prepare_read() else {
            return Ok(());
        };
        let timeout = rustix::time::Timespec {
            tv_sec: 0,
            tv_nsec: i64::try_from(TICK.as_nanos()).unwrap_or_default(),
        };
        let (wayland_ready, woken) = {
            let connection_fd = guard.connection_fd();
            let mut fds = [
                PollFd::new(&connection_fd, PollFlags::IN),
                PollFd::new(&*self.parts.waker, PollFlags::IN),
            ];
            match rustix::event::poll(&mut fds, Some(&timeout)) {
                Ok(_) | Err(rustix::io::Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
            (
                fds[0].revents().contains(PollFlags::IN),
                fds[1].revents().contains(PollFlags::IN),
            )
        };
        if wayland_ready {
            match guard.read() {
                Ok(_) => {}
                Err(wayland_client::backend::WaylandError::Io(error))
                    if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(wayland_error(error)),
            }
        } else {
            drop(guard);
        }
        if woken {
            let mut drained = [0_u8; 8];
            rustix::io::read(&*self.parts.waker, &mut drained).ok();
        }
        self.link
            .queue
            .dispatch_pending(&mut self.link.state)
            .map_err(wayland_error)?;
        Ok(())
    }
}
