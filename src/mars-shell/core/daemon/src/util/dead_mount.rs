use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::util::fuse_holder::{self, HELD, LEAVE, MOUNTED};

const ANSWER_LIMIT: Duration = Duration::from_secs(10);
const LEAVING_ALONE_LIMIT: Duration = Duration::from_secs(5);
const OWN_PROCESS_GROUP: i32 = 0;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

pub(crate) struct DeadMount {
    pub path: PathBuf,
    holder: Child,
    line: Mutex<Option<UnixStream>>,
    left: bool,
    _alone: MutexGuard<'static, ()>,
}

impl DeadMount {
    pub(crate) fn new(path: &Path) -> io::Result<DeadMount> {
        let alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        std::fs::create_dir_all(path)?;
        let (line, holder_end) = UnixStream::pair()?;
        line.set_read_timeout(Some(ANSWER_LIMIT))?;
        let holder = fuse_holder::holder_process(path)
            .stdin(OwnedFd::from(holder_end))
            .stdout(Stdio::null())
            .process_group(OWN_PROCESS_GROUP)
            .spawn()?;
        let mounted = said(&line);
        let mount = DeadMount {
            path: path.to_path_buf(),
            holder,
            line: Mutex::new(mounted.map(|_| line)),
            left: false,
            _alone: alone,
        };
        match mounted {
            Some(MOUNTED) => Ok(mount),
            Some(_) => Err(io::Error::other("no dead mount")),
            None => panic!("the dead mount's holder never answered"),
        }
    }

    #[must_use]
    pub(crate) fn stuck_threads(&self) -> usize {
        self.answer_to(HELD).unwrap_or(0)
    }

    #[must_use]
    pub(crate) fn stuck_after_leaving(mut self) -> usize {
        self.leave()
    }

    fn leave(&mut self) -> usize {
        if std::mem::replace(&mut self.left, true) {
            return 0;
        }
        let stuck = self.answer_to(LEAVE);
        if stuck.is_none() && !self.holder_left_alone() {
            let _killed_or_gone = self.holder.kill();
        }
        let _ended = self.holder.wait();
        stuck.unwrap_or(0)
    }

    fn answer_to(&self, asked: u8) -> Option<usize> {
        let mut line = self.line.lock().unwrap_or_else(PoisonError::into_inner);
        let answer = line.as_ref().and_then(|line| answer_on(line, asked));
        if answer.is_none() {
            *line = None;
        }
        answer
    }

    fn holder_left_alone(&mut self) -> bool {
        let until = Instant::now() + LEAVING_ALONE_LIMIT;
        while matches!(self.holder.try_wait(), Ok(None)) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        !matches!(self.holder.try_wait(), Ok(None))
    }
}

fn answer_on(mut line: &UnixStream, asked: u8) -> Option<usize> {
    line.write_all(&[asked]).ok()?;
    said(line).map(|count| usize::try_from(count).unwrap_or(usize::MAX))
}

fn said(mut line: &UnixStream) -> Option<u32> {
    let mut number = [0_u8; 4];
    line.read_exact(&mut number).ok()?;
    Some(u32::from_ne_bytes(number))
}

impl Drop for DeadMount {
    fn drop(&mut self) {
        let _stuck_after_leaving = self.leave();
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;
    use crate::util::test_process::running_only;

    const STUCK_AT: &str = "MARS_CORE_TEST_STUCK_AT";
    const ABOUT_TO_LOOK: &str = "MARS_CORE_TEST_STUCK_ABOUT_TO_LOOK";
    const KILLED_LIMIT: Duration = Duration::from_secs(5);
    const STUCK_LIMIT: Duration = Duration::from_secs(2);
    const OUTSIDER_LIMIT: Duration = Duration::from_secs(3);

    fn waited_until(limit: Duration, mut reached: impl FnMut() -> bool) -> bool {
        let until = Instant::now() + limit;
        while !reached() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        reached()
    }

    #[test]
    fn a_thread_reading_a_dead_mount_counts_as_stuck_until_the_mount_goes() {
        let folder = std::env::temp_dir().join(format!("mars-core-stuck-{}", std::process::id()));
        let Ok(mount) = DeadMount::new(&folder) else {
            eprintln!("no FUSE here, skipped");
            return;
        };
        let path = mount.path.clone();
        let reader = std::thread::spawn(move || std::fs::metadata(path.join("a")).is_err());
        waited_until(STUCK_LIMIT, || mount.stuck_threads() > 0);
        assert_eq!(mount.stuck_threads(), 1);
        assert_eq!(mount.stuck_after_leaving(), 0);
        assert!(reader.join().unwrap());
        std::fs::remove_dir(&folder).ok();
    }

    #[test]
    fn a_process_outside_this_one_is_answered_at_once_and_never_counted() {
        let folder =
            std::env::temp_dir().join(format!("mars-core-outsider-{}", std::process::id()));
        let Ok(mount) = DeadMount::new(&folder) else {
            eprintln!("no FUSE here, skipped");
            return;
        };
        let answered = folder.with_extension("answered");
        std::fs::remove_file(&answered).ok();
        Command::new("sh")
            .arg("-c")
            .arg("(sleep 0.3; stat -- \"$0/a\" >/dev/null 2>&1; echo $? > \"$1\") &")
            .arg(&mount.path)
            .arg(&answered)
            .status()
            .unwrap();
        waited_until(OUTSIDER_LIMIT, || answered.exists());
        let failed_before_leaving = std::fs::read_to_string(&answered).unwrap_or_default();
        assert_eq!(mount.stuck_threads(), 0);
        assert_eq!(mount.stuck_after_leaving(), 0);
        assert_eq!(failed_before_leaving.trim(), "1");
        std::fs::remove_file(&answered).ok();
        std::fs::remove_dir(&folder).ok();
    }

    #[test]
    fn process_stuck_on_its_own_dead_mount() {
        let (Some(folder), Some(about_to_look)) =
            (std::env::var_os(STUCK_AT), std::env::var_os(ABOUT_TO_LOOK))
        else {
            return;
        };
        let Ok(mount) = DeadMount::new(Path::new(&folder)) else {
            return;
        };
        std::fs::write(about_to_look, "").unwrap();
        let _answered_only_when_the_mount_goes = std::fs::metadata(mount.path.join("a"));
    }

    #[test]
    fn a_test_process_killed_while_stuck_on_its_dead_mount_ends_and_its_mount_goes() {
        let _one_dead_mount_at_a_time =
            ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let folder = std::env::temp_dir().join(format!("mars-core-killed-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mount_point = std::fs::canonicalize(&folder).unwrap();
        let about_to_look = folder.with_extension("about-to-look");
        std::fs::remove_file(&about_to_look).ok();
        let mut stuck =
            running_only("util::dead_mount::tests::process_stuck_on_its_own_dead_mount")
                .env(STUCK_AT, &mount_point)
                .env(ABOUT_TO_LOOK, &about_to_look)
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
        let mounted_or_gave_up = waited_until(KILLED_LIMIT, || {
            about_to_look.exists() || !matches!(stuck.try_wait(), Ok(None))
        });
        if !about_to_look.exists() {
            stuck.kill().unwrap();
            stuck.wait().unwrap();
            std::fs::remove_dir(&folder).ok();
            assert!(
                mounted_or_gave_up,
                "the process neither mounted nor gave up"
            );
            eprintln!("no FUSE here, skipped");
            return;
        }
        let held = waited_until(KILLED_LIMIT, || {
            fuse_holder::requests_waiting_at(&mount_point) > 0
        });
        stuck.kill().unwrap();
        let ended = waited_until(KILLED_LIMIT, || !matches!(stuck.try_wait(), Ok(None)));
        let unmounted = waited_until(KILLED_LIMIT, || !fuse_holder::is_mounted_at(&mount_point));
        std::fs::remove_file(&about_to_look).ok();
        std::fs::remove_dir(&folder).ok();
        assert!(held, "the process never looked at its mount");
        assert!(ended, "the killed process is still there");
        assert!(unmounted, "the mount is still there");
    }
}
