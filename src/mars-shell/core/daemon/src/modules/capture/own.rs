use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

use crate::util::process_stat::{self, Ancestor};

const KEPT_AFTER_ENDING: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct OwnProcesses {
    started: HashMap<Ancestor, Option<Instant>>,
}

impl OwnProcesses {
    pub(super) fn add(&mut self, pid: u32) -> Option<Ancestor> {
        let Some(stat) = process_stat::of(pid) else {
            log::warn!("capture: started {pid} but can't read it: its captures will show");
            return None;
        };
        let process = Ancestor {
            pid,
            started: stat.started,
        };
        self.started.insert(process, None);
        Some(process)
    }

    pub(super) fn ended(&mut self, process: Ancestor, now: Instant) {
        if let Some(ended) = self.started.get_mut(&process) {
            *ended = Some(now);
        }
        self.started.retain(|_, ended| {
            ended.is_none_or(|at| now.saturating_duration_since(at) < KEPT_AFTER_ENDING)
        });
    }

    #[must_use]
    pub(super) fn include(&self, lineage: &[Ancestor]) -> bool {
        lineage
            .iter()
            .any(|ancestor| self.started.contains_key(ancestor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ancestor(pid: u32, started: u64) -> Ancestor {
        Ancestor { pid, started }
    }

    fn own(started: &[(u32, u64)]) -> OwnProcesses {
        OwnProcesses {
            started: started
                .iter()
                .map(|&(pid, started)| (ancestor(pid, started), None))
                .collect(),
        }
    }

    #[test]
    fn a_process_mars_started_and_everything_below_it_are_its_own() {
        let own = own(&[(100, 10)]);
        assert!(own.include(&[ancestor(100, 10)]));
        assert!(own.include(&[ancestor(102, 12), ancestor(101, 11), ancestor(100, 10)]));
        assert!(!own.include(&[ancestor(50, 5)]));
        assert!(!own.include(&[]));
    }

    #[test]
    fn a_new_process_given_an_old_pid_is_not_its_own() {
        assert!(!own(&[(100, 10)]).include(&[ancestor(101, 100), ancestor(100, 99)]));
    }

    #[test]
    fn an_ended_process_is_still_known_for_a_while_for_captures_told_late() {
        let mut own = own(&[(100, 10)]);
        let now = Instant::now();
        own.ended(ancestor(100, 10), now);
        assert!(own.include(&[ancestor(100, 10)]));
        own.ended(ancestor(100, 99), now + KEPT_AFTER_ENDING);
        assert!(!own.include(&[ancestor(100, 10)]));
    }

    #[test]
    fn a_real_child_is_found_through_its_parent() {
        let mut child = std::process::Command::new("sh")
            .args(["-c", "sleep 5 & wait"])
            .spawn()
            .unwrap();
        let shell = child.id();
        let grandchild = (0..100)
            .find_map(|_| {
                std::thread::sleep(Duration::from_millis(10));
                let children =
                    std::fs::read_to_string(format!("/proc/{shell}/task/{shell}/children")).ok()?;
                children.split_whitespace().next()?.parse::<u32>().ok()
            })
            .unwrap();
        let mut own = OwnProcesses::default();
        let line = process_stat::lineage(grandchild);
        assert!(!own.include(&line));
        own.add(shell);
        assert!(own.include(&line));
        assert!(!own.include(&process_stat::lineage(std::process::id())));
        for pid in [grandchild, shell] {
            let pid = rustix::process::Pid::from_raw(pid.cast_signed()).unwrap();
            rustix::process::kill_process(pid, rustix::process::Signal::KILL).unwrap();
        }
        child.wait().unwrap();
    }
}
