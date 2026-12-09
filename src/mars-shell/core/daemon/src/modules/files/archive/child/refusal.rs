use crate::util::libarchive::ArchiveError;

const FULL_DISK_WORDS: [&str; 2] = ["No space left", "Disk quota exceeded"];

#[derive(Debug)]
pub(in super::super) struct Refusal {
    pub code: &'static str,
    pub msg: String,
}

impl From<ArchiveError> for Refusal {
    fn from(error: ArchiveError) -> Refusal {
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
        refusal("failed", error.to_string())
    }
}

fn says_disk_full(said: &str) -> bool {
    FULL_DISK_WORDS.iter().any(|words| said.contains(words))
}

pub(in super::super) fn tool_refusal(said: &str, otherwise: &str) -> Refusal {
    if said.to_lowercase().contains("wrong password") {
        return refusal("encrypted", "The password doesn't open it");
    }
    if says_disk_full(said) {
        return refusal("no_space", "The disk is full");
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
