use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;
use std::time::Instant;

use mars_link_pointer::Event;
use mars_link_pointer::Pilot;
use mars_link_pointer::Rect;
use mars_link_pointer::Shown;
use mars_link_pointer::Visited;
use mars_link_pointer::Why;
use mars_link_pointer::crossing::READER_SILENCE;
use mars_link_pointer::pilot::CaptureControl;
use mars_link_pointer::pilot::HidSink;
use mars_link_pointer::stall::StallGuard;

use crate::universal::sharing::Sharing;

pub(crate) const TICK: Duration = Duration::from_millis(50);
pub(crate) const STRAY_RELEASE: Duration = Duration::from_millis(400);
pub(crate) const STRAY_CLOSE: Duration = Duration::from_millis(1500);
pub(crate) const STRAY_ABANDON: Duration = Duration::from_millis(2500);
pub(crate) const STRAY_QUIET: Duration = Duration::from_millis(250);
pub(crate) const FIRST_REARM_PAUSE: Duration = Duration::from_secs(5);
const LONGEST_REARM_PAUSE: Duration = Duration::from_mins(5);
pub(crate) const HEALTHY_ARM: Duration = Duration::from_secs(30);
pub(crate) const INPUT_LAG_LIMIT: Duration = Duration::from_millis(300);
pub(crate) const READER_BACKLOG: usize = 512;
const BATCH_LIMIT: usize = 256;

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Targets {
    pub(crate) places: Vec<(String, Rect)>,
    pub(crate) shown: Vec<(String, Shown)>,
}

impl Targets {
    pub(crate) fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    fn devices(&self) -> impl Iterator<Item = String> {
        self.places
            .iter()
            .map(|(device, _)| device)
            .chain(self.shown.iter().map(|(device, _)| device))
            .cloned()
    }
}

pub(crate) trait Capture: CaptureControl {
    fn arm(&mut self, targets: Targets);
    fn abandon(&mut self, why: &str);
}

pub(crate) trait Sink: HidSink {
    fn keyboard(&mut self, device: &str, present: bool);
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Read {
    Alive,
    Emulating(bool),
    Input(Event, Instant),
    Ended,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Input {
    Pointer(Event),
    Read { session: u64, read: Read },
    Armed(Option<u64>),
    CaptureFailed,
    Sharing(Sharing),
    Stop,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Backlog(Arc<AtomicUsize>);

impl Backlog {
    pub(crate) fn admit(&self, event: &Event) -> bool {
        let droppable = matches!(
            event,
            Event::Motion { .. } | Event::Scroll { .. } | Event::ScrollSteps { .. }
        );
        if droppable && self.0.load(Ordering::Relaxed) >= READER_BACKLOG {
            return false;
        }
        self.0.fetch_add(1, Ordering::Relaxed);
        true
    }

    fn taken(&self) {
        self.0
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |queued| {
                Some(queued.saturating_sub(1))
            })
            .ok();
    }
}

fn from_reader(input: &Input) -> bool {
    matches!(
        input,
        Input::Read {
            read: Read::Input(..),
            ..
        }
    )
}

fn coalesce(batch: Vec<Input>) -> Vec<Input> {
    let mut merged: Vec<Input> = Vec::with_capacity(batch.len());
    for input in batch {
        if let (
            Some(Input::Read {
                session: before,
                read:
                    Read::Input(
                        Event::Motion {
                            dx: sum_x,
                            dy: sum_y,
                        },
                        _,
                    ),
            }),
            Input::Read {
                session,
                read: Read::Input(Event::Motion { dx, dy }, _),
            },
        ) = (merged.last_mut(), &input)
            && *before == *session
        {
            *sum_x += dx;
            *sum_y += dy;
            continue;
        }
        merged.push(input);
    }
    merged
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StrayAct {
    Release,
    Close,
    Abandon,
}

#[derive(Debug, Default)]
struct Stray {
    since: Option<Instant>,
    last: Option<Instant>,
    done: u8,
}

impl Stray {
    fn heard(&mut self, now: Instant) {
        if self
            .last
            .is_none_or(|last| now.duration_since(last) >= STRAY_QUIET)
        {
            self.since = Some(now);
            self.done = 0;
        }
        self.last = Some(now);
    }

    fn clear(&mut self) {
        *self = Stray::default();
    }

    fn due(&mut self, now: Instant) -> Option<StrayAct> {
        let (since, last) = (self.since?, self.last?);
        if now.duration_since(last) >= STRAY_QUIET {
            self.clear();
            return None;
        }
        let held = now.duration_since(since);
        let (step, act) = if held >= STRAY_ABANDON {
            (3, StrayAct::Abandon)
        } else if held >= STRAY_CLOSE {
            (2, StrayAct::Close)
        } else if held >= STRAY_RELEASE {
            (1, StrayAct::Release)
        } else {
            return None;
        };
        if self.done >= step {
            return None;
        }
        self.done = step;
        Some(act)
    }
}

pub(crate) struct Driver<S, C> {
    pilot: Pilot<S, C>,
    sharing: Sharing,
    wanted: Targets,
    armed: Option<u64>,
    armed_since: Option<Instant>,
    reader_heard: Instant,
    stray: Stray,
    retry_at: Option<Instant>,
    pause: Duration,
    last_tick: Instant,
    cap_guard: Option<StallGuard>,
    hopping: bool,
}

impl<S: Sink, C: Capture> Driver<S, C> {
    pub(crate) fn new(
        pilot: Pilot<S, C>,
        sharing: Sharing,
        cap_guard: Option<StallGuard>,
        now: Instant,
    ) -> Self {
        Driver {
            pilot,
            sharing,
            wanted: Targets::default(),
            armed: None,
            armed_since: None,
            reader_heard: now,
            stray: Stray::default(),
            retry_at: None,
            pause: FIRST_REARM_PAUSE,
            last_tick: now,
            cap_guard,
            hopping: false,
        }
    }

    pub(crate) fn holder(&self) -> Option<&str> {
        self.pilot.crossing().visiting()
    }

    pub(crate) fn handle(&mut self, now: Instant, input: Input) -> bool {
        let going = match input {
            Input::Pointer(event) => {
                self.feed(now, event);
                true
            }
            Input::Read { session, read } => {
                self.read(now, session, read);
                true
            }
            Input::Armed(session) => {
                self.armed = session;
                self.armed_since = session.map(|_| now);
                self.reader_heard = now;
                true
            }
            Input::CaptureFailed => {
                self.fail(now, "the capture session failed");
                true
            }
            Input::Sharing(sharing) => {
                self.sharing = sharing;
                if self
                    .holder()
                    .is_some_and(|device| !self.sharing.with(device))
                {
                    self.feed(now, Event::Stop);
                }
                true
            }
            Input::Stop => {
                self.feed(now, Event::Stop);
                self.sharing = Sharing::none();
                false
            }
        };
        self.settle(now);
        going
    }

    pub(crate) fn tick_if_due(&mut self, now: Instant) {
        if now.duration_since(self.last_tick) < TICK {
            return;
        }
        self.last_tick = now;
        self.feed(now, Event::Tick);
        if self.armed.is_some() && now.duration_since(self.reader_heard) >= READER_SILENCE {
            self.fail(now, "the input reader went silent");
        }
        if self
            .armed_since
            .is_some_and(|since| now.duration_since(since) >= HEALTHY_ARM)
        {
            self.pause = FIRST_REARM_PAUSE;
        }
        match self.stray.due(now) {
            Some(StrayAct::Release) => {
                log::warn!("input is captured with nowhere to go; releasing it");
                self.pilot.capture().release(None);
            }
            Some(StrayAct::Close) => self.fail(now, "input stayed captured after a release"),
            Some(StrayAct::Abandon) => self
                .pilot
                .capture()
                .abandon("input stayed captured after the session was closed"),
            None => {}
        }
        self.settle(now);
    }

    pub(crate) fn needs_ticks(&self) -> bool {
        self.armed.is_some()
            || self.holder().is_some()
            || self.stray.since.is_some()
            || self.retry_at.is_some()
    }

    fn read(&mut self, now: Instant, session: u64, read: Read) {
        let current = self.armed == Some(session);
        match read {
            Read::Alive if current => {
                self.reader_heard = now;
                self.feed(now, Event::ReaderAlive);
            }
            Read::Emulating(true) if self.holder().is_none() => self.stray.heard(now),
            Read::Emulating(false) => self.stray.clear(),
            Read::Input(event, at) => {
                if self.holder().is_none() {
                    self.stray.heard(now);
                } else if now.saturating_duration_since(at) >= INPUT_LAG_LIMIT {
                    log::warn!(
                        "captured input reached the pointer loop {} ms late",
                        now.saturating_duration_since(at).as_millis()
                    );
                    self.feed(now, Event::FellBehind);
                } else {
                    self.feed(now, event);
                }
            }
            Read::Ended if current => self.fail(now, "the input reader ended"),
            Read::Alive | Read::Emulating(true) | Read::Ended => {}
        }
    }

    fn feed(&mut self, now: Instant, event: Event) {
        for visited in self.pilot.handle(now, event) {
            self.visited(now, visited);
        }
    }

    fn visited(&mut self, now: Instant, visited: Visited) {
        match visited {
            Visited::Arrived(device) => {
                log::info!("the pointer went onto {device}");
                self.stray.clear();
                if !self.hopping
                    && let Some(guard) = &self.cap_guard
                {
                    guard.feed();
                }
                self.hopping = false;
                self.pilot.sink().keyboard(&device, true);
            }
            Visited::Left(device, Why::Hopped) => {
                log::info!("the pointer left {device} for the next device in its chain");
                self.hopping = true;
                self.pilot.sink().keyboard(&device, false);
            }
            Visited::Left(device, why) => {
                log::info!("the pointer came back from {device}: {why:?}");
                self.hopping = false;
                if let Some(guard) = &self.cap_guard {
                    guard.disarm();
                }
                self.pilot.sink().keyboard(&device, false);
                if matches!(why, Why::PushedBack | Why::EscapeHeld) {
                    self.pause = FIRST_REARM_PAUSE;
                }
                if why == Why::SendFailed {
                    self.pause_sharing(now, "a report did not reach the device");
                }
            }
        }
    }

    fn fail(&mut self, now: Instant, why: &str) {
        self.feed(now, Event::Stop);
        self.pause_sharing(now, why);
    }

    fn pause_sharing(&mut self, now: Instant, why: &str) {
        log::warn!(
            "pointer sharing paused for {} s: {why}",
            self.pause.as_secs()
        );
        self.pilot.capture().arm(Targets::default());
        self.wanted = Targets::default();
        self.armed = None;
        self.armed_since = None;
        self.retry_at = Some(now + self.pause);
        self.pause = (self.pause * 2).min(LONGEST_REARM_PAUSE);
    }

    fn settle(&mut self, now: Instant) {
        let waiting = self.retry_at.is_some_and(|at| now < at);
        if !waiting {
            self.retry_at = None;
        }
        let targets = if waiting {
            Targets::default()
        } else {
            self.targets()
        };
        if targets != self.wanted {
            self.pilot.capture().arm(targets.clone());
            for visited in self.pilot.set_reachable(now, targets.devices()) {
                self.visited(now, visited);
            }
            self.wanted = targets;
            if self.wanted.is_empty() {
                self.armed = None;
                self.armed_since = None;
            }
        }
    }

    fn targets(&self) -> Targets {
        let crossing = self.pilot.crossing();
        let mut places: Vec<(String, Rect)> = crossing
            .ready()
            .filter(|(device, _)| self.sharing.with(device))
            .map(|(device, place)| (device.to_owned(), place))
            .collect();
        places.sort_by(|a, b| a.0.cmp(&b.0));
        let mut shown: Vec<(String, Shown)> = crossing
            .shown()
            .filter(|(device, _)| self.sharing.with(device))
            .map(|(device, shown)| (device.to_owned(), shown))
            .collect();
        shown.sort_by(|a, b| a.0.cmp(&b.0));
        Targets { places, shown }
    }
}

pub(crate) fn drive<S: Sink, C: Capture>(
    mut driver: Driver<S, C>,
    inputs: &mpsc::Receiver<Input>,
    backlog: &Backlog,
    mut moved: impl FnMut(Option<&str>),
) {
    let mut told: Option<String> = None;
    loop {
        let first = if driver.needs_ticks() {
            inputs.recv_timeout(TICK)
        } else {
            inputs.recv().map_err(RecvTimeoutError::from)
        };
        let mut batch = match first {
            Ok(input) => vec![input],
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => vec![Input::Stop],
        };
        while !batch.is_empty() && batch.len() < BATCH_LIMIT {
            let Ok(input) = inputs.try_recv() else {
                break;
            };
            batch.push(input);
        }
        for _ in batch.iter().filter(|input| from_reader(input)) {
            backlog.taken();
        }
        let mut going = true;
        for input in coalesce(batch) {
            if !driver.handle(Instant::now(), input) {
                going = false;
                break;
            }
        }
        driver.tick_if_due(Instant::now());
        if driver.holder() != told.as_deref() {
            told = driver.holder().map(str::to_owned);
            moved(told.as_deref());
        }
        if !going {
            return;
        }
    }
}

#[cfg(test)]
#[path = "driver_tests.rs"]
mod tests;
