use std::borrow::Cow;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use serde_json::json;

use super::super::files::renaming::PlannedRename;
use super::super::props::request::{Recursive, Request as PermissionsRequest};
use super::archive_edits::Edit;
use super::job::{
    Answer, ClashAnswer, Halt, JobId, JobKind, Phase, Problem, ProblemCode, Request, ShownPhase,
};
use super::job_child::{ChildNote, JobOrder, Steer};
use super::trashed::TrashedItem;
use super::work::{End, Note};
use crate::util::fingerprint::ItemId;
use crate::util::wire_path::StoredPath;

const KINDS: [(JobKind, &str); 15] = [
    (JobKind::Copy, "copy"),
    (JobKind::Move, "move"),
    (JobKind::Duplicate, "duplicate"),
    (JobKind::Link, "link"),
    (JobKind::Trash, "trash"),
    (JobKind::Delete, "delete"),
    (JobKind::Undo, "undo"),
    (JobKind::Restore, "restore"),
    (JobKind::Purge, "purge"),
    (JobKind::Empty, "empty"),
    (JobKind::Permissions, "permissions"),
    (JobKind::Extract, "extract"),
    (JobKind::ArchiveEdit, "archive_edit"),
    (JobKind::Rename, "rename"),
    (JobKind::Compress, "compress"),
];

const PHASES: [(Phase, &str); 9] = [
    (Phase::Queued, "queued"),
    (Phase::Scanning, "scanning"),
    (Phase::Running, "running"),
    (Phase::Asking, "asking"),
    (Phase::Flushing, "flushing"),
    (Phase::Done, "done"),
    (Phase::Failed, "failed"),
    (Phase::Canceled, "canceled"),
    (Phase::Interrupted, "interrupted"),
];

const SHOWN_PHASES: [(ShownPhase, &str); 11] = [
    (ShownPhase::Queued, "queued"),
    (ShownPhase::Scanning, "scanning"),
    (ShownPhase::Running, "running"),
    (ShownPhase::Paused, "paused"),
    (ShownPhase::Asking, "asking"),
    (ShownPhase::Stalled, "stalled"),
    (ShownPhase::Flushing, "flushing"),
    (ShownPhase::Done, "done"),
    (ShownPhase::Failed, "failed"),
    (ShownPhase::Canceled, "canceled"),
    (ShownPhase::Interrupted, "interrupted"),
];

const CLASH_ANSWERS: [(ClashAnswer, &str); 3] = [
    (ClashAnswer::Replace, "replace"),
    (ClashAnswer::KeepBoth, "keep_both"),
    (ClashAnswer::Skip, "skip"),
];

const PROBLEM_CODES: [(ProblemCode, &str); 26] = [
    (ProblemCode::Bomb, "bomb"),
    (ProblemCode::Changed, "changed"),
    (ProblemCode::CutOff, "cut_off"),
    (ProblemCode::Denied, "denied"),
    (ProblemCode::Encrypted, "encrypted"),
    (ProblemCode::Exists, "exists"),
    (ProblemCode::Failed, "failed"),
    (ProblemCode::Gone, "gone"),
    (ProblemCode::KeptBoth, "kept_both"),
    (ProblemCode::LeftInBoth, "left_in_both"),
    (ProblemCode::Linked, "linked"),
    (ProblemCode::Metadata, "metadata"),
    (ProblemCode::Missing, "missing"),
    (ProblemCode::NoOriginal, "no_original"),
    (ProblemCode::NoSpace, "no_space"),
    (ProblemCode::NoTrash, "no_trash"),
    (ProblemCode::NoTrashHere, "no_trash_here"),
    (ProblemCode::NotReplaced, "not_replaced"),
    (ProblemCode::ReadOnly, "read_only"),
    (ProblemCode::Refused, "refused"),
    (ProblemCode::ReplacedForGood, "replaced_for_good"),
    (ProblemCode::Special, "special"),
    (ProblemCode::TooBig, "too_big"),
    (ProblemCode::Unavailable, "unavailable"),
    (ProblemCode::Unlisted, "unlisted"),
    (ProblemCode::Unreadable, "unreadable"),
];

fn pinned<T>(pins: &[(T, &str)])
where
    T: Copy
        + std::fmt::Debug
        + PartialEq
        + std::fmt::Display
        + std::str::FromStr
        + serde::Serialize,
{
    for (named, name) in pins {
        assert_eq!(serde_json::to_value(named).unwrap(), json!(name));
        assert_eq!(named.to_string(), *name);
        assert_eq!(name.parse::<T>().ok(), Some(*named), "{name}");
    }
}

#[test]
fn every_job_kind_phase_clash_answer_and_problem_code_keeps_its_wire_name() {
    pinned(&KINDS);
    pinned(&PHASES);
    pinned(&SHOWN_PHASES);
    pinned(&CLASH_ANSWERS);
    pinned(&PROBLEM_CODES);
    assert!("Copy".parse::<JobKind>().is_err());
    assert!("archive-edit".parse::<JobKind>().is_err());
}

#[test]
fn a_problem_is_its_path_code_and_msg() {
    let problem = Problem {
        path: Path::new(OsStr::from_bytes(b"/a/caf\xe9")).to_path_buf(),
        code: ProblemCode::NoTrashHere,
        msg: "no Trash".into(),
    };
    assert_eq!(
        serde_json::to_value(&problem).unwrap(),
        json!({"path": "\u{0}/a/caf%E9", "code": "no_trash_here", "msg": "no Trash"})
    );
}

fn across_the_child_wire(note: Note) -> Note {
    let wire = serde_json::to_value(ChildNote::Note(note)).unwrap();
    match serde_json::from_value(wire).unwrap() {
        ChildNote::Note(note) => note,
        ChildNote::Progress(_) => panic!("a note came back as progress"),
    }
}

#[test]
fn every_problem_code_and_end_crosses_the_job_child_wire_as_it_is() {
    for (code, _) in PROBLEM_CODES {
        let problem = Problem {
            path: PathBuf::from("/a"),
            code,
            msg: String::new(),
        };
        let Note::Problem(back) = across_the_child_wire(Note::Problem(problem)) else {
            panic!("{code} came back as another note");
        };
        assert_eq!(back.code, code);
    }
    for end in [
        End::Done,
        End::Halted(Halt::Canceled),
        End::Halted(Halt::NoSpace),
        End::Halted(Halt::ReadOnly),
        End::Halted(Halt::Told),
    ] {
        let back = across_the_child_wire(Note::Ended(end));
        assert!(
            matches!(back, Note::Ended(ended) if ended == end),
            "{end:?}"
        );
    }
}

fn every_field_set(kind: JobKind) -> Request {
    let odd = Path::new(OsStr::from_bytes(b"/src/caf\xe9.txt")).to_path_buf();
    Request {
        kind,
        sources: vec![odd.clone(), PathBuf::from("/src/b")],
        into: Some(PathBuf::from("/into")),
        window: Some("w1".into()),
        on_clash: Some(ClashAnswer::KeepBoth),
        answered: Vec::new(),
        settled_clashes: Vec::new(),
        retrying: true,
        trashed: vec![TrashedItem {
            trash: PathBuf::from("/home/u/.local/share/Trash"),
            name: OsStr::from_bytes(b"caf\xe9.txt").to_os_string(),
            item: ItemId {
                device: 1,
                inode: 2,
                born: Some((3, 4)),
            },
        }],
        permissions: Some(PermissionsRequest {
            paths: vec![odd.clone()],
            change: None,
            group: Some(100),
            recursive: Some(Recursive {
                files_mode: 0o644,
                folders_mode: 0o755,
            }),
        }),
        edits: vec![Edit::Add {
            sources: vec![odd.clone()],
            into: "docs".into(),
            moving: true,
        }],
        partly_landed: Vec::new(),
        prints: Vec::new(),
        renaming: Some(vec![PlannedRename {
            from: odd,
            to: "Trip 01.txt".into(),
        }]),
        reveal: true,
    }
}

#[test]
fn a_job_order_of_every_kind_reaches_the_child_with_every_field() {
    for (kind, _) in KINDS {
        let request = every_field_set(kind);
        let order = JobOrder {
            id: JobId(9),
            request: Cow::Borrowed(&request),
            journal: Some((StoredPath::from(Path::new("/state/fileops")), 1.5)),
            undoing: None,
        };
        let wire = serde_json::to_value(&order).unwrap();
        let back: JobOrder = serde_json::from_value(wire).unwrap();
        assert_eq!(back.id, JobId(9));
        assert_eq!(format!("{:?}", back.request), format!("{request:?}"));
        assert_eq!(
            back.journal.map(|(folder, _)| PathBuf::from(folder)),
            Some(PathBuf::from("/state/fileops"))
        );
    }
}

#[test]
fn a_steer_carries_pause_cancel_and_every_clash_answer() {
    let steers = [
        Steer::Cancel,
        Steer::Pause(true),
        Steer::Answer(Answer::All(ClashAnswer::Replace)),
        Steer::Answer(Answer::Each(vec![ClashAnswer::Skip, ClashAnswer::KeepBoth])),
    ];
    for steer in steers {
        let wire = serde_json::to_value(&steer).unwrap();
        let back: Steer = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(back).unwrap(), wire);
    }
}
