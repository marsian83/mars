use std::future;
use std::io;
use std::os::fd::OwnedFd;
use std::process::Stdio;
use std::time::Duration;

use rustix::time::{self, Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec};
use tokio::io::unix::AsyncFd;
use tokio::process::Command;

use crate::mailbox::CmdError;
use crate::util;
use crate::util::inotify::{self, Inotify};

const CALCULATE_WITHIN: Duration = Duration::from_secs(3);

#[derive(Clone, Copy)]
pub(super) enum Phase {
    Day,
    Night,
}

impl Phase {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Night => "night",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Period {
    pub(super) phase: Phase,
    pub(super) start: i64,
    pub(super) end: i64,
}

impl Period {
    pub(super) async fn current(window: &str) -> Result<Self, CmdError> {
        let asked_at = util::now_whole_s();
        let output = Command::new("mars-nightlight")
            .args(["--scheme-times", window])
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output();
        let unavailable = || CmdError::unavailable("Couldn't work out the scheme times".into());
        let answer = tokio::time::timeout(CALCULATE_WITHIN, output)
            .await
            .map_err(|_| unavailable())?
            .map_err(|error| CmdError::unavailable(format!("mars-nightlight: {error}")))?;
        if !answer.status.success() {
            return Err(unavailable());
        }
        let line = String::from_utf8_lossy(&answer.stdout);
        let mut words = line.split_whitespace();
        let phase = match words.next() {
            Some("day") => Phase::Day,
            Some("night") => Phase::Night,
            Some("no-place") => {
                return Err(CmdError::unavailable(
                    "Sunrise and sunset need a time zone with a location".into(),
                ));
            }
            _ => return Err(unavailable()),
        };
        let mut second = || {
            words
                .next()
                .and_then(|s| s.parse().ok())
                .ok_or_else(unavailable)
        };
        let start = second()?;
        let end = second()?;
        if start <= 0 || end <= start || u64::try_from(end).is_ok_and(|at| at <= asked_at) {
            return Err(unavailable());
        }
        Ok(Self { phase, start, end })
    }
}

#[derive(Default)]
pub(in crate::modules::theme) struct Clock {
    timer: Option<AsyncFd<OwnedFd>>,
    zone: Option<Inotify>,
}

impl Clock {
    pub(in crate::modules::theme) fn enabled(&self) -> bool {
        self.timer.is_some() || self.zone.is_some()
    }

    pub(super) fn watch_zone(&mut self) -> io::Result<()> {
        let zone = Inotify::new()?;
        zone.add(&util::system_root().join("etc"), inotify::dir_changes())?;
        self.zone = Some(zone);
        Ok(())
    }

    pub(super) fn arm(&mut self, period: Period) -> io::Result<()> {
        let timer = time::timerfd_create(
            TimerfdClockId::Realtime,
            TimerfdFlags::CLOEXEC | TimerfdFlags::NONBLOCK,
        )?;
        let once = Itimerspec {
            it_interval: Timespec::default(),
            it_value: Timespec {
                tv_sec: period.end,
                tv_nsec: 0,
            },
        };
        time::timerfd_settime(
            &timer,
            TimerfdTimerFlags::ABSTIME | TimerfdTimerFlags::CANCEL_ON_SET,
            &once,
        )?;
        self.timer = Some(util::readable_fd(timer)?);
        Ok(())
    }

    async fn zone_changed(&self) -> io::Result<()> {
        let Some(zone) = &self.zone else {
            return future::pending().await;
        };
        loop {
            let events = zone.events().await?;
            if events.iter().any(|e| e.name_text() == Some("localtime")) {
                return Ok(());
            }
        }
    }

    pub(in crate::modules::theme) async fn wake(&self) -> io::Result<()> {
        let Some(timer) = &self.timer else {
            return self.zone_changed().await;
        };
        tokio::select! {
            ready = timer.readable() => ready.map(drop),
            changed = self.zone_changed() => changed,
        }
    }
}
