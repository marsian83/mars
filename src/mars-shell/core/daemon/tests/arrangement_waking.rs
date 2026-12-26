#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::thread;
use std::time::Duration;

use common::Bus;
use common::BusKind;
use common::Core;
use common::eventually;
use common::screens::SOON;
use common::screens::Screens;
use common::screens::fixture;
use common::screens::wait_for_things;
use common::snap;
use serde_json::json;
use tokio::runtime::Runtime;
use zbus::Connection;
use zbus::interface;
use zbus::zvariant::OwnedObjectPath;

const LOGIND: &str = "org.freedesktop.login1";
const SEAT_PATH: &str = "/org/freedesktop/login1/seat/seat0";
const MY_DESKTOP: &str = "mine";
const ANOTHERS_DESKTOP: &str = "anothers";
const TEXT_CONSOLE: &str = "console";
const QUIET_FOR: Duration = Duration::from_millis(1500);
const ONE_MORE_TRY: Duration = Duration::from_millis(2500);

fn session_path(session: &str) -> String {
    format!("/org/freedesktop/login1/session/{session}")
}

fn my_uid() -> u32 {
    fs::metadata("/proc/self").unwrap().uid()
}

struct Seat {
    front: &'static str,
}

#[interface(name = "org.freedesktop.login1.Seat")]
impl Seat {
    #[zbus(property)]
    fn active_session(&self) -> (String, OwnedObjectPath) {
        let path = OwnedObjectPath::try_from(session_path(self.front)).unwrap();
        (self.front.into(), path)
    }
}

struct LoginSession {
    uid: u32,
    session_type: &'static str,
}

#[interface(name = "org.freedesktop.login1.Session")]
impl LoginSession {
    #[zbus(property)]
    fn user(&self) -> (u32, OwnedObjectPath) {
        let path = OwnedObjectPath::try_from("/org/freedesktop/login1/user").unwrap();
        (self.uid, path)
    }

    #[zbus(property, name = "Type")]
    fn session_type(&self) -> &str {
        self.session_type
    }
}

async fn seat_served(logind: &Connection) {
    let server = logind.object_server();
    let front = MY_DESKTOP;
    server.at(SEAT_PATH, Seat { front }).await.unwrap();
    for (session, uid, session_type) in [
        (MY_DESKTOP, my_uid(), "wayland"),
        (ANOTHERS_DESKTOP, my_uid() + 1, "wayland"),
        (TEXT_CONSOLE, my_uid() + 1, "tty"),
    ] {
        let session_there = LoginSession { uid, session_type };
        server
            .at(session_path(session), session_there)
            .await
            .unwrap();
    }
}

struct Laptop {
    core: Core,
    screens: Screens,
    logind: Connection,
    runtime: Runtime,
    _system_bus: Bus,
}

impl Laptop {
    fn new(case: &str, extra: &[&str]) -> Laptop {
        let screens = Screens::new(case, "laptop.json");
        let system_bus = Bus::start(BusKind::System);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let logind = zbus::connection::Builder::address(system_bus.address.as_str())
            .unwrap()
            .name(LOGIND)
            .unwrap()
            .build();
        let logind = runtime.block_on(logind).unwrap();
        runtime.block_on(seat_served(&logind));
        let core = screens.core(
            "arrangement,session",
            extra,
            &[("DBUS_SYSTEM_BUS_ADDRESS", system_bus.address.as_str())],
        );
        wait_for_things(&core, 1);
        let laptop = Laptop {
            core,
            screens,
            logind,
            runtime,
            _system_bus: system_bus,
        };
        eventually(SOON, || {
            laptop.prepares_for_sleep(true);
            laptop.asleep()
        });
        laptop
    }

    fn asleep(&self) -> bool {
        snap(&self.core.socket(), "session")["sleeping"] == true
    }

    fn awake(case: &str) -> Laptop {
        let laptop = Laptop::new(case, &[]);
        laptop.wakes();
        eventually(SOON, || laptop.screens.wakes() == 1);
        laptop
    }

    fn is_behind(&self) -> bool {
        snap(&self.core.socket(), "session")["behind"] == true
    }

    fn brings_forward(&self, session: &'static str) {
        self.runtime.block_on(async {
            let server = self.logind.object_server();
            let seat = server.interface::<_, Seat>(SEAT_PATH).await.unwrap();
            seat.get_mut().await.front = session;
            let told = seat.signal_emitter();
            seat.get().await.active_session_changed(told).await.unwrap();
        });
    }

    fn goes_behind(&self) {
        self.brings_forward(ANOTHERS_DESKTOP);
        eventually(SOON, || self.is_behind());
    }

    fn comes_back(&self) {
        self.brings_forward(MY_DESKTOP);
        eventually(SOON, || !self.is_behind());
    }

    fn prepares_for_sleep(&self, going_to_sleep: bool) {
        let body = (going_to_sleep,);
        let told = self.logind.emit_signal(
            None::<&str>,
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "PrepareForSleep",
            &body,
        );
        self.runtime.block_on(told).unwrap();
    }

    fn wakes(&self) {
        self.prepares_for_sleep(false);
        eventually(SOON, || !self.asleep());
    }

    fn falls_asleep(&self) {
        self.prepares_for_sleep(true);
        eventually(SOON, || self.asleep());
    }
}

#[test]
fn a_wake_lights_and_redraws_the_screens_once() {
    let laptop = Laptop::new("wake", &[]);
    assert_eq!(laptop.screens.wakes(), 0);
    laptop.wakes();
    eventually(SOON, || laptop.screens.wakes() == 1);
    thread::sleep(QUIET_FOR);
    assert_eq!(laptop.screens.wakes(), 1);
}

#[test]
fn a_wake_under_a_shut_lid_stays_dark_until_it_opens() {
    let laptop = Laptop::new("wake-shut", &[]);
    laptop.screens.set_lid("closed");
    laptop.wakes();
    thread::sleep(QUIET_FOR);
    assert_eq!(laptop.screens.wakes(), 0);
    laptop.screens.lid_moved(&laptop.core, "open");
    eventually(SOON, || laptop.screens.wakes() == 1);
}

#[test]
fn a_wake_under_a_shut_lid_lights_another_screen() {
    let laptop = Laptop::new("wake-desk", &[]);
    laptop.screens.set_lid("closed");
    let mut desk = fixture("desk.json");
    desk[1]["x"] = json!(4000);
    laptop.screens.connect_these(desk);
    wait_for_things(&laptop.core, 2);
    laptop.wakes();
    eventually(SOON, || laptop.screens.wakes() == 1);
}

#[test]
fn a_refused_wake_is_tried_again_until_it_works() {
    let laptop = Laptop::new("wake-refused", &[]);
    laptop.screens.refuse_wakes(true);
    laptop.wakes();
    eventually(SOON, || laptop.screens.wakes() == 2);
    laptop.screens.refuse_wakes(false);
    eventually(SOON, || laptop.screens.wakes() == 3);
    thread::sleep(ONE_MORE_TRY);
    assert_eq!(laptop.screens.wakes(), 3);
}

#[test]
fn falling_asleep_again_ends_the_tries() {
    let laptop = Laptop::new("wake-asleep", &[]);
    laptop.screens.refuse_wakes(true);
    laptop.wakes();
    eventually(SOON, || laptop.screens.wakes() >= 1);
    laptop.falls_asleep();
    thread::sleep(QUIET_FOR);
    let asked = laptop.screens.wakes();
    thread::sleep(ONE_MORE_TRY);
    assert_eq!(laptop.screens.wakes(), asked);
}

#[test]
fn shutting_the_lid_ends_the_tries() {
    let laptop = Laptop::new("wake-lid", &[]);
    laptop.screens.refuse_wakes(true);
    laptop.wakes();
    eventually(SOON, || laptop.screens.wakes() >= 1);
    laptop.screens.lid_moved(&laptop.core, "closed");
    thread::sleep(QUIET_FOR);
    let asked = laptop.screens.wakes();
    thread::sleep(ONE_MORE_TRY);
    assert_eq!(laptop.screens.wakes(), asked);
}

#[test]
fn an_observing_core_leaves_the_wake_to_the_live_one() {
    let laptop = Laptop::new("wake-observe", &["--observe"]);
    laptop.wakes();
    thread::sleep(QUIET_FOR);
    assert_eq!(laptop.screens.wakes(), 0);
}

#[test]
fn coming_back_from_behind_lights_and_redraws_the_screens_once() {
    let laptop = Laptop::awake("behind");
    laptop.goes_behind();
    thread::sleep(QUIET_FOR);
    assert_eq!(laptop.screens.wakes(), 1);
    laptop.comes_back();
    eventually(SOON, || laptop.screens.wakes() == 2);
    thread::sleep(QUIET_FOR);
    assert_eq!(laptop.screens.wakes(), 2);
}

#[test]
fn a_wake_behind_waits_until_the_desktop_is_in_front() {
    let laptop = Laptop::awake("behind-asleep");
    laptop.goes_behind();
    laptop.falls_asleep();
    laptop.wakes();
    thread::sleep(QUIET_FOR);
    assert_eq!(laptop.screens.wakes(), 1);
    laptop.comes_back();
    eventually(SOON, || laptop.screens.wakes() == 2);
}

#[test]
fn going_behind_ends_the_tries() {
    let laptop = Laptop::awake("behind-refused");
    laptop.screens.refuse_wakes(true);
    laptop.falls_asleep();
    laptop.wakes();
    eventually(SOON, || laptop.screens.wakes() >= 2);
    laptop.goes_behind();
    thread::sleep(QUIET_FOR);
    let asked = laptop.screens.wakes();
    thread::sleep(ONE_MORE_TRY);
    assert_eq!(laptop.screens.wakes(), asked);
}

#[test]
fn a_text_console_puts_no_desktop_behind_and_ends_no_being_behind() {
    let laptop = Laptop::awake("behind-console");
    laptop.brings_forward(TEXT_CONSOLE);
    thread::sleep(QUIET_FOR);
    assert!(!laptop.is_behind());
    laptop.goes_behind();
    laptop.brings_forward(TEXT_CONSOLE);
    thread::sleep(QUIET_FOR);
    assert!(laptop.is_behind());
    laptop.comes_back();
}
