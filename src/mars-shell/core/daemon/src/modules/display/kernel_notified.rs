use std::fs::File;
use std::io;
use std::io::Read;
use std::io::Seek;
use std::os::fd::OwnedFd;
use std::path::Path;

use tokio::io::Interest;
use tokio::io::unix::AsyncFd;

fn read_to_rearm(file: &mut File) {
    let mut text = String::new();
    drop(file.read_to_string(&mut text));
}

pub(super) struct KernelNotified {
    file: File,
    fd: AsyncFd<OwnedFd>,
}

impl KernelNotified {
    pub(super) fn open(path: &Path) -> io::Result<KernelNotified> {
        let mut file = File::open(path)?;
        read_to_rearm(&mut file);
        let dup: OwnedFd = file.try_clone()?.into();
        // SAFETY: the OwnedFd stays open and keeps its number for as long as the AsyncFd owns it
        let fd = unsafe { AsyncFd::register_with_interest(dup, Interest::PRIORITY)? };
        Ok(KernelNotified { file, fd })
    }

    pub(super) async fn changed(&mut self) -> io::Result<()> {
        let mut guard = self.fd.ready(Interest::PRIORITY).await?;
        if self.file.rewind().is_ok() {
            read_to_rearm(&mut self.file);
        }
        guard.clear_ready();
        Ok(())
    }
}

pub(super) async fn changed(attribute: &mut Option<KernelNotified>) -> io::Result<()> {
    match attribute {
        Some(attribute) => attribute.changed().await,
        None => std::future::pending().await,
    }
}
