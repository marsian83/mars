use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use mars_efi::FirmwareSnapshot;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::Plan;

use super::LuksCipher;
use super::Partitioned;
use super::StepContext;
use super::StepError;
use super::TemporaryKey;
use super::failure::erased_and_unfinished;
use super::luks_dump::LUKS_READ_TIMEOUT;
use super::luks_dump::read_header;
use super::nodes;
use super::target::EspPlace;
use super::tool;
use crate::devices::Devices;
use crate::journal::DiskJournal;
use crate::journal::InstallId;
use crate::journal::JOURNAL_FORMAT;
use crate::journal::JournalRecord;
use crate::journal::Phase;
use crate::journal::StepName;
use crate::runner::CRYPTSETUP;
use crate::runner::ChildFd;
use crate::runner::MKFS_VFAT;
use crate::runner::MOUNT;
use crate::runner::Runner;
use crate::runner::SecretKind;
use crate::runner::ToolCall;
use crate::runner::UMOUNT;

const ESP_LABEL: &str = "MARS-EFI";
const XBOOTLDR_LABEL: &str = "MARS-BOOT";
const ESP_MOUNT_OPTIONS: &str = "umask=0077,nosuid,nodev,noexec";
const ESP_DIR: &str = "esp";
pub const MAPPER_NAME: &str = "root";
const TEMPORARY_SLOT: &str = "31";
const TEMPORARY_SLOT_NUMBER: u8 = 31;
const TEMPORARY_PBKDF: &str = "pbkdf2";
const TEMPORARY_ITERATIONS: &str = "1000";
pub(crate) const SECTOR_BYTES: u64 = 4096;
const FORMAT_TIMEOUT: Duration = Duration::from_mins(2);
const MOUNT_TIMEOUT: Duration = Duration::from_secs(30);

pub struct FormatInputs<'install> {
    pub plan: &'install Plan,
    pub partitioned: &'install Partitioned,
    pub install_id: &'install InstallId,
    pub firmware: &'install FirmwareSnapshot,
    pub iso_build: &'install str,
}

pub struct Opened {
    pub esp_mount: PathBuf,
    pub root_device: String,
    pub journal: DiskJournal,
    pub temporary_key: Option<TemporaryKey>,
}

pub async fn format_and_open<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    inputs: &FormatInputs<'_>,
) -> Result<Opened, StepError> {
    let erased = erased_and_unfinished();
    let esp_mount = ctx.work_dir.join(ESP_DIR);
    clear_earlier_attempt(ctx, &esp_mount).await?;
    let mut journal = start_journal_on_esp(ctx, inputs, &esp_mount).await?;
    let (root_device, temporary_key) = match &inputs.plan.body.luks_uuid {
        Some(luks_uuid) => {
            let key = TemporaryKey::generate().map_err(|error| {
                StepError::new(ErrorCode::ToolFailed, erased.clone())
                    .because(FailureReason::MemoryNotLocked)
                    .with_line(error.to_string())
            })?;
            let mapper = encrypt_and_open(ctx, inputs.partitioned, luks_uuid, &key).await?;
            (mapper, Some(key))
        }
        None => (inputs.partitioned.root.node.clone(), None),
    };
    journal
        .finish(StepName::FormatAndOpen, Phase::Formatted)
        .await
        .map_err(|error| {
            StepError::new(ErrorCode::ToolFailed, erased).with_line(error.to_string())
        })?;
    Ok(Opened {
        esp_mount,
        root_device,
        journal,
        temporary_key,
    })
}

async fn start_journal_on_esp<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    inputs: &FormatInputs<'_>,
    esp_mount: &Path,
) -> Result<DiskJournal, StepError> {
    let erased = erased_and_unfinished();
    let esp = &inputs.partitioned.esp;
    let label = match EspPlace::of(&inputs.plan.body) {
        EspPlace::Ours => ESP_LABEL,
        EspPlace::Windows { .. } => XBOOTLDR_LABEL,
    };
    let make_fat = ToolCall::write(
        MKFS_VFAT,
        &[
            "-F",
            "32",
            "-n",
            label,
            "-i",
            &inputs.plan.body.esp_volume_id,
            &esp.node,
        ],
        FORMAT_TIMEOUT,
    );
    tool::succeeded(&ctx.runner, &make_fat, &erased).await?;
    fs::create_dir_all(esp_mount).map_err(|error| {
        StepError::new(ErrorCode::ToolFailed, erased.clone())
            .because(FailureReason::FolderNotMade)
            .with_line(format!("{}: {error}", esp_mount.display()))
    })?;
    let mount_point = esp_mount.display().to_string();
    let mount_esp = ToolCall::write(
        MOUNT,
        &[
            "--types",
            "vfat",
            "--options",
            ESP_MOUNT_OPTIONS,
            &esp.node,
            &mount_point,
        ],
        MOUNT_TIMEOUT,
    );
    tool::succeeded(&ctx.runner, &mount_esp, &erased).await?;
    DiskJournal::create(esp_mount, first_record(inputs))
        .await
        .map_err(|error| StepError::new(ErrorCode::ToolFailed, erased).with_line(error.to_string()))
}

async fn encrypt_and_open<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    partitioned: &Partitioned,
    luks_uuid: &str,
    key: &TemporaryKey,
) -> Result<String, StepError> {
    let erased = erased_and_unfinished();
    let cipher = LuksCipher::of_this_machine(&ctx.system);
    let key_bits = cipher.key_bits().to_string();
    let sector_bytes = SECTOR_BYTES.to_string();
    let key_file = ChildFd::Three.path();
    let node = partitioned.root.node.as_str();
    let format = ToolCall::write(
        CRYPTSETUP,
        &[
            "luksFormat",
            "--batch-mode",
            "--type",
            "luks2",
            "--uuid",
            luks_uuid,
            "--key-slot",
            TEMPORARY_SLOT,
            "--pbkdf",
            TEMPORARY_PBKDF,
            "--pbkdf-force-iterations",
            TEMPORARY_ITERATIONS,
            "--cipher",
            cipher.name(),
            "--key-size",
            &key_bits,
            "--sector-size",
            &sector_bytes,
            "--key-file",
            &key_file,
            node,
        ],
        FORMAT_TIMEOUT,
    )
    .with_secret(ChildFd::Three, SecretKind::TemporaryKey, key.bytes());
    tool::succeeded(&ctx.runner, &format, &erased).await?;
    let solid_state =
        nodes::is_rotational(&ctx.system, &partitioned.disk_kernel_name) == Some(false);
    let mut open_args = vec![
        "open",
        "--type",
        "luks2",
        "--key-file",
        key_file.as_str(),
        "--allow-discards",
    ];
    if solid_state {
        open_args.push("--perf-no_read_workqueue");
    }
    open_args.extend(["--persistent", node, MAPPER_NAME]);
    let open = ToolCall::write(CRYPTSETUP, &open_args, FORMAT_TIMEOUT).with_secret(
        ChildFd::Three,
        SecretKind::TemporaryKey,
        key.bytes(),
    );
    tool::succeeded(&ctx.runner, &open, &erased).await?;
    verify_fresh_volume(ctx, partitioned, luks_uuid, cipher).await?;
    Ok(nodes::mapper_path(MAPPER_NAME))
}

async fn verify_fresh_volume<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    partitioned: &Partitioned,
    luks_uuid: &str,
    cipher: LuksCipher,
) -> Result<(), StepError> {
    let erased = erased_and_unfinished();
    let node = partitioned.root.node.as_str();
    let header = read_header(&ctx.runner, node, &erased).await?;
    let only_the_temporary_slot = header.slots.len() == 1
        && header.slots.get(&TEMPORARY_SLOT_NUMBER).map(String::as_str) == Some(TEMPORARY_PBKDF);
    if !only_the_temporary_slot
        || !header.tokens.is_empty()
        || header.cipher != cipher.name()
        || header.sector_bytes != SECTOR_BYTES
    {
        return Err(
            verify_failed("the new LUKS header is not the one asked for")
                .because(FailureReason::ReadBackDiffers),
        );
    }
    let read_uuid = ToolCall::new(CRYPTSETUP, &["luksUUID", node], LUKS_READ_TIMEOUT);
    let output = tool::succeeded(&ctx.runner, &read_uuid, &erased).await?;
    if !String::from_utf8_lossy(&output.stdout)
        .trim()
        .eq_ignore_ascii_case(luks_uuid)
    {
        return Err(verify_failed("the LUKS header carries another UUID")
            .because(FailureReason::ReadBackDiffers));
    }
    let mapper = nodes::mapper_by_name(&ctx.system, MAPPER_NAME)
        .map_err(|error| verify_failed(&format!("reading the mapping: {error}")))?
        .ok_or_else(|| verify_failed("the volume did not open"))?;
    let expected_uuid_prefix = format!("CRYPT-LUKS2-{}-", luks_uuid.replace('-', ""));
    let opens_our_partition = mapper
        .dm_uuid
        .to_ascii_lowercase()
        .starts_with(&expected_uuid_prefix.to_ascii_lowercase())
        && mapper.slaves == [partitioned.root.kernel_name.clone()];
    if opens_our_partition {
        Ok(())
    } else {
        Err(verify_failed("the open volume is not our partition")
            .because(FailureReason::ReadBackDiffers))
    }
}

async fn clear_earlier_attempt<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    esp_mount: &Path,
) -> Result<(), StepError> {
    let erased = erased_and_unfinished();
    let mounts = fs::read_to_string(ctx.system.proc.join("self/mountinfo")).map_err(|error| {
        StepError::new(ErrorCode::ToolFailed, erased.clone())
            .because(FailureReason::MountsUnreadable)
            .with_line(error.to_string())
    })?;
    let mount_point = esp_mount.display().to_string();
    let esp_still_mounted = mounts
        .lines()
        .any(|line| line.split(' ').nth(4) == Some(mount_point.as_str()));
    if esp_still_mounted {
        let unmount = ToolCall::write(UMOUNT, &[&mount_point], MOUNT_TIMEOUT);
        tool::succeeded(&ctx.runner, &unmount, &erased).await?;
    }
    let mapper_left = nodes::mapper_by_name(&ctx.system, MAPPER_NAME)
        .map_err(|error| verify_failed(&format!("reading the mapping: {error}")))?;
    if mapper_left.is_some() {
        let close = ToolCall::write(CRYPTSETUP, &["close", MAPPER_NAME], FORMAT_TIMEOUT);
        tool::succeeded(&ctx.runner, &close, &erased).await?;
    }
    Ok(())
}

fn first_record(inputs: &FormatInputs<'_>) -> JournalRecord {
    JournalRecord {
        format: JOURNAL_FORMAT,
        install_id: inputs.install_id.clone(),
        iso_build: inputs.iso_build.to_owned(),
        plan: inputs.plan.body.clone(),
        plan_digest: inputs.plan.digest.clone(),
        firmware: Some(inputs.firmware.clone()),
        phase: Phase::Formatting,
        finished: vec![StepName::Preflight, StepName::Partition],
        windows_esp: None,
    }
}

fn verify_failed(what: &str) -> StepError {
    StepError::new(ErrorCode::VerifyFailed, erased_and_unfinished()).with_line(what)
}
