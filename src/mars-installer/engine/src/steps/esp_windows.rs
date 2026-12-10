use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use mars_efi::Guid;
use mars_install_proto::BootPlace;
use mars_install_proto::DiskEffect;
use mars_install_proto::Plan;
use mars_install_proto::UnfinishedAction;
use serde::Deserialize;
use serde::Serialize;
use sha2::Digest;
use sha2::Sha256;

use super::StepContext;
use super::StepError;
use super::StepErrorCode;
use super::beside_disk::disk_name;
use super::nodes;
use super::preflight::snapshot_now;
use super::shrink_table::read_gpt;
use super::tool;
use crate::devices::Devices;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::units;

pub const LOADER_FILE: &str = "EFI/systemd/systemd-bootx64.efi";
pub const LOADER_CONF_FILE: &str = "loader/loader.conf";
const MICROSOFT_LOADER: &str = "EFI/Microsoft/Boot/bootmgfw.efi";
const WINDOWS_LOADER_PATH: &str = r"\EFI\Microsoft\Boot\bootmgfw.efi";
const WINDOWS_ENTRY: &str = "Windows Boot Manager";
const ESP_TYPE: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
const MOUNT: &str = "/usr/bin/mount";
const UMOUNT: &str = "/usr/bin/umount";
const SYNC: &str = "/usr/bin/sync";
const MOUNT_DIR: &str = "windows-esp";
const TIMEOUT: Duration = Duration::from_secs(120);

pub struct EspFiles<'content> {
    pub loader: &'content [u8],
    pub loader_conf: &'content str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EspFile {
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EspWritten {
    pub partuuid: String,
    pub files: Vec<EspFile>,
    pub before: BTreeMap<String, String>,
}

type Picture = BTreeMap<String, String>;

fn effect() -> DiskEffect {
    DiskEffect::Unfinished {
        next_boot_offers: vec![
            UnfinishedAction::Remove,
            UnfinishedAction::InstallAgain,
            UnfinishedAction::Leave,
        ],
    }
}

fn fail(code: StepErrorCode, why: impl Into<String>) -> StepError {
    StepError::new(code, effect()).about(why.into())
}

fn io_fail(what: &str, error: &io::Error) -> StepError {
    fail(StepErrorCode::ToolFailed, format!("{what}: {error}"))
}

fn hash(bytes: &[u8]) -> String {
    units::hex(&Sha256::digest(bytes))
}

fn picture_of(root: &Path) -> io::Result<Picture> {
    let mut found = Picture::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder)? {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                folders.push(path);
            } else if kind.is_file() {
                let relative = path
                    .strip_prefix(root)
                    .map_err(io::Error::other)?
                    .to_string_lossy()
                    .into_owned();
                found.insert(relative.to_ascii_lowercase(), hash(&fs::read(&path)?));
            } else {
                return Err(io::Error::other(format!(
                    "{} is not a plain file",
                    path.display()
                )));
            }
        }
    }
    Ok(found)
}

async fn picture(dir: &Path) -> Result<Picture, StepError> {
    let owned = dir.to_path_buf();
    tokio::task::spawn_blocking(move || picture_of(&owned))
        .await
        .map_err(|_| StepError::new(StepErrorCode::Cancelled, effect()))?
        .map_err(|error| io_fail("reading the ESP", &error))
}

struct Esp<'ctx, R: Runner, D: Devices> {
    ctx: &'ctx StepContext<R, D>,
    device: String,
    dir: std::path::PathBuf,
}

impl<R: Runner, D: Devices> Esp<'_, R, D> {
    async fn mount(&self, writable: bool) -> Result<(), StepError> {
        fs::create_dir_all(&self.dir)
            .map_err(|error| io_fail("making the mount folder", &error))?;
        let options = if writable {
            "rw,nodev,nosuid,noexec"
        } else {
            "ro,nodev,nosuid,noexec"
        };
        let at = self.dir.to_string_lossy().into_owned();
        let call = ToolCall::write(
            MOUNT,
            &["-t", "vfat", "-o", options, &self.device, &at],
            TIMEOUT,
        );
        tool::succeeded(&self.ctx.runner, &call, &effect()).await?;
        Ok(())
    }

    async fn unmount(&self) -> Result<(), StepError> {
        let at = self.dir.to_string_lossy().into_owned();
        let call = ToolCall::write(UMOUNT, &[&at], TIMEOUT);
        tool::succeeded(&self.ctx.runner, &call, &effect()).await?;
        Ok(())
    }

    async fn flush(&self) -> Result<(), StepError> {
        let at = self.dir.to_string_lossy().into_owned();
        let call = ToolCall::write(SYNC, &["-f", &at], TIMEOUT);
        tool::succeeded(&self.ctx.runner, &call, &effect()).await?;
        Ok(())
    }
}

async fn check_is_windows_esp<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    plan: &Plan,
    partuuid: &str,
) -> Result<(), StepError> {
    let node = nodes::partition_by_partuuid(&ctx.system, partuuid).map_err(|error| {
        fail(
            StepErrorCode::DiskChanged,
            format!("finding the ESP: {error}"),
        )
    })?;
    if node.disk_kernel_name != disk_name(&plan.body.path) {
        return Err(fail(
            StepErrorCode::DiskChanged,
            "the ESP is on another disk",
        ));
    }
    let gpt = read_gpt(ctx, &plan.body.path, &effect()).await?;
    let is_esp = gpt.entries.iter().any(|entry| {
        entry.number == node.number
            && entry.unique_guid.to_string().eq_ignore_ascii_case(partuuid)
            && entry.type_guid.to_string() == ESP_TYPE
    });
    if !is_esp {
        return Err(fail(
            StepErrorCode::DiskChanged,
            "the planned partition is not an ESP",
        ));
    }
    let wanted: Guid = partuuid.parse().map_err(|_| {
        fail(
            StepErrorCode::DiskChanged,
            "the ESP's PARTUUID is not a GUID",
        )
    })?;
    let firmware = snapshot_now(&ctx.efivars)
        .await
        .map_err(|error| StepError {
            disk_effect: effect(),
            ..error
        })?;
    let names_it = firmware.entries.keys().any(|number| {
        firmware.option(*number).is_some_and(|option| {
            option.is_active()
                && option.description() == WINDOWS_ENTRY
                && option.device_path.loader().is_some_and(|loader| {
                    loader.partition.partition_guid == Some(wanted)
                        && loader.path.eq_ignore_ascii_case(WINDOWS_LOADER_PATH)
                })
        })
    });
    if names_it {
        Ok(())
    } else {
        Err(fail(
            StepErrorCode::DiskChanged,
            "Windows Boot Manager no longer names this ESP",
        ))
    }
}

fn windows_esp(plan: &Plan) -> Result<&str, StepError> {
    match plan.body.beside.as_ref().map(|beside| &beside.boot) {
        Some(BootPlace::WindowsEsp { partuuid, .. }) => Ok(partuuid),
        _ => Err(fail(
            StepErrorCode::DiskChanged,
            "this plan does not share Windows' ESP",
        )),
    }
}

pub async fn add_loader_to_windows_esp<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    plan: &Plan,
    files: &EspFiles<'_>,
) -> Result<EspWritten, StepError> {
    let partuuid = windows_esp(plan)?;
    check_is_windows_esp(ctx, plan, partuuid).await?;
    let esp = Esp {
        ctx,
        device: nodes::partuuid_path(partuuid),
        dir: ctx.work_dir.join(MOUNT_DIR),
    };
    esp.mount(false).await?;
    let looked = look(&esp.dir).await;
    esp.unmount().await?;
    let before = looked?;
    esp.mount(true).await?;
    let written = write_both(&esp, files, &before).await;
    let flushed = if written.is_ok() {
        esp.flush().await
    } else {
        Ok(())
    };
    let unmounted = esp.unmount().await;
    let written = written?;
    flushed?;
    unmounted?;
    esp.mount(false).await?;
    let after = picture(&esp.dir).await;
    esp.unmount().await?;
    check_only_ours_added(&before, &after?, &written)?;
    Ok(EspWritten {
        partuuid: partuuid.to_owned(),
        files: written,
        before,
    })
}

async fn look(dir: &Path) -> Result<Picture, StepError> {
    let before = picture(dir).await?;
    if !before.contains_key(&MICROSOFT_LOADER.to_ascii_lowercase()) {
        return Err(fail(
            StepErrorCode::DiskChanged,
            "this ESP holds no Windows loader",
        ));
    }
    for ours in [LOADER_FILE, LOADER_CONF_FILE] {
        if before.contains_key(&ours.to_ascii_lowercase()) {
            return Err(fail(
                StepErrorCode::DiskChanged,
                format!("{ours} is already there"),
            ));
        }
    }
    Ok(before)
}

async fn write_both<R: Runner, D: Devices>(
    esp: &Esp<'_, R, D>,
    files: &EspFiles<'_>,
    before: &Picture,
) -> Result<Vec<EspFile>, StepError> {
    if picture(&esp.dir).await? != *before {
        return Err(fail(
            StepErrorCode::DiskChanged,
            "the ESP changed while it was being mounted",
        ));
    }
    let loader = (LOADER_FILE, files.loader);
    let conf = (LOADER_CONF_FILE, files.loader_conf.as_bytes());
    let mut written = Vec::new();
    for (path, content) in [loader, conf] {
        let target = esp.dir.join(path);
        let result = write_new(&target, content);
        written.push(EspFile {
            path: path.to_owned(),
            sha256: hash(content),
        });
        result.map_err(|error| io_fail(&format!("writing {path}"), &error))?;
    }
    Ok(written)
}

fn write_new(target: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)?;
    file.write_all(content)?;
    file.sync_all()
}

fn check_only_ours_added(
    before: &Picture,
    after: &Picture,
    ours: &[EspFile],
) -> Result<(), StepError> {
    let mut expected = before.clone();
    for file in ours {
        expected.insert(file.path.to_ascii_lowercase(), file.sha256.clone());
    }
    if *after == expected {
        Ok(())
    } else {
        Err(fail(
            StepErrorCode::VerifyFailed,
            "the ESP does not hold exactly its old files and ours",
        ))
    }
}

pub async fn remove_ours_from_windows_esp<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    plan: &Plan,
    written: &EspWritten,
) -> Result<(), StepError> {
    let partuuid = windows_esp(plan)?;
    if partuuid != written.partuuid {
        return Err(fail(
            StepErrorCode::DiskChanged,
            "the journal names another ESP",
        ));
    }
    check_is_windows_esp(ctx, plan, partuuid).await?;
    let esp = Esp {
        ctx,
        device: nodes::partuuid_path(partuuid),
        dir: ctx.work_dir.join(MOUNT_DIR),
    };
    esp.mount(true).await?;
    let removed = remove_matching(&esp.dir, &written.files).await;
    let flushed = if removed.is_ok() {
        esp.flush().await
    } else {
        Ok(())
    };
    let unmounted = esp.unmount().await;
    removed?;
    flushed?;
    unmounted?;
    esp.mount(false).await?;
    let after = picture(&esp.dir).await;
    esp.unmount().await?;
    let after = after?;
    let others_as_before = written
        .before
        .iter()
        .all(|(path, sha)| after.get(path) == Some(sha));
    let nothing_of_ours = written
        .files
        .iter()
        .all(|file| !after.contains_key(&file.path.to_ascii_lowercase()));
    if others_as_before && nothing_of_ours {
        Ok(())
    } else {
        Err(fail(
            StepErrorCode::VerifyFailed,
            "the ESP differs from the picture taken before the install",
        ))
    }
}

async fn remove_matching(dir: &Path, files: &[EspFile]) -> Result<(), StepError> {
    let now = picture(dir).await?;
    for file in files {
        match now.get(&file.path.to_ascii_lowercase()) {
            None => {}
            Some(sha) if *sha == file.sha256 => {
                fs::remove_file(dir.join(&file.path))
                    .map_err(|error| io_fail(&format!("removing {}", file.path), &error))?;
            }
            Some(_) => {
                return Err(fail(
                    StepErrorCode::DiskChanged,
                    format!("{} is no longer the file we wrote; leaving it", file.path),
                ));
            }
        }
    }
    for folder in ["EFI/systemd", "loader"] {
        let _ = fs::remove_dir(dir.join(folder));
    }
    Ok(())
}
