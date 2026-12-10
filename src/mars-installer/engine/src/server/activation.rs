use std::env;
use std::io;
use std::os::fd::FromRawFd;
use std::os::fd::OwnedFd;
use std::os::fd::RawFd;
use std::process;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use rustix::fs::FileType;
use tokio::net::UnixListener;

const FIRST_PASSED_FD: RawFd = 3;

static TAKEN: AtomicBool = AtomicBool::new(false);

#[derive(Debug, thiserror::Error)]
pub enum ActivationError {
    #[error("not started by systemd socket activation (LISTEN_PID/LISTEN_FDS missing or not ours)")]
    NotActivated,
    #[error("systemd passed {0} sockets, expected one")]
    SocketCount(String),
    #[error("the passed socket was already taken")]
    AlreadyTaken,
    #[error("the passed file descriptor is not a socket")]
    NotASocket,
    #[error("reading the passed socket: {0}")]
    Io(#[from] io::Error),
}

pub fn activated_listener() -> Result<UnixListener, ActivationError> {
    let ours = env::var("LISTEN_PID")
        .ok()
        .and_then(|pid| pid.parse::<u32>().ok())
        .is_some_and(|pid| pid == process::id());
    if !ours {
        return Err(ActivationError::NotActivated);
    }
    let count = env::var("LISTEN_FDS").map_err(|_| ActivationError::NotActivated)?;
    if count != "1" {
        return Err(ActivationError::SocketCount(count));
    }
    let fd = take_passed_fd()?;
    let stat = rustix::fs::fstat(&fd).map_err(io::Error::from)?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::Socket {
        return Err(ActivationError::NotASocket);
    }
    let listener = std::os::unix::net::UnixListener::from(fd);
    listener.set_nonblocking(true)?;
    Ok(UnixListener::from_std(listener)?)
}

fn take_passed_fd() -> Result<OwnedFd, ActivationError> {
    if TAKEN.swap(true, Ordering::SeqCst) {
        return Err(ActivationError::AlreadyTaken);
    }
    // SAFETY: LISTEN_PID names this process, so systemd passed exactly LISTEN_FDS descriptors
    // starting at 3 and nothing else in the process opened or owns that number. TAKEN makes
    // this the only place that ever wraps it, so it gets exactly one owner.
    Ok(unsafe { OwnedFd::from_raw_fd(FIRST_PASSED_FD) })
}
