use std::process::Stdio;

use serde_json::Value;
use tokio::process::Command;

const PKEXEC: &str = "pkexec";
const HELPER: &str = "/usr/lib/mars/root/store-helper";
const VERB: &str = "clear-downloads";
const DISMISSED: i32 = 126;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    Busy,
    NeedsRepair,
    NotTrusted,
    Unknown,
}

impl Why {
    fn told(code: &str) -> Why {
        match code {
            "busy" => Why::Busy,
            "needs_repair" => Why::NeedsRepair,
            "not_trusted" => Why::NotTrusted,
            _ => Why::Unknown,
        }
    }

    #[must_use]
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Why::Busy => "busy",
            Why::NeedsRepair => "needs_repair",
            Why::NotTrusted => "not_trusted",
            Why::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Cleared { freed: u64 },
    NotAllowed,
    Refused(Why),
}

pub(super) async fn cleared() -> Outcome {
    let done = Command::new(PKEXEC)
        .args([HELPER, VERB])
        .stdin(Stdio::null())
        .output()
        .await;
    match done {
        Ok(done) => outcome(done.status.code(), &String::from_utf8_lossy(&done.stdout)),
        Err(error) => {
            log::warn!("storage: {PKEXEC} didn't start: {error}");
            Outcome::Refused(Why::Unknown)
        }
    }
}

fn outcome(exit: Option<i32>, said: &str) -> Outcome {
    let mut lines = said.lines().rev();
    let last = lines.find_map(|line| serde_json::from_str::<Value>(line).ok());
    let Some(last) = last else {
        return if exit == Some(DISMISSED) {
            Outcome::NotAllowed
        } else {
            Outcome::Refused(Why::Unknown)
        };
    };
    if let Some(freed) = last["done"]["freed"].as_u64().filter(|_| exit == Some(0)) {
        return Outcome::Cleared { freed };
    }
    let code = last["failed"]["code"].as_str().unwrap_or_default();
    log::info!("storage: the app downloads stay: {last}");
    Outcome::Refused(Why::told(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_helper_says_decides() {
        let started = "{\"started\": true}\n";
        let done = format!("{started}{{\"done\": {{\"freed\": 5}}}}\n");
        let busy = format!("{started}{{\"failed\": {{\"code\": \"busy\"}}}}\n");
        assert_eq!(outcome(Some(0), &done), Outcome::Cleared { freed: 5 });
        assert_eq!(outcome(Some(1), &busy), Outcome::Refused(Why::Busy));
        assert_eq!(outcome(Some(126), ""), Outcome::NotAllowed);
        for (exit, said) in [
            (Some(0), ""),
            (Some(0), started),
            (Some(1), done.as_str()),
            (None, started),
            (Some(2), "usage"),
            (Some(127), ""),
        ] {
            assert_eq!(
                outcome(exit, said),
                Outcome::Refused(Why::Unknown),
                "{exit:?} {said}"
            );
        }
    }
}
