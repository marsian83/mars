use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::thread;

use mars_link_core::lock;
use mars_link_pointer::Display;
use mars_link_pointer::Edge;
use mars_link_pointer::Side;
use mars_link_pointer::crossing::ESCAPE_HOLD;
use mars_link_pointer::crossing::QUIET_HAND_BACK;
use mars_link_pointer::crossing::SETTLE_AFTER_HOMING;
use mars_link_pointer::keys::ESCAPE;
use mars_link_pointer::report::Report;

use super::*;
use crate::universal::sharing::Sharing;

const TABLET: &str = "tablet";
const PHONE: &str = "phone";
const MOST_STEPS: usize = 60;
const LAPTOP: Rect = Rect {
    x: 0,
    y: 0,
    width: 1800,
    height: 1125,
};
const PHONE_PLACE: Rect = Rect {
    x: 3200,
    y: 300,
    width: 400,
    height: 800,
};
const SESSION: u64 = 7;
const PLACE: Rect = Rect {
    x: 1800,
    y: 249,
    width: 1400,
    height: 876,
};
const EDGE: Edge = Edge {
    side: Side::Right,
    across: 1800,
    from: 249,
    to: 1124,
};

#[derive(Default)]
struct Heard {
    sent: Vec<(String, Report)>,
    keyboards: Vec<(String, bool)>,
    armed: Vec<Targets>,
    released: Vec<Option<(f64, f64)>>,
    abandoned: Vec<String>,
    broken: bool,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Heard>>);

impl Fake {
    fn with<T>(&self, look: impl FnOnce(&mut Heard) -> T) -> T {
        look(&mut lock(&self.0))
    }

    fn last_armed(&self) -> Option<Vec<String>> {
        self.with(|heard| {
            heard.armed.last().map(|targets| {
                targets
                    .places
                    .iter()
                    .map(|(device, _)| device.clone())
                    .collect()
            })
        })
    }

    fn released(&self) -> usize {
        self.with(|heard| heard.released.len())
    }
}

impl HidSink for Fake {
    fn send(&mut self, device: &str, report: Report) -> bool {
        self.with(|heard| {
            heard.sent.push((device.to_owned(), report));
            !heard.broken
        })
    }
}

impl Sink for Fake {
    fn keyboard(&mut self, device: &str, present: bool) {
        self.with(|heard| heard.keyboards.push((device.to_owned(), present)));
    }
}

impl CaptureControl for Fake {
    fn release(&mut self, cursor: Option<(f64, f64)>) {
        self.with(|heard| heard.released.push(cursor));
    }
}

impl Capture for Fake {
    fn arm(&mut self, targets: Targets) {
        self.with(|heard| heard.armed.push(targets));
    }

    fn abandon(&mut self, why: &str) {
        self.with(|heard| heard.abandoned.push(why.to_owned()));
    }
}

struct Run {
    driver: Driver<Fake, Fake>,
    fake: Fake,
    now: Instant,
}

fn shared_with(device: &str, on: bool) -> Sharing {
    let mut sharing = Sharing::default();
    sharing.set(device, on);
    sharing
}

fn display() -> Display {
    Display::new(2800, 1752, 0, 320).expect("valid")
}

impl Run {
    fn new() -> Run {
        let fake = Fake::default();
        let now = Instant::now();
        let pilot = Pilot::new(fake.clone(), fake.clone(), None);
        Run {
            driver: Driver::new(pilot, Sharing::default(), None, now),
            fake,
            now,
        }
    }

    fn placed() -> Run {
        let mut run = Run::new();
        run.pointer(Event::Display {
            device: TABLET.into(),
            display: display(),
        });
        run.pointer(Event::Placed {
            device: TABLET.into(),
            place: Some(PLACE),
        });
        run
    }

    fn listening() -> Run {
        let mut run = Run::placed();
        run.pointer(Event::Listening {
            device: TABLET.into(),
            listening: true,
        });
        run.input(Input::Armed(Some(SESSION)));
        run
    }

    fn visiting() -> Run {
        let mut run = Run::listening();
        run.pointer(Event::Entered {
            device: TABLET.into(),
            edge: EDGE,
            cursor: (1799.0, 500.0),
        });
        assert_eq!(run.driver.holder(), Some(TABLET));
        run
    }

    fn chain() -> Run {
        let mut run = Run::chained();
        run.pointer(Event::Entered {
            device: TABLET.into(),
            edge: EDGE,
            cursor: (1799.0, 500.0),
        });
        run.wait(SETTLE_AFTER_HOMING, true);
        run
    }

    fn chained() -> Run {
        let mut run = Run::listening();
        run.pointer(Event::Screens {
            screens: vec![LAPTOP],
        });
        run.pointer(Event::Display {
            device: PHONE.into(),
            display: Display::new(1080, 2160, 0, 420).expect("valid"),
        });
        run.pointer(Event::Placed {
            device: PHONE.into(),
            place: Some(PHONE_PLACE),
        });
        run.pointer(Event::Listening {
            device: PHONE.into(),
            listening: true,
        });
        run
    }

    fn push_right(&mut self) {
        let holder = self.driver.holder().map(str::to_owned);
        for _ in 0..MOST_STEPS {
            if self.driver.holder() != holder.as_deref() {
                return;
            }
            self.captured(Event::Motion { dx: 50.0, dy: 0.0 });
        }
    }

    fn input(&mut self, input: Input) -> bool {
        self.driver.handle(self.now, input)
    }

    fn pointer(&mut self, event: Event) {
        self.input(Input::Pointer(event));
    }

    fn read(&mut self, read: Read) {
        self.input(Input::Read {
            session: SESSION,
            read,
        });
    }

    fn captured(&mut self, event: Event) {
        self.read(Read::Input(event, self.now));
    }

    fn wait(&mut self, how_long: Duration, alive: bool) {
        let until = self.now + how_long;
        while self.now < until {
            self.now += TICK;
            if alive {
                self.read(Read::Alive);
            }
            self.driver.tick_if_due(self.now);
        }
    }
}

#[test]
fn no_barrier_is_armed_for_a_device_without_a_route() {
    let mut run = Run::placed();
    assert_eq!(run.fake.last_armed(), None);
    run.pointer(Event::Listening {
        device: TABLET.into(),
        listening: true,
    });
    assert_eq!(run.fake.last_armed(), Some(vec![TABLET.to_owned()]));
    run.pointer(Event::Listening {
        device: TABLET.into(),
        listening: false,
    });
    assert_eq!(run.fake.last_armed(), Some(vec![]));
}

#[test]
fn unplacing_or_turning_sharing_off_disarms_and_on_rearms() {
    let mut run = Run::listening();
    run.input(Input::Sharing(shared_with(TABLET, false)));
    assert_eq!(run.fake.last_armed(), Some(vec![]));
    run.input(Input::Sharing(shared_with(TABLET, true)));
    assert_eq!(run.fake.last_armed(), Some(vec![TABLET.to_owned()]));
    run.pointer(Event::Placed {
        device: TABLET.into(),
        place: None,
    });
    assert_eq!(run.fake.last_armed(), Some(vec![]));
}

#[test]
fn only_the_device_turned_off_loses_the_pointer() {
    let mut run = Run::visiting();
    run.input(Input::Sharing(shared_with("phone", false)));
    assert_eq!(run.driver.holder(), Some(TABLET));
    assert_eq!(run.fake.last_armed(), Some(vec![TABLET.to_owned()]));
    run.input(Input::Sharing(shared_with(TABLET, false)));
    assert_eq!(run.driver.holder(), None);
    assert_eq!(run.fake.last_armed(), Some(vec![]));
}

#[test]
fn the_keyboard_is_there_only_while_the_pointer_is() {
    let mut run = Run::visiting();
    run.captured(Event::Key {
        code: ESCAPE,
        pressed: true,
    });
    run.wait(ESCAPE_HOLD, true);
    assert_eq!(run.driver.holder(), None);
    assert_eq!(
        run.fake.with(|heard| heard.keyboards.clone()),
        vec![(TABLET.to_owned(), true), (TABLET.to_owned(), false)]
    );
    assert_eq!(run.fake.released(), 1);
}

#[test]
fn quiet_input_hands_back() {
    let mut run = Run::visiting();
    run.wait(QUIET_HAND_BACK + TICK, true);
    assert_eq!(run.driver.holder(), None);
    assert_eq!(run.fake.released(), 1);
}

#[test]
fn a_reader_that_stops_reporting_hands_back_and_pauses_sharing() {
    let mut run = Run::visiting();
    run.wait(READER_SILENCE + TICK * 2, false);
    assert_eq!(run.driver.holder(), None);
    assert_eq!(run.fake.released(), 1);
    assert_eq!(run.fake.last_armed(), Some(vec![]));
    run.wait(FIRST_REARM_PAUSE + TICK, false);
    assert_eq!(run.fake.last_armed(), Some(vec![TABLET.to_owned()]));
}

#[test]
fn a_silent_reader_tears_the_session_down_even_with_nobody_visiting() {
    let mut run = Run::listening();
    run.wait(READER_SILENCE + TICK, false);
    assert_eq!(run.fake.last_armed(), Some(vec![]));
    assert_eq!(run.fake.released(), 0);
}

#[test]
fn ticks_are_needed_only_while_something_waits_on_time() {
    assert!(!Run::placed().driver.needs_ticks());
    let mut run = Run::visiting();
    assert!(run.driver.needs_ticks());
    run.pointer(Event::Listening {
        device: TABLET.into(),
        listening: false,
    });
    assert_eq!(run.driver.holder(), None);
    assert!(!run.driver.needs_ticks());
}

#[test]
fn a_failure_pause_and_a_stray_capture_need_ticks_until_they_end() {
    let mut run = Run::listening();
    run.input(Input::CaptureFailed);
    assert!(run.driver.needs_ticks());
    run.wait(FIRST_REARM_PAUSE + TICK, false);
    assert_eq!(run.fake.last_armed(), Some(vec![TABLET.to_owned()]));
    assert!(!run.driver.needs_ticks());
    run.captured(Event::Motion { dx: 1.0, dy: 0.0 });
    assert!(run.driver.needs_ticks());
    run.wait(STRAY_QUIET + TICK, false);
    assert!(!run.driver.needs_ticks());
}

#[test]
fn a_failed_report_keeps_the_pointer_home_for_the_pause() {
    let mut run = Run::visiting();
    run.fake.with(|heard| heard.broken = true);
    run.captured(Event::Motion { dx: 40.0, dy: 0.0 });
    assert_eq!(run.driver.holder(), None);
    assert_eq!(run.fake.released(), 1);
    assert_eq!(run.fake.last_armed(), Some(vec![]));
    run.wait(FIRST_REARM_PAUSE / 2, false);
    assert_eq!(run.fake.last_armed(), Some(vec![]));
    run.fake.with(|heard| heard.broken = false);
    run.wait(FIRST_REARM_PAUSE / 2 + TICK, false);
    assert_eq!(run.fake.last_armed(), Some(vec![TABLET.to_owned()]));
}

#[test]
fn a_reader_that_ends_or_a_failed_capture_hands_back() {
    for failure in [
        Input::Read {
            session: SESSION,
            read: Read::Ended,
        },
        Input::CaptureFailed,
    ] {
        let mut run = Run::visiting();
        run.input(failure);
        assert_eq!(run.driver.holder(), None);
        assert_eq!(run.fake.released(), 1);
        assert_eq!(run.fake.last_armed(), Some(vec![]));
    }
}

#[test]
fn an_old_session_ending_changes_nothing() {
    let mut run = Run::visiting();
    run.input(Input::Read {
        session: SESSION - 1,
        read: Read::Ended,
    });
    assert_eq!(run.driver.holder(), Some(TABLET));
}

#[test]
fn losing_the_link_or_a_send_hands_back() {
    let mut run = Run::visiting();
    run.pointer(Event::LinkLost {
        device: TABLET.into(),
    });
    assert_eq!(run.driver.holder(), None);
    assert_eq!(run.fake.released(), 1);
    let mut run = Run::visiting();
    run.fake.with(|heard| heard.broken = true);
    run.captured(Event::Motion { dx: 30.0, dy: 0.0 });
    assert_eq!(run.driver.holder(), None);
    assert_eq!(run.fake.released(), 1);
}

#[test]
fn the_compositor_ending_the_capture_needs_no_release() {
    let mut run = Run::visiting();
    run.pointer(Event::Deactivated);
    assert_eq!(run.driver.holder(), None);
    assert_eq!(run.fake.released(), 0);
}

#[test]
fn stopping_hands_back_and_disarms() {
    let mut run = Run::visiting();
    assert!(!run.input(Input::Stop));
    assert_eq!(run.driver.holder(), None);
    assert_eq!(run.fake.released(), 1);
    assert_eq!(run.fake.last_armed(), Some(vec![]));
}

#[test]
fn input_with_nowhere_to_go_is_released_then_closed_then_abandoned() {
    let mut run = Run::listening();
    let started = run.now;
    let mut steps = Vec::new();
    while run.now.duration_since(started) < STRAY_ABANDON + TICK {
        run.captured(Event::Motion { dx: 1.0, dy: 0.0 });
        run.read(Read::Alive);
        run.driver.tick_if_due(run.now);
        let seen = (
            run.fake.released(),
            run.fake.last_armed().is_some_and(|ready| ready.is_empty()),
            run.fake.with(|heard| heard.abandoned.len()),
        );
        if steps.last() != Some(&seen) {
            steps.push(seen);
        }
        run.now += TICK;
    }
    assert_eq!(
        steps,
        vec![(0, false, 0), (1, false, 0), (1, true, 0), (1, true, 1)]
    );
}

#[test]
fn a_short_burst_after_a_hand_back_is_not_stray() {
    let mut run = Run::listening();
    for _ in 0..4 {
        run.captured(Event::Motion { dx: 1.0, dy: 0.0 });
        run.now += TICK;
        run.driver.tick_if_due(run.now);
    }
    run.wait(STRAY_ABANDON, true);
    assert_eq!(run.fake.released(), 0);
    assert_eq!(run.fake.with(|heard| heard.abandoned.len()), 0);
}

#[test]
fn a_visit_limit_hands_back_while_the_user_keeps_moving() {
    let mut run = Run::listening();
    run.driver
        .pilot
        .set_visit_limit(Some(Duration::from_secs(2)));
    run.pointer(Event::Entered {
        device: TABLET.into(),
        edge: EDGE,
        cursor: (1799.0, 500.0),
    });
    let entered = run.now;
    while run.driver.holder().is_some() && run.now < entered + Duration::from_secs(4) {
        run.captured(Event::Motion { dx: 2.0, dy: 1.0 });
        run.wait(TICK, true);
    }
    assert_eq!(run.driver.holder(), None);
    assert!(run.now <= entered + Duration::from_secs(2) + TICK);
    assert_eq!(run.fake.released(), 1);
}

#[test]
fn a_stalled_reader_releases_within_its_limit_on_the_real_loop() {
    let fake = Fake::default();
    let pilot = Pilot::new(fake.clone(), fake.clone(), None);
    let driver = Driver::new(pilot, Sharing::default(), None, Instant::now());
    let (inputs, heard) = mpsc::channel();
    let moves = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::clone(&moves);
    let looping = thread::spawn(move || {
        drive(driver, &heard, &Backlog::default(), |holder| {
            lock(&told).push(holder.map(str::to_owned));
        });
    });
    for input in [
        Input::Pointer(Event::Display {
            device: TABLET.into(),
            display: display(),
        }),
        Input::Pointer(Event::Placed {
            device: TABLET.into(),
            place: Some(PLACE),
        }),
        Input::Pointer(Event::Listening {
            device: TABLET.into(),
            listening: true,
        }),
        Input::Armed(Some(SESSION)),
        Input::Pointer(Event::Entered {
            device: TABLET.into(),
            edge: EDGE,
            cursor: (1799.0, 500.0),
        }),
    ] {
        inputs.send(input).expect("the loop runs");
    }
    let entered = Instant::now();
    while fake.released() == 0 && entered.elapsed() < READER_SILENCE * 3 {
        thread::sleep(TICK);
    }
    let took = entered.elapsed();
    assert_eq!(fake.released(), 1);
    assert!(took < READER_SILENCE + TICK * 4, "released after {took:?}");
    inputs.send(Input::Stop).expect("the loop runs");
    looping.join().expect("the loop ends");
    assert_eq!(*lock(&moves), vec![Some(TABLET.to_owned()), None]);
}

#[test]
fn input_that_reaches_the_loop_late_hands_back() {
    let mut run = Run::visiting();
    run.captured(Event::Motion { dx: 1.0, dy: 0.0 });
    assert_eq!(run.driver.holder(), Some(TABLET));
    let late = run.now;
    run.now += INPUT_LAG_LIMIT;
    run.read(Read::Input(Event::Motion { dx: 1.0, dy: 0.0 }, late));
    assert_eq!(run.driver.holder(), None);
    assert_eq!(run.fake.released(), 1);
}

#[test]
fn a_full_backlog_drops_motion_but_never_keys_or_buttons() {
    let backlog = Backlog::default();
    let motion = Event::Motion { dx: 1.0, dy: 0.0 };
    for _ in 0..READER_BACKLOG {
        assert!(backlog.admit(&motion));
    }
    assert!(!backlog.admit(&motion));
    assert!(!backlog.admit(&Event::ScrollSteps { dx: 0, dy: 1 }));
    for pressed in [true, false] {
        assert!(backlog.admit(&Event::Key { code: 30, pressed }));
        assert!(backlog.admit(&Event::Button {
            code: 0x110,
            pressed
        }));
    }
    for _ in 0..5 {
        backlog.taken();
    }
    assert!(backlog.admit(&motion));
}

#[test]
fn queued_motion_is_merged_up_to_the_next_key() {
    let at = Instant::now();
    let motion = |session, dx| Input::Read {
        session,
        read: Read::Input(Event::Motion { dx, dy: 1.0 }, at),
    };
    let key = Input::Read {
        session: SESSION,
        read: Read::Input(
            Event::Key {
                code: 30,
                pressed: false,
            },
            at,
        ),
    };
    let merged = coalesce(vec![
        motion(SESSION, 1.0),
        motion(SESSION, 2.0),
        key.clone(),
        motion(SESSION, 4.0),
        motion(SESSION + 1, 8.0),
    ]);
    assert_eq!(
        merged,
        vec![
            Input::Read {
                session: SESSION,
                read: Read::Input(Event::Motion { dx: 3.0, dy: 2.0 }, at),
            },
            key,
            motion(SESSION, 4.0),
            motion(SESSION + 1, 8.0),
        ]
    );
}

#[test]
fn an_arm_that_stays_healthy_resets_the_pause() {
    let mut run = Run::listening();
    run.input(Input::CaptureFailed);
    run.wait(FIRST_REARM_PAUSE + TICK, false);
    run.input(Input::CaptureFailed);
    assert_eq!(run.driver.pause, FIRST_REARM_PAUSE * 4);
    run.wait(FIRST_REARM_PAUSE * 2 + TICK, false);
    run.input(Input::Armed(Some(SESSION)));
    run.wait(HEALTHY_ARM + TICK, true);
    assert_eq!(run.driver.pause, FIRST_REARM_PAUSE);
    run.input(Input::CaptureFailed);
    assert_eq!(run.driver.retry_at, Some(run.now + FIRST_REARM_PAUSE));
}

#[test]
fn a_hop_moves_the_keyboard_and_keeps_the_capture() {
    let mut run = Run::chain();
    assert_eq!(
        run.fake.last_armed(),
        Some(vec![PHONE.to_owned(), TABLET.to_owned()])
    );
    run.push_right();
    assert_eq!(run.driver.holder(), Some(PHONE));
    assert_eq!(run.fake.released(), 0);
    assert_eq!(
        run.fake.with(|heard| heard.keyboards.clone()),
        vec![
            (TABLET.to_owned(), true),
            (TABLET.to_owned(), false),
            (PHONE.to_owned(), true)
        ]
    );
}

#[test]
fn a_phone_with_sharing_off_is_a_wall() {
    let mut run = Run::chain();
    run.input(Input::Sharing(shared_with(PHONE, false)));
    assert_eq!(run.fake.last_armed(), Some(vec![TABLET.to_owned()]));
    run.push_right();
    assert_eq!(run.driver.holder(), Some(TABLET));
    run.input(Input::Sharing(shared_with(PHONE, true)));
    run.push_right();
    assert_eq!(run.driver.holder(), Some(PHONE));
}

#[test]
fn a_safety_net_on_the_second_device_hands_back_once() {
    let mut run = Run::chain();
    run.push_right();
    assert_eq!(run.driver.holder(), Some(PHONE));
    run.wait(QUIET_HAND_BACK + TICK, true);
    assert_eq!(run.driver.holder(), None);
    assert_eq!(run.fake.released(), 1);
    assert_eq!(
        run.fake.with(|heard| heard.keyboards.last().cloned()),
        Some((PHONE.to_owned(), false))
    );
    let mut run = Run::chain();
    run.push_right();
    run.input(Input::Sharing(shared_with(PHONE, false)));
    assert_eq!(run.driver.holder(), None);
    assert_eq!(run.fake.released(), 1);
}

#[test]
fn a_tablet_used_as_a_screen_is_armed_with_its_output_while_shared() {
    let shown = Shown {
        place: PLACE,
        output: Rect {
            width: 1500,
            height: 1000,
            ..PLACE
        },
    };
    let mut run = Run::chain();
    run.pointer(Event::Placed {
        device: TABLET.into(),
        place: None,
    });
    run.pointer(Event::Shown {
        device: TABLET.into(),
        shown: Some(shown),
    });
    let armed = run.fake.with(|heard| heard.armed.last().cloned());
    assert_eq!(
        armed,
        Some(Targets {
            places: vec![(PHONE.to_owned(), PHONE_PLACE)],
            shown: vec![(TABLET.to_owned(), shown)],
        })
    );
    run.input(Input::Sharing(shared_with(TABLET, false)));
    let armed = run.fake.with(|heard| heard.armed.last().cloned());
    assert_eq!(armed.map(|targets| targets.shown), Some(Vec::new()));
}

#[test]
fn turning_the_middle_device_off_brings_the_pointer_home_from_the_phone() {
    let mut run = Run::chain();
    run.push_right();
    assert_eq!(run.driver.holder(), Some(PHONE));
    run.input(Input::Sharing(shared_with(TABLET, false)));
    assert_eq!(run.driver.holder(), None);
    assert_eq!(run.fake.released(), 1);
    assert_eq!(
        run.fake.with(|heard| heard.keyboards.last().cloned()),
        Some((PHONE.to_owned(), false))
    );
}

#[test]
fn the_backup_visit_limit_runs_from_the_first_device_across_hops() {
    const LIMIT: Duration = Duration::from_millis(400);
    let fired = Arc::new(AtomicBool::new(false));
    let fire = Arc::clone(&fired);
    let mut run = Run::chained();
    run.driver.cap_guard = Some(StallGuard::start(LIMIT, move || {
        fire.store(true, Ordering::SeqCst);
    }));
    let entered = Instant::now();
    run.pointer(Event::Entered {
        device: TABLET.into(),
        edge: EDGE,
        cursor: (1799.0, 500.0),
    });
    run.wait(SETTLE_AFTER_HOMING, true);
    thread::sleep(LIMIT * 3 / 4);
    run.push_right();
    assert_eq!(run.driver.holder(), Some(PHONE));
    while !fired.load(Ordering::SeqCst) && entered.elapsed() < LIMIT * 3 / 2 {
        thread::sleep(TICK);
    }
    assert!(fired.load(Ordering::SeqCst), "the hop restarted the guard");
}
