use std::collections::BTreeSet;
use std::fmt;
use std::time::Duration;

use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::Secret;

use super::StepContext;
use super::StepError;
use super::TemporaryKey;
use super::failure::erased_and_unfinished;
use super::luks_dump::LuksHeader;
use super::luks_dump::read_header;
use super::tool;
use crate::devices::Devices;
use crate::runner::CRYPTENROLL;
use crate::runner::CRYPTSETUP;
use crate::runner::ChildFd;
use crate::runner::LockedBytes;
use crate::runner::Runner;
use crate::runner::SecretKind;
use crate::runner::ToolCall;

const PASSPHRASE_SLOT: u8 = 0;
const RECOVERY_SLOT: u8 = 1;
const TEMPORARY_SLOT: u8 = 31;
const PASSPHRASE_KDF: &str = "argon2id";
const RECOVERY_TOKEN: &str = "systemd-recovery";
const DEFAULT_ITER_TIME_MS: &str = "2000";
const KEY_TIMEOUT: Duration = Duration::from_mins(3);
const WRONG_KEY_EXIT: i32 = 2;
const MODHEX: &[u8] = b"cbdefghijklnrtuv";
const RECOVERY_GROUPS: usize = 8;
const RECOVERY_GROUP_LENGTH: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Argon2Cost {
    pub iterations: u32,
    pub memory_kib: u32,
    pub parallel: u32,
}

pub struct RecoveryKey(LockedBytes);

impl RecoveryKey {
    #[must_use]
    pub fn into_wire(self) -> Secret {
        Secret::new(String::from_utf8_lossy(self.0.as_bytes()).into_owned())
    }
}

impl fmt::Debug for RecoveryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<recovery key>")
    }
}

pub async fn enrol_keys<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    device: &str,
    temporary: &mut Option<TemporaryKey>,
    passphrase: &LockedBytes,
    cost: Option<Argon2Cost>,
) -> Result<RecoveryKey, StepError> {
    let Some(key) = temporary.as_ref() else {
        return Err(verify_failed("the temporary key is already gone"));
    };
    let key = key.bytes();
    clear_earlier_attempt(ctx, device, key).await?;
    add_passphrase(ctx, device, key, passphrase, cost).await?;
    let recovery = enrol_recovery_key(ctx, device, key).await?;
    let kill = ToolCall::write(
        CRYPTSETUP,
        &[
            "luksKillSlot",
            "--key-file",
            &ChildFd::Three.path(),
            device,
            &TEMPORARY_SLOT.to_string(),
        ],
        KEY_TIMEOUT,
    )
    .with_secret(ChildFd::Three, SecretKind::Passphrase, passphrase);
    tool::succeeded(&ctx.runner, &kill, &erased_and_unfinished()).await?;
    let verified = verify_enrolled(ctx, device, passphrase, &recovery, key).await;
    *temporary = None;
    verified.map(|()| recovery)
}

pub async fn change_passphrase<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    device: &str,
    previous: &LockedBytes,
    passphrase: &LockedBytes,
    cost: Option<Argon2Cost>,
) -> Result<(), StepError> {
    let mut args = vec![
        "luksChangeKey".to_owned(),
        "--key-slot".to_owned(),
        PASSPHRASE_SLOT.to_string(),
    ];
    args.extend(pbkdf_args(cost));
    args.extend([
        "--key-file".to_owned(),
        ChildFd::Three.path(),
        device.to_owned(),
        ChildFd::Four.path(),
    ]);
    let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
    let change = ToolCall::write(CRYPTSETUP, &borrowed, KEY_TIMEOUT)
        .with_secret(ChildFd::Three, SecretKind::PreviousPassphrase, previous)
        .with_secret(ChildFd::Four, SecretKind::Passphrase, passphrase);
    tool::succeeded(&ctx.runner, &change, &erased_and_unfinished()).await?;
    let header = read_header(&ctx.runner, device, &erased_and_unfinished()).await?;
    check_final_header(&header)?;
    opens_with(ctx, device, SecretKind::Passphrase, passphrase, true).await?;
    opens_with(ctx, device, SecretKind::PreviousPassphrase, previous, false).await
}

async fn clear_earlier_attempt<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    device: &str,
    key: &LockedBytes,
) -> Result<(), StepError> {
    let erased = erased_and_unfinished();
    let header = read_header(&ctx.runner, device, &erased).await?;
    let slots = header.slot_numbers();
    let known = BTreeSet::from([PASSPHRASE_SLOT, RECOVERY_SLOT, TEMPORARY_SLOT]);
    if !slots.contains(&TEMPORARY_SLOT) || !slots.is_subset(&known) {
        return Err(verify_failed(
            "the volume holds key slots this install did not make",
        ));
    }
    let recovery_left = slots.contains(&RECOVERY_SLOT) || !header.tokens.is_empty();
    if recovery_left {
        if !has_only_our_recovery_token(&header) {
            return Err(verify_failed(
                "the volume holds a token this install did not make",
            ));
        }
        let wipe = ToolCall::write(
            CRYPTENROLL,
            &["--wipe-slot=recovery", &unlock_with_fd_three(), device],
            KEY_TIMEOUT,
        )
        .with_secret(ChildFd::Three, SecretKind::TemporaryKey, key);
        tool::succeeded(&ctx.runner, &wipe, &erased).await?;
    }
    if slots.contains(&PASSPHRASE_SLOT) {
        let kill = ToolCall::write(
            CRYPTSETUP,
            &[
                "luksKillSlot",
                "--key-file",
                &ChildFd::Three.path(),
                device,
                &PASSPHRASE_SLOT.to_string(),
            ],
            KEY_TIMEOUT,
        )
        .with_secret(ChildFd::Three, SecretKind::TemporaryKey, key);
        tool::succeeded(&ctx.runner, &kill, &erased).await?;
    }
    Ok(())
}

async fn add_passphrase<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    device: &str,
    key: &LockedBytes,
    passphrase: &LockedBytes,
    cost: Option<Argon2Cost>,
) -> Result<(), StepError> {
    let mut args = vec![
        "luksAddKey".to_owned(),
        "--key-slot".to_owned(),
        PASSPHRASE_SLOT.to_string(),
    ];
    args.extend(pbkdf_args(cost));
    args.extend([
        "--key-file".to_owned(),
        ChildFd::Three.path(),
        device.to_owned(),
        ChildFd::Four.path(),
    ]);
    let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
    let add = ToolCall::write(CRYPTSETUP, &borrowed, KEY_TIMEOUT)
        .with_secret(ChildFd::Three, SecretKind::TemporaryKey, key)
        .with_secret(ChildFd::Four, SecretKind::Passphrase, passphrase);
    tool::succeeded(&ctx.runner, &add, &erased_and_unfinished()).await?;
    Ok(())
}

async fn enrol_recovery_key<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    device: &str,
    key: &LockedBytes,
) -> Result<RecoveryKey, StepError> {
    let enrol = ToolCall::write(
        CRYPTENROLL,
        &["--recovery-key", &unlock_with_fd_three(), device],
        KEY_TIMEOUT,
    )
    .with_secret(ChildFd::Three, SecretKind::TemporaryKey, key)
    .with_secret_stdout(SecretKind::RecoveryKey);
    let output = tool::succeeded(&ctx.runner, &enrol, &erased_and_unfinished()).await?;
    let printed = output
        .secret_stdout
        .ok_or_else(|| verify_failed("systemd-cryptenroll printed no recovery key"))?;
    let trimmed = printed.trimmed_end();
    if !is_recovery_key(trimmed) {
        return Err(verify_failed(
            "systemd-cryptenroll printed something other than a recovery key",
        ));
    }
    LockedBytes::copy_of(trimmed)
        .map(RecoveryKey)
        .map_err(|error| {
            verify_failed(&format!("locking memory for the recovery key: {error}"))
                .because(FailureReason::MemoryNotLocked)
        })
}

async fn verify_enrolled<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    device: &str,
    passphrase: &LockedBytes,
    recovery: &RecoveryKey,
    temporary: &LockedBytes,
) -> Result<(), StepError> {
    let header = read_header(&ctx.runner, device, &erased_and_unfinished()).await?;
    check_final_header(&header)?;
    opens_with(ctx, device, SecretKind::Passphrase, passphrase, true).await?;
    opens_with(ctx, device, SecretKind::RecoveryKey, &recovery.0, true).await?;
    opens_with(ctx, device, SecretKind::TemporaryKey, temporary, false).await
}

pub fn check_final_header(header: &LuksHeader) -> Result<(), StepError> {
    let slots_are_ours = header.slot_numbers() == BTreeSet::from([PASSPHRASE_SLOT, RECOVERY_SLOT])
        && header.slots.get(&PASSPHRASE_SLOT).map(String::as_str) == Some(PASSPHRASE_KDF);
    if slots_are_ours && has_only_our_recovery_token(header) {
        Ok(())
    } else {
        Err(
            verify_failed("the key slots are not exactly the passphrase and the recovery key")
                .because(FailureReason::ReadBackDiffers),
        )
    }
}

async fn opens_with<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    device: &str,
    kind: SecretKind,
    secret: &LockedBytes,
    should_open: bool,
) -> Result<(), StepError> {
    let test = ToolCall::new(
        CRYPTSETUP,
        &[
            "open",
            "--test-passphrase",
            "--key-file",
            &ChildFd::Three.path(),
            device,
        ],
        KEY_TIMEOUT,
    )
    .with_secret(ChildFd::Three, kind, secret);
    let output = tool::finished(&ctx.runner, &test, &erased_and_unfinished()).await?;
    let as_expected = if should_open {
        output.succeeded()
    } else {
        output.exit_code == WRONG_KEY_EXIT
    };
    if as_expected {
        Ok(())
    } else {
        Err(StepError::tool_failed(
            &test,
            &output,
            erased_and_unfinished(),
        ))
    }
}

fn has_only_our_recovery_token(header: &LuksHeader) -> bool {
    matches!(
        header.tokens.as_slice(),
        [token] if token.kind == RECOVERY_TOKEN && token.slots == BTreeSet::from([RECOVERY_SLOT])
    )
}

fn pbkdf_args(cost: Option<Argon2Cost>) -> Vec<String> {
    let mut args = vec!["--pbkdf".to_owned(), PASSPHRASE_KDF.to_owned()];
    match cost {
        Some(cost) => args.extend([
            "--pbkdf-force-iterations".to_owned(),
            cost.iterations.to_string(),
            "--pbkdf-memory".to_owned(),
            cost.memory_kib.to_string(),
            "--pbkdf-parallel".to_owned(),
            cost.parallel.to_string(),
        ]),
        None => args.extend(["--iter-time".to_owned(), DEFAULT_ITER_TIME_MS.to_owned()]),
    }
    args
}

fn unlock_with_fd_three() -> String {
    format!("--unlock-key-file={}", ChildFd::Three.path())
}

fn is_recovery_key(text: &[u8]) -> bool {
    let groups: Vec<&[u8]> = text.split(|byte| *byte == b'-').collect();
    groups.len() == RECOVERY_GROUPS
        && groups.iter().all(|group| {
            group.len() == RECOVERY_GROUP_LENGTH && group.iter().all(|byte| MODHEX.contains(byte))
        })
}

fn verify_failed(what: &str) -> StepError {
    StepError::new(ErrorCode::VerifyFailed, erased_and_unfinished()).with_line(what)
}
