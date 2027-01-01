use super::extraction::links_restored;
use super::listing::{entry_of, utc_ms};
use super::progress::Percents;
use super::running::{bytes_under, judged};
use super::*;
use serde_json::json;

use crate::util::wire_path::wire_path;

#[test]
fn progress_is_the_last_whole_percent_even_split_across_reads() {
    let mut percents = Percents::default();
    assert_eq!(percents.last_in(b"  0% \x08\x08\x08\x08 1"), Some(0));
    assert_eq!(percents.last_in(b"2% 1 - a.bin\x08\x08  5"), Some(12));
    assert_eq!(percents.last_in(b"3% 1\x08\x08"), Some(53));
    assert_eq!(percents.last_in(b" 0M Scan ../\x08\x08"), None);
}

#[test]
fn only_the_first_word_of_an_update_is_its_percent() {
    let mut percents = Percents::default();
    assert_eq!(percents.last_in(b" 40% 3 - 50% off.pdf\x08\x08"), Some(40));
    assert_eq!(percents.last_in(b"    \x08\x08 7 - 100%.txt\x08"), None);
    assert_eq!(percents.last_in(b"\r 41%\r"), Some(41));
}

#[test]
fn a_folder_that_cant_be_read_is_skipped_and_the_rest_still_counted() {
    use std::os::unix::fs::PermissionsExt;

    let root = std::env::temp_dir().join(format!("mars-7z-measure-{}", std::process::id()));
    let shut = [root.join("a-shut"), root.join("z-shut")];
    fs::create_dir_all(&shut[0]).unwrap();
    for at in ["b", "c/d"] {
        fs::create_dir_all(root.join(at)).unwrap();
    }
    for (name, bytes) in [
        ("b/one", 100),
        ("c/d/two", 20),
        ("three", 3),
        ("a-shut/x", 7),
    ] {
        fs::write(root.join(name), vec![0_u8; bytes]).unwrap();
    }
    fs::create_dir_all(&shut[1]).unwrap();
    for folder in &shut {
        fs::set_permissions(folder, fs::Permissions::from_mode(0o000)).unwrap();
    }
    let unpacking = root.join(WORK_FOLDER);

    let counted = bytes_under(&root);
    let restored = links_restored(&root.join("gone"), &unpacking);
    let restored_with_a_shut_folder = links_restored(&root, &unpacking);

    for folder in &shut {
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).unwrap();
    }
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(counted, 123);
    assert!(restored.is_ok());
    assert!(restored_with_a_shut_folder.is_ok());
}

#[test]
fn a_full_disk_is_told_apart_from_an_archive_that_cant_be_read() {
    use std::os::unix::process::ExitStatusExt;
    use std::process::{ExitStatus, Output};

    let code_of = |stderr: &str| {
        let failed = Output {
            status: ExitStatus::from_raw(2 << 8),
            stdout: Vec::new(),
            stderr: stderr.into(),
        };
        judged(failed).unwrap_err().code
    };

    assert_eq!(
        code_of("ERROR: Can not open output file : No space left on device : a.bin\n"),
        "no_space"
    );
    assert_eq!(code_of("ERROR: Data Error : a.bin\n"), "unreadable");
    assert_eq!(code_of("ERROR: Wrong password : a.bin\n"), "encrypted");
}

#[test]
fn listing_times_are_read_as_utc() {
    assert_eq!(utc_ms("1970-01-01 00:00:00"), Some(0));
    assert_eq!(
        utc_ms("2026-11-23 17:26:48.7798912"),
        Some(1_795_454_808_779)
    );
}

#[test]
fn blocks_become_wire_entries() {
    let block = "Path = d/b.txt\nSize = 5\nPacked Size = \nModified = 1970-01-01 00:00:01\nAttributes = A -rw-r--r--\nCRC = \nEncrypted = +";
    assert_eq!(
        entry_of(block),
        Some(json!([
            wire_path(Path::new("d/b.txt")),
            "file",
            5,
            1_000,
            true
        ]))
    );
    let folder = "Path = d\nSize = 0\nAttributes = D drwxr-xr-x\nEncrypted = -";
    assert_eq!(entry_of(folder).unwrap()[1], "folder");
}
