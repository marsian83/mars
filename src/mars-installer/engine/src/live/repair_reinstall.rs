use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use mars_install_proto::DiskChange;
use mars_install_proto::UnlockedMars;

use super::live_steps::LiveSteps;
use super::repair_disk::also_changed;
use super::repair_disk::left_untouched;
use super::repair_disk::refused;
use super::repair_disk::untouched;
use super::repair_steps::Writable;
use super::repair_steps::opened_root;
use crate::hardware;
use crate::repair::accounts;
use crate::repair::accounts::AccountFiles;
use crate::repair::stamp::stamp;
use crate::runner::ToolCall;
use crate::state::ProgressSink;
use crate::steps::StepError;
use crate::steps::StepErrorCode;
use crate::steps::machine_packages;
use crate::steps::machine_packages::OfflineStore;
use crate::steps::target::InstallRun;
use crate::steps::tool;
use crate::steps::write_image;
use crate::steps::write_image::WriteInputs;

const BTRFS: &str = "/usr/bin/btrfs";
const CHATTR: &str = "/usr/bin/chattr";
const FALLOCATE: &str = "/usr/bin/fallocate";
const LOSETUP: &str = "/usr/bin/losetup";
const MOUNT: &str = "/usr/bin/mount";
const CP: &str = "/usr/bin/cp";
const LOCALE_GEN: &str = "/usr/bin/locale-gen";
const QUICK: Duration = Duration::from_secs(30);
const LONG: Duration = Duration::from_secs(60 * 60);
const WRITABLE_TOP: &str = "repair-rw";
const IMAGE_ROOT: &str = "repair-image";
const SCRATCH: &str = "@reinstall-image";
const NEW_ROOT: &str = "@reinstall-new";
const ROOT: &str = "@";
const OLD_ROOT_PREFIX: &str = "@old-";
const IMAGE_FILE: &str = "root.img";
const LOCALE_GEN_LIST: &str = "/etc/locale.gen";
const CARRIED: [&str; 18] = [
    "etc/hostname",
    "etc/hosts",
    "etc/machine-id",
    "etc/locale.conf",
    "etc/locale.gen",
    "etc/vconsole.conf",
    "etc/localtime",
    "etc/adjtime",
    "etc/fstab",
    "etc/crypttab",
    "etc/X11/xorg.conf.d/00-keyboard.conf",
    "etc/NetworkManager/system-connections",
    "etc/snapper/configs",
    "etc/conf.d/snapper",
    "etc/sudoers.d",
    "var/lib/iwd",
    "var/lib/bluetooth",
    "var/lib/sbctl",
];
const ACCOUNT_FILES: [&str; 4] = ["etc/passwd", "etc/shadow", "etc/group", "etc/gshadow"];

fn failed(what: &str, error: &io::Error) -> StepError {
    refused(StepErrorCode::ToolFailed, format!("{what}: {error}"))
}

impl LiveSteps {
    pub(super) async fn reinstall(
        &self,
        unlocked: &UnlockedMars,
        progress: ProgressSink<'_>,
    ) -> Result<UnlockedMars, StepError> {
        let old = self.writable(unlocked).await?;
        let top = self.mount_writable_top(&old).await?;
        let built = self.build_new_root(&old, &top, progress).await;
        let unmounted = self.unmount_if_mounted(Path::new(old.target.root())).await;
        if let Err(error) = built.and(unmounted) {
            self.forget_scratch(&top).await;
            self.unmount_if_mounted(&top).await?;
            return Err(left_untouched(error));
        }
        let swapped = swap_roots(&top).await;
        let unmounted = self.unmount_if_mounted(&top).await;
        let set_aside = DiskChange::SystemSetAside { kept_as: swapped? };
        unmounted.map_err(also_changed(set_aside.clone()))?;
        let new = self
            .writable(unlocked)
            .await
            .map_err(also_changed(set_aside.clone()))?;
        let finished = self.settle_new_root(&new).await;
        self.done_writing(&new, finished)
            .await
            .map_err(also_changed(set_aside))
    }

    async fn mount_writable_top(&self, old: &Writable) -> Result<PathBuf, StepError> {
        let top = self.ctx.work_dir.join(WRITABLE_TOP);
        self.unmount_if_mounted(&top).await?;
        tokio::fs::create_dir_all(&top)
            .await
            .map_err(|error| failed("making the repair folder", &error))?;
        let at = top.display().to_string();
        let device = opened_root(&old.mars);
        let mount = ToolCall::write(
            MOUNT,
            &["--types", "btrfs", "--options", "subvolid=5", &device, &at],
            QUICK,
        );
        tool::succeeded(&self.ctx.runner, &mount, &untouched()).await?;
        Ok(top)
    }

    async fn btrfs(&self, args: &[&str], timeout: Duration) -> Result<String, StepError> {
        let call = ToolCall::write(BTRFS, args, timeout);
        let output = tool::succeeded(&self.ctx.runner, &call, &untouched()).await?;
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    async fn forget_scratch(&self, top: &Path) {
        let image_root = self.ctx.work_dir.join(IMAGE_ROOT);
        if let Err(error) = self.unmount_if_mounted(&image_root).await {
            self.log.line(&format!("unmounting the new image: {error}"));
        }
        let image = top.join(SCRATCH).join(IMAGE_FILE).display().to_string();
        let attached = ToolCall::new(LOSETUP, &["--associated", &image], QUICK);
        if let Ok(output) = tool::succeeded(&self.ctx.runner, &attached, &untouched()).await {
            let listed = String::from_utf8_lossy(&output.stdout).into_owned();
            for device in listed.lines().filter_map(|line| line.split(':').next()) {
                let detach = ToolCall::write(LOSETUP, &["--detach", device], QUICK);
                if let Err(error) = tool::succeeded(&self.ctx.runner, &detach, &untouched()).await {
                    self.log.line(&format!("detaching {device}: {error}"));
                }
            }
        }
        for name in [SCRATCH, NEW_ROOT] {
            let path = top.join(name);
            if !path.exists() {
                continue;
            }
            let at = path.display().to_string();
            if let Err(error) = self.btrfs(&["subvolume", "delete", &at], LONG).await {
                self.log.line(&format!("deleting {name}: {error}"));
            }
        }
    }

    async fn build_new_root(
        &self,
        old: &Writable,
        top: &Path,
        progress: ProgressSink<'_>,
    ) -> Result<(), StepError> {
        self.forget_scratch(top).await;
        let scratch = top.join(SCRATCH).display().to_string();
        self.btrfs(&["subvolume", "create", &scratch], QUICK)
            .await?;
        let nocow = ToolCall::write(CHATTR, &["+C", &scratch], QUICK);
        tool::succeeded(&self.ctx.runner, &nocow, &untouched()).await?;
        let image_bytes = self.image_bytes().await?.to_string();
        let image = top.join(SCRATCH).join(IMAGE_FILE).display().to_string();
        let room = ToolCall::write(FALLOCATE, &["--length", &image_bytes, &image], QUICK);
        tool::succeeded(&self.ctx.runner, &room, &untouched()).await?;
        let attach = ToolCall::write(LOSETUP, &["--find", "--show", &image], QUICK);
        let attached = tool::succeeded(&self.ctx.runner, &attach, &untouched()).await?;
        let device = String::from_utf8_lossy(&attached.stdout).trim().to_owned();
        let inputs = WriteInputs {
            image: &self.paths.root_image,
            device: &device,
            copy: &self.copy,
        };
        let written = write_image::write_image(&self.ctx, &inputs, progress).await?;
        self.log.line(&format!(
            "wrote a fresh Mars beside the old one: filesystem {}, scrub: {}",
            written.fsid, written.scrub_summary
        ));
        let image_root = self.ctx.work_dir.join(IMAGE_ROOT);
        tokio::fs::create_dir_all(&image_root)
            .await
            .map_err(|error| failed("making the image folder", &error))?;
        let image_at = image_root.display().to_string();
        let mount = ToolCall::write(
            MOUNT,
            &[
                "--types",
                "btrfs",
                "--options",
                "ro,subvol=@",
                &device,
                &image_at,
            ],
            QUICK,
        );
        tool::succeeded(&self.ctx.runner, &mount, &untouched()).await?;
        let new_root = top.join(NEW_ROOT);
        let new_at = new_root.display().to_string();
        self.btrfs(&["subvolume", "create", &new_at], QUICK).await?;
        let from = format!("{image_at}/.");
        let copy = ToolCall::write(CP, &["--archive", &from, &new_at], LONG);
        tool::succeeded(&self.ctx.runner, &copy, &untouched()).await?;
        self.unmount_if_mounted(&image_root).await?;
        let detach = ToolCall::write(LOSETUP, &["--detach", &device], QUICK);
        tool::succeeded(&self.ctx.runner, &detach, &untouched()).await?;
        self.btrfs(&["subvolume", "delete", &scratch], LONG).await?;
        let old_root = PathBuf::from(old.target.root());
        self.carry_machine_files(&old_root, &new_root).await?;
        carry_accounts(&old_root, &new_root).await
    }

    async fn image_bytes(&self) -> Result<u64, StepError> {
        let image = self.paths.root_image.clone();
        tokio::task::spawn_blocking(move || {
            mars_image_writer::SealedImage::open(&image).map(|sealed| sealed.filesystem_bytes())
        })
        .await
        .map_err(|_| StepError::new(StepErrorCode::Cancelled, untouched()))?
        .map_err(|error| {
            refused(
                StepErrorCode::ImageDamaged,
                format!("reading the image: {error}"),
            )
        })
    }

    async fn carry_machine_files(&self, old_root: &Path, new_root: &Path) -> Result<(), StepError> {
        for path in CARRIED {
            let from = old_root.join(path);
            if tokio::fs::symlink_metadata(&from).await.is_err() {
                continue;
            }
            let to = new_root.join(path);
            remove_any(&to)
                .await
                .map_err(|error| failed(&format!("clearing {path}"), &error))?;
            if let Some(parent) = to.parent() {
                tokio::fs::create_dir_all(parent)
                    .await
                    .map_err(|error| failed(&format!("making the folder for {path}"), &error))?;
            }
            let (from, to) = (from.display().to_string(), to.display().to_string());
            let copy = ToolCall::write(CP, &["--archive", &from, &to], QUICK);
            tool::succeeded(&self.ctx.runner, &copy, &untouched()).await?;
        }
        Ok(())
    }

    async fn settle_new_root(&self, new: &Writable) -> Result<(), StepError> {
        let target = &new.target;
        if tokio::fs::metadata(target.host_path(LOCALE_GEN_LIST))
            .await
            .is_ok()
        {
            let generate = target.chrooted_write(LOCALE_GEN, &[], LONG);
            tool::succeeded(&self.ctx.runner, &generate, &untouched()).await?;
        }
        match hardware::read_result(&self.paths.hardware_result).await {
            Some(needs) => {
                let run = InstallRun {
                    folder: InstallRun::LIVE.to_owned(),
                };
                machine_packages::install_machine_packages(
                    &self.ctx,
                    target,
                    &run,
                    &OfflineStore::on_the_medium(),
                    &needs.install,
                )
                .await?;
            }
            None => self
                .log
                .line("the hardware probe left no list, so no machine packages were added"),
        }
        self.boot_and_check(new).await
    }
}

async fn remove_any(path: &Path) -> io::Result<()> {
    match tokio::fs::symlink_metadata(path).await {
        Ok(found) if found.is_dir() => tokio::fs::remove_dir_all(path).await,
        Ok(_) => tokio::fs::remove_file(path).await,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

async fn read_accounts(root: &Path) -> Result<AccountFiles, StepError> {
    let mut texts = Vec::with_capacity(ACCOUNT_FILES.len());
    for name in ACCOUNT_FILES {
        let text = tokio::fs::read_to_string(root.join(name))
            .await
            .map_err(|error| failed(&format!("reading {name}"), &error))?;
        texts.push(text);
    }
    let [passwd, shadow, group, gshadow]: [String; 4] = texts
        .try_into()
        .map_err(|_| refused(StepErrorCode::ToolFailed, "account files".to_owned()))?;
    Ok(AccountFiles {
        passwd,
        shadow,
        group,
        gshadow,
    })
}

async fn carry_accounts(old_root: &Path, new_root: &Path) -> Result<(), StepError> {
    let merged = accounts::merged(
        &read_accounts(new_root).await?,
        &read_accounts(old_root).await?,
    );
    let texts = [merged.passwd, merged.shadow, merged.group, merged.gshadow];
    for (name, text) in ACCOUNT_FILES.iter().zip(texts) {
        tokio::fs::write(new_root.join(name), text)
            .await
            .map_err(|error| failed(&format!("writing {name}"), &error))?;
    }
    Ok(())
}

async fn swap_roots(top: &Path) -> Result<String, StepError> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let kept_as = format!("{OLD_ROOT_PREFIX}{}", stamp(now));
    let kept = top.join(&kept_as);
    let root = top.join(ROOT);
    tokio::fs::rename(&root, &kept)
        .await
        .map_err(|error| failed("setting the old system aside", &error))?;
    let Err(error) = tokio::fs::rename(top.join(NEW_ROOT), &root).await else {
        return Ok(kept_as);
    };
    match tokio::fs::rename(&kept, &root).await {
        Ok(()) => Err(failed("putting the new system in place", &error)),
        Err(stuck) => {
            let failure = failed(
                &format!(
                    "putting the new system in place failed ({error}) and the old one stays at {}",
                    kept.display()
                ),
                &stuck,
            );
            Err(also_changed(DiskChange::SystemSetAside { kept_as })(
                failure,
            ))
        }
    }
}
