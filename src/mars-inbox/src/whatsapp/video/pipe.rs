use std::fs::File;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::time::{Duration, Instant};

pub(super) const O_NONBLOCK: i32 = 0o4000;
const FRAMES_QUEUED: usize = 6;
const WRITE_RETRY_FOR: Duration = Duration::from_millis(150);
const WRITE_RETRY_EVERY: Duration = Duration::from_millis(3);

pub(super) fn group_pipe_path(dir: &Path, n: usize) -> PathBuf {
    dir.join(format!("call-theirs-{n}.h264"))
}

pub(super) fn pipe_paths(dir: &Path) -> (PathBuf, PathBuf) {
    (dir.join("call-theirs.h264"), dir.join("call-ours.h264"))
}

type OnReader = Box<dyn Fn() + Send>;

pub(super) struct Pipe {
    frames: SyncSender<(Vec<u8>, bool)>,
    gap: Arc<AtomicBool>,
}

impl Pipe {
    pub(super) fn open(path: PathBuf, on_reader: Option<OnReader>) -> Pipe {
        let (frames, rx) = sync_channel::<(Vec<u8>, bool)>(FRAMES_QUEUED);
        let gap = Arc::new(AtomicBool::new(false));
        let writer_gap = Arc::clone(&gap);
        std::thread::spawn(move || write_pipe(&path, &rx, on_reader.as_deref(), &writer_gap));
        Pipe { frames, gap }
    }

    pub(super) fn send(&self, au: &[u8], key: bool) {
        if let Err(TrySendError::Full(_)) = self.frames.try_send((au.to_vec(), key)) {
            self.gap.store(true, Ordering::Relaxed);
        }
    }
}

fn open_reader(path: &Path) -> Option<File> {
    std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(O_NONBLOCK)
        .open(path)
        .ok()
}

fn write_pipe(
    path: &Path,
    rx: &Receiver<(Vec<u8>, bool)>,
    on_reader: Option<&(dyn Fn() + Send)>,
    gap: &AtomicBool,
) {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    if !path.exists() {
        std::process::Command::new("mkfifo").arg(path).status().ok();
    }
    let mut out: Option<File> = None;
    let mut need_key = true;
    while let Ok((au, key)) = rx.recv() {
        if gap.swap(false, Ordering::Relaxed) {
            need_key = true;
        }
        if out.is_none() {
            let Some(file) = open_reader(path) else {
                continue;
            };
            out = Some(file);
            need_key = true;
            if let Some(callback) = on_reader {
                callback();
            }
        }
        if need_key && !key {
            continue;
        }
        need_key = false;
        let Some(file) = out.as_mut() else { continue };
        if write_all(file, &au).is_err() {
            out = None;
        }
    }
    std::fs::remove_file(path).ok();
}

fn write_all(out: &mut File, mut data: &[u8]) -> std::io::Result<()> {
    let until = Instant::now() + WRITE_RETRY_FOR;
    while !data.is_empty() {
        match out.write(data) {
            Ok(n) => data = &data[n..],
            Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < until => {
                std::thread::sleep(WRITE_RETRY_EVERY);
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
