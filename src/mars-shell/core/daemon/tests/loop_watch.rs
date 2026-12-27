#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::io::ErrorKind;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use common::{Core, LONG_WAIT};
use mars_core_proto::{Role, ToCore};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::json;

const LIMIT: Duration = Duration::from_secs(2);
const STALL: Duration = Duration::from_secs(1);
const HANG: Duration = Duration::from_secs(5);
const TRIGGER: &str = "WATCHDOG=trigger";

struct Systemd {
    dir: PathBuf,
    socket: UnixDatagram,
}

impl Systemd {
    fn new(name: &str) -> Systemd {
        let dir = common::scratch().join(format!("mars-core-{name}-{}", std::process::id()));
        common::remove_dir_if_present(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let socket = UnixDatagram::bind(dir.join("notify.sock")).unwrap();
        Systemd { dir, socket }
    }

    fn start_core(&self, watchdog: Option<Duration>) -> Core {
        let path = self.dir.join("notify.sock");
        let micros = watchdog.unwrap_or_default().as_micros().to_string();
        let mut env = vec![("NOTIFY_SOCKET", path.to_str().unwrap())];
        if watchdog.is_some() {
            env.push(("WATCHDOG_USEC", micros.as_str()));
        }
        Core::start_with(&[], &env)
    }

    fn hears_within(&self, wait: Duration) -> Option<String> {
        self.socket.set_read_timeout(Some(wait)).unwrap();
        let mut message = [0; 128];
        match self.socket.recv(&mut message) {
            Ok(length) => Some(String::from_utf8_lossy(&message[..length]).to_string()),
            Err(error) if error.kind() == ErrorKind::WouldBlock => None,
            Err(error) => panic!("{error}"),
        }
    }
}

impl Drop for Systemd {
    fn drop(&mut self) {
        common::remove_dir_if_present(&self.dir);
    }
}

fn hold_the_loop(core: &Core, for_each: &[Duration]) {
    let mut client = core.client(Role::Ctl);
    for held in for_each {
        let block = ToCore::Cmd {
            id: Some("held".into()),
            verb: "test.block".into(),
            args: json!({"ms": held.as_millis()}),
        };
        client.send(&block).unwrap();
    }
}

#[test]
fn without_a_watchdog_systemd_only_hears_that_core_is_ready() {
    let systemd = Systemd::new("no-watchdog");
    let core = systemd.start_core(None);
    assert_eq!(systemd.hears_within(LONG_WAIT).as_deref(), Some("READY=1"));
    hold_the_loop(&core, &[HANG]);
    assert_eq!(systemd.hears_within(HANG), None);
}

#[test]
fn core_stops_the_clock_of_systemd_and_reports_a_hang_itself() {
    let systemd = Systemd::new("hang");
    let core = systemd.start_core(Some(LIMIT));
    assert_eq!(
        systemd.hears_within(LONG_WAIT).as_deref(),
        Some("READY=1\nWATCHDOG_USEC=0")
    );
    hold_the_loop(&core, &[STALL]);
    assert_eq!(systemd.hears_within(LIMIT * 2), None);
    hold_the_loop(&core, &[HANG]);
    assert_eq!(systemd.hears_within(HANG).as_deref(), Some(TRIGGER));
}

#[test]
fn a_loop_busy_before_and_after_being_frozen_past_the_limit_is_no_hang() {
    let systemd = Systemd::new("frozen");
    let core = systemd.start_core(Some(LIMIT));
    systemd.hears_within(LONG_WAIT).unwrap();
    let pid = Pid::from_raw(core.pid().cast_signed()).unwrap();
    hold_the_loop(&core, &[STALL, STALL / 4]);
    thread::sleep(STALL * 4 / 5);
    kill_process(pid, Signal::STOP).unwrap();
    thread::sleep(LIMIT * 2);
    kill_process(pid, Signal::CONT).unwrap();
    assert_eq!(systemd.hears_within(LIMIT * 2), None);
    hold_the_loop(&core, &[HANG]);
    assert_eq!(systemd.hears_within(HANG).as_deref(), Some(TRIGGER));
}
