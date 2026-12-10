use std::mem::ManuallyDrop;
use std::os::fd::{FromRawFd, OwnedFd, RawFd};

use rustix::fs::{FileType, Mode, OFlags};

const OPEN_FILES: &str = "/proc/self/fd";
const ANYWHERE: &str = "/";
const LAST_STANDARD_STREAM: RawFd = 2;

pub fn on_all_but_files_and_folders() {
    let no_reading_or_writing = OFlags::PATH | OFlags::CLOEXEC;
    let Ok(unusable) = rustix::fs::open(ANYWHERE, no_reading_or_writing, Mode::empty()) else {
        return;
    };
    let Ok(mut open) = std::fs::read_dir(OPEN_FILES) else {
        return;
    };
    let numbers: Vec<RawFd> = open
        .by_ref()
        .flatten()
        .filter_map(|file| file.file_name().to_str()?.parse().ok())
        .filter(|number| *number > LAST_STANDARD_STREAM)
        .collect();
    for number in numbers {
        // SAFETY: never closed through this handle, only pointed at a file refusing every read and write, so its owner still owns an open file; one closed since the listing is skipped or reopened unowned, and the process exits right after.
        let mut file = ManuallyDrop::new(unsafe { OwnedFd::from_raw_fd(number) });
        if is_a_file_or_folder_or_closed(&file) {
            continue;
        }
        let _let_go_or_closed_meanwhile = rustix::io::dup2(&unusable, &mut file);
    }
}

fn is_a_file_or_folder_or_closed(file: &OwnedFd) -> bool {
    rustix::fs::fstat(file).map_or(true, |about| {
        matches!(
            FileType::from_raw_mode(about.st_mode),
            FileType::RegularFile | FileType::Directory
        )
    })
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::process::{Child, Stdio};
    use std::time::{Duration, Instant};

    use mars_core_testkit::running_only;

    const CALLS: &str = "MARS_CORE_TEST_HANG_UP_CALLS";
    const ANSWER_LIMIT: Duration = Duration::from_secs(10);

    struct KilledAtTheEnd(Child);

    impl Drop for KilledAtTheEnd {
        fn drop(&mut self) {
            let _killed_or_gone = self.0.kill();
            let _ended = self.0.wait();
        }
    }

    fn call_within(called: &UnixListener, limit: Duration) -> Option<UnixStream> {
        called.set_nonblocking(true).ok()?;
        let until = Instant::now() + limit;
        loop {
            match called.accept() {
                Ok((call, _)) => {
                    call.set_nonblocking(false).ok()?;
                    return Some(call);
                }
                Err(_) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => return None,
            }
        }
    }

    #[test]
    fn process_that_hangs_up_and_stays() {
        let Some(calls) = std::env::var_os(CALLS) else {
            return;
        };
        let _call = UnixStream::connect(calls).unwrap();
        super::on_all_but_files_and_folders();
        loop {
            std::thread::park();
        }
    }

    #[test]
    fn a_peer_hears_the_end_while_the_process_that_hung_up_still_lives() {
        let folder = std::env::temp_dir().join(format!("mars-core-hang-up-{}", std::process::id()));
        let _left_from_an_earlier_run = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let calls = folder.join("calls");
        let called = UnixListener::bind(&calls).unwrap();
        let mut staying = KilledAtTheEnd(
            running_only("hang_up::tests::process_that_hangs_up_and_stays")
                .env(CALLS, &calls)
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let call = call_within(&called, ANSWER_LIMIT);
        let _removed = std::fs::remove_dir_all(&folder);
        let mut call = call.expect("the process never called");
        call.set_read_timeout(Some(ANSWER_LIMIT)).unwrap();
        let heard = call.read(&mut [0_u8; 1]);
        let lives = staying.0.try_wait();
        assert!(matches!(heard, Ok(0)), "{heard:?}");
        assert!(matches!(lives, Ok(None)), "{lives:?}");
    }
}
