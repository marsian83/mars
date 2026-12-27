use std::io;
use std::os::fd::OwnedFd;

use rustix::io::Errno;
use rustix::time::{
    Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec, timerfd_create,
    timerfd_settime,
};
use tokio::io::Interest;
use tokio::io::unix::AsyncFd;

const EXPIRY_COUNT_BYTES: usize = 8;
const UNSET: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 0,
};

pub struct WallAlarm {
    timer: AsyncFd<OwnedFd>,
    set_for: Option<u64>,
}

impl WallAlarm {
    pub fn new() -> io::Result<WallAlarm> {
        let timer = timerfd_create(
            TimerfdClockId::Realtime,
            TimerfdFlags::NONBLOCK | TimerfdFlags::CLOEXEC,
        )?;
        // SAFETY: the OwnedFd moves into the AsyncFd, which keeps it open while registered.
        let timer = unsafe { AsyncFd::register_with_interest(timer, Interest::READABLE) }?;
        Ok(WallAlarm {
            timer,
            set_for: None,
        })
    }

    pub fn set(&mut self, epoch_s: Option<u64>) -> io::Result<()> {
        if epoch_s == self.set_for {
            return Ok(());
        }
        let at = match epoch_s {
            Some(second) => Timespec {
                tv_sec: i64::try_from(second.max(1)).unwrap_or(i64::MAX),
                tv_nsec: 0,
            },
            None => UNSET,
        };
        let once = Itimerspec {
            it_interval: UNSET,
            it_value: at,
        };
        let wall_clock = TimerfdTimerFlags::ABSTIME | TimerfdTimerFlags::CANCEL_ON_SET;
        match timerfd_settime(self.timer.get_ref(), wall_clock, &once) {
            Ok(_) | Err(Errno::CANCELED) => {
                self.set_for = epoch_s;
                Ok(())
            }
            Err(error) => Err(error.into()),
        }
    }

    pub async fn rang_or_clock_set(&mut self) -> io::Result<()> {
        loop {
            let mut ready = self.timer.readable().await?;
            let mut expiries = [0_u8; EXPIRY_COUNT_BYTES];
            let read = ready.try_io(|timer| {
                rustix::io::read(timer.get_ref(), &mut expiries).map_err(io::Error::from)
            });
            match read {
                Err(_would_block) => {}
                Ok(Err(error)) if error.raw_os_error() != Some(Errno::CANCELED.raw_os_error()) => {
                    return Err(error);
                }
                Ok(_) => {
                    self.set_for = None;
                    return Ok(());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time;

    use super::*;
    use crate::util;

    const LONG_ENOUGH: Duration = Duration::from_secs(3);
    const A_MOMENT: Duration = Duration::from_millis(50);

    #[tokio::test]
    async fn it_rings_at_its_second_and_again_when_set_again() {
        let mut alarm = WallAlarm::new().expect("a timer");
        for _ in 0..2 {
            let at = util::now_whole_s() + 1;
            alarm.set(Some(at)).expect("set");
            time::timeout(LONG_ENOUGH, alarm.rang_or_clock_set())
                .await
                .expect("in time")
                .expect("read");
            assert!(util::now_whole_s() >= at);
        }
    }

    #[tokio::test]
    async fn a_time_already_past_rings_at_once_and_an_unset_one_never() {
        let mut alarm = WallAlarm::new().expect("a timer");
        alarm.set(Some(util::now_whole_s() - 5)).expect("set");
        time::timeout(LONG_ENOUGH, alarm.rang_or_clock_set())
            .await
            .expect("at once")
            .expect("read");
        alarm.set(Some(util::now_whole_s() + 1)).expect("set");
        alarm.set(None).expect("unset");
        assert!(
            time::timeout(
                Duration::from_millis(1100) + A_MOMENT,
                alarm.rang_or_clock_set()
            )
            .await
            .is_err()
        );
    }
}
