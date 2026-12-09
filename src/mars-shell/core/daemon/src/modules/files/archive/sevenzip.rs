use std::convert::Infallible;
use std::ffi::OsStr;
use std::fs::{self, DirEntry};
use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use rustix::fs::{CWD, RenameFlags};
use rustix::process::{Pid, PidfdFlags, Resource, Rlimit, Signal};
use serde_json::{Value, json};

use super::child::{Picks, Refusal, refusal};
use crate::util::wire_path::wire_path;
use mars_fetch::stop_with_core;

const TOOL: &str = "7z";
const SIGNATURE: &[u8] = b"7z\xBC\xAF\x27\x1C";
const WORK_FOLDER: &str = ".unpacking";
const LOOK_AT_SPENDING_EVERY: Duration = Duration::from_millis(250);
const MEASURING_SHARE: u32 = 4;
const MS_PER_DAY: i64 = 86_400_000;
const PROGRESS_CHUNK: usize = 4096;

#[must_use]
pub(super) fn is_seven_zip(archive: &Path) -> bool {
    let mut start = [0_u8; SIGNATURE.len()];
    fs::File::open(archive)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| start == SIGNATURE)
}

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

fn run(args: &[&OsStr], password: &str) -> Result<Output, Refusal> {
    let output = spawned(args, password)?
        .wait_with_output()
        .map_err(|error| refusal("failed", error.to_string()))?;
    judged(output)
}

fn run_unpacking(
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

fn bytes_under(folder: &Path) -> u64 {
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

fn each_entry_under<E>(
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

fn followed_percents(mut stdout: impl Read, noted: &mut dyn FnMut(f64)) -> io::Result<()> {
    let mut percents = Percents::default();
    let mut chunk = [0_u8; PROGRESS_CHUNK];
    loop {
        let read = stdout.read(&mut chunk)?;
        if read == 0 {
            return Ok(());
        }
        if let Some(percent) = percents.last_in(&chunk[..read]) {
            noted(f64::from(percent) / 100.0);
        }
    }
}

#[derive(Default)]
struct Percents {
    unfinished: Vec<u8>,
}

impl Percents {
    fn last_in(&mut self, chunk: &[u8]) -> Option<u8> {
        self.unfinished.extend_from_slice(chunk);
        let finished = self
            .unfinished
            .iter()
            .rposition(|byte| ends_an_update(*byte))
            .map_or(0, |at| at + 1);
        let updates: Vec<u8> = self.unfinished.drain(..finished).collect();
        updates
            .split(|byte| ends_an_update(*byte))
            .filter_map(percent_of)
            .next_back()
    }
}

fn ends_an_update(byte: u8) -> bool {
    matches!(byte, b'\x08' | b'\r' | b'\n')
}

fn percent_of(update: &[u8]) -> Option<u8> {
    let first = update
        .split(u8::is_ascii_whitespace)
        .find(|word| !word.is_empty())?;
    let digits = std::str::from_utf8(first.strip_suffix(b"%")?).ok()?;
    digits.parse().ok().filter(|percent| *percent <= 100)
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

pub(super) fn listed(archive: &Path, password: &str) -> Result<Vec<Value>, Refusal> {
    let output = run(
        &[
            OsStr::new("l"),
            OsStr::new("-slt"),
            OsStr::new("-ba"),
            OsStr::new("-sccUTF-8"),
            OsStr::new("--"),
            archive.as_os_str(),
        ],
        password,
    )?;
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text.split("\n\n").filter_map(entry_of).collect())
}

fn entry_of(block: &str) -> Option<Value> {
    let field = |key: &str| {
        block.lines().find_map(|line| {
            let value = line.strip_prefix(key)?.strip_prefix(" =")?;
            Some(value.strip_prefix(' ').unwrap_or(value))
        })
    };
    let name = field("Path").filter(|name| !name.is_empty())?;
    let attributes = field("Attributes").unwrap_or_default();
    let mode = attributes.split_whitespace().nth(1).unwrap_or_default();
    let kind = if mode.starts_with('l') {
        "link"
    } else if mode.starts_with('d') || attributes.starts_with('D') {
        "folder"
    } else {
        "file"
    };
    let size = field("Size").and_then(|size| size.parse::<u64>().ok());
    let modified_ms = field("Modified").and_then(utc_ms).unwrap_or(0);
    let encrypted = field("Encrypted") == Some("+");
    Some(json!([
        wire_path(Path::new(name)),
        kind,
        size,
        modified_ms,
        encrypted
    ]))
}

fn utc_ms(text: &str) -> Option<i64> {
    let (date, time) = text.split_once(' ')?;
    let mut ymd = date.split('-').map(str::parse::<i64>);
    let (year, month, day) = (ymd.next()?.ok()?, ymd.next()?.ok()?, ymd.next()?.ok()?);
    let (clock, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let mut hms = clock.split(':').map(str::parse::<i64>);
    let (hour, minute, second) = (hms.next()?.ok()?, hms.next()?.ok()?, hms.next()?.ok()?);
    let millis = format!("{fraction:0<3}")[..3].parse::<i64>().ok()?;
    let seconds = hour * 3_600 + minute * 60 + second;
    Some(days_from_civil(year, month, day) * MS_PER_DAY + seconds * 1_000 + millis)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

pub(super) fn extracted(
    archive: &Path,
    password: &str,
    picks: &Picks,
    limit: u64,
    noted: &mut dyn FnMut(f64),
) -> Result<Value, Refusal> {
    rustix::process::setrlimit(
        Resource::Fsize,
        Rlimit {
            current: Some(limit),
            maximum: Some(limit),
        },
    )
    .map_err(|error| refusal("failed", error.to_string()))?;
    let work = Path::new(WORK_FOLDER);
    let outcome = unpacked_and_moved(archive, password, picks, limit, noted);
    match fs::remove_dir_all(work) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => log::debug!("archives: {WORK_FOLDER} stays: {error}"),
    }
    outcome
}

fn unpacked_and_moved(
    archive: &Path,
    password: &str,
    picks: &Picks,
    limit: u64,
    noted: &mut dyn FnMut(f64),
) -> Result<Value, Refusal> {
    let out = format!("-o{WORK_FOLDER}");
    let mut args: Vec<&OsStr> = [
        "x",
        "-bsp1",
        "-bso0",
        "-y",
        "-spd",
        "-sccUTF-8",
        out.as_str(),
        "--",
    ]
    .into_iter()
    .map(OsStr::new)
    .collect();
    args.push(archive.as_os_str());
    args.extend(picks.inner.iter().map(OsStr::new));
    run_unpacking(&args, password, limit, noted)?;
    let work = PathBuf::from(WORK_FOLDER);
    let moves: Vec<(PathBuf, PathBuf)> = if picks.inner.is_empty() {
        let from = work.join(&picks.strip);
        fs::read_dir(&from)?
            .map(|found| {
                found.map(|found| (from.join(found.file_name()), found.file_name().into()))
            })
            .collect::<Result<_, _>>()?
    } else {
        picks
            .inner
            .iter()
            .filter_map(|pick| Some((work.join(pick), PathBuf::from(picks.landing(pick)?))))
            .collect()
    };
    let mut entries = 0_u64;
    let mut landed = Vec::new();
    for (from, to) in moves {
        if from.symlink_metadata().is_err() {
            continue;
        }
        if let Some(parent) = to.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        match to.symlink_metadata() {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(&to)?,
            Ok(_) => fs::remove_file(&to)?,
            Err(_) => {}
        }
        rustix::fs::renameat_with(CWD, &from, CWD, &to, RenameFlags::NOREPLACE)
            .map_err(io::Error::from)?;
        landed.push(to);
        entries += 1;
    }
    let unpacking = std::env::current_dir()?.join(WORK_FOLDER);
    for landing in &landed {
        links_restored(landing, &unpacking)?;
    }
    Ok(json!({"bytes": 0, "entries": entries, "refused": 0}))
}

fn links_restored(landing: &Path, unpacking: &Path) -> io::Result<()> {
    let Ok(meta) = landing.symlink_metadata() else {
        return Ok(());
    };
    if meta.is_symlink() {
        return link_restored(landing, unpacking);
    }
    if !meta.is_dir() {
        return Ok(());
    }
    each_entry_under(landing, &mut |entry| {
        if entry.file_type().is_ok_and(|kind| kind.is_symlink()) {
            link_restored(&entry.path(), unpacking)?;
        }
        Ok(())
    })
}

fn link_restored(link: &Path, unpacking: &Path) -> io::Result<()> {
    let target = match fs::read_link(link) {
        Ok(target) => target,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let Ok(stored) = target.strip_prefix(unpacking) else {
        return Ok(());
    };
    match fs::remove_file(link) {
        Ok(()) => std::os::unix::fs::symlink(Path::new("/").join(stored), link),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests;
