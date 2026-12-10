use std::time::Duration;

use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;

use super::Scope;
use super::StepContext;
use super::StepError;
use super::boot_kernel;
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
use super::target::loader_entry;
use super::target::system_files;
use super::tool;
use crate::devices::Devices;
use crate::runner::BOOTCTL;
use crate::runner::BTRFS;
use crate::runner::MKINITCPIO;
use crate::runner::Runner;
use crate::runner::SBCTL;
use crate::runner::ToolCall;

const QUICK: Duration = Duration::from_mins(1);
const KEYS_TIMEOUT: Duration = Duration::from_mins(2);
const IMAGE_TIMEOUT: Duration = Duration::from_mins(10);
const SWAP_TIMEOUT: Duration = Duration::from_mins(5);
const SIGNING_KEY_FILES: [&str; 2] = ["db/db.key", "db/db.pem"];
const KEYS: &str = "make the signing keys";
const SPLASH: &str = "set up the boot splash";

pub struct BootSetup<'install> {
    pub disk: &'install InstalledDisk,
    pub swap: Option<SwapFile>,
    pub scope: Scope,
}

pub async fn set_up_boot<R: Runner, D: Devices>(
    context: &StepContext<R, D>,
    target: &TargetSystem,
    setup: &BootSetup<'_>,
) -> Result<(), StepError> {
    let effect = erased_and_unfinished();
    let runner = &context.runner;
    let files = target.files(&effect);
    let disk = setup.disk;
    make_signing_keys(runner, &files).await?;
    let kernel = boot_kernel::kernel_to_start(&files, &disk.esp, setup.scope).await?;
    write_boot_files(&files, setup, &kernel).await?;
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
    let main_entry = loader_entry::main_entry_file(&files, &disk.esp).await?;
    files
        .place(boot_files::loader_entries(&disk.esp, main_entry))
        .await?;
    if let Some(swap) = setup.swap {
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
    setup: &BootSetup<'_>,
    kernel: &Kernel,
) -> Result<(), StepError> {
    let disk = setup.disk;
    let mut entries = sharp_splash(files, setup.scope).await?;
    let image = files.read(&kernel.image_in_modules()).await?;
    entries.extend([
        boot_files::boot_folder(&disk.esp),
        kernel.copy_to_boot(image, &disk.esp),
    ]);
    entries.extend(boot_files::image_config(disk, kernel));
    files.place(entries).await
}

async fn sharp_splash(
    files: &TargetFiles<'_>,
    scope: Scope,
) -> Result<Vec<TargetEntry>, StepError> {
    let splash = files.read_text(boot_files::PLYMOUTHD_CONF).await?;
    match (boot_files::with_sharp_splash(&splash), scope) {
        (Some(sharp), _) => Ok(vec![system_files::shared_file(
            boot_files::PLYMOUTHD_CONF,
            sharp,
        )]),
        (None, Scope::Repair) => Ok(Vec::new()),
        (None, Scope::Fresh) => Err(
            StepError::new(ErrorCode::ImageDamaged, files.effect.clone())
                .because(FailureReason::ImageContents)
                .with_line(format!(
                    "{SPLASH}: {} does not choose the mars theme",
                    boot_files::PLYMOUTHD_CONF
                )),
        ),
    }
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
