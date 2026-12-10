use std::fs::File;
use std::io;
use std::os::fd::BorrowedFd;
use std::os::fd::OwnedFd;

use rustix::fs::Mode;
use rustix::fs::OFlags;
use rustix::ioctl::Getter;
use rustix::ioctl::IntegerSetter;
use rustix::ioctl::Opcode;
use tokio::process::Command;

const CONSOLE: &str = "/dev/tty0";
const VT_GETSTATE: Opcode = 0x5603;
const VT_ACTIVATE: Opcode = 0x5606;
const STATE_BITS: u16 = 16;
const STDIN: i32 = 0;

#[repr(C)]
struct VtStat {
    active: u16,
    _signal: u16,
    in_use: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Consoles {
    pub(super) active: u16,
    in_use: u16,
}

impl Consoles {
    #[must_use]
    pub(super) fn first_free_from(self, first: u16) -> Option<u16> {
        (first..STATE_BITS).find(|vt| self.in_use & (1 << vt) == 0)
    }
}

pub(super) struct ConsoleSwitch {
    console: OwnedFd,
}

impl ConsoleSwitch {
    pub(super) fn open() -> io::Result<Self> {
        Ok(Self {
            console: open_tty(CONSOLE)?,
        })
    }

    pub(super) fn consoles(&self) -> io::Result<Consoles> {
        // SAFETY: VT_GETSTATE writes one struct vt_stat, three unsigned shorts, which VtStat
        // mirrors with repr(C); the descriptor is an open console.
        let state =
            unsafe { rustix::ioctl::ioctl(&self.console, Getter::<VT_GETSTATE, VtStat>::new()) }?;
        Ok(Consoles {
            active: state.active,
            in_use: state.in_use,
        })
    }

    pub(super) fn activate(&self, vt: u16) -> io::Result<()> {
        // SAFETY: VT_ACTIVATE takes the console number as its integer argument and reads no
        // memory; the descriptor is an open console.
        unsafe {
            rustix::ioctl::ioctl(
                &self.console,
                IntegerSetter::<VT_ACTIVATE>::new_usize(usize::from(vt)),
            )
        }?;
        Ok(())
    }
}

pub(super) fn open_vt(vt: u16) -> io::Result<File> {
    Ok(File::from(open_tty(&format!("/dev/tty{vt}"))?))
}

fn open_tty(path: &str) -> io::Result<OwnedFd> {
    let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
    Ok(rustix::fs::open(path, flags, Mode::empty())?)
}

pub(super) fn make_stdin_the_controlling_terminal(command: &mut Command) {
    // SAFETY: the closure runs in the child between fork and exec. It allocates nothing and
    // makes two system calls, setsid and the TIOCSCTTY ioctl, both async-signal-safe. Standard
    // input is the console the parent handed the child, open for the whole of the closure.
    unsafe {
        command.pre_exec(|| {
            rustix::process::setsid()?;
            let console = BorrowedFd::borrow_raw(STDIN);
            rustix::process::ioctl_tiocsctty(console)?;
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_terminal_takes_the_first_console_nobody_holds_from_the_third_up() {
        let consoles = Consoles {
            active: 1,
            in_use: 0b0000_0000_0001_1111,
        };
        assert_eq!(consoles.first_free_from(3), Some(5));
        let crowded = Consoles {
            active: 2,
            in_use: 0b1111_1111_1111_1111,
        };
        assert_eq!(crowded.first_free_from(3), None);
        let quiet = Consoles {
            active: 1,
            in_use: 0b0000_0000_0000_0111,
        };
        assert_eq!(quiet.first_free_from(3), Some(3));
    }
}
