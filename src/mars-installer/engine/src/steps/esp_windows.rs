use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use mars_efi::Guid;
use mars_efi::VariableStore;
use mars_install_proto::BootPlace;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::PlanBody;
use mars_install_proto::UnfinishedAction;
use sha2::Digest;
use sha2::Sha256;

use super::StepContext;
use super::StepError;
use super::beside_disk::disk_name;
use super::disk_ledger::DiskLedger;
use super::disk_ledger::DiskWork;
use super::disk_ledger::Removal;
use super::nodes;
use super::preflight::snapshot_now;
use super::shrink_table::read_gpt;
use super::target::EspPlace;
use super::target::InstalledDisk;
use super::tool;
use super::write_image::noting_cleanup;
use crate::devices::Devices;
use crate::journal::DiskJournal;
use crate::journal::EspFile;
use crate::journal::EspWritten;
use crate::journal::JournalError;
use crate::journal::NvramRecord;
use crate::journal::RecordedEsp;
use crate::runner::Effect;
use crate::runner::MOUNT;
use crate::runner::Runner;
use crate::runner::SYNC;
use crate::runner::ToolCall;
use crate::runner::UMOUNT;
use crate::scan;
use crate::scan::ESP_TYPE;
use crate::scan::SystemView;
use crate::units;

pub const LOADER_FILE: &str = "EFI/systemd/systemd-bootx64.efi";
pub const LOADER_CONF_FILE: &str = "loader/loader.conf";
const OUR_FOLDERS: [&str; 2] = ["EFI/systemd", "loader"];
const MICROSOFT_LOADER: &str = "EFI/Microsoft/Boot/bootmgfw.efi";
const WINDOWS_LOADER_PATH: &str = r"\EFI\Microsoft\Boot\bootmgfw.efi";
const WINDOWS_ENTRY: &str = "Windows Boot Manager";
const MOUNT_DIR: &str = "windows-esp";
const READ_ONLY: &str = "ro,nodev,nosuid,noexec";
const READ_WRITE: &str = "rw,nodev,nosuid,noexec";
const TIMEOUT: Duration = Duration::from_mins(2);

pub type Picture = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsEsp {
    pub partuuid: String,
    pub disk_path: String,
}

pub struct EspFiles<'content> {
    pub loader: &'content [u8],
    pub loader_conf: &'content str,
}

impl WindowsEsp {
    #[must_use]
    pub fn of(disk: &InstalledDisk) -> Option<Self> {
        match &disk.esp {
            EspPlace::Windows { partuuid } => Some(Self {
                partuuid: partuuid.clone(),
                disk_path: disk.disk_path.clone(),
            }),
            EspPlace::Ours => None,
        }
    }

    #[must_use]
    pub fn of_plan(plan: &PlanBody) -> Option<Self> {
        match plan.beside.as_ref().map(|beside| &beside.boot) {
            Some(BootPlace::WindowsEsp { partuuid, .. }) => Some(Self {
                partuuid: partuuid.clone(),
                disk_path: plan.path.clone(),
            }),
            Some(BootPlace::OwnEsp) | None => None,
        }
    }
}

impl EspFiles<'_> {
    fn ours(&self) -> [(&'static str, &[u8]); 2] {
        [
            (LOADER_FILE, self.loader),
            (LOADER_CONF_FILE, self.loader_conf.as_bytes()),
        ]
    }

    fn hashed(&self) -> Vec<EspFile> {
        self.ours()
            .into_iter()
            .map(|(path, content)| EspFile {
                path: path.to_owned(),
                sha256: hash(content),
            })
            .collect()
    }
}

fn effect() -> DiskEffect {
    DiskEffect::Unfinished {
        next_boot_offers: vec![
            UnfinishedAction::Remove,
            UnfinishedAction::InstallAgain,
            UnfinishedAction::Leave,
        ],
    }
}

fn fail(code: ErrorCode, why: impl Into<String>) -> StepError {
    StepError::new(code, effect()).with_line(why.into())
}

fn io_fail(what: &str, error: &io::Error) -> StepError {
    fail(ErrorCode::ToolFailed, format!("{what}: {error}"))
}

fn journal_fail(error: &JournalError) -> StepError {
    fail(ErrorCode::ToolFailed, error.to_string())
}

fn hash(bytes: &[u8]) -> String {
    units::hex(&Sha256::digest(bytes))
}

pub fn picture_of(root: &Path) -> io::Result<Picture> {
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

#[must_use]
pub fn with_ours_added(before: &Picture, ours: &[EspFile]) -> Picture {
    let mut expected = before.clone();
    for file in ours {
        expected.insert(file.path.to_ascii_lowercase(), file.sha256.clone());
    }
    expected
}

async fn picture(dir: &Path) -> Result<Picture, StepError> {
    let owned = dir.to_path_buf();
    tokio::task::spawn_blocking(move || picture_of(&owned))
        .await
        .map_err(|_| StepError::new(ErrorCode::Cancelled, effect()))?
        .map_err(|error| io_fail("reading the ESP", &error))
}

struct CheckedEsp {
    kernel_name: String,
    device_number: String,
}

fn device_number_of(system: &SystemView, kernel_name: &str) -> io::Result<String> {
    let file = system.sys.join("class/block").join(kernel_name).join("dev");
    Ok(fs::read_to_string(file)?.trim().to_owned())
}

struct Mounted<'ctx, R: Runner, D: Devices> {
    ctx: &'ctx StepContext<R, D>,
    esp: CheckedEsp,
    dir: PathBuf,
}

impl<'ctx, R: Runner, D: Devices> Mounted<'ctx, R, D> {
    fn of(ctx: &'ctx StepContext<R, D>, esp: CheckedEsp) -> Self {
        Self {
            ctx,
            esp,
            dir: ctx.work_dir.join(MOUNT_DIR),
        }
    }

    fn device(&self) -> String {
        format!("/dev/{}", self.esp.kernel_name)
    }

    fn still_the_checked_device(&self) -> Result<(), StepError> {
        let now = device_number_of(&self.ctx.system, &self.esp.kernel_name)
            .map_err(|error| io_fail("reading the ESP's device number", &error))?;
        if now == self.esp.device_number {
            Ok(())
        } else {
            Err(fail(
                ErrorCode::DiskChanged,
                "the ESP's device changed since it was checked",
            ))
        }
    }

    async fn mount(&self, options: &str) -> Result<(), StepError> {
        fs::create_dir_all(&self.dir).map_err(|error| {
            io_fail("making the mount folder", &error).because(FailureReason::FolderNotMade)
        })?;
        scan::unmount_if_mounted(
            &self.ctx.runner,
            &self.ctx.system,
            &self.dir,
            Effect::Writes,
        )
        .await
        .map_err(|failed| fail(ErrorCode::ToolFailed, failed.to_string()))?;
        self.still_the_checked_device()?;
        let at = self.dir.to_string_lossy().into_owned();
        let call = ToolCall::write(
            MOUNT,
            &["-t", "vfat", "-o", options, &self.device(), &at],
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

    async fn picture_read_only(&self) -> Result<Picture, StepError> {
        self.mount(READ_ONLY).await?;
        let looked = picture(&self.dir).await;
        let unmounted = self.unmount().await;
        match looked {
            Ok(found) => unmounted.map(|()| found),
            Err(error) => Err(noting_cleanup(error, unmounted)),
        }
    }

    async fn close_after<T>(&self, work: Result<T, StepError>) -> Result<T, StepError> {
        let flushed = if work.is_ok() {
            self.flush().await
        } else {
            Ok(())
        };
        let unmounted = self.unmount().await;
        match work.and_then(|value| flushed.map(|()| value)) {
            Ok(value) => unmounted.map(|()| value),
            Err(error) => Err(noting_cleanup(error, unmounted)),
        }
    }
}

async fn check_is_windows_esp<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    esp: &WindowsEsp,
) -> Result<CheckedEsp, StepError> {
    let node = nodes::partition_by_partuuid(&ctx.system, &esp.partuuid)
        .map_err(|error| fail(ErrorCode::DiskChanged, format!("finding the ESP: {error}")))?;
    let device_number = device_number_of(&ctx.system, &node.kernel_name)
        .map_err(|error| io_fail("reading the ESP's device number", &error))?;
    if node.disk_kernel_name != disk_name(&esp.disk_path) {
        return Err(fail(ErrorCode::DiskChanged, "the ESP is on another disk"));
    }
    let gpt = read_gpt(ctx, &esp.disk_path, &effect()).await?;
    let is_esp = gpt.entries.iter().any(|entry| {
        entry.number == node.number
            && entry.unique_guid.matches_text(&esp.partuuid)
            && entry.type_guid.matches_text(ESP_TYPE)
    });
    if !is_esp {
        return Err(fail(
            ErrorCode::DiskChanged,
            "the planned partition is not an ESP",
        ));
    }
    if boot_manager_names(ctx, &esp.partuuid).await? {
        Ok(CheckedEsp {
            kernel_name: node.kernel_name,
            device_number,
        })
    } else {
        Err(fail(
            ErrorCode::DiskChanged,
            "Windows Boot Manager no longer names this ESP",
        ))
    }
}

async fn boot_manager_names<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    partuuid: &str,
) -> Result<bool, StepError> {
    let wanted: Guid = partuuid
        .parse()
        .map_err(|_| fail(ErrorCode::DiskChanged, "the ESP's PARTUUID is not a GUID"))?;
    let firmware = snapshot_now(&ctx.efivars)
        .await
        .map_err(|error| StepError {
            disk_effect: effect(),
            ..error
        })?;
    Ok(firmware.entries.keys().any(|number| {
        firmware.option(*number).is_some_and(|option| {
            option.is_active()
                && option.description() == WINDOWS_ENTRY
                && option.device_path.loader().is_some_and(|loader| {
                    loader.partition.partition_guid == Some(wanted)
                        && loader.path.eq_ignore_ascii_case(WINDOWS_LOADER_PATH)
                })
        })
    }))
}

pub struct EspBooks<'books> {
    pub journal: &'books mut DiskJournal,
    pub record: Option<&'books mut NvramRecord>,
    pub ledger: &'books mut DiskLedger,
}

impl EspBooks<'_> {
    async fn keep(
        &mut self,
        store: &dyn VariableStore,
        written: Option<&EspWritten>,
    ) -> Result<(), StepError> {
        self.journal
            .set_windows_esp(written.cloned())
            .await
            .map_err(|error| journal_fail(&error))?;
        let Some(record) = self.record.as_deref_mut() else {
            return Ok(());
        };
        record.esp = match written {
            Some(written) => Some(recorded_of_written(written).ok_or_else(|| {
                fail(
                    ErrorCode::VerifyFailed,
                    "our files on the ESP are not the loader and its config",
                )
            })?),
            None => None,
        };
        record
            .write(store)
            .await
            .map_err(|error| journal_fail(&error))
    }
}

pub async fn put_loader_on_windows_esp<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    esp: &WindowsEsp,
    files: &EspFiles<'_>,
    mut books: EspBooks<'_>,
) -> Result<EspWritten, StepError> {
    let store = &*ctx.efivars;
    if let Some(earlier) = books.journal.record().windows_esp.clone() {
        let removal = remove_ours_from_windows_esp(ctx, esp, &earlier).await?;
        books.ledger.settle(&DiskWork::EspFiles(earlier), removal);
        books.keep(store, None).await?;
    }
    let planned = look_at_windows_esp(ctx, esp, files).await?;
    books.keep(store, Some(&planned)).await?;
    let added = add_loader_to_windows_esp(ctx, esp, files, &planned).await;
    books.ledger.record(DiskWork::EspFiles(planned.clone()));
    let Err(failed) = added else {
        return Ok(planned);
    };
    match remove_ours_from_windows_esp(ctx, esp, &planned).await {
        Ok(removal) => {
            books.ledger.settle(&DiskWork::EspFiles(planned), removal);
            books.keep(store, None).await?;
            Err(failed)
        }
        Err(cleanup) => Err(noting_cleanup(failed, Err(cleanup))),
    }
}

#[must_use]
pub fn recorded_of_written(written: &EspWritten) -> Option<RecordedEsp> {
    let sha_of = |path: &str| {
        written
            .files
            .iter()
            .find(|file| file.path == path)
            .map(|file| file.sha256.clone())
    };
    if written.files.len() != 2 {
        return None;
    }
    Some(RecordedEsp {
        partuuid: written.partuuid.clone(),
        loader_sha256: sha_of(LOADER_FILE)?,
        conf_sha256: sha_of(LOADER_CONF_FILE)?,
    })
}

#[must_use]
pub fn written_of_recorded(recorded: &RecordedEsp) -> EspWritten {
    EspWritten {
        partuuid: recorded.partuuid.clone(),
        files: vec![
            EspFile {
                path: LOADER_FILE.to_owned(),
                sha256: recorded.loader_sha256.clone(),
            },
            EspFile {
                path: LOADER_CONF_FILE.to_owned(),
                sha256: recorded.conf_sha256.clone(),
            },
        ],
        before: Picture::new(),
    }
}

pub async fn look_at_windows_esp<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    esp: &WindowsEsp,
    files: &EspFiles<'_>,
) -> Result<EspWritten, StepError> {
    let checked = check_is_windows_esp(ctx, esp).await?;
    let before = Mounted::of(ctx, checked).picture_read_only().await?;
    if !before.contains_key(&MICROSOFT_LOADER.to_ascii_lowercase()) {
        return Err(fail(
            ErrorCode::DiskChanged,
            "this ESP holds no Windows loader",
        ));
    }
    for (ours, _) in files.ours() {
        if before.contains_key(&ours.to_ascii_lowercase()) {
            return Err(fail(
                ErrorCode::DiskChanged,
                format!("{ours} is already there"),
            ));
        }
    }
    Ok(EspWritten {
        partuuid: esp.partuuid.clone(),
        files: files.hashed(),
        before,
    })
}

pub async fn add_loader_to_windows_esp<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    esp: &WindowsEsp,
    files: &EspFiles<'_>,
    planned: &EspWritten,
) -> Result<(), StepError> {
    if planned.partuuid != esp.partuuid || planned.files != files.hashed() {
        return Err(fail(
            ErrorCode::DiskChanged,
            "the journal names other files or another ESP",
        ));
    }
    let checked = check_is_windows_esp(ctx, esp).await?;
    let mounted = Mounted::of(ctx, checked);
    mounted.mount(READ_WRITE).await?;
    let written = write_both(&mounted.dir, files, &planned.before).await;
    mounted.close_after(written).await?;
    let after = mounted.picture_read_only().await?;
    if after == with_ours_added(&planned.before, &planned.files) {
        Ok(())
    } else {
        Err(fail(
            ErrorCode::VerifyFailed,
            "the ESP does not hold exactly its old files and ours",
        ))
    }
}

async fn write_both(dir: &Path, files: &EspFiles<'_>, before: &Picture) -> Result<(), StepError> {
    if picture(dir).await? != *before {
        return Err(fail(
            ErrorCode::DiskChanged,
            "the ESP changed since it was looked at",
        ));
    }
    for (path, content) in files.ours() {
        write_new(&dir.join(path), content)
            .map_err(|error| io_fail(&format!("writing {path}"), &error))?;
    }
    Ok(())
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

pub async fn remove_ours_from_windows_esp<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    esp: &WindowsEsp,
    written: &EspWritten,
) -> Result<Removal, StepError> {
    if esp.partuuid != written.partuuid {
        return Err(fail(
            ErrorCode::DiskChanged,
            "the journal names another ESP",
        ));
    }
    let checked = check_is_windows_esp(ctx, esp).await?;
    let mounted = Mounted::of(ctx, checked);
    mounted.mount(READ_WRITE).await?;
    let removed = remove_matching(&mounted.dir, written).await;
    let (found, removal) = mounted.close_after(removed).await?;
    let after = mounted.picture_read_only().await?;
    if ours_gone(&found, &after, written) {
        Ok(removal)
    } else {
        Err(fail(
            ErrorCode::VerifyFailed,
            "the ESP still holds our files or lost or gained others",
        ))
    }
}

fn ours_gone(found: &Picture, after: &Picture, written: &EspWritten) -> bool {
    let none_left = written
        .files
        .iter()
        .all(|file| !after.contains_key(&file.path.to_ascii_lowercase()));
    let outside_ours = |picture: &Picture| -> Vec<String> {
        picture
            .keys()
            .filter(|path| !in_our_folders(path))
            .cloned()
            .collect()
    };
    none_left && outside_ours(after) == outside_ours(found)
}

fn in_our_folders(path: &str) -> bool {
    OUR_FOLDERS.iter().any(|folder| {
        path.strip_prefix(&folder.to_ascii_lowercase())
            .is_some_and(|rest| rest.starts_with('/'))
    })
}

async fn remove_matching(
    dir: &Path,
    written: &EspWritten,
) -> Result<(Picture, Removal), StepError> {
    let now = picture(dir).await?;
    let mut removal = Removal::NothingThere;
    for file in &written.files {
        match now.get(&file.path.to_ascii_lowercase()) {
            None => {}
            Some(sha) if *sha == file.sha256 => {
                fs::remove_file(dir.join(&file.path))
                    .map_err(|error| io_fail(&format!("removing {}", file.path), &error))?;
                removal = Removal::Removed;
            }
            Some(_) => {
                return Err(fail(
                    ErrorCode::DiskChanged,
                    format!("{} is no longer the file we wrote; leaving it", file.path),
                ));
            }
        }
    }
    let folders_before: Vec<String> = written
        .before
        .keys()
        .filter_map(|path| path.rsplit_once('/').map(|(folder, _)| folder.to_owned()))
        .collect();
    for folder in OUR_FOLDERS {
        let held_files_before = folders_before
            .iter()
            .any(|kept| kept.starts_with(&folder.to_ascii_lowercase()));
        if !held_files_before {
            remove_folder_if_empty(&dir.join(folder))
                .map_err(|error| io_fail(&format!("removing {folder}"), &error))?;
        }
    }
    Ok((now, removal))
}

fn remove_folder_if_empty(folder: &Path) -> io::Result<()> {
    match fs::remove_dir(folder) {
        Ok(()) => Ok(()),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
            ) =>
        {
            Ok(())
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(paths: &[(&str, &str)]) -> Picture {
        paths
            .iter()
            .map(|(path, sha)| ((*path).to_owned(), (*sha).to_owned()))
            .collect()
    }

    fn written() -> EspWritten {
        EspWritten {
            partuuid: "e1".to_owned(),
            files: vec![
                EspFile {
                    path: LOADER_FILE.to_owned(),
                    sha256: "aa".to_owned(),
                },
                EspFile {
                    path: LOADER_CONF_FILE.to_owned(),
                    sha256: "bb".to_owned(),
                },
            ],
            before: listing(&[
                ("efi/microsoft/boot/bootmgfw.efi", "01"),
                ("efi/boot/bootx64.efi", "02"),
            ]),
        }
    }

    #[test]
    fn windows_may_change_its_own_files_once_ours_are_gone() {
        let after = listing(&[
            ("efi/microsoft/boot/bootmgfw.efi", "99"),
            ("efi/boot/bootx64.efi", "02"),
        ]);
        assert!(ours_gone(&written().before, &after, &written()));
    }

    #[test]
    fn one_of_our_files_left_behind_is_not_gone() {
        let after = listing(&[
            ("efi/microsoft/boot/bootmgfw.efi", "01"),
            ("efi/boot/bootx64.efi", "02"),
            ("loader/loader.conf", "bb"),
        ]);
        assert!(!ours_gone(&written().before, &after, &written()));
    }

    #[test]
    fn a_file_outside_our_folders_lost_or_gained_is_not_as_before() {
        let lost = listing(&[("efi/microsoft/boot/bootmgfw.efi", "01")]);
        assert!(!ours_gone(&written().before, &lost, &written()));
        let gained = listing(&[
            ("efi/microsoft/boot/bootmgfw.efi", "01"),
            ("efi/boot/bootx64.efi", "02"),
            ("efi/other/grubx64.efi", "03"),
        ]);
        assert!(!ours_gone(&written().before, &gained, &written()));
    }

    #[test]
    fn other_files_in_our_folders_do_not_count() {
        let after = listing(&[
            ("efi/microsoft/boot/bootmgfw.efi", "01"),
            ("efi/boot/bootx64.efi", "02"),
            ("loader/random-seed", "04"),
        ]);
        assert!(ours_gone(&written().before, &after, &written()));
    }

    #[test]
    fn files_windows_added_after_the_install_do_not_stop_the_removal() {
        let found = listing(&[
            ("efi/microsoft/boot/bootmgfw.efi", "01"),
            ("efi/microsoft/boot/en-us/new.mui", "05"),
            ("efi/systemd/systemd-bootx64.efi", "aa"),
        ]);
        let after = listing(&[
            ("efi/microsoft/boot/bootmgfw.efi", "01"),
            ("efi/microsoft/boot/en-us/new.mui", "05"),
        ]);
        assert!(ours_gone(&found, &after, &written()));
    }

    #[test]
    fn the_nvram_record_keeps_our_two_files_by_their_hashes() {
        let recorded = recorded_of_written(&written()).unwrap();
        assert_eq!(recorded.loader_sha256, "aa");
        assert_eq!(recorded.conf_sha256, "bb");
        let back = written_of_recorded(&recorded);
        assert_eq!(back.files, written().files);
        assert_eq!(back.partuuid, "e1");
        let mut other = written();
        other.files.pop();
        assert_eq!(recorded_of_written(&other), None);
    }
}
