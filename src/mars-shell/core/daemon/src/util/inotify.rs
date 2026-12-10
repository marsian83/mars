use std::ffi::{OsStr, OsString};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};
use tokio::io::unix::AsyncFd;

pub use rustix::fs::inotify::ReadFlags as Happened;
pub use rustix::fs::inotify::WatchFlags as Watch;

const EVENT_BUFFER_BYTES: usize = 8192;

pub struct Event {
    pub wd: i32,
    pub name: Option<OsString>,
    pub flags: ReadFlags,
}

impl Event {
    #[must_use]
    pub fn name_text(&self) -> Option<&str> {
        self.name.as_deref().and_then(OsStr::to_str)
    }
}

pub struct Inotify {
    fd: AsyncFd<OwnedFd>,
}

impl Inotify {
    pub fn new() -> io::Result<Inotify> {
        let fd = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
        Ok(Inotify {
            fd: super::readable_fd(fd)?,
        })
    }

    pub fn add(&self, path: &Path, mask: WatchFlags) -> io::Result<i32> {
        Ok(inotify::add_watch(self.fd.get_ref(), path, mask)?)
    }

    pub fn remove(&self, wd: i32) {
        if let Err(error) = inotify::remove_watch(self.fd.get_ref(), wd) {
            log::debug!("inotify watch {wd} was gone already: {error}");
        }
    }

    pub async fn events(&self) -> io::Result<Vec<Event>> {
        let mut buf = [MaybeUninit::<u8>::uninit(); EVENT_BUFFER_BYTES];
        loop {
            let mut guard = self.fd.readable().await?;
            let mut out = Vec::new();
            let mut reader = inotify::Reader::new(self.fd.get_ref(), &mut buf);
            loop {
                match reader.next() {
                    Ok(event) => out.push(Event {
                        wd: event.wd(),
                        name: event
                            .file_name()
                            .map(|name| OsStr::from_bytes(name.to_bytes()).to_os_string()),
                        flags: event.events(),
                    }),
                    Err(rustix::io::Errno::AGAIN) => break,
                    Err(error) => return Err(error.into()),
                }
            }
            guard.clear_ready();
            if !out.is_empty() {
                return Ok(out);
            }
        }
    }
}

#[must_use]
pub fn dir_changes() -> WatchFlags {
    WatchFlags::CREATE
        | WatchFlags::DELETE
        | WatchFlags::MOVED_FROM
        | WatchFlags::MOVED_TO
        | WatchFlags::CLOSE_WRITE
}
