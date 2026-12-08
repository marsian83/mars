use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::Path;
use std::process::{Output, Stdio};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::process::{Child, Command};

use super::row::{Can, Kind, Row};
use super::{FAILED, TIMEOUT};
use crate::mailbox::CmdError;
use crate::modules::files::places::{self, DeviceKind};

const DISCONNECT_LIMIT: Duration = Duration::from_secs(10);
const LIST_LIMIT: Duration = Duration::from_secs(2);
const STALLED: &str = "stalled";
const GIO: &str = "gio";

fn mount_names() -> io::Result<BTreeSet<String>> {
    Ok(fs::read_dir(places::gvfs_folder())?
        .flatten()
        .filter_map(|found| found.file_name().into_string().ok())
        .collect())
}

async fn mount_names_within_limit() -> Result<BTreeSet<String>, CmdError> {
    let reading = tokio::task::spawn_blocking(mount_names);
    match tokio::time::timeout(LIST_LIMIT, reading).await {
        Ok(Ok(Ok(names))) => Ok(names),
        Ok(Ok(Err(error))) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Ok(Ok(Err(error))) => Err(CmdError::new(
            FAILED,
            format!("reading gvfs mounts: {error}"),
        )),
        Ok(Err(panicked)) => Err(CmdError::new(
            FAILED,
            format!("reading gvfs mounts: {panicked}"),
        )),
        Err(_) => Err(CmdError::new(TIMEOUT, "gvfs mounts did not answer".into())),
    }
}

fn row(name: &str) -> Row {
    let device = places::gvfs_device(name, places::gvfs_folder().join(name));
    let kind = match device.kind {
        DeviceKind::Phone => Kind::Phone,
        DeviceKind::Network | DeviceKind::Drive => Kind::Network,
    };
    let mut row = Row::new(name.to_string(), device.name, kind);
    row.path = Some(device.path.to_string_lossy().into_owned());
    row.mounted = true;
    row.can = Can {
        unmount: true,
        ..Can::default()
    };
    row
}

pub(super) async fn rows() -> Result<Vec<Row>, CmdError> {
    let names = mount_names_within_limit().await?;
    Ok(names.iter().map(|name| row(name)).collect())
}

fn gio(args: &[&OsStr]) -> Command {
    let mut command = Command::new(GIO);
    command
        .arg("mount")
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

fn spawned(command: &mut Command) -> Result<Child, CmdError> {
    command
        .spawn()
        .map_err(|error| CmdError::unavailable(format!("starting gio: {error}")))
}

fn finished(output: io::Result<Output>) -> Result<(), CmdError> {
    let output = output.map_err(|error| CmdError::new(FAILED, format!("gio: {error}")))?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(CmdError::new(FAILED, said))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Letting {
    Ask,
    Force,
}

async fn unmount(path: &Path, letting: Letting) -> Option<Result<(), CmdError>> {
    let mut args = vec![OsStr::new("-u")];
    if letting == Letting::Force {
        args.push(OsStr::new("-f"));
    }
    args.push(path.as_os_str());
    let child = match spawned(&mut gio(&args)) {
        Ok(child) => child,
        Err(refused) => return Some(Err(refused)),
    };
    let output = tokio::time::timeout(DISCONNECT_LIMIT, child.wait_with_output()).await;
    output.ok().map(finished)
}

pub(super) async fn disconnect(path: &str) -> Result<Value, CmdError> {
    let path = Path::new(path);
    let is_a_share = path.parent() == Some(places::gvfs_folder().as_path())
        && path.file_name().is_some_and(|name| name != "..");
    if !is_a_share {
        return Err(CmdError::bad_request(format!(
            "{} is not a connected share",
            path.display()
        )));
    }
    let done = match unmount(path, Letting::Ask).await {
        Some(done) => done,
        None => unmount(path, Letting::Force)
            .await
            .unwrap_or_else(|| Err(CmdError::new(STALLED, "the share does not let go".into()))),
    };
    done.map(|()| json!({}))
}
