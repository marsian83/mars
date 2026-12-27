use std::fs;
use std::os::unix::fs::MetadataExt;

use rustix::io::Errno;
use rustix::process::{self, Pid, Signal};

const PROC: &str = "proc";

pub fn signal_each_named(command: &str, signal: Signal) {
    let uid = process::getuid().as_raw();
    let Ok(processes) = fs::read_dir(super::system_root().join(PROC)) else {
        return;
    };
    for found in processes.flatten() {
        let Some(pid) = found
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<i32>().ok())
            .and_then(Pid::from_raw)
        else {
            continue;
        };
        let pid_dir = found.path();
        let owned = fs::metadata(&pid_dir).is_ok_and(|meta| meta.uid() == uid);
        let named =
            fs::read_to_string(pid_dir.join("comm")).is_ok_and(|comm| comm.trim_end() == command);
        if !owned || !named {
            continue;
        }
        match process::kill_process(pid, signal) {
            Ok(()) | Err(Errno::SRCH) => {}
            Err(error) => log::warn!("signalling {command} ({}): {error}", pid.as_raw_nonzero()),
        }
    }
}
