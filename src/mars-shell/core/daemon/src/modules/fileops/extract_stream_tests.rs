use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::extract_tests::{asked, extract, names, never_asked, ran};
use super::job::{Answer, ClashAnswer, ProblemCode, Request};
use super::tests::{Scratch, problems};

fn compressed(
    scratch: &Scratch,
    tool: &str,
    plain_name: &str,
    bytes: &[u8],
    as_name: &str,
) -> PathBuf {
    let plain = scratch.0.join(plain_name);
    fs::write(&plain, bytes).unwrap();
    let archive = scratch.0.join(as_name);
    let made = Command::new(tool)
        .arg("-c")
        .arg(&plain)
        .stdout(fs::File::create(&archive).unwrap())
        .status()
        .unwrap();
    assert!(made.success());
    fs::remove_file(plain).unwrap();
    archive
}

fn keeping_both(sources: &[PathBuf], into: &Path) -> Request {
    Request {
        on_clash: Some(ClashAnswer::KeepBoth),
        ..extract(sources, into)
    }
}

#[test]
fn a_compressed_file_unpacks_beside_itself_under_its_own_name_and_stays() {
    let scratch = Scratch::new("stream-beside");
    let archive = compressed(
        &scratch,
        "gzip",
        "name-in-the-header.txt",
        b"hello\n",
        "notes.txt.gz",
    );
    let notes = ran(extract(&[archive], &scratch.0), None, never_asked);
    assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    assert_eq!(names(&scratch.0), ["notes.txt", "notes.txt.gz"]);
    assert_eq!(fs::read(scratch.0.join("notes.txt")).unwrap(), b"hello\n");
}

#[test]
fn every_single_stream_suffix_loses_only_its_own_end() {
    let scratch = Scratch::new("stream-suffixes");
    let into = scratch.dir("into");
    let archives = [
        compressed(&scratch, "xz", "x", b"x", "dump.sql.xz"),
        compressed(&scratch, "gzip", "x", b"x", "a.b.gz"),
    ];
    for archive in archives {
        let notes = ran(extract(&[archive], &into), None, never_asked);
        assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    }
    assert_eq!(names(&into), ["a.b", "dump.sql"]);
}

#[test]
fn a_name_already_there_is_kept_and_the_new_file_is_numbered() {
    let scratch = Scratch::new("stream-clash");
    let archive = compressed(&scratch, "gzip", "p", b"new", "notes.txt.gz");
    fs::write(scratch.0.join("notes.txt"), "mine").unwrap();
    let notes = ran(keeping_both(&[archive], &scratch.0), None, never_asked);
    assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    assert_eq!(
        fs::read_to_string(scratch.0.join("notes.txt")).unwrap(),
        "mine"
    );
    let numbered: Vec<String> = names(&scratch.0)
        .into_iter()
        .filter(|name| name != "notes.txt" && name != "notes.txt.gz")
        .collect();
    assert_eq!(numbered.len(), 1, "{numbered:?}");
    assert_eq!(
        fs::read_to_string(scratch.0.join(&numbered[0])).unwrap(),
        "new"
    );
}

#[test]
fn a_name_already_there_is_asked_about_when_no_answer_was_given() {
    let scratch = Scratch::new("stream-asks");
    let archive = compressed(&scratch, "gzip", "p", b"new", "notes.txt.gz");
    fs::write(scratch.0.join("notes.txt"), "mine").unwrap();
    let notes = ran(extract(&[archive], &scratch.0), None, |_| {
        Answer::All(ClashAnswer::Skip)
    });
    assert!(asked(&notes));
    assert_eq!(
        fs::read_to_string(scratch.0.join("notes.txt")).unwrap(),
        "mine"
    );
}

#[test]
fn a_cut_off_file_leaves_no_output_and_says_why() {
    let scratch = Scratch::new("stream-corrupt");
    let bytes: Vec<u8> = (0..200_000_u32).flat_map(u32::to_le_bytes).collect();
    let archive = compressed(&scratch, "gzip", "p", &bytes, "data.bin.gz");
    let whole = fs::read(&archive).unwrap();
    fs::write(&archive, &whole[..whole.len() / 2]).unwrap();
    let into = scratch.dir("into");
    let notes = ran(extract(&[archive], &into), None, never_asked);
    assert_eq!(problems(&notes), [ProblemCode::Unreadable]);
    assert!(names(&into).is_empty(), "{:?}", names(&into));
}

#[test]
fn a_file_that_is_not_compressed_is_refused_not_copied() {
    let scratch = Scratch::new("stream-plain");
    let archive = scratch.0.join("fake.txt.gz");
    fs::write(&archive, "just text").unwrap();
    let into = scratch.dir("into");
    let notes = ran(extract(&[archive], &into), None, never_asked);
    assert_eq!(problems(&notes), [ProblemCode::Unreadable]);
    assert!(names(&into).is_empty(), "{:?}", names(&into));
}

#[test]
fn a_file_that_unpacks_to_far_more_than_it_is_stops_at_the_bomb_limit() {
    let scratch = Scratch::new("stream-bomb");
    let zeros = vec![0_u8; 64 * 1024 * 1024];
    let archive = compressed(&scratch, "xz", "z", &zeros, "zeros.bin.xz");
    let into = scratch.dir("into");
    let notes = ran(extract(&[archive], &into), None, never_asked);
    assert_eq!(problems(&notes), [ProblemCode::Bomb]);
    assert!(names(&into).is_empty(), "{:?}", names(&into));
}
