use std::fs::OpenOptions;
use std::io;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use mars_install_proto::Step;

use crate::steps::StepError;

const LOG_MODE: u32 = 0o600;

pub(super) struct InstallLog {
    path: PathBuf,
    writing: Mutex<()>,
}

impl InstallLog {
    pub(super) fn create(path: &Path) -> io::Result<Self> {
        OpenOptions::new()
            .create(true)
            .append(true)
            .mode(LOG_MODE)
            .open(path)?;
        Ok(Self {
            path: path.to_owned(),
            writing: Mutex::new(()),
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn started(&self, step: Step) {
        self.line(&format!("{} started", step_name(step)));
    }

    pub(super) fn finished<T>(&self, step: Step, result: &Result<T, StepError>) {
        match result {
            Ok(_) => self.line(&format!("{} done", step_name(step))),
            Err(error) => self.line(&format!("{} failed: {}", step_name(step), described(error))),
        }
    }

    #[expect(
        clippy::print_stderr,
        reason = "a log line that can't be written goes to the journal instead"
    )]
    pub(super) fn line(&self, text: &str) {
        let _held = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let appended = OpenOptions::new()
            .append(true)
            .open(&self.path)
            .and_then(|mut file| writeln!(file, "{seconds} {text}"));
        if let Err(error) = appended {
            eprintln!("writing the install log {}: {error}", self.path.display());
        }
    }
}

pub(super) fn described(error: &StepError) -> String {
    let mut text = format!("{error}");
    if let Some(tool) = &error.tool {
        text.push_str(&format!(" | {}", tool.call));
        if let Some(code) = tool.exit_code {
            text.push_str(&format!(" exited {code}"));
        }
        for line in &tool.stderr_tail {
            text.push_str(&format!(" | {line}"));
        }
    }
    text
}

fn step_name(step: Step) -> String {
    serde_json::to_value(step)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{step:?}"))
}

#[cfg(test)]
mod tests {
    use mars_install_proto::DiskEffect;

    use super::*;
    use crate::steps::StepErrorCode;

    #[test]
    fn lines_name_the_step_and_why_it_failed() {
        let dir = tempfile::tempdir().unwrap();
        let log = InstallLog::create(&dir.path().join("install.log")).unwrap();
        log.started(Step::WriteImage);
        let failed: Result<(), StepError> = Err(StepError::new(
            StepErrorCode::ToolFailed,
            DiskEffect::Untouched,
        )
        .about("btrfstune -f -u /dev/mapper/root".to_owned()));
        log.finished(Step::WriteImage, &failed);
        let text = std::fs::read_to_string(log.path()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with(" write_image started"));
        assert!(lines[1].contains("write_image failed: ToolFailed"));
        assert!(lines[1].contains("btrfstune -f -u /dev/mapper/root"));
    }
}
