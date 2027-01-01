use std::fs;
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::index::{Index, NodeKind};
use super::names::Spelling;
use super::note::ArchiveNote;
use super::rebuild::{Changes, Compression, Tool};
use crate::modules::helper_ops;
use crate::util::helper::{Helper, HelperError, Reply};
use crate::util::wire_path::wire_path;

const LONG_UNPACK_BYTES: u64 = 32 * 1024 * 1024;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let root = std::env::temp_dir().join(format!("mars-archive-{name}-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(&root).unwrap();
        Scratch(root)
    }

    fn dir(&self, name: &str) -> PathBuf {
        let dir = self.0.join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

fn run(program: &str, args: &[&str], at: &Path) {
    let status = Command::new(program)
        .args(args)
        .current_dir(at)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "{program} {args:?}");
}

fn source_tree(scratch: &Scratch) -> PathBuf {
    let src = scratch.dir("src");
    let dir = src.join("dir");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("a.txt"), b"hello\n").unwrap();
    fs::write(dir.join("name with space.txt"), b"x").unwrap();
    fs::write(dir.join("new\nline.txt"), b"nl").unwrap();
    fs::write(dir.join("ünïcödé.txt"), b"u").unwrap();
    fs::write(dir.join("sub/zeros.bin"), vec![0_u8; 300_000]).unwrap();
    symlink("a.txt", dir.join("ok-link")).unwrap();
    src
}

fn made_archives(scratch: &Scratch) -> Vec<PathBuf> {
    let src = source_tree(scratch);
    let out = scratch.dir("out");
    let at = |name: &str| out.join(name).to_string_lossy().into_owned();
    run("bsdtar", &["-cf", &at("t.tar"), "dir"], &src);
    run("bsdtar", &["-czf", &at("t.tar.gz"), "dir"], &src);
    run("bsdtar", &["-cJf", &at("t.tar.xz"), "dir"], &src);
    run("bsdtar", &["--zstd", "-cf", &at("t.tar.zst"), "dir"], &src);
    run(
        "bsdtar",
        &["--format=iso9660", "-cf", &at("t.iso"), "dir"],
        &src,
    );
    run(
        "bsdtar",
        &["--format=cpio", "-cf", &at("t.cpio"), "dir"],
        &src,
    );
    run("zip", &["-qry", &at("t.zip"), "dir"], &src);
    run(
        "7z",
        &["a", "-bd", "-snl", "-ms=on", &at("t.7z"), "dir"],
        &src,
    );
    [
        "t.tar",
        "t.tar.gz",
        "t.tar.xz",
        "t.tar.zst",
        "t.iso",
        "t.cpio",
        "t.zip",
        "t.7z",
    ]
    .iter()
    .map(|name| out.join(name))
    .collect()
}

async fn called(op: &str, args: Value) -> (Result<Value, HelperError>, Vec<Value>) {
    let mut call = Helper::spawn(helper_ops::program(), Duration::ZERO)
        .unwrap()
        .call(op, args)
        .unwrap();
    let mut notes = Vec::new();
    loop {
        match call.next().await {
            Reply::Note(note) => notes.push(note),
            Reply::Done(done) => return (Ok(done), notes),
            Reply::Failed(failure) => return (Err(HelperError::Failed(failure)), notes),
            Reply::Gone => return (Err(HelperError::Gone), notes),
        }
    }
}

async fn indexed(archive: &Path) -> Index {
    let (done, notes) = called("archives.list", json!({"archive": wire_path(archive)})).await;
    done.unwrap();
    let notes: Vec<ArchiveNote> = notes.into_iter().map(ArchiveNote::read).collect();
    let format = notes
        .last()
        .map(|note| note.format.as_str())
        .unwrap_or_default();
    let mut index = Index::new(format);
    for note in &notes {
        index.add_all(&note.entries);
    }
    index
}

fn failure_code(result: Result<Value, HelperError>) -> String {
    match result {
        Err(HelperError::Failed(failure)) => failure.code,
        other => panic!("expected a failure, got {other:?}"),
    }
}

fn is_iso(archive: &Path) -> bool {
    archive.extension().is_some_and(|suffix| suffix == "iso")
}

#[tokio::test]
async fn every_format_lists_as_folders_with_exact_names() {
    let scratch = Scratch::new("formats");
    for archive in made_archives(&scratch) {
        let index = indexed(&archive).await;
        let named = archive.display();
        assert!(index.is_folder("dir"), "{named}");
        let a = index
            .node("dir/a.txt")
            .unwrap_or_else(|| panic!("{named}: a.txt"));
        assert_eq!((a.kind, a.size), (NodeKind::File, Some(6)), "{named}");
        for name in [
            "dir/name with space.txt",
            "dir/new\nline.txt",
            "dir/ünïcödé.txt",
        ] {
            assert!(index.node(name).is_some(), "{named}: {name:?}");
        }
        let zeros = index.node("dir/sub/zeros.bin").and_then(|node| node.size);
        assert_eq!(zeros, Some(300_000), "{named}");
        if !is_iso(&archive) {
            let link = index.node("dir/ok-link").map(|node| node.kind);
            assert_eq!(link, Some(NodeKind::Link), "{named}");
        }
        assert_eq!(index.skipped, 0, "{named}");
    }
}

#[tokio::test]
async fn zip_names_without_the_utf8_flag_read_as_cp437() {
    let scratch = Scratch::new("cp437");
    let src = scratch.dir("src");
    fs::write(
        src.join(std::ffi::OsStr::from_bytes(b"Gr\x81\xe1e.txt")),
        b"x",
    )
    .unwrap();
    let archive = scratch.0.join("old.zip");
    run(
        "sh",
        &["-c", &format!("zip -q '{}' Gr*", archive.display())],
        &src,
    );
    let index = indexed(&archive).await;
    assert!(index.node("Grüße.txt").is_some());
}

fn evil_tar(scratch: &Scratch) -> PathBuf {
    let src = scratch.dir("evil-src");
    let outside = scratch.dir("outside");
    fs::create_dir_all(src.join("ok")).unwrap();
    fs::write(src.join("ok/fine.txt"), b"x").unwrap();
    fs::write(src.join("escape.txt"), b"x").unwrap();
    fs::write(src.join("pwn.txt"), b"pwn").unwrap();
    symlink(&outside, src.join("link")).unwrap();
    let archive = scratch.0.join("evil.tar");
    let script = format!(
        "bsdtar -cf '{}' -P -s '|^pwn.txt$|link/pwn.txt|' -s '|^escape.txt$|../escape.txt|' link pwn.txt escape.txt ok",
        archive.display()
    );
    run("sh", &["-c", &script], &src);
    archive
}

#[tokio::test]
async fn climbing_names_are_counted_and_nothing_lands_outside() {
    let scratch = Scratch::new("evil");
    let archive = evil_tar(&scratch);
    let index = indexed(&archive).await;
    assert_eq!(index.skipped, 2);
    assert!(index.node("link/pwn.txt").is_none());
    assert!(index.node("ok/fine.txt").is_some());
    let staging = scratch.dir("staging");
    let (done, _) = called(
        "archives.extract",
        json!({"archive": wire_path(&archive), "into": wire_path(&staging)}),
    )
    .await;
    assert_eq!(fs::read_dir(scratch.0.join("outside")).unwrap().count(), 0);
    assert!(!scratch.0.join("escape.txt").exists());
    assert!(
        staging
            .join("link")
            .symlink_metadata()
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(done.unwrap()["refused"], 1);
    assert!(staging.join("ok/fine.txt").exists());
}

#[tokio::test]
async fn picked_entries_land_without_their_parents() {
    let scratch = Scratch::new("picks");
    let archives = made_archives(&scratch);
    for archive in archives.iter().filter(|archive| !is_iso(archive)) {
        let named = archive.file_name().unwrap().to_string_lossy().into_owned();
        let staging = scratch.dir(&format!("staging-{named}"));
        let args = json!({
            "archive": wire_path(archive),
            "into": wire_path(&staging),
            "picks": ["dir/sub", "dir/a.txt"],
            "strip": "dir",
        });
        let (done, _) = called("archives.extract", args).await;
        assert_eq!(done.unwrap()["bytes"], 300_006, "{named}");
        assert_eq!(fs::read(staging.join("a.txt")).unwrap(), b"hello\n");
        assert_eq!(
            fs::metadata(staging.join("sub/zeros.bin")).unwrap().len(),
            300_000
        );
        assert!(!staging.join("dir").exists(), "{named}");
        assert!(!staging.join("ok-link").exists(), "{named}");
    }
}

#[tokio::test]
async fn a_hard_link_picked_without_its_file_lands_with_the_contents() {
    let scratch = Scratch::new("hard-links");
    let src = scratch.dir("src");
    fs::write(src.join("a.txt"), b"hello\n").unwrap();
    for name in ["b.txt", "c.txt"] {
        fs::hard_link(src.join("a.txt"), src.join(name)).unwrap();
    }
    let archive = scratch.0.join("links.tar");
    let at = archive.to_string_lossy().into_owned();
    run("bsdtar", &["-cf", &at, "a.txt", "b.txt", "c.txt"], &src);

    let into = scratch.dir("into");
    let (done, _) = called(
        "archives.extract",
        json!({
            "archive": wire_path(&archive),
            "into": wire_path(&into),
            "picks": ["b.txt", "c.txt"],
        }),
    )
    .await;

    let done = done.unwrap();
    assert_eq!((&done["entries"], &done["refused"]), (&json!(2), &json!(0)));
    assert_eq!(names_in(&into), ["b.txt", "c.txt"]);
    for name in ["b.txt", "c.txt"] {
        assert_eq!(fs::read(into.join(name)).unwrap(), b"hello\n");
    }
}

fn shares(notes: Vec<Value>) -> Vec<f64> {
    notes
        .into_iter()
        .map(|note| ArchiveNote::read(note).fraction)
        .collect()
}

#[tokio::test]
async fn unpacking_notes_the_share_done_and_ends_at_the_whole() {
    let scratch = Scratch::new("unpack-progress");
    for archive in made_archives(&scratch) {
        let named = archive.file_name().unwrap().to_string_lossy().into_owned();
        let staging = scratch.dir(&format!("staging-{named}"));
        let args = json!({"archive": wire_path(&archive), "into": wire_path(&staging)});
        let (done, notes) = called("archives.extract", args).await;
        done.unwrap();
        let shares = shares(notes);
        assert_eq!(shares.last(), Some(&1.0), "{named}: {shares:?}");
        assert!(
            shares.windows(2).all(|pair| pair[0] <= pair[1]),
            "{named}: {shares:?}"
        );
    }
}

#[tokio::test]
async fn a_long_unpack_notes_shares_on_the_way() {
    let scratch = Scratch::new("unpack-long");
    let src = scratch.dir("src");
    let mut noise = fs::File::open("/dev/urandom")
        .unwrap()
        .take(LONG_UNPACK_BYTES);
    io::copy(
        &mut noise,
        &mut fs::File::create(src.join("noise.bin")).unwrap(),
    )
    .unwrap();
    let archive = scratch.0.join("noise.tar.bz2");
    run(
        "bsdtar",
        &["-cjf", &archive.to_string_lossy(), "noise.bin"],
        &src,
    );
    fs::remove_file(src.join("noise.bin")).unwrap();
    let staging = scratch.dir("staging");
    let args = json!({"archive": wire_path(&archive), "into": wire_path(&staging)});

    let (done, notes) = called("archives.extract", args).await;

    done.unwrap();
    let shares = shares(notes);
    assert!(
        shares.iter().any(|share| *share > 0.0 && *share < 1.0),
        "{shares:?}"
    );
    assert_eq!(shares.last(), Some(&1.0), "{shares:?}");
}

#[tokio::test]
async fn unpacking_past_the_limit_stops() {
    let scratch = Scratch::new("bomb");
    let archives = made_archives(&scratch);
    let archive = archives
        .iter()
        .find(|archive| archive.ends_with("t.tar.gz"))
        .unwrap();
    let staging = scratch.dir("staging");
    let args =
        json!({"archive": wire_path(archive), "into": wire_path(&staging), "limit": 100_000});
    let (done, _) = called("archives.extract", args).await;
    assert_eq!(failure_code(done), "bomb");
}

#[tokio::test]
async fn encrypted_entries_need_the_password() {
    let scratch = Scratch::new("encrypted");
    let src = source_tree(&scratch);
    let archive = scratch.0.join("enc.zip");
    run(
        "zip",
        &[
            "-q",
            "-P",
            "secret",
            &archive.to_string_lossy(),
            "dir/a.txt",
        ],
        &src,
    );
    let index = indexed(&archive).await;
    assert!(index.encrypted);
    let staging = scratch.dir("staging");
    let args = |password: Option<&str>| json!({"archive": wire_path(&archive), "into": wire_path(&staging), "password": password});
    let (without, _) = called("archives.extract", args(None)).await;
    assert_eq!(failure_code(without), "encrypted");
    let (wrong, _) = called("archives.extract", args(Some("wrong"))).await;
    assert_eq!(failure_code(wrong), "encrypted");
    let (right, _) = called("archives.extract", args(Some("secret"))).await;
    right.unwrap();
    assert_eq!(fs::read(staging.join("dir/a.txt")).unwrap(), b"hello\n");
}

fn seven_zipped(scratch: &Scratch, src: &Path, name: &str, switches: &[&str]) -> PathBuf {
    let archive = scratch.0.join(name);
    let mut args = vec!["a", "-bd", "-psecret"];
    args.extend_from_slice(switches);
    let at = archive.to_string_lossy().into_owned();
    args.extend([at.as_str(), "dir/a.txt", "dir/sub"]);
    run("7z", &args, src);
    archive
}

#[tokio::test]
async fn encrypted_7z_lists_and_unpacks_through_the_7z_tool() {
    let scratch = Scratch::new("encrypted-7z");
    let src = source_tree(&scratch);
    for (name, switches) in [("content.7z", &[][..]), ("headers.7z", &["-mhe=on"][..])] {
        let archive = seven_zipped(&scratch, &src, name, switches);
        let listing = |password: Option<&str>| {
            called(
                "archives.list",
                json!({"archive": wire_path(&archive), "password": password}),
            )
        };
        if name == "headers.7z" {
            assert_eq!(failure_code(listing(None).await.0), "encrypted");
            assert_eq!(failure_code(listing(Some("wrong")).await.0), "encrypted");
        }
        let (done, notes) = listing(Some("secret")).await;
        done.unwrap();
        let notes: Vec<ArchiveNote> = notes.into_iter().map(ArchiveNote::read).collect();
        let names: Vec<&str> = notes
            .iter()
            .flat_map(|note| &note.entries)
            .filter_map(|entry| entry[0].as_str())
            .collect();
        assert!(names.contains(&"dir/a.txt"), "{name}: {names:?}");
        assert!(names.contains(&"dir/sub/zeros.bin"), "{name}: {names:?}");

        let staging = scratch.dir(&format!("staging-{name}"));
        let args = |password: Option<&str>| {
            json!({
                "archive": wire_path(&archive),
                "into": wire_path(&staging),
                "picks": ["dir/a.txt"],
                "strip": "dir",
                "limit": 1_000_000,
                "password": password,
            })
        };
        let (without, _) = called("archives.extract", args(None)).await;
        assert_eq!(failure_code(without), "encrypted", "{name}");
        let (wrong, _) = called("archives.extract", args(Some("wrong"))).await;
        assert_eq!(failure_code(wrong), "encrypted", "{name}");
        let (right, notes) = called("archives.extract", args(Some("secret"))).await;
        right.unwrap();
        assert_eq!(shares(notes).last(), Some(&1.0), "{name}");
        let mut landed: Vec<String> = fs::read_dir(&staging)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        landed.sort();
        assert_eq!(landed, ["a.txt"], "{name}");
        assert_eq!(fs::read(staging.join("a.txt")).unwrap(), b"hello\n");

        let tiny = called(
            "archives.extract",
            json!({"archive": wire_path(&archive), "into": wire_path(&scratch.dir(&format!("bomb-{name}"))),
                   "limit": 1_000, "password": "secret"}),
        )
        .await
        .0;
        assert_eq!(failure_code(tiny), "bomb", "{name}");
    }
}

#[test]
fn only_regular_files_browse_as_archives() {
    let scratch = Scratch::new("fifo");
    let fifo = scratch.0.join("x.zip");
    run("mkfifo", &[&fifo.to_string_lossy()], &scratch.0);
    let real = scratch.0.join("y.zip");
    fs::write(&real, b"PK").unwrap();
    let mime = super::super::mime::MimeDb::from_folders(vec![PathBuf::from("/usr/share/mime")]);
    let thumbs = super::super::thumbs::ThumbnailCache::shared();
    let readers = super::super::listing::Readers {
        mime: &mime,
        thumbs: &thumbs,
    };
    assert_ne!(
        readers
            .entry(&scratch.0, std::ffi::OsStr::new("x.zip"))
            .unwrap()
            .contents,
        super::super::listing::Contents::Archive
    );
    assert_eq!(
        readers
            .entry(&scratch.0, std::ffi::OsStr::new("y.zip"))
            .unwrap()
            .contents,
        super::super::listing::Contents::Archive
    );
}

#[tokio::test]
async fn listings_say_which_tool_rewrites_them_from_the_filters_read() {
    let scratch = Scratch::new("writers");
    let expected = [
        Some(Tool::Tar(Compression::None)),
        Some(Tool::Tar(Compression::Gzip)),
        Some(Tool::Tar(Compression::Xz)),
        Some(Tool::Tar(Compression::Zstd)),
        None,
        None,
        Some(Tool::SevenZip),
        Some(Tool::SevenZip),
    ];
    for (archive, wanted) in made_archives(&scratch).iter().zip(expected) {
        let (done, _) = called("archives.list", json!({"archive": wire_path(archive)})).await;
        assert_eq!(
            Tool::listed_in(&done.unwrap()),
            wanted,
            "{}",
            archive.display()
        );
    }
    let more = Scratch::new("writers-more");
    let src = source_tree(&more);
    let uuencoded = more.0.join("u.tar.gz");
    run(
        "bsdtar",
        &["--uuencode", "-cf", &uuencoded.to_string_lossy(), "dir"],
        &src,
    );
    let (done, _) = called("archives.list", json!({"archive": wire_path(&uuencoded)})).await;
    assert_eq!(Tool::listed_in(&done.unwrap()), None);
    let headers = seven_zipped(&more, &src, "headers.7z", &["-mhe=on"]);
    let (done, _) = called(
        "archives.list",
        json!({"archive": wire_path(&headers), "password": "secret"}),
    )
    .await;
    let done = done.unwrap();
    assert_eq!(Tool::listed_in(&done), Some(Tool::SevenZip));
    assert_eq!(done["header_encrypted"], json!(true));
    for (name, wanted) in [
        ("app.apk", None),
        ("lib.JAR", None),
        ("add-on.xpi", None),
        ("app.ipa", None),
        ("bundle.aab", None),
        ("comic.cbz", Some(Tool::SevenZip)),
        ("book.epub", Some(Tool::SevenZip)),
    ] {
        let package = more.0.join(name);
        run(
            "bsdtar",
            &["--format=zip", "-cf", &package.to_string_lossy(), "dir"],
            &src,
        );
        let (done, _) = called("archives.list", json!({"archive": wire_path(&package)})).await;
        assert_eq!(Tool::listed_in(&done.unwrap()), wanted, "{name}");
    }
}

#[test]
fn the_name_check_after_a_rebuild_finds_what_the_tool_missed() {
    let present: std::collections::HashSet<String> = ["keep.txt", "dir", "dir/x.txt", "new"]
        .iter()
        .map(ToString::to_string)
        .collect();
    let removing = |name: &str| Changes {
        removes: vec![name.to_string()],
        ..Changes::default()
    };
    assert_eq!(removing("gone.txt").missed(&present), None);
    assert_eq!(removing("dir/x.txt").missed(&present), Some("dir/x.txt"));
    assert_eq!(removing("dir").missed(&present), Some("dir"));
    let replacing = Changes {
        removes: vec!["dir/x.txt".into()],
        adds: vec!["dir".into()],
        ..Changes::default()
    };
    assert_eq!(replacing.missed(&present), None);
    let renaming = |from: &str, to: &str| Changes {
        renames: vec![(from.to_string(), to.to_string())],
        ..Changes::default()
    };
    assert_eq!(renaming("old", "new").missed(&present), None);
    assert_eq!(
        renaming("keep.txt", "kept.txt").missed(&present),
        Some("keep.txt")
    );
    assert_eq!(renaming("old", "other").missed(&present), Some("other"));
}

#[test]
fn an_edit_reaches_a_name_only_when_every_name_below_is_spelled_as_the_tool_matches() {
    let mut index = Index::new("GNU tar format");
    index.add_all(&[
        json!(["./dir/", "folder", null, 0, false]),
        json!(["./dir/a.txt", "file", 1, 0, false]),
        json!(["/abs.txt", "file", 1, 0, false]),
        json!(["odd//b.txt", "file", 1, 0, false]),
        json!(["plain.txt", "file", 1, 0, false]),
    ]);
    let tar = Tool::Tar(Compression::Gzip);
    assert_eq!(index.spelling_under("plain.txt"), Some(Spelling::AsShown));
    assert_eq!(index.spelling_under("dir"), Some(Spelling::Led));
    assert!(tar.matches_names(Spelling::Led));
    assert!(!Tool::SevenZip.matches_names(Spelling::Led));
    assert_eq!(index.spelling_under("abs.txt"), Some(Spelling::Led));
    assert_eq!(index.spelling_under("odd"), Some(Spelling::Altered));
    assert!(!tar.matches_names(Spelling::Altered));
    assert_eq!(index.spelling_under("missing"), None);
}

#[tokio::test]
async fn an_encrypted_7z_counts_every_file_against_one_limit_and_keeps_absolute_links() {
    let scratch = Scratch::new("encrypted-7z-whole");
    let src = scratch.dir("src");
    fs::create_dir_all(src.join("top")).unwrap();
    for name in ["one", "two", "three"] {
        fs::write(src.join("top").join(name), vec![b'x'; 400]).unwrap();
    }
    symlink("/etc", src.join("top/abs")).unwrap();
    symlink("one", src.join("top/rel")).unwrap();
    let archive = scratch.0.join("links.7z");
    run(
        "7z",
        &[
            "a",
            "-bd",
            "-bso0",
            "-psecret",
            "-mhe=on",
            "-snl",
            &archive.to_string_lossy(),
            "top",
        ],
        &src,
    );
    let extract = |into: &Path, limit: u64| {
        called(
            "archives.extract",
            json!({"archive": wire_path(&archive), "into": wire_path(into),
                   "limit": limit, "password": "secret"}),
        )
    };
    let small = scratch.dir("small");
    assert_eq!(failure_code(extract(&small, 1_000).await.0), "bomb");
    assert_eq!(
        fs::read_dir(&small).unwrap().count(),
        0,
        "nothing is left behind"
    );

    let into = scratch.dir("whole");
    extract(&into, 1_000_000).await.0.unwrap();
    assert_eq!(
        fs::read_link(into.join("top/abs")).unwrap(),
        Path::new("/etc")
    );
    assert_eq!(
        fs::read_link(into.join("top/rel")).unwrap(),
        Path::new("one")
    );
    assert_eq!(names_in(&into), ["top"]);
}

#[tokio::test]
async fn a_failed_7z_extraction_leaves_no_work_folder() {
    let scratch = Scratch::new("encrypted-7z-wrong");
    let src = source_tree(&scratch);
    let archive = seven_zipped(&scratch, &src, "content.7z", &[]);
    let into = scratch.dir("into");
    let (wrong, _) = called(
        "archives.extract",
        json!({"archive": wire_path(&archive), "into": wire_path(&into),
               "limit": 1_000_000, "password": "wrong"}),
    )
    .await;
    assert_eq!(failure_code(wrong), "encrypted");
    assert_eq!(fs::read_dir(&into).unwrap().count(), 0);
}

#[tokio::test]
async fn a_picked_hard_link_whose_file_the_archive_lacks_is_told_apart_from_a_refused_entry() {
    let scratch = Scratch::new("lost-link");
    let src = scratch.dir("src");
    fs::write(src.join("a.txt"), b"hello\n").unwrap();
    fs::hard_link(src.join("a.txt"), src.join("b.txt")).unwrap();
    run("bsdtar", &["-cf", "both.tar", "a.txt", "b.txt"], &src);
    let args = ["-cf", "link.tar", "--exclude", "a.txt", "@both.tar"];
    run("bsdtar", &args, &src);

    let into = scratch.dir("into");
    let (done, _) = called(
        "archives.extract",
        json!({
            "archive": wire_path(&src.join("link.tar")),
            "into": wire_path(&into),
            "picks": ["b.txt"],
        }),
    )
    .await;

    let done = done.unwrap();
    assert_eq!(
        (&done["lost_links"], &done["refused"]),
        (&json!(1), &json!(0))
    );
    assert!(names_in(&into).is_empty());
}

#[tokio::test]
async fn an_encrypted_7z_may_hold_a_folder_named_like_the_work_folder() {
    let scratch = Scratch::new("encrypted-7z-unpacking");
    let src = scratch.dir("src");
    for folder in [".unpacking", "top"] {
        fs::create_dir_all(src.join(folder)).unwrap();
        fs::write(src.join(folder).join("a.txt"), folder).unwrap();
    }
    let archive = scratch.0.join("named.7z");
    let at = archive.to_string_lossy().into_owned();
    let args = [
        "a",
        "-bd",
        "-bso0",
        "-psecret",
        at.as_str(),
        ".unpacking",
        "top",
    ];
    run("7z", &args, &src);

    let into = scratch.dir("into");
    let (done, _) = called(
        "archives.extract",
        json!({"archive": wire_path(&archive), "into": wire_path(&into),
               "limit": 1_000_000, "password": "secret"}),
    )
    .await;

    done.unwrap();
    assert_eq!(names_in(&into), [".unpacking", "top"]);
    for folder in [".unpacking", "top"] {
        assert_eq!(
            fs::read_to_string(into.join(folder).join("a.txt")).unwrap(),
            folder
        );
    }
}

#[tokio::test]
async fn a_dropped_reading_stops_its_reader() {
    let helper = Helper::spawn(helper_ops::program(), Duration::ZERO).unwrap();
    let pid = helper.pid();
    let mut call = helper.call("test.echo", json!({})).unwrap();
    assert!(matches!(call.next().await, Reply::Note(_)));
    let mut steps = tokio::task::JoinSet::new();
    let reading = super::Reading {
        step: steps.spawn(async move { call.answer().await.is_ok() }),
        _reader: Some(super::StopsOnDrop(helper)),
    };
    drop(reading);
    let gone_by = std::time::Instant::now() + Duration::from_secs(2);
    while Path::new(&format!("/proc/{pid}")).exists() {
        assert!(std::time::Instant::now() < gone_by, "the reader still runs");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn unpacking(path: PathBuf, copies: &super::unpack::CopyRoots) -> super::unpack::Unpacking {
    super::unpack::Unpacking {
        path,
        copies: copies.clone(),
        declared_size: None,
        password: None,
        most: None,
    }
}

fn system_mime() -> Arc<super::super::mime::MimeDb> {
    Arc::new(super::super::mime::MimeDb::from_folders(vec![
        PathBuf::from("/usr/share/mime"),
    ]))
}

#[tokio::test]
async fn unpacks_of_one_entry_at_once_each_get_the_whole_file_and_leave_no_staging() {
    let scratch = Scratch::new("unpack-twice");
    let archive = made_archives(&scratch)
        .into_iter()
        .find(|archive| archive.to_string_lossy().ends_with(".tar.gz"))
        .unwrap();
    let copies = super::unpack::CopyRoots::under(&scratch.dir("memory"), &scratch.dir("disk"));
    let mime = system_mime();
    let entry = archive.join("dir/sub/zeros.bin");
    let (first, second) = tokio::join!(
        super::unpack::unpacked(unpacking(entry.clone(), &copies), Arc::clone(&mime)),
        super::unpack::unpacked(unpacking(entry.clone(), &copies), Arc::clone(&mime)),
    );
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_eq!(first.path, second.path);
    assert_eq!(first.folder, second.folder);
    assert_eq!(first.archive, archive);
    assert_eq!(fs::metadata(&first.path).unwrap().len(), 300_000);
    let run = first.folder.parent().unwrap();
    let mut left: Vec<String> = fs::read_dir(run)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    let copy = first.folder.file_name().unwrap().to_string_lossy();
    assert_eq!(left, [copy.as_ref(), "lock"], "only the copy folder stays");

    let climbing = PathBuf::from(format!("{}/../../etc/passwd", archive.display()));
    let refused = super::unpack::unpacked(unpacking(climbing, &copies), mime).await;
    assert_eq!(refused.unwrap_err().code, "not_found");
}

#[tokio::test]
async fn an_entry_past_the_memory_cap_is_unpacked_again_on_disk_whatever_the_index_said() {
    let scratch = Scratch::new("unpack-memory-cap");
    let archive = made_archives(&scratch)
        .into_iter()
        .find(|archive| archive.to_string_lossy().ends_with(".tar.gz"))
        .unwrap();
    let (memory, disk) = (scratch.dir("memory"), scratch.dir("disk"));
    let copies = super::unpack::CopyRoots::with_memory_cap(&memory, &disk, 1_000);
    let entry = archive.join("dir/sub/zeros.bin");
    let lying = super::unpack::Unpacking {
        declared_size: Some(10),
        ..unpacking(entry.clone(), &copies)
    };

    let copied = super::unpack::unpacked(lying, system_mime()).await.unwrap();

    assert!(copied.path.starts_with(&disk), "{}", copied.path.display());
    assert_eq!(fs::metadata(&copied.path).unwrap().len(), 300_000);

    let previewed = super::unpack::Unpacking {
        declared_size: Some(10),
        most: Some(1_000),
        ..unpacking(
            entry,
            &super::unpack::CopyRoots::with_memory_cap(&memory, &disk, 500),
        )
    };
    let refused = super::unpack::unpacked(previewed, system_mime()).await;
    assert_eq!(refused.unwrap_err().code, "too_big");
}

fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn an_entry_that_went_past_memory_leaves_nothing_there_and_is_found_on_disk_next_time() {
    let scratch = Scratch::new("unpack-past-memory-again");
    let archive = made_archives(&scratch)
        .into_iter()
        .find(|archive| archive.to_string_lossy().ends_with(".tar.gz"))
        .unwrap();
    let (memory, disk) = (scratch.dir("memory"), scratch.dir("disk"));
    let copies = super::unpack::CopyRoots::with_memory_cap(&memory, &disk, 1_000);
    let lying = || super::unpack::Unpacking {
        declared_size: Some(10),
        ..unpacking(archive.join("dir/sub/zeros.bin"), &copies)
    };
    let memory_run = copies.for_size(Some(10)).folder().unwrap();

    let first = super::unpack::unpacked(lying(), system_mime())
        .await
        .unwrap();
    assert_eq!(
        names_in(&memory_run),
        ["lock"],
        "no empty copy folder in memory"
    );
    fs::set_permissions(&archive, fs::Permissions::from_mode(0o000)).unwrap();

    let again = super::unpack::unpacked(lying(), system_mime())
        .await
        .unwrap();
    assert_eq!(again.path, first.path);
    assert!(again.path.starts_with(&disk));
    assert_eq!(
        names_in(&memory_run),
        ["lock"],
        "nothing unpacked into memory again"
    );
}

#[tokio::test]
async fn an_unpack_meant_for_memory_lands_on_disk_when_memory_cant_be_claimed() {
    let scratch = Scratch::new("unpack-no-memory");
    let archive = made_archives(&scratch)
        .into_iter()
        .find(|archive| archive.to_string_lossy().ends_with(".tar.gz"))
        .unwrap();
    let memory = scratch.0.join("memory");
    fs::write(&memory, "not a folder").unwrap();
    let disk = scratch.dir("disk");
    let copies = super::unpack::CopyRoots::under(&memory, &disk);
    let small = super::unpack::Unpacking {
        declared_size: Some(300_000),
        ..unpacking(archive.join("dir/sub/zeros.bin"), &copies)
    };

    let copied = super::unpack::unpacked(small, system_mime()).await.unwrap();

    assert!(copied.path.starts_with(&disk), "{}", copied.path.display());
    assert_eq!(fs::metadata(&copied.path).unwrap().len(), 300_000);
}
