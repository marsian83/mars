use std::fs;
use std::path::Path;

use super::units::UNIT_PREFIX;

const PROGRAM: &str = "claude";
const SERVER_WORDS: [&str; 2] = ["rc", "remote-control"];

#[must_use]
pub(super) fn servers_run_by_hand() -> Vec<u32> {
    let Ok(processes) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    processes
        .flatten()
        .filter_map(|process| {
            let pid: u32 = process.file_name().to_str()?.parse().ok()?;
            is_server_by_hand(&process.path()).then_some(pid)
        })
        .collect()
}

fn is_server_by_hand(process: &Path) -> bool {
    fs::read(process.join("cmdline")).is_ok_and(|line| serves_remote_control(&line))
        && fs::read_to_string(process.join("cgroup"))
            .is_ok_and(|cgroup| !cgroup.contains(UNIT_PREFIX))
}

fn serves_remote_control(command_line: &[u8]) -> bool {
    let mut words = command_line.split(|byte| *byte == 0);
    let program = words.next().unwrap_or_default();
    let program = program.rsplit(|byte| *byte == b'/').next();
    let first = words.next().unwrap_or_default();
    program == Some(PROGRAM.as_bytes()) && SERVER_WORDS.iter().any(|word| word.as_bytes() == first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_server_counts_as_one() {
        assert!(serves_remote_control(b"/opt/claude-code/bin/claude\0rc\0"));
        assert!(serves_remote_control(
            b"claude\0remote-control\0--spawn\0same-dir\0"
        ));
        assert!(!serves_remote_control(b"claude\0--remote-control\0"));
        assert!(!serves_remote_control(b"claude\0"));
        assert!(!serves_remote_control(b"vim\0rc\0"));
        assert!(!serves_remote_control(b""));
    }
}
