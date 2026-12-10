use std::collections::BTreeSet;

const SIGNED_MARK: &str = "\u{2713} ";
const SIGNED_SUFFIX: &str = " is signed";
const FAILURE_MARKS: [&str; 2] = ["\u{2717}", "\u{203c}"];

pub fn signed_files(sbctl_verify: &str) -> Result<BTreeSet<String>, String> {
    let mut signed = BTreeSet::new();
    for line in sbctl_verify.lines().map(str::trim) {
        if FAILURE_MARKS.iter().any(|mark| line.starts_with(mark)) {
            return Err(line.to_owned());
        }
        if let Some(path) = line
            .strip_prefix(SIGNED_MARK)
            .and_then(|rest| rest.strip_suffix(SIGNED_SUFFIX))
        {
            signed.insert(path.to_owned());
        }
    }
    Ok(signed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_unsigned_or_unreadable_file_fails() {
        let report = "Verifying file database and EFI images in /efi...\n\u{2713} /efi/EFI/mars/mars.efi is signed\n\u{2717} /efi/EFI/BOOT/BOOTX64.EFI is not signed\n";
        assert_eq!(
            signed_files(report),
            Err("\u{2717} /efi/EFI/BOOT/BOOTX64.EFI is not signed".to_owned())
        );
        let unreadable = "\u{203c} /efi/EFI/mars/mars.efi failed to verify file\n";
        assert!(signed_files(unreadable).is_err());
        let clean = "\u{2713} /efi/EFI/mars/mars.efi is signed\n";
        assert!(
            signed_files(clean)
                .unwrap()
                .contains("/efi/EFI/mars/mars.efi")
        );
    }
}
