use std::collections::HashMap;
use std::env;
use std::os::fd::{FromRawFd, OwnedFd, RawFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixDatagram};
use std::process;
use std::time::Duration;

use crate::loop_watch;

pub(super) struct Systemd {
    notify: Option<NotifySocket>,
    watchdog: Option<Duration>,
    fds: Vec<PassedFd>,
}

#[derive(Clone)]
struct NotifySocket {
    path: String,
}

struct PassedFd {
    name: String,
    fd: RawFd,
}

const FIRST_LISTEN_FD: RawFd = 3;

impl Systemd {
    pub(super) fn take_from_env() -> Systemd {
        let get = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
        let me = process::id().to_string();
        let notify = get("NOTIFY_SOCKET").map(|path| NotifySocket { path });
        let watchdog = get("WATCHDOG_USEC")
            .filter(|_| get("WATCHDOG_PID").is_none_or(|pid| pid == me))
            .and_then(|micros| micros.parse::<u64>().ok())
            .map(Duration::from_micros);
        let mut fds = Vec::new();
        if get("LISTEN_PID").as_deref() == Some(me.as_str()) {
            let count: RawFd = get("LISTEN_FDS")
                .and_then(|count| count.parse().ok())
                .unwrap_or(0);
            let names = get("LISTEN_FDNAMES").unwrap_or_default();
            let mut names = names.split(':');
            for fd in FIRST_LISTEN_FD..FIRST_LISTEN_FD + count {
                let name = names.next().unwrap_or_default().to_string();
                fds.push(PassedFd { name, fd });
            }
        }
        for name in [
            "NOTIFY_SOCKET",
            "WATCHDOG_USEC",
            "WATCHDOG_PID",
            "LISTEN_PID",
            "LISTEN_FDS",
            "LISTEN_FDNAMES",
        ] {
            // SAFETY: called first thing in main, before any other thread exists.
            unsafe { env::remove_var(name) };
        }
        Systemd {
            notify,
            watchdog,
            fds,
        }
    }

    pub(super) fn listen_fds(&self) -> HashMap<String, OwnedFd> {
        self.fds
            .iter()
            .map(|passed| {
                // SAFETY: systemd passed these fds to this process (LISTEN_PID matched) and
                let fd = unsafe { OwnedFd::from_raw_fd(passed.fd) };
                if let Err(error) = rustix::io::fcntl_setfd(&fd, rustix::io::FdFlags::CLOEXEC) {
                    log::warn!("socket {} stays inheritable: {error}", passed.name);
                }
                (passed.name.clone(), fd)
            })
            .collect()
    }

    pub(super) fn ready(&self) {
        let Some(notify) = &self.notify else { return };
        let Some(limit) = self.watchdog else {
            return notify.send("READY=1");
        };
        let systemd = notify.clone();
        loop_watch::start(limit, move || systemd.send("WATCHDOG=trigger"));
        notify.send("READY=1\nWATCHDOG_USEC=0");
    }
}

impl NotifySocket {
    fn send(&self, msg: &str) {
        let addr = match self.path.strip_prefix('@') {
            Some(abstract_name) => SocketAddr::from_abstract_name(abstract_name.as_bytes()),
            None => SocketAddr::from_pathname(&self.path),
        };
        let sent = addr.and_then(|addr| {
            UnixDatagram::unbound().and_then(|socket| socket.send_to_addr(msg.as_bytes(), &addr))
        });
        if let Err(error) = sent {
            log::warn!("sd_notify {msg}: {error}");
        }
    }
}
