#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;
use std::sync::atomic::AtomicBool;

use mars_image_writer::MANIFEST;
use mars_image_writer::MediumChecked;
use mars_image_writer::MediumError;
use mars_image_writer::Progress;
use tempfile::TempDir;

const ROOT_IMAGE: &str = "mars-image/root.sfs";
const PACKAGE: &str = "mars-image/store/linux.pkg.tar.zst";
const LIVE_SYSTEM: &str = "arch/x86_64/airootfs.sfs";

struct Medium {
    dir: TempDir,
    release_key: String,
}

impl Medium {
    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn check(&self) -> Result<MediumChecked, MediumError> {
        self.check_with_key(&self.release_key)
    }

    fn check_with_key(&self, release_key: &str) -> Result<MediumChecked, MediumError> {
        mars_image_writer::verify_medium(
            self.root(),
            release_key,
            &AtomicBool::new(false),
            &mut |_| {},
        )
    }
}

struct KeyPair {
    secret: PathBuf,
    public: PathBuf,
}

impl KeyPair {
    fn generate(dir: &Path, name: &str) -> Self {
        let secret = dir.join(format!("{name}.key"));
        let public = dir.join(format!("{name}.pub"));
        let status = Command::new("/usr/bin/minisign")
            .args(["-G", "-E", "-W", "-f", "-p"])
            .arg(&public)
            .arg("-s")
            .arg(&secret)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
        Self { secret, public }
    }

    fn release_key(&self) -> String {
        fs::read_to_string(&self.public)
            .unwrap()
            .lines()
            .rfind(|line| !line.trim().is_empty())
            .unwrap()
            .to_owned()
    }
}

fn signed_medium() -> Medium {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let keys_dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let files: [(&str, Vec<u8>); 3] = [
        (
            ROOT_IMAGE,
            (0..3_000_000_u32)
                .map(|value| value.to_le_bytes()[1])
                .collect(),
        ),
        (PACKAGE, b"package".repeat(1000)),
        (LIVE_SYSTEM, vec![7; 70_000]),
    ];
    for (relative, contents) in &files {
        let path = dir.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let keys = KeyPair::generate(keys_dir.path(), "release");
    let listed = [PathBuf::from("mars-image"), PathBuf::from(LIVE_SYSTEM)];
    mars_image_writer::write_manifest(dir.path(), &listed, &keys.secret, &keys.public).unwrap();
    Medium {
        dir,
        release_key: keys.release_key(),
    }
}

fn flip_byte(path: &Path, offset: usize) {
    let mut contents = fs::read(path).unwrap();
    contents[offset] ^= 1;
    fs::write(path, contents).unwrap();
}

#[test]
fn a_signed_medium_checks_out_with_progress_to_the_end() {
    let medium = signed_medium();
    let mut last: Option<Progress> = None;

    let checked = mars_image_writer::verify_medium(
        medium.root(),
        &medium.release_key,
        &AtomicBool::new(false),
        &mut |progress| last = Some(progress),
    )
    .unwrap();

    assert_eq!(checked.files, 3);
    assert_eq!(checked.bytes, 3_000_000 + 7000 + 70_000);
    assert_eq!(last.unwrap().done_bytes, checked.bytes);
}

#[test]
fn a_flipped_byte_names_the_damaged_file() {
    let medium = signed_medium();
    flip_byte(&medium.root().join(ROOT_IMAGE), 2_000_000);

    let outcome = medium.check();

    assert!(matches!(outcome, Err(MediumError::Damaged { path }) if path == Path::new(ROOT_IMAGE)));
}

#[test]
fn the_live_system_is_checked_too() {
    let medium = signed_medium();
    flip_byte(&medium.root().join(LIVE_SYSTEM), 10);

    let outcome = medium.check();

    assert!(
        matches!(outcome, Err(MediumError::Damaged { path }) if path == Path::new(LIVE_SYSTEM))
    );
}

#[test]
fn a_missing_file_is_named() {
    let medium = signed_medium();
    fs::remove_file(medium.root().join(PACKAGE)).unwrap();

    let outcome = medium.check();

    assert!(matches!(outcome, Err(MediumError::Missing { path }) if path == Path::new(PACKAGE)));
}

#[test]
fn a_cut_short_file_is_named_before_any_hashing() {
    let medium = signed_medium();
    let image = medium.root().join(ROOT_IMAGE);
    let contents = fs::read(&image).unwrap();
    fs::write(&image, &contents[..contents.len() - 1]).unwrap();

    let outcome = medium.check();

    assert!(matches!(
        outcome,
        Err(MediumError::WrongSize { path, expected: 3_000_000, found: 2_999_999 })
            if path == Path::new(ROOT_IMAGE)
    ));
}

#[test]
fn a_changed_manifest_fails_its_signature() {
    let medium = signed_medium();
    let manifest = medium.root().join(MANIFEST);
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, text.replace(" 70000 ", " 70001 ")).unwrap();

    let outcome = medium.check();

    assert!(matches!(outcome, Err(MediumError::BadSignature)));
}

#[test]
fn a_medium_signed_with_another_key_is_refused() {
    let medium = signed_medium();
    let keys_dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let other_key = KeyPair::generate(keys_dir.path(), "other").release_key();

    let outcome = medium.check_with_key(&other_key);

    assert!(matches!(outcome, Err(MediumError::BadSignature)));
}

#[test]
fn a_cancelled_check_stops() {
    let medium = signed_medium();

    let outcome = mars_image_writer::verify_medium(
        medium.root(),
        &medium.release_key,
        &AtomicBool::new(true),
        &mut |_| {},
    );

    assert!(matches!(outcome, Err(MediumError::Cancelled)));
}
