use std::fs;
use std::io;
use std::path::Path;
use std::process::{self, Command, Stdio};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};

use thiserror::Error;

const PACMAN: &str = "pacman";
const PRINT_FORMAT: &str = "%n %v %r %s";
const PACMAN_NOTICE: &str = "::";
const PACMAN_ERROR: &str = "error: ";
const SYSTEM_CONFIG: &str = "/etc/pacman.conf";
const HELD_CONFIG: &str = "/etc/pacman.d/mars-undo-held.conf";
const INCLUDE_KEY: &str = "Include";
const CONFIG_PAST_HOLDS: &str = "pacman-past-holds.conf";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Printed {
    pub(super) name: String,
    pub(super) version: String,
    pub(super) repo: String,
    pub(super) download: u64,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Transaction<'a> {
    Install(&'a [String]),
    UpdateAll { also: &'a [String] },
    Remove(&'a [String]),
}

#[derive(Debug, Error)]
pub(crate) enum PrintError {
    #[error("running pacman: {0}")]
    Start(#[from] io::Error),
    #[error("writing pacman's settings without the holds: {0}")]
    Config(io::Error),
    #[error("{0}")]
    Refused(String),
    #[error("pacman printed a line that isn't a package: {0:?}")]
    Unreadable(String),
}

impl<'a> Transaction<'a> {
    fn operation(self) -> &'static [&'static str] {
        match self {
            Transaction::Install(_) => &["-Sp", "--needed"],
            Transaction::UpdateAll { .. } => &["-Sup", "--needed"],
            Transaction::Remove(_) => &["-Rsp"],
        }
    }

    fn targets(self) -> Vec<&'a str> {
        match self {
            Transaction::Install(packages)
            | Transaction::UpdateAll { also: packages }
            | Transaction::Remove(packages) => packages.iter().map(String::as_str).collect(),
        }
    }
}

pub(super) fn printed(
    db_path: &Path,
    transaction: Transaction<'_>,
) -> Result<Vec<Printed>, PrintError> {
    print(Command::new(PACMAN), db_path, transaction)
}

pub(super) fn printed_past_holds(
    db_path: &Path,
    transaction: Transaction<'_>,
) -> Result<Vec<Printed>, PrintError> {
    let system_config = fs::read_to_string(SYSTEM_CONFIG).map_err(PrintError::Config)?;
    let config = db_path.join(CONFIG_PAST_HOLDS);
    written_whole(&config, &without_holds(&system_config)).map_err(PrintError::Config)?;
    let mut command = Command::new(PACMAN);
    command.arg("--config").arg(&config);
    print(command, db_path, transaction)
}

fn written_whole(path: &Path, text: &str) -> io::Result<()> {
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let write = WRITES.fetch_add(1, Ordering::Relaxed);
    let part = path.with_extension(format!("part-{}-{write}", process::id()));
    fs::write(&part, text)?;
    fs::rename(&part, path).inspect_err(|_| {
        fs::remove_file(&part).ok();
    })
}

fn without_holds(config: &str) -> String {
    config
        .lines()
        .filter(|line| !includes_holds(line))
        .flat_map(|line| [line, "\n"])
        .collect()
}

fn includes_holds(line: &str) -> bool {
    line.split_once('=')
        .is_some_and(|(key, value)| key.trim() == INCLUDE_KEY && value.trim() == HELD_CONFIG)
}

fn print(
    mut command: Command,
    db_path: &Path,
    transaction: Transaction<'_>,
) -> Result<Vec<Printed>, PrintError> {
    command
        .args(transaction.operation())
        .args(["--noconfirm", "--print-format", PRINT_FORMAT, "--dbpath"])
        .arg(db_path);
    let targets = transaction.targets();
    if !targets.is_empty() {
        command.arg("--").args(targets);
    }
    let output = command.env("LC_ALL", "C").stdin(Stdio::null()).output()?;
    if !output.status.success() {
        return Err(PrintError::Refused(refusal(&String::from_utf8_lossy(
            &output.stderr,
        ))));
    }
    parsed(&String::from_utf8_lossy(&output.stdout))
}

fn refusal(stderr: &str) -> String {
    stderr
        .lines()
        .find_map(|line| line.strip_prefix(PACMAN_ERROR))
        .unwrap_or(stderr.trim())
        .to_string()
}

pub(super) fn parsed(stdout: &str) -> Result<Vec<Printed>, PrintError> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with(PACMAN_NOTICE))
        .map(str::parse)
        .collect()
}

impl FromStr for Printed {
    type Err = PrintError;

    fn from_str(line: &str) -> Result<Printed, PrintError> {
        let unreadable = || PrintError::Unreadable(line.to_string());
        let mut fields = line.split_whitespace();
        let (Some(name), Some(version), Some(repo), Some(size), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            return Err(unreadable());
        };
        Ok(Printed {
            name: name.to_string(),
            version: version.to_string(),
            repo: repo.to_string(),
            download: size.parse().map_err(|_| unreadable())?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn print_format_lines_become_packages_with_epochs_kept() {
        let stdout = "alsa-card-profiles 1:1.6.12-1 extra 28969\n\
            glib2 2.90.2-1 core 5367648\n\n\
            :: Replace foo with extra/bar? [Y/n]\n";
        assert_eq!(
            parsed(stdout).unwrap(),
            [
                Printed {
                    name: "alsa-card-profiles".to_string(),
                    version: "1:1.6.12-1".to_string(),
                    repo: "extra".to_string(),
                    download: 28_969,
                },
                Printed {
                    name: "glib2".to_string(),
                    version: "2.90.2-1".to_string(),
                    repo: "core".to_string(),
                    download: 5_367_648,
                },
            ]
        );
        assert!(parsed("").unwrap().is_empty());
    }

    #[test]
    fn a_line_that_is_not_four_fields_is_refused() {
        for line in [
            "glib2 2.90.2-1 core",
            "glib2 2.90.2-1 core big",
            "a b c 1 extra",
        ] {
            assert!(
                matches!(parsed(line), Err(PrintError::Unreadable(_))),
                "{line}"
            );
        }
    }

    #[test]
    fn settings_past_holds_drop_only_the_include_of_the_holds() {
        let config = "[options]\nHoldPkg = pacman glibc\n\n[core]\n\
            Include = /etc/pacman.d/mirrorlist\n\n\
            Include = /etc/pacman.d/multilib.conf\n\
            Include=/etc/pacman.d/mars-undo-held.conf\n\
            Include = /etc/pacman.d/local.conf\n";
        assert_eq!(
            without_holds(config),
            "[options]\nHoldPkg = pacman glibc\n\n[core]\n\
            Include = /etc/pacman.d/mirrorlist\n\n\
            Include = /etc/pacman.d/multilib.conf\n\
            Include = /etc/pacman.d/local.conf\n"
        );
        assert_eq!(without_holds("[options]\n"), "[options]\n");
    }

    #[test]
    fn pacman_refusals_keep_only_its_error_line() {
        let stderr = "warning: something\nerror: target not found: nosuchpkg\n";
        assert_eq!(refusal(stderr), "target not found: nosuchpkg");
        assert_eq!(refusal("odd failure\n"), "odd failure");
    }
}
