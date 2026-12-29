use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;

use tokio::process::Command;

pub(super) const UNIT_PREFIX: &str = "mars-claude-remote-";
const SOCKET_OF_THIS_EXTENSION: &str = "mars-ext@claude.socket";
const SLICE: &str = r"app-mars\x2dextensions-claude.slice";
const SERVER_PROPERTIES: [&str; 8] = [
    "Restart=always",
    "RestartSec=5",
    "RestartSteps=6",
    "RestartMaxDelaySec=5min",
    "StartLimitIntervalSec=0",
    "TimeoutStopSec=15",
    "OOMPolicy=continue",
    "StandardOutput=null",
];
const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

pub(super) struct Units {
    systemctl: PathBuf,
    systemd_run: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Unit {
    pub(super) name: String,
    pub(super) running: bool,
}

impl Units {
    #[must_use]
    pub(super) fn new(systemctl: PathBuf, systemd_run: PathBuf) -> Units {
        Units {
            systemctl,
            systemd_run,
        }
    }

    pub(super) async fn list(&self) -> io::Result<Vec<Unit>> {
        let shown = Command::new(&self.systemctl)
            .args(["--user", "show", "--property=Id,ActiveState"])
            .arg(format!("{UNIT_PREFIX}*.service"))
            .stdin(Stdio::null())
            .output()
            .await?;
        if !shown.status.success() {
            return Err(failure(&shown.stderr));
        }
        Ok(units_in(&String::from_utf8_lossy(&shown.stdout)))
    }

    pub(super) async fn start(&self, claude: &Path, folder: &Path) -> io::Result<()> {
        let mut run = Command::new(&self.systemd_run);
        run.args(["--user", "--quiet", "--collect"])
            .arg(format!("--unit={}", unit_of(folder)))
            .arg(format!("--slice={SLICE}"))
            .arg(format!(
                "--description=Claude Remote Control in {}",
                folder.display()
            ))
            .arg("--working-directory")
            .arg(folder)
            .arg(format!("--property=PartOf={SOCKET_OF_THIS_EXTENSION}"));
        for property in SERVER_PROPERTIES {
            run.arg(format!("--property={property}"));
        }
        run.arg("--").arg(claude).args([
            "remote-control",
            "--spawn",
            "same-dir",
            "--no-create-session-in-dir",
        ]);
        finished(run).await
    }

    pub(super) async fn folder_of(&self, pid: u32) -> io::Result<PathBuf> {
        let read = Command::new(&self.systemd_run)
            .args(["--user", "--quiet", "--collect", "--pipe", "--wait", "--"])
            .args(["readlink", "--zero"])
            .arg(format!("/proc/{pid}/cwd"))
            .stdin(Stdio::null())
            .output()
            .await?;
        if !read.status.success() {
            return Err(failure(&read.stderr));
        }
        let folder = read.stdout.strip_suffix(b"\0").unwrap_or(&read.stdout);
        Ok(PathBuf::from(OsStr::from_bytes(folder)))
    }

    pub(super) async fn stop(&self, unit: &str) -> io::Result<()> {
        self.manage("stop", unit).await
    }

    pub(super) async fn try_now(&self, unit: &str) -> io::Result<()> {
        self.manage("restart", unit).await
    }

    async fn manage(&self, verb: &str, unit: &str) -> io::Result<()> {
        let mut run = Command::new(&self.systemctl);
        run.args(["--user", verb, unit]);
        finished(run).await
    }
}

async fn finished(mut run: Command) -> io::Result<()> {
    let done = run.stdin(Stdio::null()).output().await?;
    if done.status.success() {
        Ok(())
    } else {
        Err(failure(&done.stderr))
    }
}

fn failure(stderr: &[u8]) -> io::Error {
    io::Error::other(String::from_utf8_lossy(stderr).trim().to_string())
}

#[must_use]
pub(super) fn unit_of(folder: &Path) -> String {
    let hash = folder
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(FNV_START, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME)
        });
    format!("{UNIT_PREFIX}{hash:016x}.service")
}

fn units_in(shown: &str) -> Vec<Unit> {
    shown
        .split("\n\n")
        .filter_map(|block| {
            let value = |key: &str| {
                block
                    .lines()
                    .filter_map(|line| line.split_once('='))
                    .find(|(name, _)| *name == key)
                    .map(|(_, value)| value)
            };
            Some(Unit {
                name: value("Id")?.to_string(),
                running: value("ActiveState")? == "active",
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_always_has_the_same_unit() {
        let site = unit_of(Path::new("/home/alice/site"));
        assert_eq!(site, unit_of(Path::new("/home/alice/site")));
        assert_ne!(site, unit_of(Path::new("/home/alice/site2")));
    }

    #[test]
    fn what_systemd_shows_reads_as_units() {
        let shown = "Id=mars-claude-remote-1.service\nActiveState=active\n\n\
                     ActiveState=activating\nId=mars-claude-remote-2.service\n";
        let unit = |name: &str, running| Unit {
            name: name.into(),
            running,
        };
        assert_eq!(
            units_in(shown),
            [
                unit("mars-claude-remote-1.service", true),
                unit("mars-claude-remote-2.service", false)
            ]
        );
        assert!(units_in("").is_empty());
    }
}
