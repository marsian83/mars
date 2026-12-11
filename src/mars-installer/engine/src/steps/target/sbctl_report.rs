use serde::Deserialize;

use super::boot_files;
use super::layout::EspPlace;

const SIGNED: i8 = 1;
const MISSING: i8 = -1;

#[derive(Deserialize)]
struct VerifiedFile {
    file_name: String,
    is_signed: i8,
}

pub struct Verify {
    pub esp_path: String,
    pub files: Vec<String>,
}

impl Verify {
    #[must_use]
    pub fn of(esp: &EspPlace) -> Self {
        let uki = boot_files::uki(esp);
        let files = match esp {
            EspPlace::Ours => vec![
                uki,
                boot_files::LOADER_ON_ESP.to_owned(),
                boot_files::FALLBACK_LOADER_ON_ESP.to_owned(),
            ],
            EspPlace::Windows { .. } => vec![uki, boot_files::SYSTEMD_BOOT_SIGNED.to_owned()],
        };
        Self {
            esp_path: format!("SYSTEMD_ESP_PATH={}", esp.boot_mount_point()),
            files,
        }
    }
}

pub fn all_signed(
    verify_json: &[u8],
    warnings: &[u8],
    required: &[impl AsRef<str>],
) -> Result<(), String> {
    let verified: Vec<VerifiedFile> = if verify_json.trim_ascii().is_empty() {
        Vec::new()
    } else {
        serde_json::from_slice(verify_json).map_err(|error| {
            with_warnings(
                format!("sbctl's report couldn't be read ({error})"),
                warnings,
            )
        })?
    };
    for path in required.iter().map(AsRef::as_ref) {
        match verified.iter().find(|file| file.file_name == path) {
            Some(file) if file.is_signed == SIGNED => {}
            Some(file) if file.is_signed == MISSING => {
                return Err(format!("{path} does not exist"));
            }
            Some(_) => return Err(format!("{path} is not signed")),
            None => return Err(unchecked(path, warnings)),
        }
    }
    Ok(())
}

fn unchecked(path: &str, warnings: &[u8]) -> String {
    with_warnings(format!("sbctl gave no verdict on {path}"), warnings)
}

fn with_warnings(why: String, warnings: &[u8]) -> String {
    match String::from_utf8_lossy(warnings).trim() {
        "" => why,
        said => format!("{why}: {said}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UKI: &str = "/efi/EFI/mars/mars.efi";
    const LOADER: &str = "/efi/EFI/BOOT/BOOTX64.EFI";

    fn report(entries: &[(&str, i8)]) -> Vec<u8> {
        let entries: Vec<String> = entries
            .iter()
            .map(|(path, signed)| format!(r#"{{"file_name":"{path}","is_signed":{signed}}}"#))
            .collect();
        format!("[{}]", entries.join(",")).into_bytes()
    }

    #[test]
    fn every_required_file_signed_passes() {
        let json = report(&[(UKI, 1), (LOADER, 1)]);
        assert_eq!(all_signed(&json, b"", &[UKI, LOADER]), Ok(()));
    }

    #[test]
    fn an_unsigned_or_missing_file_fails_by_name() {
        let unsigned = report(&[(UKI, 1), (LOADER, 0)]);
        assert_eq!(
            all_signed(&unsigned, b"", &[UKI, LOADER]),
            Err(format!("{LOADER} is not signed"))
        );
        let missing = report(&[(UKI, -1)]);
        assert_eq!(
            all_signed(&missing, b"", &[UKI]),
            Err(format!("{UKI} does not exist"))
        );
    }

    #[test]
    fn a_file_sbctl_left_out_fails_with_its_warning() {
        let json = report(&[(UKI, 1)]);
        let warning = format!("\u{203c} {LOADER} permission denied. Can't read file\n");
        assert_eq!(
            all_signed(&json, warning.as_bytes(), &[UKI, LOADER]),
            Err(format!(
                "sbctl gave no verdict on {LOADER}: \u{203c} {LOADER} permission denied. Can't read file"
            ))
        );
    }

    #[test]
    fn on_our_own_esp_sbctl_checks_the_boot_image_and_both_loaders() {
        let verify = Verify::of(&EspPlace::Ours);
        assert_eq!(verify.esp_path, "SYSTEMD_ESP_PATH=/efi");
        assert_eq!(
            verify.files,
            [
                UKI,
                boot_files::LOADER_ON_ESP,
                boot_files::FALLBACK_LOADER_ON_ESP
            ]
        );
    }

    #[test]
    fn beside_windows_sbctl_is_pointed_at_the_partition_holding_the_boot_image() {
        let verify = Verify::of(&EspPlace::Windows {
            partuuid: "8c2ba639-6454-456e-8bec-30bad8934e1a".to_owned(),
        });
        assert_eq!(verify.esp_path, "SYSTEMD_ESP_PATH=/boot");
        assert_eq!(
            verify.files,
            ["/boot/EFI/mars/mars.efi", boot_files::SYSTEMD_BOOT_SIGNED]
        );
    }

    #[test]
    fn no_report_at_all_fails() {
        assert!(all_signed(b"", b"", &[UKI]).is_err());
        let warning = format!("{UKI} is not a valid EFI binary");
        let stopped = all_signed(b"not json", warning.as_bytes(), &[UKI]).unwrap_err();
        assert!(stopped.ends_with(&warning), "{stopped}");
    }
}
