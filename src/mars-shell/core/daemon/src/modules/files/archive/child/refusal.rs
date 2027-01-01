use crate::util::disk_space::is_disk_full;
use crate::util::libarchive::ArchiveError;

const FULL_DISK_WORDS: [&str; 2] = ["No space left", "Disk quota exceeded"];

#[derive(Debug)]
pub(in super::super) struct Refusal {
    pub code: &'static str,
    pub msg: String,
}

impl From<ArchiveError> for Refusal {
    fn from(error: ArchiveError) -> Refusal {
        if error.disk_full {
            return disk_full();
        }
        Refusal {
            code: if error.needs_password {
                "encrypted"
            } else {
                "unreadable"
            },
            msg: error.message,
        }
    }
}

impl From<std::io::Error> for Refusal {
    fn from(error: std::io::Error) -> Refusal {
        if is_disk_full(&error) {
            return disk_full();
        }
        refusal("failed", error.to_string())
    }
}

fn disk_full() -> Refusal {
    refusal("no_space", "The disk is full")
}

fn says_disk_full(said: &str) -> bool {
    FULL_DISK_WORDS.iter().any(|words| said.contains(words))
}

pub(in super::super) fn tool_refusal(said: &str, otherwise: &str) -> Refusal {
    if said.to_lowercase().contains("wrong password") {
        return refusal("encrypted", "The password doesn't open it");
    }
    if says_disk_full(said) {
        return disk_full();
    }
    let last = said.lines().rev().find(|line| !line.trim().is_empty());
    refusal("failed", last.unwrap_or(otherwise).trim())
}

pub(in super::super) fn refusal(code: &'static str, msg: impl Into<String>) -> Refusal {
    Refusal {
        code,
        msg: msg.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use rustix::io::Errno;

    use super::*;

    #[test]
    fn a_full_disk_has_its_own_code_wherever_it_was_met() {
        let archive_error = |disk_full| ArchiveError {
            message: "Write failed".into(),
            needs_password: false,
            disk_full,
        };
        assert_eq!(Refusal::from(archive_error(true)).code, "no_space");
        assert_eq!(Refusal::from(archive_error(false)).code, "unreadable");
        for full in [Errno::NOSPC, Errno::DQUOT] {
            assert_eq!(Refusal::from(io::Error::from(full)).code, "no_space");
        }
        assert_eq!(Refusal::from(io::Error::from(Errno::ACCESS)).code, "failed");
    }
}
