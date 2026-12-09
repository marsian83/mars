use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::Duration;

use super::super::child::{Refusal, refusal, tool_refusal};
use super::super::note::{ArchiveNote, Ticker, fraction_of};
use crate::util::helper_child::Request;
use mars_fetch::stop_with_core;

const SAID: &str = ".said";
const LOOK_EVERY: Duration = Duration::from_millis(250);
const PASSWORD_ASKS: usize = 3;
const NEARLY_DONE: f64 = 0.99;
const PRIVATE_FILE: u32 = 0o600;
const COPY_BYTES: u64 = 16 * 1024 * 1024;

pub(super) struct Watch<'run> {
    pub(super) request: &'run Request,
    pub(super) work: &'run Path,
    pub(super) expected: u64,
}

pub(super) enum Input<'password> {
    Password(Option<&'password str>),
    Archive(File),
}

#[derive(Clone, Copy)]
pub(super) struct Share {
    pub(super) done: usize,
    pub(super) count: usize,
}

impl Watch<'_> {
    pub(super) fn noted(&self, fraction: f64) {
        self.request.note(ArchiveNote::progress(fraction).wire());
    }

    pub(super) fn copied(
        &self,
        source: &mut File,
        copy: &Path,
        share: Share,
    ) -> Result<(), Refusal> {
        let size = source.metadata()?.len();
        let mut target = File::options()
            .write(true)
            .create_new(true)
            .mode(PRIVATE_FILE)
            .open(copy)?;
        let mut ticker = Ticker::new();
        let mut done = 0;
        loop {
            let copied = io::copy(&mut Read::take(&mut *source, COPY_BYTES), &mut target).map_err(
                |error| match error.kind() {
                    io::ErrorKind::StorageFull => refusal("no_space", "The disk is full"),
                    _ => Refusal::from(error),
                },
            )?;
            if copied == 0 {
                return Ok(());
            }
            done += copied;
            let fraction = share.fraction(done, size);
            if ticker.due(fraction) {
                self.noted(fraction);
            }
        }
    }

    pub(super) fn ran(
        &self,
        mut command: Command,
        input: Input<'_>,
        share: Share,
    ) -> Result<(), Refusal> {
        let said = self.work.join(SAID);
        command
            .stdout(Stdio::null())
            .stderr(File::create(&said)?)
            .env("LC_ALL", "C.UTF-8");
        stop_with_core(&mut command);
        let password = match input {
            Input::Archive(file) => {
                command.stdin(file);
                None
            }
            Input::Password(Some(password)) => {
                command.stdin(Stdio::piped());
                Some(password)
            }
            Input::Password(None) => {
                command.stdin(Stdio::null());
                None
            }
        };
        let program = command.get_program().to_string_lossy().into_owned();
        let mut child = command
            .spawn()
            .map_err(|error| refusal("missing", format!("{program}: {error}")))?;
        if let (Some(password), Some(mut stdin)) = (password, child.stdin.take()) {
            for _ in 0..PASSWORD_ASKS {
                if writeln!(stdin, "{password}").is_err() {
                    break;
                }
            }
        }
        let base = self.written();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            std::thread::sleep(LOOK_EVERY);
            let grown = self.written().saturating_sub(base);
            self.noted(share.fraction(grown, self.expected));
        };
        let outcome = finished(status, &said);
        fs::remove_file(&said).ok();
        outcome
    }

    fn written(&self) -> u64 {
        let Ok(entries) = fs::read_dir(self.work) else {
            return 0;
        };
        entries
            .flatten()
            .filter(|entry| entry.file_name() != SAID)
            .filter_map(|entry| entry.metadata().ok())
            .filter(fs::Metadata::is_file)
            .map(|metadata| metadata.len())
            .sum()
    }
}

impl Share {
    pub(super) fn fraction(self, done: u64, total: u64) -> f64 {
        self.fraction_within(fraction_of(done, total))
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "a share count is a handful of passes"
    )]
    pub(super) fn fraction_within(self, within: f64) -> f64 {
        (self.done as f64 + within.min(NEARLY_DONE)) / self.count.max(1) as f64
    }
}

fn finished(status: ExitStatus, said: &Path) -> Result<(), Refusal> {
    if status.success() {
        return Ok(());
    }
    let text = fs::read_to_string(said).unwrap_or_default();
    Err(tool_refusal(&text, "The archive couldn't be rewritten"))
}
