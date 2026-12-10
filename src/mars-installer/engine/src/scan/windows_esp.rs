use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use mars_efi::FirmwareSnapshot;

use super::tool_text::first_number;
use super::tool_text::run_bytes;
use crate::runner::FSCK_FAT;
use crate::runner::MDIR;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::units::MIB;

const READ_TIMEOUT: Duration = Duration::from_mins(1);
const BOOT_MANAGER: &str = "Windows Boot Manager";
const BOOT_MANAGER_LOADER: &str = "\\EFI\\Microsoft\\Boot\\bootmgfw.efi";
pub(crate) const MIN_ESP_FREE_BYTES: u64 = 8 * MIB;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EspFacts {
    pub(crate) partuuid: String,
    pub(crate) path: String,
    pub(crate) has_windows: bool,
    pub(crate) shareable: bool,
}

pub(crate) fn boot_manager_esps(snapshot: &FirmwareSnapshot) -> BTreeSet<String> {
    snapshot
        .entries
        .keys()
        .filter_map(|number| snapshot.option(*number))
        .filter(|option| option.is_active() && option.description() == BOOT_MANAGER)
        .filter_map(|option| option.device_path.loader())
        .filter(|loader| loader.path.eq_ignore_ascii_case(BOOT_MANAGER_LOADER))
        .filter_map(|loader| Some(loader.partition.partition_guid?.to_string()))
        .collect()
}

pub(crate) async fn read_esp<R: Runner>(runner: &R, path: &str, partuuid: &str) -> EspFacts {
    let listing = list_files(runner, path).await;
    let free = free_bytes(runner, path).await;
    let fsck_clean = fsck_is_clean(runner, path).await;
    let has_windows = listing
        .as_ref()
        .is_some_and(|files| files.iter().any(|file| file.starts_with("/efi/microsoft/")));
    let shareable = match (&listing, free) {
        (Some(files), Some(free)) => {
            fsck_clean && free >= MIN_ESP_FREE_BYTES && has_windows && no_other_loader(files)
        }
        _ => false,
    };
    EspFacts {
        partuuid: partuuid.to_owned(),
        path: path.to_owned(),
        has_windows,
        shareable,
    }
}

async fn list_files<R: Runner>(runner: &R, path: &str) -> Option<Vec<String>> {
    let call = ToolCall::new(MDIR, &["-/", "-b", "-i", path, "::"], READ_TIMEOUT);
    let ran = run_bytes(runner, &call).await?;
    if ran.exit_code != 0 {
        return None;
    }
    let files = ran
        .text()
        .lines()
        .filter_map(|line| line.trim().strip_prefix("::"))
        .map(str::to_ascii_lowercase)
        .collect();
    Some(files)
}

async fn free_bytes<R: Runner>(runner: &R, path: &str) -> Option<u64> {
    let call = ToolCall::new(MDIR, &["-i", path, "::"], READ_TIMEOUT);
    let ran = run_bytes(runner, &call).await?;
    if ran.exit_code != 0 {
        return None;
    }
    let text = ran.text();
    let line = text
        .lines()
        .rev()
        .find(|line| line.contains("bytes free"))?;
    let digits: String = line
        .split("bytes free")
        .next()?
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    first_number(&digits)
}

async fn fsck_is_clean<R: Runner>(runner: &R, path: &str) -> bool {
    let call = ToolCall::new(FSCK_FAT, &["-n", path], READ_TIMEOUT);
    run_bytes(runner, &call)
        .await
        .is_some_and(|ran| ran.exit_code == 0)
}

fn no_other_loader(files: &[String]) -> bool {
    let vendor_loader = files.iter().any(|file| {
        let mut parts = file.trim_start_matches('/').split('/');
        parts.next() == Some("efi")
            && parts
                .next()
                .is_some_and(|vendor| vendor != "microsoft" && vendor != "boot")
            && Path::new(file)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("efi"))
    });
    let foreign = files.iter().any(|file| {
        file.starts_with("/efi/systemd/")
            || file.starts_with("/efi/linux/")
            || file == "/loader/loader.conf"
            || file == "/limine.conf"
            || file == "/refind.conf"
            || file.starts_with("/vmlinuz")
    });
    !vendor_loader && !foreign
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(list: &[&str]) -> Vec<String> {
        list.iter().map(|file| (*file).to_owned()).collect()
    }

    #[test]
    fn only_microsoft_folders_leave_an_esp_shareable() {
        assert!(no_other_loader(&files(&[
            "/efi/microsoft/boot/bootmgfw.efi",
            "/efi/boot/bootx64.efi"
        ])));
        assert!(!no_other_loader(&files(&["/efi/ubuntu/shimx64.efi"])));
        assert!(!no_other_loader(&files(&["/loader/loader.conf"])));
        assert!(!no_other_loader(&files(&["/efi/linux/arch.efi"])));
    }
}
