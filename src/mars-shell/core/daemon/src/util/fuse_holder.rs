use std::collections::HashMap;
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags};
use rustix::io::{Errno, FdFlags};
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};

use crate::util::test_process::running_only;

pub(super) const HELD: u8 = b'h';
pub(super) const LEAVE: u8 = b'l';
pub(super) const MOUNTED: u32 = 1;
const NOT_MOUNTED: u32 = 0;
const MOUNT_AT: &str = "MARS_CORE_TEST_DEAD_MOUNT_AT";
const LEAVING_LIMIT: Duration = Duration::from_secs(2);
const CONNECTIONS: &str = "/sys/fs/fuse/connections";

const INIT: u32 = 26;
const FORGET: u32 = 2;
const INTERRUPT: u32 = 36;
const BATCH_FORGET: u32 = 42;
const IN_HEADER: usize = 40;
const OUT_HEADER: usize = 16;
const INIT_OUT: usize = 64;
const MAX_WRITE: u32 = 4096;
const READ_BUFFER: usize = 1 << 18;
const PARENT_HOPS: usize = 64;

type Held = HashMap<u64, u32>;

#[must_use]
pub(super) fn holder_process(mount_at: &Path) -> Command {
    let mut command = running_only("util::fuse_holder::tests::holder");
    command.env(MOUNT_AT, mount_at);
    command
}

struct Mounted {
    fuse: OwnedFd,
    mount_point: PathBuf,
    device: Option<String>,
}

impl Mounted {
    fn new(mount_at: &Path) -> io::Result<Mounted> {
        let mount_point = std::fs::canonicalize(mount_at)?;
        let (ours, theirs) = UnixStream::pair()?;
        rustix::io::fcntl_setfd(&theirs, FdFlags::empty())?;
        let status = Command::new("fusermount3")
            .args(["-o", "fsname=mars-dead,subtype=marsdead", "--"])
            .arg(mount_at)
            .env("_FUSE_COMMFD", theirs.as_raw_fd().to_string())
            .stdin(Stdio::null())
            .status()?;
        drop(theirs);
        if !status.success() {
            return Err(io::Error::other(format!("fusermount3: {status}")));
        }
        Ok(Mounted {
            fuse: received_fd(&ours)?,
            device: dead_mount_device(&mount_point),
            mount_point,
        })
    }

    fn leave(self) -> u32 {
        let connection = self.still_mounted_connection();
        if let Some(connection) = &connection {
            let _aborted_or_gone = std::fs::write(connection.join("abort"), "1");
        }
        drop(self.fuse);
        let stuck = connection.as_deref().map_or(0, waiting_after_abort);
        if connection.is_some() {
            let _unmounted_or_already_gone = Command::new("fusermount3")
                .args(["-u", "-z", "--"])
                .arg(&self.mount_point)
                .stdin(Stdio::null())
                .status();
        }
        stuck
    }

    fn still_mounted_connection(&self) -> Option<PathBuf> {
        let device = dead_mount_device(&self.mount_point)?;
        if self.device.as_ref() != Some(&device) {
            return None;
        }
        connection_of(&device)
    }
}

fn connection_of(device: &str) -> Option<PathBuf> {
    let (_, minor) = device.split_once(':')?;
    Some(Path::new(CONNECTIONS).join(minor))
}

#[must_use]
pub(super) fn is_mounted_at(mount_point: &Path) -> bool {
    dead_mount_device(mount_point).is_some()
}

#[must_use]
pub(super) fn requests_waiting_at(mount_point: &Path) -> u32 {
    dead_mount_device(mount_point)
        .and_then(|device| connection_of(&device))
        .map_or(0, |connection| waiting(&connection))
}

fn waiting(connection: &Path) -> u32 {
    std::fs::read_to_string(connection.join("waiting"))
        .ok()
        .and_then(|count| count.trim().parse().ok())
        .unwrap_or(0)
}

fn waiting_after_abort(connection: &Path) -> u32 {
    let until = Instant::now() + LEAVING_LIMIT;
    while waiting(connection) > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    waiting(connection)
}

fn received_fd(socket: &UnixStream) -> io::Result<OwnedFd> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut ancillary = RecvAncillaryBuffer::new(&mut space);
    let mut byte = [0_u8; 1];
    rustix::net::recvmsg(
        socket.as_fd(),
        &mut [io::IoSliceMut::new(&mut byte)],
        &mut ancillary,
        RecvFlags::CMSG_CLOEXEC,
    )?;
    for message in ancillary.drain() {
        if let RecvAncillaryMessage::ScmRights(mut fds) = message
            && let Some(fd) = fds.next()
        {
            return Ok(fd);
        }
    }
    Err(io::Error::other("fusermount3 sent no fd"))
}

#[must_use]
fn dead_mount_device(mount_point: &Path) -> Option<String> {
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    let wanted = mount_point.to_str()?;
    mounts
        .lines()
        .filter_map(|line| dead_mount_device_in(line, wanted))
        .next_back()
        .map(str::to_owned)
}

fn dead_mount_device_in<'a>(line: &'a str, wanted: &str) -> Option<&'a str> {
    let (mount, about) = line.split_once(" - ")?;
    let mut fields = mount.split(' ').skip(2);
    let device = fields.next()?;
    let at = fields.nth(1)?;
    let kind = about.split(' ').next()?;
    (at == wanted && kind == "fuse.marsdead").then_some(device)
}

fn hold_for_the_test_process(mount_at: &Path) {
    let test = rustix::process::getppid().map_or(0, |test| test.as_raw_nonzero().get());
    let test = test.cast_unsigned();
    let line = io::stdin();
    let line = line.as_fd();
    let Ok(mounted) = Mounted::new(mount_at) else {
        say(line, NOT_MOUNTED);
        return;
    };
    say(line, MOUNTED);
    let mut held = Held::new();
    let mut buffer = vec![0_u8; READ_BUFFER];
    let mut serving = true;
    loop {
        match next(mounted.fuse.as_fd(), line, serving, &mut buffer) {
            Next::Request(length) => {
                if let Some(request) = buffer.get(..length).and_then(Request::parse) {
                    answer(&mounted.fuse, &request, &mut held, test);
                }
            }
            Next::MountGone => serving = false,
            Next::AskedWhatIsHeld => say(line, held_threads_of(test, &held)),
            Next::Leave => break,
        }
    }
    say(line, mounted.leave());
}

enum Next {
    Request(usize),
    MountGone,
    AskedWhatIsHeld,
    Leave,
}

fn next(fuse: BorrowedFd<'_>, line: BorrowedFd<'_>, serving: bool, buffer: &mut [u8]) -> Next {
    loop {
        let mut ready = [
            PollFd::new(&line, PollFlags::IN),
            PollFd::new(&fuse, PollFlags::IN),
        ];
        let watched = if serving {
            &mut ready[..]
        } else {
            &mut ready[..1]
        };
        match rustix::event::poll(watched, None) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(_) => return Next::Leave,
        }
        if !ready[0].revents().is_empty() {
            let mut asked = [0_u8; 1];
            return match rustix::io::read(line, &mut asked) {
                Ok(1) if asked[0] == HELD => Next::AskedWhatIsHeld,
                Err(Errno::INTR) => continue,
                _ => Next::Leave,
            };
        }
        if !serving {
            continue;
        }
        match rustix::io::read(fuse, &mut *buffer) {
            Ok(length) => return Next::Request(length),
            Err(Errno::INTR | Errno::NOENT | Errno::AGAIN) => {}
            Err(_) => return Next::MountGone,
        }
    }
}

fn say(line: BorrowedFd<'_>, number: u32) {
    let _heard_or_test_gone = rustix::io::write(line, &number.to_ne_bytes());
}

fn held_threads_of(test: u32, held: &Held) -> u32 {
    let threads = held
        .values()
        .filter(|thread| Path::new(&format!("/proc/{test}/task/{thread}")).exists())
        .count();
    u32::try_from(threads).unwrap_or(u32::MAX)
}

struct Request<'a> {
    opcode: u32,
    unique: u64,
    pid: u32,
    body: &'a [u8],
}

impl Request<'_> {
    fn parse(bytes: &[u8]) -> Option<Request<'_>> {
        Some(Request {
            opcode: u32_at(bytes, 4)?,
            unique: u64_at(bytes, 8)?,
            pid: u32_at(bytes, 32)?,
            body: bytes.get(IN_HEADER..)?,
        })
    }
}

fn answer(fuse: &OwnedFd, request: &Request<'_>, held: &mut Held, test: u32) {
    match request.opcode {
        INIT => reply(fuse, request.unique, 0, &init_reply(request.body)),
        INTERRUPT => {
            if let Some(interrupted) = u64_at(request.body, 0)
                && held.remove(&interrupted).is_some()
            {
                reply(fuse, interrupted, -Errno::INTR.raw_os_error(), &[]);
            }
        }
        FORGET | BATCH_FORGET => {}
        _ if from_the_test_side_but_not_this_holder(request.pid, test) => {
            held.insert(request.unique, request.pid);
        }
        _ => reply(fuse, request.unique, -Errno::IO.raw_os_error(), &[]),
    }
}

fn init_reply(init: &[u8]) -> [u8; INIT_OUT] {
    let mut out = [0_u8; INIT_OUT];
    out[0..4].copy_from_slice(&7_u32.to_ne_bytes());
    out[4..8].copy_from_slice(&u32_at(init, 4).unwrap_or(0).to_ne_bytes());
    out[8..12].copy_from_slice(&u32_at(init, 8).unwrap_or(0).to_ne_bytes());
    out[20..24].copy_from_slice(&MAX_WRITE.to_ne_bytes());
    out[24..28].copy_from_slice(&1_u32.to_ne_bytes());
    out
}

fn reply(fuse: &OwnedFd, unique: u64, error: i32, payload: &[u8]) {
    let length = u32::try_from(OUT_HEADER + payload.len()).unwrap_or(u32::MAX);
    let mut message = Vec::with_capacity(OUT_HEADER + payload.len());
    message.extend_from_slice(&length.to_ne_bytes());
    message.extend_from_slice(&error.to_ne_bytes());
    message.extend_from_slice(&unique.to_ne_bytes());
    message.extend_from_slice(payload);
    let _sent_or_gone = rustix::io::write(fuse, &message);
}

fn from_the_test_side_but_not_this_holder(thread: u32, test: u32) -> bool {
    let holder = std::process::id();
    let mut process = status_field(thread, "Tgid:");
    for _ in 0..PARENT_HOPS {
        match process {
            Some(found) if found == holder => return false,
            Some(found) if found == test => return true,
            Some(found) if found > 1 => process = status_field(found, "PPid:"),
            _ => return false,
        }
    }
    false
}

fn status_field(pid: u32, field: &str) -> Option<u32> {
    std::fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix(field))?
        .trim()
        .parse()
        .ok()
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_ne_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    #[test]
    fn holder() {
        if let Some(mount_at) = std::env::var_os(super::MOUNT_AT) {
            super::hold_for_the_test_process(std::path::Path::new(&mount_at));
        }
    }
}
