use std::ffi::OsString;
use std::fs;
use std::fs::File;
use std::iter;
use std::path::Path;
use std::path::PathBuf;
use std::process::Child;
use std::process::Command;
use std::process::Stdio;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use anyhow::Context;
use serde_json::json;

use super::qemu_args::AGENT_SOCKET;
use super::qemu_args::ENGINE_SOCKET;
use super::qemu_args::MachineSpec;
use super::qemu_args::QMP_SOCKET;
use super::qemu_args::TPM_SOCKET;
use super::qemu_args::qemu_args;
use super::qmp::Qmp;
use super::serial_log::SerialLog;
use crate::guest::Agent;
use crate::hex;

const QMP_WAIT: Duration = Duration::from_secs(20);
const TPM_WAIT: Duration = Duration::from_secs(10);
const EXIT_POLL: Duration = Duration::from_millis(250);
const SOCKET_DIR_CHARACTERS: usize = 12;
const QEMU_LOG: &str = "qemu.log";
const TAIL_LINES: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shutdown {
    Clean,
    Cut,
}

pub(crate) struct Machine {
    child: Child,
    swtpm: Option<Child>,
    qmp: Qmp,
    pub(crate) serial: SerialLog,
    sockets: PathBuf,
    logs: PathBuf,
    started: Instant,
}

impl Machine {
    pub(crate) fn start(spec: &MachineSpec<'_>, sockets_root: &Path) -> anyhow::Result<Self> {
        fs::create_dir_all(spec.logs)?;
        let sockets = sockets_root.join(socket_dir_name(spec.logs));
        if sockets.exists() {
            fs::remove_dir_all(&sockets)?;
        }
        fs::create_dir_all(&sockets)?;
        let mut swtpm = if spec.options.tpm {
            Some(start_swtpm(
                &spec.vars.with_file_name("tpm"),
                spec.logs,
                &sockets,
            )?)
        } else {
            None
        };
        let log = File::create(spec.logs.join(QEMU_LOG))?;
        let started = Instant::now();
        let mut child = Command::new("qemu-system-x86_64")
            .args(qemu_args(spec, &sockets).into_vec())
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()
            .context("starting qemu-system-x86_64")?;
        let qmp = match Qmp::connect(&sockets.join(QMP_SOCKET), QMP_WAIT) {
            Ok(qmp) => qmp,
            Err(error) => {
                for process in iter::once(&mut child).chain(swtpm.as_mut()) {
                    end(process);
                }
                let log = tail_of(&spec.logs.join(QEMU_LOG));
                return Err(error.context(format!("QEMU didn't start:\n{log}")));
            }
        };
        Ok(Self {
            child,
            swtpm,
            qmp,
            serial: SerialLog::new(spec.logs.join("serial.log")),
            sockets,
            logs: spec.logs.to_owned(),
            started,
        })
    }

    pub(crate) fn started(&self) -> Instant {
        self.started
    }

    pub(crate) fn logs(&self) -> &Path {
        &self.logs
    }

    pub(crate) fn agent(&self, limit: Duration) -> anyhow::Result<Agent> {
        Agent::connect(&self.sockets.join(AGENT_SOCKET), limit)
    }

    pub(crate) fn engine_socket(&self) -> PathBuf {
        self.sockets.join(ENGINE_SOCKET)
    }

    pub(crate) fn qmp(&mut self) -> &mut Qmp {
        &mut self.qmp
    }

    pub(crate) fn screenshot(&mut self, name: &str) -> anyhow::Result<PathBuf> {
        let path = self.logs.join(format!("{name}.png"));
        self.qmp.screendump(&path, "png")?;
        Ok(path)
    }

    pub(crate) fn screen_pixels(&mut self, name: &str) -> anyhow::Result<PathBuf> {
        let path = self.logs.join(format!("{name}.ppm"));
        self.qmp.screendump(&path, "ppm")?;
        Ok(path)
    }

    pub(crate) fn cut_power(&mut self) -> anyhow::Result<()> {
        self.child.kill().context("killing QEMU")?;
        self.child.wait().context("waiting for QEMU to end")?;
        Ok(())
    }

    pub(crate) fn wait_for_exit(&mut self, limit: Duration) -> anyhow::Result<bool> {
        let deadline = Instant::now() + limit;
        loop {
            if self.child.try_wait()?.is_some() {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
            thread::sleep(EXIT_POLL);
        }
    }

    pub(crate) fn power_down(&mut self, limit: Duration) -> anyhow::Result<Shutdown> {
        self.qmp.execute("system_powerdown", &json!({}))?;
        if self.wait_for_exit(limit)? {
            return Ok(Shutdown::Clean);
        }
        self.cut_power()?;
        Ok(Shutdown::Cut)
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        for process in iter::once(&mut self.child).chain(self.swtpm.as_mut()) {
            end(process);
        }
        fs::remove_dir_all(&self.sockets).ok();
    }
}

fn end(process: &mut Child) {
    if matches!(process.try_wait(), Ok(None)) && process.kill().is_ok() {
        process.wait().ok();
    }
}

fn socket_dir_name(logs: &Path) -> String {
    let hash = hex::sha256(&[logs.as_os_str().as_encoded_bytes()]);
    hash[..SOCKET_DIR_CHARACTERS].to_owned()
}

fn start_swtpm(state: &Path, logs: &Path, sockets: &Path) -> anyhow::Result<Child> {
    fs::create_dir_all(state)?;
    let socket = sockets.join(TPM_SOCKET);
    let mut child = Command::new("swtpm")
        .args(["socket", "--tpm2", "--tpmstate"])
        .arg(path_word("dir=", state))
        .arg("--ctrl")
        .arg(path_word("type=unixio,path=", &socket))
        .arg("--log")
        .arg(path_word("file=", &logs.join("swtpm.log")))
        .stdin(Stdio::null())
        .spawn()
        .context("starting swtpm (a case asked for a TPM)")?;
    let deadline = Instant::now() + TPM_WAIT;
    while !socket.exists() {
        if Instant::now() >= deadline || child.try_wait()?.is_some() {
            end(&mut child);
            anyhow::bail!("swtpm made no socket within {TPM_WAIT:?}");
        }
        thread::sleep(EXIT_POLL);
    }
    Ok(child)
}

fn path_word(before: &str, path: &Path) -> OsString {
    let mut word = OsString::from(before);
    word.push(path);
    word
}

fn tail_of(path: &Path) -> String {
    let Ok(text) = fs::read_to_string(path) else {
        return String::new();
    };
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(TAIL_LINES)..].join("\n")
}
