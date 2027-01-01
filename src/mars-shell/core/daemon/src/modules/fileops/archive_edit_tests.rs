use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use serde_json::Value;

use super::super::files::trash::TrashPlace;
use super::archive_edits::{self, Edit};
use super::job::{Answer, ClashAnswer, Halt, JobId, JobKind, Phase, ProblemCode, Request};
use super::plan;
use super::replace_tests::unplugged;
use super::tests::{Scratch, ended, problems};
use super::undo::{UndoPlan, Undoable};
use super::undo_tests::forget_trashed_from;
use super::work::{Controls, End, Note, Work};
use super::worker;
use crate::util::jobs::{PauseGate, StopFlag, StopOnDrop};

const PASSWORD: &str = "pw";
const MORE_THAN_ANY_DISK_HAS_FREE: u64 = 15 << 40;

fn tree(scratch: &Scratch, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let tree = scratch.dir(name);
    for (path, text) in files {
        let path = tree.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    tree
}

pub(super) fn packed(scratch: &Scratch, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let from = tree(scratch, &format!("{name}-tree"), files);
    let archive = scratch.0.join(name);
    let made = if Path::new(name)
        .extension()
        .is_some_and(|extension| extension == "7z")
    {
        Command::new("7z")
            .args(["a", "-bd", "-bso0"])
            .arg(&archive)
            .arg(".")
            .current_dir(&from)
            .status()
    } else {
        Command::new("bsdtar")
            .arg("-a")
            .arg("-cf")
            .arg(&archive)
            .arg("-C")
            .arg(&from)
            .args(files.iter().map(|(path, _)| *path))
            .status()
    };
    assert!(made.unwrap().success());
    archive
}

fn encrypted_zip(scratch: &Scratch, name: &str) -> PathBuf {
    let from = tree(
        scratch,
        &format!("{name}-tree"),
        &[("secret.txt", "s"), ("dir/b.txt", "b")],
    );
    let archive = scratch.0.join(name);
    let made = Command::new("7z")
        .args(["a", "-bd", "-bso0", "-ppw", "-mem=AES256"])
        .arg(&archive)
        .args(["secret.txt", "dir"])
        .current_dir(&from)
        .status()
        .unwrap();
    assert!(made.success());
    archive
}

fn is_tar(archive: &Path) -> bool {
    archive.to_string_lossy().contains(".tar")
}

pub(super) fn names(archive: &Path) -> Vec<String> {
    let mut found: Vec<String> = if is_tar(archive) {
        let listed = Command::new("bsdtar")
            .arg("-tf")
            .arg(archive)
            .output()
            .unwrap();
        String::from_utf8_lossy(&listed.stdout)
            .lines()
            .map(|line| {
                line.trim_start_matches("./")
                    .trim_end_matches('/')
                    .to_string()
            })
            .filter(|line| !line.is_empty())
            .collect()
    } else {
        let listed = Command::new("7z")
            .args(["l", "-slt", "-ba", "-ppw"])
            .arg(archive)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        String::from_utf8_lossy(&listed.stdout)
            .lines()
            .filter_map(|line| line.strip_prefix("Path = "))
            .map(str::to_string)
            .collect()
    };
    found.sort();
    found.dedup();
    let all = found.clone();
    found.retain(|name| {
        !all.iter()
            .any(|other| other.starts_with(&format!("{name}/")))
    });
    found
}

fn read(archive: &Path, entry: &str) -> String {
    let output = if is_tar(archive) {
        Command::new("bsdtar")
            .arg("-xOf")
            .arg(archive)
            .arg(entry)
            .output()
    } else {
        Command::new("7z")
            .args(["x", "-so", "-ppw", "-spd"])
            .arg(archive)
            .arg(entry)
            .stdin(Stdio::null())
            .output()
    };
    String::from_utf8_lossy(&output.unwrap().stdout).into_owned()
}

fn edit(archive: &Path, sources: &[PathBuf], edits: Vec<Edit>) -> Request {
    Request {
        kind: JobKind::ArchiveEdit,
        sources: sources.to_vec(),
        into: Some(archive.to_path_buf()),
        window: None,
        on_clash: None,
        answered: Vec::new(),
        settled_clashes: Vec::new(),
        retrying: false,
        trashed: Vec::new(),
        permissions: None,
        edits,
        partly_landed: Vec::new(),
        prints: Vec::new(),
        renaming: None,
        reveal: false,
    }
}

fn routed(kind: JobKind, sources: &[PathBuf], into: Option<&Path>) -> Request {
    let mut request = Request {
        kind,
        into: into.map(Path::to_path_buf),
        ..edit(Path::new("/"), sources, Vec::new())
    };
    archive_edits::routed(&mut request).unwrap();
    plan::admitted(&request).unwrap();
    request
}

type Act = Box<dyn FnOnce(&StopFlag) + Send>;

pub(super) struct Run {
    passwords: Vec<Option<&'static str>>,
    answer: Option<ClashAnswer>,
    plan: Option<UndoPlan>,
    when_running: Option<Act>,
    trashes_into: Option<TrashPlace>,
}

impl Run {
    pub(super) fn plain() -> Run {
        Run {
            passwords: Vec::new(),
            answer: None,
            plan: None,
            when_running: None,
            trashes_into: None,
        }
    }
}

pub(super) fn ran(request: Request, run: Run) -> Vec<Note> {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let handle = runtime.handle().clone();
    let (notes, mut noted) = tokio::sync::mpsc::unbounded_channel();
    let (answers, answered) = mpsc::channel();
    let owner = StopOnDrop::default();
    let stop = owner.flag();
    let flag = owner.flag();
    let Run {
        passwords,
        answer,
        plan,
        mut when_running,
        trashes_into,
    } = run;
    let running = std::thread::spawn(move || {
        let controls = Controls {
            stop,
            pause: PauseGate::default(),
            answers: answered,
            notes,
        };
        let mut work = Work::new(JobId(7), request, Arc::default(), controls).with_runtime(handle);
        if let Some(plan) = plan {
            work = work.for_job(None, Some(Arc::new(plan)));
        }
        if let Some(place) = trashes_into {
            work = work.trashing_into(place);
        }
        worker::run(&work);
    });
    let mut passwords = passwords.into_iter();
    let mut seen = Vec::new();
    while let Some((_, note)) = noted.blocking_recv() {
        match &note {
            Note::Asking { .. } => {
                let answer = answer.expect("a clash was asked");
                answers.send(Answer::All(answer)).unwrap();
            }
            Note::Password { .. } => {
                let text = passwords.next().flatten().map(str::to_string);
                answers.send(Answer::Password(text)).unwrap();
            }
            Note::Entered(Phase::Running) => {
                if let Some(act) = when_running.take() {
                    act(&flag);
                }
            }
            _ => {}
        }
        seen.push(note);
    }
    running.join().unwrap();
    drop(owner);
    seen
}

fn messages(notes: &[Note]) -> Vec<String> {
    notes
        .iter()
        .filter_map(|note| match note {
            Note::Problem(problem) => Some(format!("{}: {}", problem.code, problem.msg)),
            _ => None,
        })
        .collect()
}

fn asked(notes: &[Note]) -> Vec<Value> {
    notes
        .iter()
        .filter_map(|note| match note {
            Note::Asking { rows, .. } => Some(rows.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

fn undo_items(notes: Vec<Note>) -> Vec<Undoable> {
    notes
        .into_iter()
        .filter_map(|note| match note {
            Note::Undoable(item) => Some(item),
            _ => None,
        })
        .collect()
}

fn leftovers(folder: &Path) -> Vec<String> {
    fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("mars-part"))
        .collect()
}

const FORMATS: [&str; 5] = ["a.zip", "a.7z", "a.tar", "a.tar.gz", "a.tar.zst"];
const START: [(&str, &str); 3] = [("a.txt", "a"), ("dir/b.txt", "b"), ("dir/sub/c.txt", "c")];

#[test]
fn a_file_dropped_into_a_folder_of_each_format_lands_inside_it() {
    let scratch = Scratch::new("archive-edit-add");
    let new = tree(
        &scratch,
        "disk",
        &[("new.txt", "fresh"), ("pack/x.txt", "x")],
    );
    for format in FORMATS {
        let archive = packed(&scratch, format, &START);
        let before = fs::metadata(&archive).unwrap().ino();
        let sources = [new.join("new.txt"), new.join("pack")];
        let request = routed(JobKind::Copy, &sources, Some(&archive.join("dir")));

        let notes = ran(request, Run::plain());

        assert!(
            problems(&notes).is_empty(),
            "{format}: {:?}",
            messages(&notes)
        );
        let found = names(&archive);
        for wanted in [
            "a.txt",
            "dir/b.txt",
            "dir/new.txt",
            "dir/pack/x.txt",
            "dir/sub/c.txt",
        ] {
            assert!(found.contains(&wanted.to_string()), "{format}: {found:?}");
        }
        assert_eq!(read(&archive, "dir/new.txt"), "fresh", "{format}");
        assert_ne!(fs::metadata(&archive).unwrap().ino(), before, "{format}");
        assert!(leftovers(&scratch.0).is_empty(), "{format}");
        let items = undo_items(notes);
        assert!(
            items
                .iter()
                .any(|item| matches!(item, Undoable::Trashed(_))),
            "{format}"
        );
        assert!(new.join("new.txt").exists());
    }
    forget_trashed_from(&scratch.0);
}

#[test]
fn removes_renames_and_a_new_folder_go_in_one_rebuild() {
    let scratch = Scratch::new("archive-edit-names");
    for format in ["names.zip", "names.7z", "names.tar.gz"] {
        let archive = packed(&scratch, format, &START);
        let edits = vec![
            Edit::Remove(vec!["a.txt".into()]),
            Edit::Rename {
                from: "dir".into(),
                to: "docs".into(),
            },
            Edit::NewFolder(String::from("New folder")),
        ];

        let notes = ran(edit(&archive, &[], edits), Run::plain());

        assert!(
            problems(&notes).is_empty(),
            "{format}: {:?}",
            messages(&notes)
        );
        assert_eq!(
            names(&archive),
            ["New folder", "docs/b.txt", "docs/sub/c.txt"],
            "{format}"
        );
        let trashed = undo_items(notes)
            .into_iter()
            .filter(|item| matches!(item, Undoable::Trashed(_)))
            .count();
        assert_eq!(trashed, 1, "{format}");
    }
    forget_trashed_from(&scratch.0);
}

#[test]
fn trashing_entries_and_renaming_one_are_routed_into_edits() {
    let scratch = Scratch::new("archive-edit-routes");
    let archive = packed(&scratch, "r.tar.zst", &START);
    let request = routed(JobKind::Trash, &[archive.join("dir/sub")], None);
    assert_eq!(request.kind, JobKind::ArchiveEdit);
    assert!(problems(&ran(request, Run::plain())).is_empty());
    assert_eq!(names(&archive), ["a.txt", "dir/b.txt"]);

    let args = serde_json::json!({"path": archive.join("a.txt"), "name": "z&~ [1]*.txt"});
    let request = archive_edits::rename_request(&args).unwrap();
    assert!(problems(&ran(request, Run::plain())).is_empty());
    assert_eq!(names(&archive), ["dir/b.txt", "z&~ [1]*.txt"]);
    forget_trashed_from(&scratch.0);
}

#[test]
fn an_update_the_disk_has_no_room_for_says_what_it_needs_and_nothing_else() {
    let scratch = Scratch::new("archive-edit-no-room");
    let archive = packed(&scratch, "r.zip", &START);
    let huge = scratch.0.join("huge.img");
    let file = fs::File::create(&huge).unwrap();
    file.set_len(MORE_THAN_ANY_DISK_HAS_FREE).unwrap();
    let edits = vec![Edit::Add {
        sources: vec![huge.clone()],
        into: String::new(),
        moving: false,
    }];

    let notes = ran(edit(&archive, &[huge], edits), Run::plain());

    assert_eq!(problems(&notes), [ProblemCode::NoSpace], "{notes:?}");
    assert_eq!(ended(&notes), End::Halted(Halt::Told));
    assert_eq!(names(&archive), ["a.txt", "dir/b.txt", "dir/sub/c.txt"]);
}

#[test]
fn an_archive_itself_is_trashed_and_deleted_like_any_file() {
    let scratch = Scratch::new("archive-edit-whole");
    let disk = tree(&scratch, "disk", &[("notes.txt", "n")]);
    let sources = [packed(&scratch, "w.zip", &START), disk.join("notes.txt")];
    for kind in [JobKind::Trash, JobKind::Delete] {
        let request = routed(kind, &sources, None);
        assert_eq!(request.kind, kind);
        assert_eq!(request.sources, sources);
        assert!(request.edits.is_empty());
    }

    let mut mixed = Request {
        kind: JobKind::Trash,
        into: None,
        ..edit(
            Path::new("/"),
            &[sources[0].clone(), sources[0].join("a.txt")],
            Vec::new(),
        )
    };
    assert_eq!(
        archive_edits::routed(&mut mixed).unwrap_err().code,
        "read_only"
    );
}

#[test]
fn an_archive_file_goes_into_another_archive_but_an_entry_of_one_doesnt() {
    let scratch = Scratch::new("archive-edit-nested");
    let photos = packed(&scratch, "photos.zip", &START);
    let backup = packed(&scratch, "backup.tar", &START);
    let request = routed(
        JobKind::Copy,
        std::slice::from_ref(&photos),
        Some(&backup.join("dir")),
    );

    let notes = ran(request, Run::plain());

    assert!(problems(&notes).is_empty(), "{notes:?}");
    assert!(names(&backup).contains(&"dir/photos.zip".to_string()));

    let mut entry = Request {
        kind: JobKind::Copy,
        ..edit(&backup, &[photos.join("a.txt")], Vec::new())
    };
    assert_eq!(
        archive_edits::routed(&mut entry).unwrap_err().code,
        "read_only"
    );
    forget_trashed_from(&scratch.0);
}

#[test]
fn an_entry_already_there_is_asked_about_and_replaced_or_kept_both() {
    let scratch = Scratch::new("archive-edit-clash");
    let disk = tree(&scratch, "disk", &[("a.txt", "newer")]);
    for format in ["c.zip", "c.tar.gz"] {
        let archive = packed(&scratch, format, &START);
        let request = routed(JobKind::Copy, &[disk.join("a.txt")], Some(&archive));
        let notes = ran(
            request.clone(),
            Run {
                answer: Some(ClashAnswer::Replace),
                ..Run::plain()
            },
        );
        let rows = asked(&notes);
        assert_eq!(rows.len(), 1, "{format}: {rows:?}");
        assert_eq!(
            rows[0]["source"]["path"],
            disk.join("a.txt").to_string_lossy().as_ref()
        );
        assert!(
            problems(&notes).is_empty(),
            "{format}: {:?}",
            messages(&notes)
        );
        assert_eq!(read(&archive, "a.txt"), "newer", "{format}");

        let notes = ran(
            request,
            Run {
                answer: Some(ClashAnswer::KeepBoth),
                ..Run::plain()
            },
        );
        assert!(
            problems(&notes).is_empty(),
            "{format}: {:?}",
            messages(&notes)
        );
        assert!(names(&archive).contains(&"a 2.txt".to_string()), "{format}");
        assert_eq!(read(&archive, "a.txt"), "newer", "{format}");
    }
    forget_trashed_from(&scratch.0);
}

#[test]
fn an_encrypted_zip_asks_for_its_password_and_keeps_new_entries_encrypted() {
    let scratch = Scratch::new("archive-edit-encrypted");
    let archive = encrypted_zip(&scratch, "e.zip");
    let disk = tree(&scratch, "disk", &[("added.txt", "plain")]);
    let request = routed(JobKind::Copy, &[disk.join("added.txt")], Some(&archive));

    let notes = ran(
        request,
        Run {
            passwords: vec![Some("wrong"), Some(PASSWORD)],
            ..Run::plain()
        },
    );

    assert!(problems(&notes).is_empty(), "{:?}", messages(&notes));
    let asks = notes
        .iter()
        .filter(|note| matches!(note, Note::Password { .. }))
        .count();
    assert_eq!(asks, 2);
    assert_eq!(read(&archive, "added.txt"), "plain");
    let listed = Command::new("7z")
        .args(["l", "-slt", "-ba", "-ppw"])
        .arg(&archive)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&listed.stdout);
    let block = text
        .split("\n\n")
        .find(|block| block.contains("Path = added.txt"))
        .unwrap();
    assert!(block.contains("Encrypted = +"), "{block}");
    forget_trashed_from(&scratch.0);
}

fn big_tar(scratch: &Scratch) -> PathBuf {
    let from = scratch.dir("big-tree");
    let noise = Command::new("head")
        .args(["-c", "48000000", "/dev/urandom"])
        .output()
        .unwrap();
    fs::write(from.join("noise.bin"), noise.stdout).unwrap();
    let archive = scratch.0.join("big.tar.xz");
    let made = Command::new("bsdtar")
        .arg("-cJf")
        .arg(&archive)
        .args(["--options", "xz:compression-level=0", "-C"])
        .arg(&from)
        .arg("noise.bin")
        .status()
        .unwrap();
    assert!(made.success());
    archive
}

#[test]
fn a_cancel_mid_rebuild_leaves_the_original_and_no_pieces() {
    let scratch = Scratch::new("archive-edit-cancel");
    let archive = big_tar(&scratch);
    let before = fs::read(&archive).unwrap();
    let disk = tree(&scratch, "disk", &[("late.txt", "x")]);
    let request = routed(JobKind::Copy, &[disk.join("late.txt")], Some(&archive));
    let cancel: Act = Box::new(|stop: &StopFlag| {
        let stop = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            stop.set();
        });
    });

    let notes = ran(
        request,
        Run {
            when_running: Some(cancel),
            ..Run::plain()
        },
    );

    assert!(undo_items(notes).is_empty());
    assert_eq!(fs::read(&archive).unwrap(), before);
    assert!(
        leftovers(&scratch.0).is_empty(),
        "{:?}",
        leftovers(&scratch.0)
    );
}

#[test]
fn an_archive_changed_during_the_rebuild_is_put_back_and_the_edit_fails() {
    let scratch = Scratch::new("archive-edit-changed");
    let archive = big_tar(&scratch);
    let disk = tree(&scratch, "disk", &[("late.txt", "x")]);
    let request = routed(JobKind::Copy, &[disk.join("late.txt")], Some(&archive));
    let touched = archive.clone();
    let change: Act = Box::new(move |_: &StopFlag| {
        std::thread::spawn(move || {
            let building = touched
                .with_file_name(".big.tar.xz.mars-part-7")
                .join("big.tar.xz");
            while fs::metadata(&building).map_or(true, |meta| meta.len() == 0) {
                std::thread::sleep(Duration::from_millis(20));
            }
            let mut file = fs::OpenOptions::new().append(true).open(&touched).unwrap();
            std::io::Write::write_all(&mut file, b"\0").unwrap();
        });
    });

    let notes = ran(
        request,
        Run {
            when_running: Some(change),
            ..Run::plain()
        },
    );

    assert_eq!(problems(&notes), [ProblemCode::Changed]);
    assert!(undo_items(notes).is_empty());
    assert!(!names(&archive).contains(&"late.txt".to_string()));
    assert!(leftovers(&scratch.0).is_empty());
}

#[test]
fn undo_puts_the_old_archive_back() {
    let scratch = Scratch::new("archive-edit-undo");
    let archive = packed(&scratch, "u.zip", &START);
    let before = fs::read(&archive).unwrap();
    let notes = ran(
        edit(&archive, &[], vec![Edit::Remove(vec!["dir".into()])]),
        Run::plain(),
    );
    assert_eq!(names(&archive), ["a.txt"]);
    let plan = UndoPlan {
        undoes: Some(JobKind::ArchiveEdit),
        items: undo_items(notes),
    };

    let notes = ran(
        Request {
            kind: JobKind::Undo,
            into: None,
            ..edit(&archive, &[], Vec::new())
        },
        Run {
            plan: Some(plan),
            ..Run::plain()
        },
    );

    assert!(problems(&notes).is_empty(), "{:?}", messages(&notes));
    assert_eq!(fs::read(&archive).unwrap(), before);
    forget_trashed_from(&scratch.0);
}

#[test]
fn moving_files_in_sends_them_to_the_trash_once_the_archive_holds_them() {
    let scratch = Scratch::new("archive-edit-move");
    let archive = packed(&scratch, "m.tar", &START);
    let disk = tree(&scratch, "disk", &[("moved.txt", "m")]);
    let request = routed(JobKind::Move, &[disk.join("moved.txt")], Some(&archive));

    let notes = ran(request, Run::plain());

    assert!(problems(&notes).is_empty(), "{notes:?}");
    assert_eq!(read(&archive, "moved.txt"), "m");
    assert!(!disk.join("moved.txt").exists());
    forget_trashed_from(&scratch.0);
}

#[test]
fn moving_files_in_trashes_only_what_went_in_and_keeps_skipped_clashes() {
    let scratch = Scratch::new("archive-edit-move-skip");
    let archive = packed(&scratch, "s.tar", &START);
    let disk = tree(
        &scratch,
        "disk",
        &[
            ("a.txt", "mine"),
            ("fresh.txt", "f"),
            ("dir/b.txt", "mine"),
            ("dir/new.txt", "n"),
        ],
    );
    let sources = [disk.join("a.txt"), disk.join("fresh.txt"), disk.join("dir")];
    let request = routed(JobKind::Move, &sources, Some(&archive));

    let notes = ran(
        request,
        Run {
            answer: Some(ClashAnswer::Skip),
            ..Run::plain()
        },
    );

    assert!(problems(&notes).is_empty(), "{:?}", messages(&notes));
    assert_eq!(read(&archive, "a.txt"), "a");
    assert_eq!(read(&archive, "dir/b.txt"), "b");
    assert_eq!(read(&archive, "fresh.txt"), "f");
    assert_eq!(read(&archive, "dir/new.txt"), "n");
    assert_eq!(fs::read_to_string(disk.join("a.txt")).unwrap(), "mine");
    assert_eq!(fs::read_to_string(disk.join("dir/b.txt")).unwrap(), "mine");
    assert!(!disk.join("fresh.txt").exists());
    assert!(!disk.join("dir/new.txt").exists());
    forget_trashed_from(&scratch.0);
}

fn moved_dir_in(name: &str, answer: ClashAnswer) -> (Scratch, PathBuf, PathBuf, Vec<Note>) {
    let scratch = Scratch::new(name);
    let archive = packed(&scratch, "k.tar", &START);
    let disk = tree(
        &scratch,
        "disk",
        &[("dir/b.txt", "mine"), ("dir/sub", "a file")],
    );
    let request = routed(JobKind::Move, &[disk.join("dir")], Some(&archive));
    let notes = ran(
        request,
        Run {
            answer: Some(answer),
            ..Run::plain()
        },
    );
    (scratch, archive, disk, notes)
}

#[test]
fn moving_a_folder_in_whose_clashes_are_kept_both_trashes_all_of_it() {
    let (scratch, archive, disk, notes) =
        moved_dir_in("archive-edit-move-keep-both", ClashAnswer::KeepBoth);

    assert!(problems(&notes).is_empty(), "{:?}", messages(&notes));
    assert_eq!(read(&archive, "dir/b.txt"), "b");
    assert_eq!(read(&archive, "dir/b 2.txt"), "mine");
    assert_eq!(read(&archive, "dir/sub 2"), "a file");
    assert!(!disk.join("dir").exists());
    forget_trashed_from(&scratch.0);
}

#[test]
fn moving_a_folder_in_whose_file_replaces_a_folder_keeps_both_and_trashes_all_of_it() {
    let (scratch, archive, disk, notes) =
        moved_dir_in("archive-edit-move-replace", ClashAnswer::Replace);

    assert!(problems(&notes).is_empty(), "{:?}", messages(&notes));
    assert_eq!(read(&archive, "dir/b.txt"), "mine");
    assert_eq!(read(&archive, "dir/sub/c.txt"), "c");
    assert_eq!(read(&archive, "dir/sub 2"), "a file");
    assert!(!disk.join("dir").exists());
    forget_trashed_from(&scratch.0);
}

#[test]
fn an_old_archive_the_trash_refuses_stays_and_nothing_moved_in_leaves_its_place() {
    let scratch = Scratch::new("archive-edit-no-trash");
    let archive = packed(&scratch, "t.zip", &START);
    let before = fs::read(&archive).unwrap();
    let disk = tree(&scratch, "disk", &[("moved.txt", "m")]);
    let sources = [disk.join("moved.txt")];
    let adding = Edit::Add {
        sources: sources.to_vec(),
        into: String::new(),
        moving: true,
    };
    let request = edit(&archive, &sources, vec![adding]);

    let notes = ran(
        request,
        Run {
            trashes_into: Some(unplugged(&scratch)),
            ..Run::plain()
        },
    );

    assert_eq!(
        problems(&notes),
        [ProblemCode::NotReplaced],
        "{:?}",
        messages(&notes)
    );
    assert_eq!(fs::read(&archive).unwrap(), before);
    assert!(disk.join("moved.txt").exists());
    assert!(leftovers(&scratch.0).is_empty());
}

#[test]
fn read_only_kinds_are_refused_by_the_job_and_left_as_they_were() {
    let scratch = Scratch::new("archive-edit-refused");
    let from = tree(&scratch, "kinds-tree", &[("a.txt", "a")]);
    let iso = scratch.0.join("disc.iso");
    let uuencoded = scratch.0.join("u.tar.gz");
    for (archive, switches) in [
        (&iso, &["--format", "iso9660"][..]),
        (&uuencoded, &["--uuencode", "--format", "ustar"][..]),
    ] {
        let made = Command::new("bsdtar")
            .args(switches)
            .arg("-cf")
            .arg(archive)
            .arg("-C")
            .arg(&from)
            .arg("a.txt")
            .status()
            .unwrap();
        assert!(made.success());
        let before = fs::read(archive).unwrap();
        let mut request = Request {
            kind: JobKind::Trash,
            ..edit(Path::new("/"), &[archive.join("a.txt")], Vec::new())
        };
        archive_edits::routed(&mut request).unwrap();
        plan::admitted(&request).unwrap();

        let notes = ran(request, Run::plain());

        assert_eq!(
            problems(&notes),
            [ProblemCode::ReadOnly],
            "{}",
            archive.display()
        );
        assert_eq!(fs::read(archive).unwrap(), before);
        assert!(leftovers(&scratch.0).is_empty());
    }
}

fn raw_names(archive: &Path) -> Vec<String> {
    let listed = Command::new("bsdtar")
        .arg("-tf")
        .arg(archive)
        .output()
        .unwrap();
    let mut found: Vec<String> = String::from_utf8_lossy(&listed.stdout)
        .lines()
        .map(str::to_string)
        .collect();
    found.sort();
    found
}

#[test]
fn tar_names_stored_with_a_leading_slash_are_edited_and_others_kept_as_stored() {
    let scratch = Scratch::new("archive-edit-stored-names");
    let from = tree(
        &scratch,
        "stored-tree",
        &[
            ("abs.txt", "a"),
            ("other.txt", "o"),
            ("x.txt", "x"),
            ("keep.txt", "k"),
        ],
    );
    let archive = scratch.0.join("stored.tar");
    let made = Command::new("bsdtar")
        .args(["-cPf"])
        .arg(&archive)
        .args([
            "-s",
            ",^abs.txt$,/abs.txt,",
            "-s",
            ",^other.txt$,/other.txt,",
        ])
        .args(["-s", ",^x.txt$,dir//x.txt,"])
        .arg("-C")
        .arg(&from)
        .args(["abs.txt", "other.txt", "x.txt", "keep.txt"])
        .status()
        .unwrap();
    assert!(made.success());
    let edits = vec![
        Edit::Remove(vec!["abs.txt".into()]),
        Edit::Rename {
            from: "keep.txt".into(),
            to: "kept.txt".into(),
        },
    ];

    let notes = ran(edit(&archive, &[], edits), Run::plain());

    assert!(problems(&notes).is_empty(), "{:?}", messages(&notes));
    assert_eq!(
        raw_names(&archive),
        ["/other.txt", "dir//x.txt", "kept.txt"]
    );

    let before = fs::read(&archive).unwrap();
    let notes = ran(
        edit(&archive, &[], vec![Edit::Remove(vec!["dir/x.txt".into()])]),
        Run::plain(),
    );

    assert_eq!(
        problems(&notes),
        [ProblemCode::Failed],
        "{:?}",
        messages(&notes)
    );
    assert_eq!(fs::read(&archive).unwrap(), before);
    assert!(leftovers(&scratch.0).is_empty());
    forget_trashed_from(&scratch.0);
}

#[test]
fn a_compressed_tar_keeps_its_compression_through_an_edit() {
    let scratch = Scratch::new("archive-edit-filters");
    for (name, magic) in [
        ("a.tar.gz", &b"\x1f\x8b"[..]),
        ("a.tar.bz2", b"BZh"),
        ("a.tar.xz", b"\xfd7zXZ\0"),
        ("a.tar.zst", b"\x28\xb5\x2f\xfd"),
        ("a.tar.lz4", b"\x04\x22\x4d\x18"),
        ("a.tar.lz", b"LZIP"),
        ("a.tar.lzma", b"\x5d\0\0"),
        ("a.tar.Z", b"\x1f\x9d"),
    ] {
        let archive = packed(&scratch, name, &START);
        assert!(
            fs::read(&archive).unwrap().starts_with(magic),
            "{name} made"
        );
        let edits = vec![Edit::NewFolder(String::from("New folder"))];

        let notes = ran(edit(&archive, &[], edits), Run::plain());

        assert!(
            problems(&notes).is_empty(),
            "{name}: {:?}",
            messages(&notes)
        );
        assert!(
            fs::read(&archive).unwrap().starts_with(magic),
            "{name} kept"
        );
        assert!(
            names(&archive).contains(&"New folder".to_string()),
            "{name}"
        );
    }
    forget_trashed_from(&scratch.0);
}

#[test]
fn a_new_folder_under_an_entry_that_is_not_a_folder_is_refused() {
    let scratch = Scratch::new("archive-edit-new-folder-parent");
    let archive = packed(&scratch, "a.tar.gz", &START);
    let before = fs::read(&archive).unwrap();
    let edits = vec![Edit::NewFolder(String::from("a.txt/New folder"))];

    let notes = ran(edit(&archive, &[], edits), Run::plain());

    assert_eq!(
        problems(&notes),
        [ProblemCode::Gone],
        "{:?}",
        messages(&notes)
    );
    assert_eq!(fs::read(&archive).unwrap(), before);
    forget_trashed_from(&scratch.0);
}

#[test]
fn an_edit_joins_a_queued_one_only_with_the_same_archive_answer_and_window() {
    let rename = |from: &str| Edit::Rename {
        from: from.into(),
        to: format!("{from}-renamed"),
    };
    let queued = edit(Path::new("/a.zip"), &[], vec![rename("a.txt")]);
    let joining = edit(Path::new("/a.zip"), &[], vec![rename("b.txt")]);
    assert!(archive_edits::joins(&queued, &joining));

    let other_archive = edit(Path::new("/b.zip"), &[], vec![rename("b.txt")]);
    let other_answer = Request {
        on_clash: Some(ClashAnswer::Skip),
        ..edit(Path::new("/a.zip"), &[], vec![rename("b.txt")])
    };
    let other_window = Request {
        window: Some("w2".into()),
        ..edit(Path::new("/a.zip"), &[], vec![rename("b.txt")])
    };
    let retried = Request {
        retrying: true,
        ..edit(Path::new("/a.zip"), &[], vec![rename("b.txt")])
    };
    assert!(
        !archive_edits::joins(&retried, &joining),
        "a retry has answers"
    );
    let same_entry = edit(Path::new("/a.zip"), &[], vec![rename("a.txt")]);
    for (why, apart) in [
        ("archive", other_archive),
        ("answer", other_answer),
        ("window", other_window),
        ("retry", retried),
        ("entry", same_entry),
    ] {
        assert!(!archive_edits::joins(&queued, &apart), "{why}");
    }
}

#[test]
fn a_7z_edit_needs_room_for_a_copy_of_the_archive_and_a_tar_edit_does_not() {
    use super::super::files::archive::rebuild::{Compression, Tool};
    let archive = 100;
    let adding = 10;
    let room = |tool| adding + super::archive_editing::rewritten_bytes(tool, archive, adding);
    assert_eq!(room(Tool::SevenZip), 2 * archive + 2 * adding);
    assert_eq!(room(Tool::Tar(Compression::Gzip)), archive + 2 * adding);
}

#[test]
fn a_replace_of_an_entry_whose_stored_name_the_tool_cant_match_adds_the_new_one_beside_it() {
    let scratch = Scratch::new("archive-edit-unmatched-replace");
    let from = tree(&scratch, "stored-tree", &[("x.txt", "old")]);
    let archive = scratch.0.join("unmatched.tar");
    let made = Command::new("bsdtar")
        .args(["-cPf"])
        .arg(&archive)
        .args(["-s", ",^x.txt$,dir//x.txt,"])
        .arg("-C")
        .arg(&from)
        .arg("x.txt")
        .status()
        .unwrap();
    assert!(made.success());
    let disk = tree(&scratch, "disk", &[("x.txt", "new")]);
    let request = routed(
        JobKind::Copy,
        &[disk.join("x.txt")],
        Some(&archive.join("dir")),
    );

    let notes = ran(
        request,
        Run {
            answer: Some(ClashAnswer::Replace),
            ..Run::plain()
        },
    );

    assert_eq!(
        problems(&notes),
        [ProblemCode::Failed],
        "{:?}",
        messages(&notes)
    );
    assert!(
        messages(&notes)[0].ends_with("the new one was added as x 2.txt"),
        "{:?}",
        messages(&notes)
    );
    assert_eq!(raw_names(&archive), ["dir//x.txt", "dir/x 2.txt"]);
    assert_eq!(read(&archive, "dir/x 2.txt"), "new");
    forget_trashed_from(&scratch.0);
}
