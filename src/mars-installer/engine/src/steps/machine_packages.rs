use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;

use super::StepContext;
use super::StepError;
use super::failure::erased_and_unfinished;
use super::target::InstallRun;
use super::target::TargetEntry;
use super::target::TargetFiles;
use super::target::TargetSystem;
use super::target::entries;
use super::target::failures;
use super::tool;
use crate::devices::Devices;
use crate::runner::MOUNT;
use crate::runner::PACMAN;
use crate::runner::PACMAN_KEY;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::runner::UMOUNT;

const UPDATE_DONE: &str = "/usr/lib/systemd/systemd-update-done";
const QUICK: Duration = Duration::from_mins(1);
const INSTALL_TIMEOUT: Duration = Duration::from_mins(30);
const CHECK_TIMEOUT: Duration = Duration::from_mins(10);
const KEYRING_TIMEOUT: Duration = Duration::from_mins(10);
const STORE_IN_TARGET: &str = "/mnt";
const SYNC_DATABASES: &str = "/var/lib/pacman/sync";
const HOOKS_FOLDER: &str = "hooks";
const CONFIG_FILE: &str = "pacman.conf";
const MASKED_HOOKS: [&str; 6] = [
    "60-mkinitcpio-remove.hook",
    "90-mkinitcpio-install.hook",
    "00-mars-undo-prepare.hook",
    "00-mars-undo-note-removals.hook",
    "zzz-mars-undo-arm.hook",
    "zzz-mars-undo-held.hook",
];
const MASK: &str = "/dev/null";
const TARGET_PACMAN_CONF: &str = "/etc/pacman.conf";
const WEAK_PACKAGE_LEVELS: [&str; 6] = [
    "Never",
    "Optional",
    "TrustAll",
    "PackageNever",
    "PackageOptional",
    "PackageTrustAll",
];
const ACTION: &str = "install the machine packages";
const HAND_INSTALLED_FILES: &str = "LocalFileSigLevel";
const ARCH_HAND_INSTALLED_LEVELS: [&str; 2] = ["Optional", "PackageOptional"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineStore {
    pub folder: PathBuf,
    pub repository: String,
}

impl OfflineStore {
    pub const LIVE_FOLDER: &str = "/run/archiso/bootmnt/mars/store";
    pub const LIVE_REPOSITORY: &str = "mars-machine";

    #[must_use]
    pub fn on_the_medium() -> Self {
        Self {
            folder: PathBuf::from(Self::LIVE_FOLDER),
            repository: Self::LIVE_REPOSITORY.to_owned(),
        }
    }
}

pub async fn install_machine_packages<R: Runner, D: Devices>(
    context: &StepContext<R, D>,
    target: &TargetSystem,
    run: &InstallRun,
    store: &OfflineStore,
    packages: &[String],
) -> Result<(), StepError> {
    let effect = erased_and_unfinished();
    let well_formed =
        is_repository_name(&store.repository) && packages.iter().all(|name| is_package_name(name));
    if !well_formed {
        return Err(StepError::new(ErrorCode::ImageDamaged, effect)
            .because(FailureReason::PackageNameRefused));
    }
    let runner = &context.runner;
    let files = target.files(&effect);
    if !packages.is_empty() {
        store_folder_is_free(&files).await?;
    }
    init_keyring(runner, target, &effect).await?;
    if !packages.is_empty() {
        write_pacman_setup(run, &store.repository, &effect).await?;
        let mounted_store = target.host_path(STORE_IN_TARGET);
        let store_folder = store.folder.display().to_string();
        let bind = ToolCall::write(
            MOUNT,
            &["--bind", "--options", "ro", &store_folder, &mounted_store],
            QUICK,
        );
        tool::succeeded(runner, &bind, &effect).await?;
        let installed = install(runner, target, run, packages, &effect).await;
        let unbind = ToolCall::write(UMOUNT, &[&mounted_store], QUICK);
        let unbound = tool::succeeded(runner, &unbind, &effect).await;
        installed?;
        unbound?;
        let database = format!("{SYNC_DATABASES}/{}.db", store.repository);
        files
            .place(vec![TargetEntry::Absent { path: database }])
            .await?;
    }
    check_packages(runner, target, packages, &effect).await?;
    check_signatures_required(target, &effect).await?;
    let stamp = target.chrooted_write(UPDATE_DONE, &[], QUICK);
    tool::succeeded(runner, &stamp, &effect).await?;
    Ok(())
}

async fn init_keyring<R: Runner>(
    runner: &R,
    target: &TargetSystem,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    for step in ["--init", "--populate"] {
        let call = target.chrooted_write(PACMAN_KEY, &[step], KEYRING_TIMEOUT);
        tool::succeeded(runner, &call, effect).await?;
    }
    Ok(())
}

pub(crate) async fn check_packages<R: Runner>(
    runner: &R,
    target: &TargetSystem,
    packages: &[String],
    effect: &DiskEffect,
) -> Result<(), StepError> {
    if !packages.is_empty() {
        let mut query = vec!["-Q", "--"];
        query.extend(packages.iter().map(String::as_str));
        let installed = target.chrooted(PACMAN, &query, QUICK);
        tool::succeeded(runner, &installed, effect).await?;
    }
    let database = target.chrooted(PACMAN, &["-Dk"], CHECK_TIMEOUT);
    tool::succeeded(runner, &database, effect).await?;
    Ok(())
}

pub(crate) async fn check_signatures_required(
    target: &TargetSystem,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let conf = target
        .read(TARGET_PACMAN_CONF)
        .await
        .map_err(|error| failures::target_file_failed(&error, effect))?;
    if requires_signatures(&String::from_utf8_lossy(&conf)) {
        Ok(())
    } else {
        Err(failures::not_as_planned(
            "check the installed pacman.conf",
            "it lets packages in without a valid signature",
            effect,
        ))
    }
}

async fn store_folder_is_free(files: &TargetFiles<'_>) -> Result<(), StepError> {
    let folder = files
        .status(STORE_IN_TARGET)
        .await?
        .as_ref()
        .is_some_and(entries::is_directory);
    if folder && files.names_in(STORE_IN_TARGET).await?.is_empty() {
        Ok(())
    } else {
        Err(
            StepError::new(ErrorCode::ImageDamaged, files.effect.clone())
                .because(FailureReason::ImageContents)
                .with_line(format!(
                    "{ACTION}: {STORE_IN_TARGET} in the image is not an empty folder"
                )),
        )
    }
}

async fn install<R: Runner>(
    runner: &R,
    target: &TargetSystem,
    run: &InstallRun,
    packages: &[String],
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let config = run.path(CONFIG_FILE);
    let mut args = vec!["--config", &config, "-Sy", "--needed", "--noconfirm", "--"];
    args.extend(packages.iter().map(String::as_str));
    let call = target.chrooted_write(PACMAN, &args, INSTALL_TIMEOUT);
    tool::succeeded(runner, &call, effect).await?;
    Ok(())
}

async fn write_pacman_setup(
    run: &InstallRun,
    repository: &str,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let hooks = run.path(HOOKS_FOLDER);
    let config = run.path(CONFIG_FILE);
    let text = pacman_conf(run, repository);
    let written = async {
        tokio::fs::create_dir_all(&hooks).await?;
        for hook in MASKED_HOOKS {
            let mask = Path::new(&hooks).join(hook);
            match tokio::fs::remove_file(&mask).await {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            tokio::fs::symlink(MASK, &mask).await?;
        }
        tokio::fs::write(&config, text).await
    };
    written
        .await
        .map_err(|error| failures::host_file_failed(&run.folder, &error, effect))
}

#[must_use]
pub fn pacman_conf(run: &InstallRun, repository: &str) -> String {
    format!(
        "[options]\nHookDir = /etc/pacman.d/hooks/\nHookDir = {hooks}/\nCacheDir = {STORE_IN_TARGET}/\nArchitecture = auto\nCheckSpace\nSigLevel = Required DatabaseOptional\nLocalFileSigLevel = Required\n\n[{repository}]\nSigLevel = PackageRequired DatabaseNever\nServer = file://{STORE_IN_TARGET}\n",
        hooks = run.path(HOOKS_FOLDER),
    )
}

#[must_use]
pub fn requires_signatures(pacman_conf: &str) -> bool {
    let mut options_require = false;
    let mut section = "";
    for line in pacman_conf.lines().map(str::trim) {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            section = name;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if !key.ends_with("SigLevel") {
            continue;
        }
        let levels: Vec<&str> = value.split_whitespace().collect();
        let weakened = levels.iter().any(|level| {
            WEAK_PACKAGE_LEVELS.contains(level)
                && !(key == HAND_INSTALLED_FILES && ARCH_HAND_INSTALLED_LEVELS.contains(level))
        });
        if weakened {
            return false;
        }
        if section == "options" && key == "SigLevel" {
            options_require = levels
                .iter()
                .any(|level| matches!(*level, "Required" | "PackageRequired"));
        }
    }
    options_require
}

pub(crate) fn is_package_name(name: &str) -> bool {
    name.chars()
        .next()
        .is_some_and(|first| first != '-' && first != '.')
        && name.chars().all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || "@._+-".contains(character)
        })
}

fn is_repository_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || "_-".contains(character)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offline_config_requires_package_signatures() {
        let run = InstallRun {
            folder: InstallRun::LIVE.to_owned(),
        };
        let conf = pacman_conf(&run, OfflineStore::LIVE_REPOSITORY);
        assert!(requires_signatures(&conf));
        assert!(conf.contains(
            "[mars-machine]\nSigLevel = PackageRequired DatabaseNever\nServer = file:///mnt\n"
        ));
    }

    #[test]
    fn a_package_level_that_lets_unsigned_in_fails_the_check() {
        let arch = "[options]\nSigLevel    = Required DatabaseOptional\n[core]\nInclude = /etc/pacman.d/mirrorlist\n";
        assert!(requires_signatures(arch));
        let optional = "[options]\nSigLevel = Optional TrustedOnly\n";
        assert!(!requires_signatures(optional));
        let never = "[options]\nSigLevel = Required\n[mars]\nSigLevel = Never\n";
        assert!(!requires_signatures(never));
        let silent = "[options]\nArchitecture = auto\n";
        assert!(!requires_signatures(silent));
        let strict =
            "[options]\nSigLevel = Required DatabaseRequired\nLocalFileSigLevel = Required\n";
        assert!(requires_signatures(strict));
        let remote = "[options]\nSigLevel = Required\nRemoteFileSigLevel = Optional\n";
        assert!(!requires_signatures(remote));
    }

    #[test]
    fn files_installed_by_hand_may_keep_archs_optional() {
        let mars = "[options]\nSigLevel = Required DatabaseOptional\nLocalFileSigLevel = Optional\n[mars]\nInclude = /etc/pacman.d/mars-mirrorlist\n";
        assert!(requires_signatures(mars));
        let never = "[options]\nSigLevel = Required\nLocalFileSigLevel = Never\n";
        assert!(!requires_signatures(never));
    }

    #[test]
    fn package_names_can_not_be_options() {
        assert!(is_package_name("nvidia-open-dkms"));
        assert!(is_package_name("lib32-vulkan-radeon"));
        assert!(!is_package_name("--config=/tmp/x"));
        assert!(!is_package_name(""));
        assert!(!is_package_name("Vulkan"));
    }
}
