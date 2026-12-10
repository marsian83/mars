use std::time::Duration;

use super::StepContext;
use super::StepError;
use super::StepErrorCode;
use super::failure::erased_and_unfinished;
use super::target::EspPlace;
use super::target::InstalledDisk;
use super::target::SwapFile;
use super::target::TargetEntry;
use super::target::TargetFiles;
use super::target::TargetSystem;
use super::target::boot_files;
use super::target::boot_files::Kernel;
use super::target::failures;
use super::target::layout;
use super::target::system_files;
use super::tool;
use crate::devices::Devices;
use crate::runner::Runner;
use crate::runner::ToolCall;

const SBCTL: &str = "/usr/bin/sbctl";
const BOOTCTL: &str = "/usr/bin/bootctl";
const MKINITCPIO: &str = "/usr/bin/mkinitcpio";
const BTRFS: &str = "/usr/bin/btrfs";
const QUICK: Duration = Duration::from_secs(60);
const KEYS_TIMEOUT: Duration = Duration::from_secs(120);
const IMAGE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const SWAP_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const SIGNING_KEY_FILES: [&str; 2] = ["db/db.key", "db/db.pem"];
const KEYS: &str = "make the signing keys";
const KERNEL: &str = "find the kernel";
const SPLASH: &str = "set up the boot splash";

pub async fn set_up_boot<R: Runner, D: Devices>(
    context: &StepContext<R, D>,
    target: &TargetSystem,
    disk: &InstalledDisk,
    swap: Option<SwapFile>,
) -> Result<(), StepError> {
    let effect = erased_and_unfinished();
    let runner = &context.runner;
    let files = target.files(&effect);
    make_signing_keys(runner, &files).await?;
    let kernel = only_kernel(&files).await?;
    write_boot_files(&files, disk, &kernel).await?;
    let sign_loader = target.chrooted_write(
        SBCTL,
        &[
            "sign",
            "-s",
            "-o",
            boot_files::SYSTEMD_BOOT_SIGNED,
            boot_files::SYSTEMD_BOOT,
        ],
        QUICK,
    );
    tool::succeeded(runner, &sign_loader, &effect).await?;
    if disk.esp == EspPlace::Ours {
        let install_loader = target.chrooted_write(
            BOOTCTL,
            &[
                "install",
                "--no-variables",
                &format!("--esp-path={}", layout::ESP_MOUNT_POINT),
            ],
            QUICK,
        );
        tool::succeeded(runner, &install_loader, &effect).await?;
    }
    let build_image = target.chrooted_write(MKINITCPIO, &["-p", &kernel.package], IMAGE_TIMEOUT);
    tool::succeeded(runner, &build_image, &effect).await?;
    let uki = boot_files::uki(&disk.esp);
    let sign_image = target.chrooted_write(SBCTL, &["sign", "-s", &uki], QUICK);
    tool::succeeded(runner, &sign_image, &effect).await?;
    files.place(boot_files::loader_entries(&disk.esp)).await?;
    if let Some(swap) = swap {
        make_swap_file(runner, &files, swap).await?;
    }
    Ok(())
}

pub async fn signed_loader(target: &TargetSystem) -> Result<Vec<u8>, StepError> {
    let effect = erased_and_unfinished();
    target
        .files(&effect)
        .read(boot_files::SYSTEMD_BOOT_SIGNED)
        .await
}

async fn write_boot_files(
    files: &TargetFiles<'_>,
    disk: &InstalledDisk,
    kernel: &Kernel,
) -> Result<(), StepError> {
    let splash = files.read_text(boot_files::PLYMOUTHD_CONF).await?;
    let Some(sharp) = boot_files::with_sharp_splash(&splash) else {
        return Err(
            StepError::new(StepErrorCode::ImageDamaged, files.effect.clone()).about(format!(
                "{SPLASH}: {} does not choose the mars theme",
                boot_files::PLYMOUTHD_CONF
            )),
        );
    };
    let image = files.read(&kernel.image_in_modules()).await?;
    let mut entries = vec![
        system_files::shared_file(boot_files::PLYMOUTHD_CONF, sharp),
        boot_files::boot_folder(&disk.esp),
        kernel.copy_to_boot(image, &disk.esp),
    ];
    entries.extend(boot_files::image_config(disk, kernel));
    files.place(entries).await
}

async fn make_signing_keys<R: Runner>(
    runner: &R,
    files: &TargetFiles<'_>,
) -> Result<(), StepError> {
    let conf = files.read_text(boot_files::SBCTL_CONF).await?;
    let Some(keydir) = boot_files::sbctl_home_is_boot_state(&conf, layout::BOOT_STATE_MOUNT_POINT)
    else {
        return Err(failures::not_as_planned(
            KEYS,
            "sbctl.conf keeps its keys outside @boot-state",
            files.effect,
        ));
    };
    let create = files
        .system
        .chrooted_write(SBCTL, &["create-keys"], KEYS_TIMEOUT);
    tool::succeeded(runner, &create, files.effect).await?;
    for key_file in SIGNING_KEY_FILES {
        let path = format!("{keydir}/{key_file}");
        if !files.is_regular_file(&path).await? {
            return Err(failures::not_as_planned(
                KEYS,
                &format!("{path} is missing"),
                files.effect,
            ));
        }
    }
    Ok(())
}

pub(crate) async fn only_kernel(files: &TargetFiles<'_>) -> Result<Kernel, StepError> {
    let mut kernels = Vec::new();
    for version in files.names_in(boot_files::MODULES).await? {
        let package_file = format!("{}/{version}/pkgbase", boot_files::MODULES);
        if files.is_regular_file(&package_file).await? {
            let package = files.read_text(&package_file).await?.trim().to_owned();
            kernels.push(Kernel { version, package });
        }
    }
    match <[Kernel; 1]>::try_from(kernels) {
        Ok([kernel]) if is_package_name(&kernel.package) => Ok(kernel),
        Ok(_) => Err(failures::not_as_planned(
            KERNEL,
            "its pkgbase is not a package name",
            files.effect,
        )),
        Err(kernels) => Err(failures::not_as_planned(
            KERNEL,
            &format!("the system holds {} kernels, not one", kernels.len()),
            files.effect,
        )),
    }
}

async fn make_swap_file<R: Runner>(
    runner: &R,
    files: &TargetFiles<'_>,
    swap: SwapFile,
) -> Result<(), StepError> {
    let leftover = TargetEntry::Absent {
        path: layout::SWAP_FILE.to_owned(),
    };
    files.place(vec![leftover]).await?;
    let call = ToolCall::write(
        BTRFS,
        &[
            "filesystem",
            "mkswapfile",
            "--size",
            &swap.bytes.to_string(),
            &files.system.host_path(layout::SWAP_FILE),
        ],
        SWAP_TIMEOUT,
    );
    tool::succeeded(runner, &call, files.effect).await?;
    Ok(())
}

fn is_package_name(name: &str) -> bool {
    name.chars()
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && name.chars().all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || "._+-".contains(character)
        })
}
