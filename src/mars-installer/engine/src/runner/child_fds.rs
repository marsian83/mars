use std::io;
use std::mem::ManuallyDrop;
use std::os::fd::AsRawFd;
use std::os::fd::BorrowedFd;
use std::os::fd::FromRawFd;
use std::os::fd::OwnedFd;
use std::os::fd::RawFd;

use rustix::pipe::PipeFlags;
use tokio::process::Command;

use super::SecretInput;

const ABOVE_CHILD_FDS: RawFd = 10;

pub(super) struct SecretPipes {
    read_ends: Vec<(OwnedFd, RawFd)>,
}

impl SecretPipes {
    pub(super) fn filled(secrets: &[SecretInput<'_>]) -> io::Result<Self> {
        let mut read_ends = Vec::with_capacity(secrets.len());
        for secret in secrets {
            let (read_end, write_end) = rustix::pipe::pipe_with(PipeFlags::CLOEXEC)?;
            let bytes = secret.value.as_bytes();
            let written = rustix::io::write(&write_end, bytes)?;
            if written != bytes.len() {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "a secret did not fit its pipe",
                ));
            }
            drop(write_end);
            let out_of_the_way = rustix::io::fcntl_dupfd_cloexec(&read_end, ABOVE_CHILD_FDS)?;
            read_ends.push((out_of_the_way, secret.fd.number()));
        }
        Ok(Self { read_ends })
    }

    pub(super) fn hand_to(&self, command: &mut Command) {
        let moves: Vec<(RawFd, RawFd)> = self
            .read_ends
            .iter()
            .map(|(source, target)| (source.as_raw_fd(), *target))
            .collect();
        if moves.is_empty() {
            return;
        }
        // SAFETY: the closure runs in the child between fork and exec. It allocates nothing and
        // calls only dup2, which is async-signal-safe. Every source is a pipe end the parent keeps
        // open until the child has started, numbered from ABOVE_CHILD_FDS up, so no source is
        // also a target; each target number is owned by nothing in the child, and dup2 leaves it
        // without close-on-exec so the tool inherits it. ManuallyDrop keeps the child from
        // closing the target it just made.
        unsafe {
            command.pre_exec(move || {
                for (source, target) in &moves {
                    let source = BorrowedFd::borrow_raw(*source);
                    let mut target = ManuallyDrop::new(OwnedFd::from_raw_fd(*target));
                    rustix::io::dup2(source, &mut target)?;
                }
                Ok(())
            });
        }
    }
}
