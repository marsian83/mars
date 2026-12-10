use std::fs;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixListener as StdUnixListener;
use std::os::unix::net::UnixStream as StdUnixStream;
use std::path::{Path, PathBuf};
use std::process;
use std::time::Duration;

use anyhow::{Context, bail};
use tokio::net::UnixListener;

use crate::conn;
use crate::hub::Hub;
use crate::stall;

pub(super) const PRIVATE_SOCKET_MODE: u32 = 0o600;
pub(super) const RETRY_AFTER: Duration = Duration::from_millis(100);

pub(super) struct Pidfile(PathBuf);

impl Pidfile {
    pub(super) fn claim(path: &Path) -> anyhow::Result<Pidfile> {
        if let Some(pid) = running_core(path) {
            bail!("a core already runs here (pid {pid}, {})", path.display());
        }
        fs::write(path, format!("{}\n", process::id()))
            .with_context(|| format!("writing {}", path.display()))?;
        Ok(Pidfile(path.to_path_buf()))
    }
}

fn running_core(pidfile: &Path) -> Option<u32> {
    let pid: u32 = fs::read_to_string(pidfile).ok()?.trim().parse().ok()?;
    let command = fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
    (pid != process::id() && command.trim() == "mars-core").then_some(pid)
}

impl Drop for Pidfile {
    fn drop(&mut self) {
        let mine =
            fs::read_to_string(&self.0).is_ok_and(|text| text.trim() == process::id().to_string());
        if mine {
            remove_if_present(&self.0);
        }
    }
}

pub(super) fn remove_if_present(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        log::warn!("removing {}: {error}", path.display());
    }
}

pub(super) fn bind(path: &Path, activated: Option<OwnedFd>) -> anyhow::Result<UnixListener> {
    if let Some(fd) = activated {
        let listener = StdUnixListener::from(fd);
        listener.set_nonblocking(true)?;
        return Ok(UnixListener::from_std(listener)?);
    }
    if StdUnixStream::connect(path).is_ok() {
        bail!("something already answers on {}", path.display());
    }
    remove_if_present(path);
    let listener =
        UnixListener::bind(path).with_context(|| format!("binding {}", path.display()))?;
    crate::util::file_mode::set_mode(path, PRIVATE_SOCKET_MODE)?;
    Ok(listener)
}

pub(super) async fn serve(listener: UnixListener, hub: Hub) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                stall::spawn("clients", conn::serve(hub.clone(), stream));
            }
            Err(error) => {
                log::warn!("accept: {error}");
                tokio::time::sleep(RETRY_AFTER).await;
            }
        }
    }
}

pub(super) fn cleanup(path: &Path, activated: bool) {
    if !activated {
        remove_if_present(path);
    }
}
