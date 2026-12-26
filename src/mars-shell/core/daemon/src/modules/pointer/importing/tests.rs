use std::env;
use std::fs;
use std::os::unix::fs as unix_fs;
use std::path::PathBuf;
use std::process::Command;

use super::{ImportError, stage};
use crate::modules::pointer::building;
use crate::util;

struct Fixture {
    folder: PathBuf,
    source: PathBuf,
    target: PathBuf,
}

fn arrow() -> Vec<u8> {
    let words: [u32; 17] = [
        u32::from_le_bytes(*b"Xcur"),
        16,
        0x0001_0000,
        1,
        0xfffd_0002,
        24,
        28,
        36,
        0xfffd_0002,
        24,
        1,
        1,
        1,
        0,
        0,
        0,
        0xff00_0000,
    ];
    words.into_iter().flat_map(u32::to_le_bytes).collect()
}

impl Fixture {
    fn new() -> Fixture {
        let folder = env::temp_dir().join(format!("mars-pointer-import-{}", util::random_hex()));
        fs::create_dir(&folder).unwrap();
        let source = folder.join("source");
        let target = folder.join("target");
        fs::create_dir_all(source.join("Theme/cursors")).unwrap();
        fs::write(source.join("Theme/cursors/left_ptr"), arrow()).unwrap();
        fs::create_dir(&target).unwrap();
        Fixture {
            folder,
            source,
            target,
        }
    }

    async fn staged(&self, options: &[&str]) -> Result<String, ImportError> {
        let archive = self.folder.join("pointer.download");
        let made = Command::new("bsdtar")
            .current_dir(&self.source)
            .args(["-cf"])
            .arg(&archive)
            .args(options)
            .arg(".")
            .status()
            .unwrap();
        assert!(made.success());
        stage(&archive, &self.target).await
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.folder).unwrap();
    }
}

#[tokio::test]
async fn zip_and_compressed_tar_keep_only_pointer_files_and_the_name() {
    for options in [&["--format", "zip"][..], &["-z"], &["-J"], &["--zstd"]] {
        let fixture = Fixture::new();
        let source = fixture.source.join("Theme");
        fs::write(
            source.join("index.theme"),
            "[Icon Theme]\nName=Bright Pink\nInherits=Other\n",
        )
        .unwrap();
        fs::write(source.join("install.sh"), "ignored").unwrap();
        fs::create_dir(source.join("cursors_scalable")).unwrap();
        unix_fs::symlink("move", source.join("cursors_scalable/dnd-move")).unwrap();
        unix_fs::symlink("./left_ptr", source.join("cursors/default")).unwrap();
        unix_fs::symlink("default", source.join("cursors/arrow")).unwrap();
        assert_eq!(fixture.staged(options).await.unwrap(), "Bright Pink");
        assert_eq!(
            fs::read(fixture.target.join("cursors/arrow")).unwrap(),
            arrow()
        );
        assert_eq!(
            fs::read_to_string(fixture.target.join("index.theme")).unwrap(),
            "[Icon Theme]\nName=Bright Pink\n"
        );
        assert!(!fixture.target.join("install.sh").exists());
        assert!(!fixture.target.join("cursors_scalable").exists());
        assert!(building::largest_png(&fixture.target.join("cursors/default")).is_ok());
    }
}

#[tokio::test]
async fn an_unlabelled_theme_uses_its_folder_name() {
    let fixture = Fixture::new();
    assert_eq!(fixture.staged(&[]).await.unwrap(), "Theme");
}

#[tokio::test]
async fn ambiguous_and_incomplete_themes_are_refused() {
    let several = Fixture::new();
    fs::create_dir_all(several.source.join("Other/cursors")).unwrap();
    fs::write(several.source.join("Other/cursors/default"), arrow()).unwrap();
    assert!(
        several
            .staged(&[])
            .await
            .unwrap_err()
            .to_string()
            .contains("only one")
    );
    let incomplete = Fixture::new();
    fs::rename(
        incomplete.source.join("Theme/cursors/left_ptr"),
        incomplete.source.join("Theme/cursors/hand2"),
    )
    .unwrap();
    assert!(
        incomplete
            .staged(&[])
            .await
            .unwrap_err()
            .to_string()
            .contains("arrow")
    );
}

#[tokio::test]
async fn no_links_can_leave_the_theme_or_point_to_a_missing_shape() {
    for target in ["../elsewhere", "/etc/passwd", "default", "missing"] {
        let fixture = Fixture::new();
        unix_fs::symlink(target, fixture.source.join("Theme/cursors/default")).unwrap();
        assert!(
            fixture
                .staged(&[])
                .await
                .unwrap_err()
                .to_string()
                .contains("link")
        );
        assert!(!fixture.target.join("index.theme").exists());
    }
}

#[tokio::test]
async fn duplicate_and_traversing_entries_never_overwrite_another_file() {
    for replacement in ["./Theme/cursors/left_ptr", "../outside"] {
        let fixture = Fixture::new();
        let outside = fixture.folder.join("outside");
        fs::write(&outside, "unchanged").unwrap();
        fs::write(fixture.source.join("extra"), arrow()).unwrap();
        let rule = format!("|^./extra$|{replacement}|");
        assert!(fixture.staged(&["-P", "-s", &rule]).await.is_err());
        assert_eq!(fs::read_to_string(outside).unwrap(), "unchanged");
    }
}

#[tokio::test]
async fn malformed_shapes_and_oversized_files_are_refused() {
    let fixture = Fixture::new();
    fs::write(fixture.source.join("Theme/cursors/left_ptr"), b"Xcur").unwrap();
    assert!(
        fixture
            .staged(&[])
            .await
            .unwrap_err()
            .to_string()
            .contains("Xcursor")
    );
    let large = Fixture::new();
    let file = large.source.join("Theme/cursors/left_ptr");
    fs::File::create(file)
        .unwrap()
        .set_len(building::MAX_SHAPE_BYTES + 1)
        .unwrap();
    assert!(
        large
            .staged(&["-z"])
            .await
            .unwrap_err()
            .to_string()
            .contains("too large")
    );
}
