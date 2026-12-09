use std::convert::Infallible;
use std::ffi::OsStr;
use std::fs::{self, DirEntry};
use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use rustix::process::{Pid, PidfdFlags, Signal};

use super::super::child::{Refusal, refusal};
use super::WORK_FOLDER;
use super::progress::followed_percents;
use mars_fetch::stop_with_core;

const TOOL: &str = "7z";
const LOOK_AT_SPENDING_EVERY: Duration = Duration::from_millis(250);
const MEASURING_SHARE: u32 = 4;

fn spawned(args: &[&OsStr], password: &str) -> Result<Child, Refusal> {
    let mut command = Command::new(TOOL);
    command
        .args(args)
        .env("TZ", "UTC0")
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    stop_with_core(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| refusal("missing", format!("{TOOL}: {error}")))?;
    if let Some(mut stdin) = child.stdin.take()
        && let Err(error) = writeln!(stdin, "{password}")
    {
        log::debug!("archives: {TOOL} took no password: {error}");
    }
    Ok(child)
}

pub(super) fn run(args: &[&OsStr], password: &str) -> Result<Output, Refusal> {
    let output = spawned(args, password)?
        .wait_with_output()
        .map_err(|error| refusal("failed", error.to_string()))?;
    judged(output)
}

pub(super) fn run_unpacking(
    args: &[&OsStr],
    password: &str,
    limit: u64,
    noted: &mut dyn FnMut(f64),
) -> Result<(), Refusal> {
    let mut child = spawned(args, password)?;
    let pidfd = rustix::process::pidfd_open(Pid::from_child(&child), PidfdFlags::empty())
        .map_err(io::Error::from)?;
    let mut stderr = child.stderr.take().expect("the tool's stderr is piped");
    let said = std::thread::spawn(move || {
        let mut said = Vec::new();
        stderr.read_to_end(&mut said).map(|_| said)
    });
    let stdout = child.stdout.take().expect("the tool's stdout is piped");
    let over = AtomicBool::new(false);
    let (finished, ending) = mpsc::channel::<()>();
    let status = std::thread::scope(|scope| {
        let (tool, past) = (&pidfd, &over);
        scope.spawn(move || stop_past(limit, tool, past, &ending));
        let followed = followed_percents(stdout, noted);
        let status = child.wait();
        drop(finished);
        followed.and(status)
    })?;
    let stderr = said
        .join()
        .map_err(|_| refusal("failed", format!("{TOOL}: its errors couldn't be read")))??;
    if over.load(Ordering::Relaxed) || bytes_under(Path::new(WORK_FOLDER)) > limit {
        return Err(unpacks_to_more());
    }
    judged(Output {
        status,
        stdout: Vec::new(),
        stderr,
    })
    .map(|_| ())
}

fn stop_past(limit: u64, tool: &OwnedFd, over: &AtomicBool, ending: &mpsc::Receiver<()>) {
    let mut pause = LOOK_AT_SPENDING_EVERY;
    while let Err(RecvTimeoutError::Timeout) = ending.recv_timeout(pause) {
        let measuring = Instant::now();
        if bytes_under(Path::new(WORK_FOLDER)) > limit {
            over.store(true, Ordering::Relaxed);
            if let Err(error) = rustix::process::pidfd_send_signal(tool, Signal::KILL) {
                log::debug!("archives: {TOOL} past its limit didn't stop: {error}");
            }
            return;
        }
        pause = LOOK_AT_SPENDING_EVERY.max(measuring.elapsed() * MEASURING_SHARE);
    }
}

pub(super) fn bytes_under(folder: &Path) -> u64 {
    let mut bytes = 0;
    let Ok(()) = each_entry_under::<Infallible>(folder, &mut |entry| {
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            bytes += meta.len();
        }
        Ok(())
    });
    bytes
}

pub(super) fn each_entry_under<E>(
    folder: &Path,
    visit: &mut dyn FnMut(&DirEntry) -> Result<(), E>,
) -> Result<(), E> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => {
            log::debug!("archives: {} is skipped: {error}", folder.display());
            return Ok(());
        }
    };
    for entry in entries.flatten() {
        visit(&entry)?;
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            each_entry_under(&entry.path(), visit)?;
        }
    }
    Ok(())
}

fn unpacks_to_more() -> Refusal {
    refusal("bomb", "The archive unpacks to more than it says")
}

fn judged(output: Output) -> Result<Output, Refusal> {
    if output.status.success() {
        return Ok(output);
    }
    if output.status.signal() == Some(Signal::XFSZ.as_raw()) {
        return Err(unpacks_to_more());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    if said.to_lowercase().contains("wrong password") {
        return Err(refusal("encrypted", "The password doesn't open it"));
    }
    let last = said.lines().rev().find(|line| !line.trim().is_empty());
    Err(refusal(
        "unreadable",
        last.unwrap_or("The archive can't be read").trim(),
    ))
}
