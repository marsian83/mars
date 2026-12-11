use std::collections::BTreeSet;

const SIGNED_MARK: &str = "\u{2713} ";
const SIGNED_SUFFIX: &str = " is signed";
const FAILURE_MARKS: [&str; 2] = ["\u{2717}", "\u{203c}"];

#[must_use]
pub fn verify_report(stdout: &[u8], stderr: &[u8]) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(stdout),
        String::from_utf8_lossy(stderr)
    )
}

pub fn signed_files(
    sbctl_verify: &str,
    not_ours: &BTreeSet<String>,
) -> Result<BTreeSet<String>, String> {
    let report = VerifyReport::read(sbctl_verify);
    match report
        .failed
        .into_iter()
        .find(|failed| !not_ours.contains(&failed.path.to_ascii_lowercase()))
    {
        Some(failed) => Err(failed.line),
        None => Ok(report.signed),
    }
}

#[must_use]
pub fn every_signed_file(sbctl_verify: &str) -> BTreeSet<String> {
    VerifyReport::read(sbctl_verify).signed
}

struct FailedLine {
    path: String,
    line: String,
}

struct VerifyReport {
    signed: BTreeSet<String>,
    failed: Vec<FailedLine>,
}

impl VerifyReport {
    fn read(sbctl_verify: &str) -> Self {
        let mut report = Self {
            signed: BTreeSet::new(),
            failed: Vec::new(),
        };
        for line in sbctl_verify.lines().map(str::trim) {
            let failed_path = FAILURE_MARKS
                .iter()
                .find_map(|mark| line.strip_prefix(mark))
                .map(|rest| rest.split_whitespace().next().unwrap_or_default());
            if let Some(path) = failed_path {
                report.failed.push(FailedLine {
                    path: path.to_owned(),
                    line: line.to_owned(),
                });
            } else if let Some(path) = line
                .strip_prefix(SIGNED_MARK)
                .and_then(|rest| rest.strip_suffix(SIGNED_SUFFIX))
            {
                report.signed.insert(path.to_owned());
            }
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warning_on_stderr_counts_beside_the_verdicts_on_stdout() {
        let report = verify_report(
            "\u{2713} /efi/EFI/mars/mars.efi is signed\n".as_bytes(),
            "\u{203c} /boot/EFI/mars/mars.efi does not exist\n".as_bytes(),
        );
        assert_eq!(
            signed_files(&report, &BTreeSet::new()),
            Err("\u{203c} /boot/EFI/mars/mars.efi does not exist".to_owned())
        );
    }

    #[test]
    fn every_unsigned_or_unreadable_file_fails() {
        let report = "Verifying file database and EFI images in /efi...\n\u{2713} /efi/EFI/mars/mars.efi is signed\n\u{2717} /efi/EFI/BOOT/BOOTX64.EFI is not signed\n";
        assert_eq!(
            signed_files(report, &BTreeSet::new()),
            Err("\u{2717} /efi/EFI/BOOT/BOOTX64.EFI is not signed".to_owned())
        );
        let unreadable = "\u{203c} /efi/EFI/mars/mars.efi failed to verify file\n";
        assert!(signed_files(unreadable, &BTreeSet::new()).is_err());
        let clean = "\u{2713} /efi/EFI/mars/mars.efi is signed\n";
        assert!(
            signed_files(clean, &BTreeSet::new())
                .unwrap()
                .contains("/efi/EFI/mars/mars.efi")
        );
    }

    #[test]
    fn windows_own_files_may_be_unsigned_by_our_keys_and_nothing_else() {
        let report = "\u{2713} /boot/EFI/mars/mars.efi is signed\n\u{2717} /efi/EFI/Microsoft/Boot/bootmgfw.efi is not signed\n";
        let windows = BTreeSet::from(["/efi/efi/microsoft/boot/bootmgfw.efi".to_owned()]);
        assert!(
            signed_files(report, &windows)
                .unwrap()
                .contains("/boot/EFI/mars/mars.efi")
        );
        let ours_unsigned = "\u{2717} /efi/EFI/systemd/systemd-bootx64.efi is not signed\n";
        assert!(signed_files(ours_unsigned, &windows).is_err());
    }

    #[test]
    fn a_used_system_counts_only_what_is_signed() {
        let report = "\u{2713} /efi/EFI/mars/mars.efi is signed\n\u{2717} /efi/EFI/tools/shell.efi is not signed\n";
        let signed = every_signed_file(report);
        assert!(signed.contains("/efi/EFI/mars/mars.efi"));
        assert!(!signed.contains("/efi/EFI/tools/shell.efi"));
        assert!(signed_files(report, &BTreeSet::new()).is_err());
    }
}
