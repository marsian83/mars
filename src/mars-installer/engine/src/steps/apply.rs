use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::Secret;
use tokio::fs;
use tokio::task;

use super::StepContext;
use super::StepError;
use super::failure::erased_and_unfinished;
use super::target::Account;
use super::target::CopilotKey;
use super::target::FirstLogin;
use super::target::HardwareClock;
use super::target::InstalledDisk;
use super::target::Keyboard;
use super::target::Owner;
use super::target::StateSeed;
use super::target::SwapFile;
use super::target::TargetEntry;
use super::target::TargetFiles;
use super::target::TargetSystem;
use super::target::ThemeChoice;
use super::target::ZSHRC;
use super::target::account;
use super::target::account::PasswdEntry;
use super::target::entries;
use super::target::failures;
use super::target::swap;
use super::target::system_files;
use super::tool;
use crate::devices::Devices;
use crate::runner::CHPASSWD;
use crate::runner::ChildFd;
use crate::runner::FINDMNT;
use crate::runner::LOCALE_GEN;
use crate::runner::LockedBytes;
use crate::runner::PASSWD;
use crate::runner::Runner;
use crate::runner::SH;
use crate::runner::SecretKind;
use crate::runner::USERADD;
use crate::runner::USERDEL;
use crate::runner::USERMOD;

const CHPASSWD_FROM_FD_3: &str = r#"exec "$1" <&3"#;
const MEMINFO: &str = "/proc/meminfo";
const QUICK: Duration = Duration::from_mins(1);
const LOCALE_GEN_TIMEOUT: Duration = Duration::from_mins(5);
const FIRST_ORDINARY_UID: u32 = 1000;
const PASSWD_FILE: &str = "/etc/passwd";
const GROUP_FILE: &str = "/etc/group";
const TRIPWIRE_RECORD: &str = "/var/lib/mars-tripwire/known.json";
const USER_ZSHRC: &str = "/usr/share/mars/zsh/user-zshrc";
const ACTION: &str = "apply the answers";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallAnswers {
    pub hostname: String,
    pub locale: String,
    pub keyboard: Keyboard,
    pub timezone: String,
    pub account: Account,
    pub theme: Option<ThemeChoice>,
    pub wifi_profile: Option<PathBuf>,
    pub copilot_key: Option<CopilotKey>,
    pub hardware_clock: HardwareClock,
    pub secure_boot_after_first_start: bool,
    pub state_seed: StateSeed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Applied {
    pub user: Owner,
    pub swap: Option<SwapFile>,
}

pub async fn apply_answers<R: Runner, D: Devices>(
    context: &StepContext<R, D>,
    target: &TargetSystem,
    disk: &InstalledDisk,
    answers: &InstallAnswers,
    password: &Secret,
) -> Result<Applied, StepError> {
    let effect = erased_and_unfinished();
    let files = target.files(&effect);
    let zone_file = system_files::zone_path(&answers.timezone)
        .filter(|_| answers_are_well_formed(answers))
        .ok_or_else(|| refused("the answers", &effect))?;
    let chpasswd_input = answers
        .account
        .chpasswd_input(password)
        .ok_or_else(|| refused("the account password", &effect))?;
    if !files.is_regular_file(&zone_file).await? {
        return Err(refused("the time zone", &effect));
    }
    let swap = swap_for_machine(target, &effect).await?;
    files
        .place(system_entries(&files, disk, answers, swap).await?)
        .await?;
    let runner = &context.runner;
    let locale_gen = target.chrooted_write(LOCALE_GEN, &[], LOCALE_GEN_TIMEOUT);
    tool::succeeded(runner, &locale_gen, &effect).await?;
    let user = create_user(runner, &files, &answers.account, chpasswd_input).await?;
    let home = answers.account.home();
    let zshrc = new_zshrc(&files, &home).await?;
    let first_login = FirstLogin {
        home: &home,
        owner: user,
        zshrc: zshrc.as_deref(),
        theme: answers.theme.as_ref(),
        copilot_key: answers.copilot_key.as_ref(),
        secure_boot_after_first_start: answers.secure_boot_after_first_start,
    };
    files.place(first_login.entries()).await?;
    files
        .place(seed_entries(&answers.state_seed, &home, user, &effect).await?)
        .await?;
    let verify_fstab = target.chrooted(FINDMNT, &["--verify", "--tab-file", "/etc/fstab"], QUICK);
    tool::succeeded(runner, &verify_fstab, &effect).await?;
    Ok(Applied { user, swap })
}

async fn seed_entries(
    seed: &StateSeed,
    home: &str,
    owner: Owner,
    effect: &DiskEffect,
) -> Result<Vec<TargetEntry>, StepError> {
    let folder = seed.folder.display().to_string();
    let seed = seed.clone();
    let home = home.to_owned();
    task::spawn_blocking(move || seed.entries(&home, owner))
        .await
        .expect("listing the state seed has no panicking path")
        .map_err(|error| failures::host_file_failed(&folder, &error, effect))
}

async fn new_zshrc(files: &TargetFiles<'_>, home: &str) -> Result<Option<Vec<u8>>, StepError> {
    if files.status(&format!("{home}/{ZSHRC}")).await?.is_some() {
        return Ok(None);
    }
    Ok(Some(files.read(USER_ZSHRC).await?))
}

fn answers_are_well_formed(answers: &InstallAnswers) -> bool {
    system_files::is_hostname(&answers.hostname)
        && system_files::is_locale(&answers.locale)
        && answers.keyboard.is_well_formed()
        && answers.account.is_well_formed()
        && answers
            .theme
            .as_ref()
            .is_none_or(ThemeChoice::is_well_formed)
        && answers
            .copilot_key
            .as_ref()
            .is_none_or(CopilotKey::is_well_formed)
        && answers
            .wifi_profile
            .as_deref()
            .is_none_or(|profile| iwd_name(profile).is_some())
}

fn iwd_name(profile: &Path) -> Option<&str> {
    profile
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(system_files::iwd_profile_name)
}

async fn swap_for_machine(
    target: &TargetSystem,
    effect: &DiskEffect,
) -> Result<Option<SwapFile>, StepError> {
    let meminfo = fs::read_to_string(MEMINFO)
        .await
        .map_err(|error| failures::host_file_failed(MEMINFO, &error, effect))?;
    let Some(ram_bytes) = swap::ram_bytes(&meminfo) else {
        return Err(StepError::new(ErrorCode::ToolFailed, effect.clone())
            .because(FailureReason::LiveFile)
            .with_line(format!("{MEMINFO} names no MemTotal in kB")));
    };
    let free_bytes = swap::free_bytes(target.root())
        .await
        .map_err(|error| failures::host_file_failed(target.root(), &error, effect))?;
    Ok(SwapFile::for_machine(ram_bytes, free_bytes))
}

async fn system_entries(
    files: &TargetFiles<'_>,
    disk: &InstalledDisk,
    answers: &InstallAnswers,
    swap: Option<SwapFile>,
) -> Result<Vec<TargetEntry>, StepError> {
    let image_locales = files.read_text("/etc/locale.gen").await?;
    let locale_gen = system_files::with_locale_enabled(&image_locales, &answers.locale)
        .ok_or_else(|| refused("the language", files.effect))?;
    let mut entries = vec![
        system_files::machine_id(*uuid::Uuid::new_v4().as_bytes()),
        system_files::shared_file("/etc/hostname", format!("{}\n", answers.hostname)),
        system_files::shared_file("/etc/locale.gen", locale_gen),
        system_files::shared_file("/etc/locale.conf", format!("LANG={}\n", answers.locale)),
        system_files::shared_file("/etc/vconsole.conf", answers.keyboard.vconsole_conf()),
        system_files::shared_folder("/etc/X11/xorg.conf.d"),
        system_files::shared_file(
            "/etc/X11/xorg.conf.d/00-keyboard.conf",
            answers.keyboard.xorg_keyboard_conf(),
        ),
        system_files::localtime_link(&answers.timezone),
        system_files::adjtime(answers.hardware_clock),
        system_files::shared_file("/etc/fstab", disk.fstab(swap)),
        TargetEntry::Absent {
            path: TRIPWIRE_RECORD.to_owned(),
        },
    ];
    entries.extend(system_files::session_at_boot(&answers.account.username));
    if let Some(profile) = &answers.wifi_profile {
        let name = iwd_name(profile).ok_or_else(|| refused("the Wi-Fi network", files.effect))?;
        let contents = fs::read(profile).await.map_err(|error| {
            failures::host_file_failed(&profile.display().to_string(), &error, files.effect)
        })?;
        entries.extend(system_files::iwd_profile(name, contents));
    }
    Ok(entries)
}

async fn create_user<R: Runner>(
    runner: &R,
    files: &TargetFiles<'_>,
    account: &Account,
    chpasswd_input: Secret,
) -> Result<Owner, StepError> {
    let target = files.system;
    remove_live_user(runner, files).await?;
    let call = match passwd_entry(files, account).await? {
        Some(entry) if entry.owner.uid < FIRST_ORDINARY_UID => {
            return Err(refused("the account name", files.effect));
        }
        Some(_) => target.chrooted_write(USERMOD, &user_args(account), QUICK),
        None => {
            let mut args = vec!["--create-home"];
            args.extend(user_args(account));
            target.chrooted_write(USERADD, &args, QUICK)
        }
    };
    tool::succeeded(runner, &call, files.effect).await?;
    set_password(runner, files, chpasswd_input).await?;
    let lock_root = target.chrooted_write(PASSWD, &["--lock", "root"], QUICK);
    tool::succeeded(runner, &lock_root, files.effect).await?;
    let Some(entry) = passwd_entry(files, account).await? else {
        return Err(not_as_written(
            "the new account is not in /etc/passwd",
            files,
        ));
    };
    if entry.home != account.home() || entry.shell != account::LOGIN_SHELL {
        return Err(not_as_written("the new account's home or shell", files));
    }
    let home = files.status(&entry.home).await?;
    let owned = home.is_some_and(|stat| {
        entries::is_directory(&stat)
            && stat.st_uid == entry.owner.uid
            && stat.st_gid == entry.owner.gid
    });
    if !owned {
        return Err(not_as_written(
            "the home folder is not the new account's",
            files,
        ));
    }
    Ok(entry.owner)
}

async fn set_password<R: Runner>(
    runner: &R,
    files: &TargetFiles<'_>,
    chpasswd_input: Secret,
) -> Result<(), StepError> {
    let password_line =
        LockedBytes::copy_of(chpasswd_input.expose().as_bytes()).map_err(|error| {
            StepError::new(ErrorCode::ToolFailed, files.effect.clone())
                .because(FailureReason::MemoryNotLocked)
                .with_line(error.to_string())
        })?;
    drop(chpasswd_input);
    let call = files
        .system
        .chrooted_write(SH, &["-c", CHPASSWD_FROM_FD_3, "sh", CHPASSWD], QUICK)
        .with_secret(ChildFd::Three, SecretKind::AccountPassword, &password_line);
    tool::succeeded(runner, &call, files.effect).await?;
    Ok(())
}

async fn remove_live_user<R: Runner>(runner: &R, files: &TargetFiles<'_>) -> Result<(), StepError> {
    let passwd = files.read_text(PASSWD_FILE).await?;
    if !account::names(&passwd, account::LIVE_USER) {
        return Ok(());
    }
    let Some(live) = account::entry_named(&passwd, account::LIVE_USER) else {
        return Err(not_as_written(
            "/etc/passwd names the live user oddly",
            files,
        ));
    };
    if live.owner.uid < FIRST_ORDINARY_UID {
        return Err(not_as_written("the live user is a system account", files));
    }
    let remove = files
        .system
        .chrooted_write(USERDEL, &["--remove", account::LIVE_USER], QUICK);
    tool::succeeded(runner, &remove, files.effect).await?;
    let passwd = files.read_text(PASSWD_FILE).await?;
    let group = files.read_text(GROUP_FILE).await?;
    let gone = !account::names(&passwd, account::LIVE_USER)
        && !account::names(&group, account::LIVE_USER)
        && files.status(&live.home).await?.is_none();
    if gone {
        Ok(())
    } else {
        Err(not_as_written(
            "the live user, its group or its home is still there",
            files,
        ))
    }
}

fn user_args(account: &Account) -> Vec<&str> {
    let mut args = vec!["--groups", account::GROUPS, "--shell", account::LOGIN_SHELL];
    if !account.full_name.is_empty() {
        args.extend(["--comment", account.full_name.as_str()]);
    }
    args.push(account.username.as_str());
    args
}

async fn passwd_entry(
    files: &TargetFiles<'_>,
    account: &Account,
) -> Result<Option<PasswdEntry>, StepError> {
    let passwd = files.read_text(PASSWD_FILE).await?;
    let named = account::names(&passwd, &account.username);
    match account.entry_in(&passwd) {
        Some(entry) => Ok(Some(entry)),
        None if named => Err(not_as_written("/etc/passwd names the account oddly", files)),
        None => Ok(None),
    }
}

fn refused(what: &str, effect: &DiskEffect) -> StepError {
    StepError::new(ErrorCode::AnswerRefused, effect.clone())
        .because(FailureReason::AnswerNotWritable)
        .with_line(format!("{ACTION}: {what}"))
}

fn not_as_written(why: &str, files: &TargetFiles<'_>) -> StepError {
    failures::not_as_planned(ACTION, why, files.effect)
}
