use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, SystemTime};

use serde_json::json;

use super::super::files::trash::{self, TrashPlace, Untrashable};
use super::commands;
use super::job::{ClashAnswer, JobId, JobKind, ProblemCode, Request};
use super::manifest::{Contents, Manifest, Room};
use super::removing;
use super::replace_tests::{Elsewhere, elsewhere, names_in};
use super::tests::{self, Scratch};
use super::trash_tests::temp_folders_journaled;
use super::undo::{Removal, UndoBook, UndoPlan, Undoable};
use super::undoing;
use super::walking::Folder;
use super::work::{Controls, Note, Work};
use super::worker;
use crate::util::file_uri;
use crate::util::fingerprint::Fingerprint;
use crate::util::jobs::{PauseGate, StopOnDrop};

fn scratch(name: &str) -> Scratch {
    Scratch::new(&format!("undo-{name}"))
}

fn run(request: Request, plan: Option<UndoPlan>) -> Vec<Note> {
    noted_by(request, plan, worker::run)
}

fn noted_by(request: Request, plan: Option<UndoPlan>, act: impl FnOnce(&Work)) -> Vec<Note> {
    noted_trashing_into(None, request, plan, act)
}

pub(super) fn noted_trashing_into(
    place: Option<TrashPlace>,
    request: Request,
    plan: Option<UndoPlan>,
    act: impl FnOnce(&Work),
) -> Vec<Note> {
    noted_trashing_gated(place, request, plan, PauseGate::default(), act)
}

pub(super) fn noted_trashing_gated(
    place: Option<TrashPlace>,
    request: Request,
    plan: Option<UndoPlan>,
    pause: PauseGate,
    act: impl FnOnce(&Work),
) -> Vec<Note> {
    let (notes, mut noted) = tokio::sync::mpsc::unbounded_channel();
    let (_answers, answered) = mpsc::channel();
    let owner = StopOnDrop::default();
    let mut work = Work::new(
        JobId(1),
        request,
        Arc::default(),
        Controls {
            stop: owner.flag(),
            pause,
            answers: answered,
            notes,
        },
    );
    if let Some(plan) = plan {
        work = work.for_job(None, Some(Arc::new(plan)));
    }
    if let Some(place) = place {
        work = work.trashing_into(place);
    }
    act(&work);
    let mut found = Vec::new();
    while let Ok((_, note)) = noted.try_recv() {
        found.push(note);
    }
    found
}

pub(super) fn request(kind: JobKind, sources: Vec<PathBuf>, into: Option<&Path>) -> Request {
    let mut request = Request {
        kind,
        sources,
        into: into.map(Path::to_path_buf),
        window: None,
        on_clash: None,
        answered: Vec::new(),
        settled_clashes: Vec::new(),
        retrying: false,
        trashed: Vec::new(),
        permissions: None,
        edits: Vec::new(),
        partly_landed: Vec::new(),
        prints: Vec::new(),
        renaming: None,
        reveal: false,
    };
    request.print_the_chosen_items();
    request
}

pub(super) fn undoable(notes: Vec<Note>) -> Vec<Undoable> {
    notes
        .into_iter()
        .filter_map(|note| match note {
            Note::Undoable(item) => Some(item),
            _ => None,
        })
        .collect()
}

pub(super) fn problems(notes: &[Note]) -> Vec<(ProblemCode, PathBuf)> {
    notes
        .iter()
        .filter_map(|note| match note {
            Note::Problem(problem) => Some((problem.code, problem.path.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_move_goes_back_except_the_item_that_was_swapped_since() {
    let root = scratch("move");
    let (from, into) = (root.join("from"), root.join("into"));
    fs::create_dir_all(from.join("folder")).unwrap();
    fs::create_dir_all(&into).unwrap();
    fs::write(from.join("a"), "a").unwrap();
    fs::write(from.join("folder/inside"), "x").unwrap();
    let sources = vec![from.join("a"), from.join("folder")];
    let items = undoable(run(request(JobKind::Move, sources, Some(&into)), None));
    assert_eq!(items.len(), 2);
    fs::remove_file(into.join("a")).unwrap();
    fs::write(into.join("a"), "someone else's").unwrap();

    let plan = UndoPlan {
        undoes: Some(JobKind::Move),
        items,
    };
    let notes = run(request(JobKind::Undo, Vec::new(), None), Some(plan));

    assert_eq!(
        problems(&notes),
        vec![(ProblemCode::Changed, into.join("a"))]
    );
    assert_eq!(fs::read(from.join("folder/inside")).unwrap(), b"x");
    assert!(!into.join("folder").exists());
    assert_eq!(fs::read(into.join("a")).unwrap(), b"someone else's");
    assert!(!from.join("a").exists());
}

#[test]
fn a_move_back_never_replaces_what_took_the_old_name() {
    let root = scratch("taken");
    let (from, into) = (root.join("from"), root.join("into"));
    fs::create_dir_all(&from).unwrap();
    fs::create_dir_all(&into).unwrap();
    fs::write(from.join("a"), "ours").unwrap();
    let items = undoable(run(
        request(JobKind::Move, vec![from.join("a")], Some(&into)),
        None,
    ));
    fs::write(from.join("a"), "new").unwrap();

    let plan = UndoPlan {
        undoes: Some(JobKind::Move),
        items,
    };
    let notes = run(request(JobKind::Undo, Vec::new(), None), Some(plan));

    assert_eq!(
        problems(&notes),
        vec![(ProblemCode::Exists, from.join("a"))]
    );
    assert_eq!(fs::read(from.join("a")).unwrap(), b"new");
    assert_eq!(fs::read(into.join("a")).unwrap(), b"ours");
}

#[test]
fn an_edited_copy_is_left_where_it_is() {
    let root = scratch("copy");
    let (from, into) = (root.join("from"), root.join("into"));
    fs::create_dir_all(&from).unwrap();
    fs::create_dir_all(into.join("merged")).unwrap();
    fs::create_dir_all(from.join("merged")).unwrap();
    fs::write(from.join("merged/new.txt"), "copy me").unwrap();
    let items = undoable(run(
        request(JobKind::Copy, vec![from.join("merged")], Some(&into)),
        None,
    ));
    let paths: Vec<_> = items
        .iter()
        .map(|item| item.shown_path().to_path_buf())
        .collect();
    assert_eq!(paths, vec![into.join("merged/new.txt")]);
    assert_eq!(items[0].returns_to(), from.join("merged/new.txt"));
    fs::write(into.join("merged/new.txt"), "edited since").unwrap();

    let plan = UndoPlan {
        undoes: Some(JobKind::Copy),
        items,
    };
    let notes = run(request(JobKind::Undo, Vec::new(), None), Some(plan));

    assert_eq!(
        problems(&notes),
        vec![(ProblemCode::Changed, into.join("merged/new.txt"))]
    );
    assert_eq!(
        fs::read(into.join("merged/new.txt")).unwrap(),
        b"edited since"
    );
}

fn mode_of(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

#[test]
fn a_folders_modes_change_as_a_job_and_go_back_except_what_was_replaced() {
    let root = scratch("modes");
    let target = root.join("target");
    fs::create_dir_all(target.join("sub")).unwrap();
    for leaf in ["sub/leaf", "kept", "swapped"] {
        fs::write(target.join(leaf), "x").unwrap();
        fs::set_permissions(target.join(leaf), fs::Permissions::from_mode(0o644)).unwrap();
    }
    symlink("/", target.join("sub/jump")).unwrap();
    let args = json!({
        "paths": [target],
        "recursive": {"owner": "write", "group": "none", "other": "none"},
    });
    let changing = commands::request(JobKind::Permissions, &args).unwrap();
    let notes = run(changing, None);
    assert!(problems(&notes).is_empty());
    assert_eq!(mode_of(&target.join("sub/leaf")), 0o600);
    assert_eq!(mode_of(&target.join("sub")), 0o700);
    assert_eq!(mode_of(&target), 0o700);
    let items = undoable(notes);
    assert_eq!(items.len(), 5);
    assert_eq!(items[0].shown_path(), target);

    fs::write(root.join("new"), "someone else's").unwrap();
    fs::set_permissions(root.join("new"), fs::Permissions::from_mode(0o600)).unwrap();
    fs::rename(root.join("new"), target.join("swapped")).unwrap();
    let plan = UndoPlan {
        undoes: Some(JobKind::Permissions),
        items,
    };
    let notes = run(request(JobKind::Undo, Vec::new(), None), Some(plan));

    assert_eq!(
        problems(&notes),
        vec![(ProblemCode::Changed, target.join("swapped"))]
    );
    assert_eq!(mode_of(&target.join("sub/leaf")), 0o644);
    assert_eq!(mode_of(&target.join("kept")), 0o644);
    assert_eq!(mode_of(&target.join("swapped")), 0o600);
}

#[test]
fn a_folder_gone_before_its_modes_change_is_a_gone_problem() {
    let root = scratch("modes-gone");
    let target = root.join("target");
    fs::create_dir_all(&target).unwrap();
    let args = json!({
        "paths": [target],
        "recursive": {"owner": "write", "group": "none", "other": "none"},
    });
    let changing = commands::request(JobKind::Permissions, &args).unwrap();
    fs::remove_dir(&target).unwrap();

    let notes = run(changing, None);

    assert_eq!(problems(&notes), vec![(ProblemCode::Gone, target)]);
}

#[test]
fn one_item_alone_is_a_props_change_not_a_job() {
    let refused = commands::request(
        JobKind::Permissions,
        &json!({"paths": ["/a"], "mode": "0644"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "bad_request");
}

pub(super) fn forget_trashed_from(root: &Path) {
    let place = trash::MountTable::read().place_for(root);
    let Some(trash) = trash::trash_folder_if_present(&place) else {
        return;
    };
    for entry in fs::read_dir(trash.join("info"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let info = entry.path();
        if fs::read_to_string(&info).is_ok_and(|text| trashed_from(&text, &place, root)) {
            let name = info.file_stem().unwrap().to_owned();
            let kept = trash.join("files").join(&name);
            fs::remove_dir_all(&kept)
                .or_else(|_| fs::remove_file(&kept))
                .ok();
            fs::remove_file(&info).ok();
        }
    }
}

fn trashed_from(info: &str, place: &TrashPlace, root: &Path) -> bool {
    info.lines()
        .filter_map(|line| line.strip_prefix("Path="))
        .any(|recorded| {
            let recorded = PathBuf::from(OsString::from_vec(file_uri::percent_decode(recorded)));
            let original = match place {
                TrashPlace::Drive { top } => top.join(recorded),
                _ => recorded,
            };
            original.starts_with(root)
        })
}

fn replacing(kind: JobKind, from: &Path, into: &Path) -> Request {
    Request {
        on_clash: Some(ClashAnswer::Replace),
        ..request(kind, vec![from.to_path_buf()], Some(into))
    }
}

fn undo_of(undoes: Option<JobKind>, items: Vec<Undoable>) -> Vec<Note> {
    let plan = UndoPlan { undoes, items };
    run(request(JobKind::Undo, Vec::new(), None), Some(plan))
}

#[test]
fn a_replaced_file_comes_back_from_the_trash_when_a_copy_is_undone() {
    let root = scratch("replaced-copy");
    let (from, into) = (root.join("from"), root.join("into"));
    fs::create_dir_all(&from).unwrap();
    fs::create_dir_all(&into).unwrap();
    fs::write(from.join("a"), "new").unwrap();
    fs::write(into.join("a"), "old").unwrap();
    let notes = run(replacing(JobKind::Copy, &from.join("a"), &into), None);
    assert!(problems(&notes).is_empty());
    assert_eq!(fs::read(into.join("a")).unwrap(), b"new");
    let items = undoable(notes);
    assert_eq!(items.len(), 2);

    let notes = undo_of(Some(JobKind::Copy), items);

    assert!(problems(&notes).is_empty());
    assert_eq!(fs::read(into.join("a")).unwrap(), b"old");
    assert_eq!(fs::read(from.join("a")).unwrap(), b"new");
}

#[test]
fn a_replaced_file_comes_back_when_a_move_is_undone() {
    let root = scratch("replaced-move");
    let (from, into) = (root.join("from"), root.join("into"));
    fs::create_dir_all(&from).unwrap();
    fs::create_dir_all(&into).unwrap();
    fs::write(from.join("a"), "new").unwrap();
    fs::write(into.join("a"), "old").unwrap();
    let items = undoable(run(replacing(JobKind::Move, &from.join("a"), &into), None));
    assert_eq!(fs::read(into.join("a")).unwrap(), b"new");

    let notes = undo_of(Some(JobKind::Move), items);

    assert!(problems(&notes).is_empty());
    assert_eq!(fs::read(into.join("a")).unwrap(), b"old");
    assert_eq!(fs::read(from.join("a")).unwrap(), b"new");
}

#[test]
fn an_edited_replacement_stays_and_the_replaced_file_stays_in_the_trash() {
    let root = scratch("replaced-edited");
    let (from, into) = (root.join("from"), root.join("into"));
    fs::create_dir_all(&from).unwrap();
    fs::create_dir_all(&into).unwrap();
    fs::write(from.join("a"), "new").unwrap();
    fs::write(into.join("a"), "old").unwrap();
    let items = undoable(run(replacing(JobKind::Copy, &from.join("a"), &into), None));
    fs::write(into.join("a"), "edited since").unwrap();

    let notes = undo_of(Some(JobKind::Copy), items);

    assert_eq!(
        problems(&notes),
        vec![
            (ProblemCode::Changed, into.join("a")),
            (ProblemCode::Exists, into.join("a"))
        ]
    );
    assert_eq!(fs::read(into.join("a")).unwrap(), b"edited since");
}

fn made(
    command: fn(&serde_json::Value) -> Result<commands::Made, crate::mailbox::CmdError>,
    args: &serde_json::Value,
) -> Vec<Undoable> {
    command(args).unwrap().item.into_iter().collect()
}

#[test]
fn a_new_folder_is_removed_while_empty_and_the_same_one() {
    let root = scratch("new-folder");
    let items = made(
        commands::new_folder,
        &json!({"folder": *root, "name": "fresh"}),
    );
    assert_eq!(items.len(), 1);
    let notes = undo_of(None, items);
    assert!(problems(&notes).is_empty());
    assert!(!root.join("fresh").exists());

    let items = made(
        commands::new_folder,
        &json!({"folder": *root, "name": "filled"}),
    );
    fs::write(root.join("filled/inside"), "x").unwrap();
    let notes = undo_of(None, items);
    assert_eq!(
        problems(&notes),
        vec![(ProblemCode::Changed, root.join("filled"))]
    );
    assert!(root.join("filled/inside").exists());

    let items = made(
        commands::new_folder,
        &json!({"folder": *root, "name": "swapped"}),
    );
    fs::remove_dir(root.join("swapped")).unwrap();
    fs::create_dir(root.join("swapped")).unwrap();
    let notes = undo_of(None, items);
    assert_eq!(
        problems(&notes),
        vec![(ProblemCode::Changed, root.join("swapped"))]
    );
    assert!(root.join("swapped").is_dir());
}

#[test]
fn a_new_file_goes_to_the_trash_only_while_unchanged() {
    let root = scratch("new-file");
    let items = made(
        commands::new_file,
        &json!({"folder": *root, "name": "fresh.txt"}),
    );
    assert_eq!(items.len(), 1);
    let notes = undo_of(None, items);
    assert!(problems(&notes).is_empty());
    assert!(!root.join("fresh.txt").exists());

    let items = made(
        commands::new_file,
        &json!({"folder": *root, "name": "typed.txt"}),
    );
    fs::write(root.join("typed.txt"), "typed").unwrap();
    let notes = undo_of(None, items);
    assert_eq!(
        problems(&notes),
        vec![(ProblemCode::Changed, root.join("typed.txt"))]
    );
    assert_eq!(fs::read(root.join("typed.txt")).unwrap(), b"typed");
}

#[test]
fn deleting_for_good_checks_the_print_and_never_follows_links() {
    let root = scratch("forever");
    let outside = root.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep"), "keep").unwrap();
    let (staging, doomed) = (root.join("staging"), root.join("doomed"));
    fs::create_dir_all(staging.join("deep")).unwrap();
    fs::write(staging.join("deep/file"), "x").unwrap();
    symlink(&outside, staging.join("deep/link")).unwrap();
    fs::rename(&staging, &doomed).unwrap();
    let edited = root.join("edited");
    fs::write(&edited, "one").unwrap();
    let items = vec![
        Undoable::Forever {
            removal: Removal::AsMade(as_made(&doomed)),
            path: doomed.clone(),
        },
        Undoable::Forever {
            removal: Removal::AsMade(as_made(&edited)),
            path: edited.clone(),
        },
    ];
    later_tick();
    fs::write(&edited, "two, longer").unwrap();

    let notes = undo_of(Some(JobKind::Undo), items);

    assert_eq!(
        problems(&notes),
        vec![(ProblemCode::Changed, edited.clone())]
    );
    assert!(!doomed.exists());
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
    assert_eq!(fs::read(&edited).unwrap(), b"two, longer");
    assert!(undoable(notes).is_empty());
}

fn later_tick() {
    thread::sleep(Duration::from_millis(20));
}

fn copied(root: &Path, source: &Path) -> Vec<Undoable> {
    let into = root.join("into");
    fs::create_dir_all(&into).unwrap();
    undoable(run(
        request(JobKind::Copy, vec![source.to_path_buf()], Some(&into)),
        None,
    ))
}

fn as_made(path: &Path) -> Manifest {
    as_landed(path, Fingerprint::read(path).unwrap())
}

fn as_landed(path: &Path, print: Fingerprint) -> Manifest {
    let contents = match Folder::open(path) {
        Ok(top) => {
            let mut room = Room::FULL;
            Contents::listed(&top, print, &mut room)
        }
        Err(_) => Contents::Unlisted,
    };
    Manifest::of_item(print, &contents).unwrap()
}

fn for_good(items: Vec<Undoable>) -> Vec<Undoable> {
    items
        .into_iter()
        .map(|item| match item {
            Undoable::Placed { now_at, print, .. } => Undoable::Forever {
                removal: Removal::AsMade(as_landed(&now_at, print)),
                path: now_at,
            },
            other => other,
        })
        .collect()
}

#[test]
fn deleting_a_copied_tree_for_good_keeps_what_was_edited_or_added_inside() {
    let root = scratch("forever-tree");
    let (source, outside) = (root.join("project"), root.join("outside"));
    fs::create_dir_all(source.join("sub/deeper")).unwrap();
    fs::create_dir_all(source.join("untouched")).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep"), "keep").unwrap();
    for leaf in [
        "top.txt",
        "sub/edited.txt",
        "sub/deeper/plain.txt",
        "untouched/a.txt",
    ] {
        fs::write(source.join(leaf), "same").unwrap();
    }
    symlink(&outside, source.join("sub/link")).unwrap();
    let items = for_good(copied(&root, &source));
    let copy = root.join("into/project");
    later_tick();
    fs::write(copy.join("sub/edited.txt"), "SAME").unwrap();
    fs::write(copy.join("sub/deeper/added.txt"), "mine").unwrap();

    let notes = undo_of(Some(JobKind::Undo), items);

    let mut kept = problems(&notes);
    kept.sort();
    assert_eq!(
        kept,
        vec![
            (ProblemCode::Changed, copy.join("sub/deeper/added.txt")),
            (ProblemCode::Changed, copy.join("sub/edited.txt")),
        ]
    );
    assert_eq!(fs::read(copy.join("sub/edited.txt")).unwrap(), b"SAME");
    assert_eq!(
        fs::read(copy.join("sub/deeper/added.txt")).unwrap(),
        b"mine"
    );
    for gone in ["top.txt", "sub/link", "sub/deeper/plain.txt", "untouched"] {
        assert!(copy.join(gone).symlink_metadata().is_err(), "{gone}");
    }
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
}

fn set_time(path: &Path, time: SystemTime) {
    fs::File::open(path).unwrap().set_modified(time).unwrap();
}

#[test]
fn deleting_for_good_keeps_an_added_file_whose_time_is_older_than_the_copy() {
    let root = scratch("forever-old-times");
    let source = root.join("photos");
    fs::create_dir_all(source.join("sub")).unwrap();
    let taken = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    let older = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    for (leaf, text) in [("a.jpg", "a"), ("sub/b.jpg", "b")] {
        fs::write(source.join(leaf), text).unwrap();
        set_time(&source.join(leaf), taken);
    }
    for folder in [source.join("sub"), source.clone()] {
        set_time(&folder, taken);
    }
    let items = for_good(copied(&root, &source));
    let copy = root.join("into/photos");
    fs::write(copy.join("sub/kept.jpg"), "k").unwrap();
    set_time(&copy.join("sub/kept.jpg"), older);
    fs::create_dir_all(copy.join("sub/brought")).unwrap();
    fs::write(copy.join("sub/brought/c.jpg"), "c").unwrap();
    set_time(&copy.join("sub/brought/c.jpg"), older);
    set_time(&copy.join("sub/brought"), older);
    set_time(&copy.join("sub"), taken);

    let notes = undo_of(Some(JobKind::Undo), items);

    let mut kept = problems(&notes);
    kept.sort();
    assert_eq!(
        kept,
        vec![
            (ProblemCode::Changed, copy.join("sub/brought")),
            (ProblemCode::Changed, copy.join("sub/kept.jpg")),
        ]
    );
    assert_eq!(fs::read(copy.join("sub/kept.jpg")).unwrap(), b"k");
    assert_eq!(fs::read(copy.join("sub/brought/c.jpg")).unwrap(), b"c");
    for gone in ["a.jpg", "sub/b.jpg"] {
        assert!(copy.join(gone).symlink_metadata().is_err(), "{gone}");
    }
}

#[test]
fn deleting_for_good_keeps_an_unreadable_folder_and_goes_on_past_it() {
    let root = scratch("forever-unreadable");
    let source = root.join("tree");
    for leaf in ["a/x.txt", "locked/y.txt", "z/w.txt"] {
        fs::create_dir_all(source.join(leaf).parent().unwrap()).unwrap();
        fs::write(source.join(leaf), "x").unwrap();
    }
    let items = for_good(copied(&root, &source));
    let copy = root.join("into/tree");
    fs::set_permissions(copy.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read_dir(copy.join("locked")).is_ok() {
        eprintln!("skipped: this user reads a folder with no permissions");
        return;
    }

    let notes = undo_of(Some(JobKind::Undo), items);

    assert_eq!(
        problems(&notes),
        vec![(ProblemCode::Denied, copy.join("locked"))]
    );
    assert!(copy.join("locked").exists());
    for gone in ["a", "z"] {
        assert!(copy.join(gone).symlink_metadata().is_err(), "{gone}");
    }
}

#[test]
fn a_tree_over_the_listing_room_has_no_manifest_and_uses_none_of_the_room() {
    let root = scratch("listing-room");
    fs::create_dir_all(root.join("tree/inner")).unwrap();
    fs::write(root.join("tree/inner/file"), "x").unwrap();
    fs::write(root.join("tree/file"), "x").unwrap();
    let top = Folder::open(&root.join("tree")).unwrap();
    let print = Fingerprint::read(&root.join("tree")).unwrap();

    let small = Room {
        entries: 2,
        ..Room::FULL
    };
    let mut room = small;
    let too_many = Contents::listed(&top, print, &mut room);
    assert!(matches!(too_many, Contents::TooMany));
    assert_eq!(room, small);
    let mut room = Room {
        encoded_bytes: 8,
        ..Room::FULL
    };
    assert!(matches!(
        Contents::listed(&top, print, &mut room),
        Contents::TooMany
    ));
    assert!(Manifest::of_item(print, &too_many).is_none());
    assert!(Manifest::of_item(print, &Contents::Unlisted).is_none());

    let mut room = Room::FULL;
    let listed = Contents::listed(&top, print, &mut room);
    assert_eq!(room.entries, Room::FULL.entries - 3);
    assert!(Manifest::of_item(print, &listed).is_some());
}

#[test]
fn the_listing_room_counts_a_name_as_it_is_encoded_not_as_its_bytes() {
    let root = scratch("listing-encoded");
    let tree = root.dir("tree");
    let name = std::ffi::OsStr::from_bytes(&[0xff; 200]);
    fs::write(tree.join(name), "x").unwrap();
    let top = Folder::open(&tree).unwrap();
    let print = Fingerprint::read(&tree).unwrap();

    let mut room = Room::FULL;
    let listed = Contents::listed(&top, print, &mut room);

    let charged = Room::FULL.encoded_bytes - room.encoded_bytes;
    let encoded = serde_json::to_vec(&Manifest::of_item(print, &listed)).unwrap();
    assert!(charged >= "%FF".len() * 200, "{charged}");
    assert!(charged <= encoded.len(), "{charged} > {}", encoded.len());
}

#[must_use]
fn swapped_in_on_the_same_inode(path: &Path, make: impl Fn(&Path)) -> bool {
    let old = fs::symlink_metadata(path).unwrap();
    let held = path.with_extension("held");
    fs::create_dir_all(&held).unwrap();
    if old.is_dir() {
        fs::remove_dir(path).unwrap();
    } else {
        fs::remove_file(path).unwrap();
    }
    let mut reused = false;
    for attempt in 0..64 {
        make(path);
        reused = fs::symlink_metadata(path).unwrap().ino() == old.ino();
        if reused {
            break;
        }
        fs::rename(path, held.join(attempt.to_string())).unwrap();
    }
    fs::remove_dir_all(&held).unwrap();
    reused
}

fn skipped_without_reuse(root: &Path) {
    eprintln!(
        "skipped: the file system under {} never hands an inode number back",
        root.display()
    );
}

fn new_file_like(old: &Path) -> impl Fn(&Path) {
    let meta = fs::symlink_metadata(old).unwrap();
    let (size, modified) = (meta.len(), meta.modified().unwrap());
    move |path: &Path| {
        fs::write(path, vec![b'n'; usize::try_from(size).unwrap()]).unwrap();
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(modified).unwrap();
    }
}

#[test]
fn undo_never_takes_a_new_item_on_a_reused_inode_for_the_one_it_made() {
    let root = scratch("reused");
    fs::write(root.join("copied.txt"), "copied").unwrap();
    fs::write(root.join("lost.txt"), "lost").unwrap();
    let copy = copied(&root, &root.join("copied.txt"));
    let lost = for_good(copied(&root, &root.join("lost.txt")));
    let new_file = made(
        commands::new_file,
        &json!({"folder": *root, "name": "new.txt"}),
    );
    let new_folder = made(
        commands::new_folder,
        &json!({"folder": *root, "name": "new"}),
    );
    let (moved_from, moved_to) = (root.join("moved.txt"), root.join("into/moved.txt"));
    fs::write(&moved_from, "moved").unwrap();
    let moved = undoable(run(
        request(
            JobKind::Move,
            vec![moved_from.clone()],
            Some(&root.join("into")),
        ),
        None,
    ));
    let copied_to = copy[0].shown_path().to_path_buf();
    let lost_to = lost[0].shown_path().to_path_buf();
    let files_swapped = [&copied_to, &lost_to, &root.join("new.txt"), &moved_to]
        .into_iter()
        .all(|path| swapped_in_on_the_same_inode(path, new_file_like(path)));
    let folder_swapped = swapped_in_on_the_same_inode(&root.join("new"), |path| {
        fs::create_dir(path).unwrap();
    });
    if !(files_swapped && folder_swapped) {
        return skipped_without_reuse(&root);
    }

    let mut notes = undo_of(Some(JobKind::Copy), copy);
    notes.extend(undo_of(Some(JobKind::Undo), lost));
    notes.extend(undo_of(None, new_file));
    notes.extend(undo_of(None, new_folder));
    notes.extend(undo_of(Some(JobKind::Move), moved));

    assert_eq!(
        problems(&notes),
        vec![
            (ProblemCode::Changed, copied_to.clone()),
            (ProblemCode::Changed, lost_to.clone()),
            (ProblemCode::Changed, root.join("new.txt")),
            (ProblemCode::Changed, root.join("new")),
            (ProblemCode::Changed, moved_to.clone()),
        ]
    );
    for kept in [&copied_to, &lost_to, &root.join("new.txt"), &moved_to] {
        assert!(kept.exists(), "{}", kept.display());
    }
    assert!(root.join("new").is_dir());
    assert!(!moved_from.exists());
}

#[test]
fn mode_undo_leaves_a_new_file_on_the_reused_inode_alone() {
    let root = scratch("reused-mode");
    let target = root.join("target");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("file"), "x").unwrap();
    fs::set_permissions(target.join("file"), fs::Permissions::from_mode(0o644)).unwrap();
    let args = json!({
        "paths": [target],
        "recursive": {"owner": "write", "group": "none", "other": "none"},
    });
    let items = undoable(run(
        commands::request(JobKind::Permissions, &args).unwrap(),
        None,
    ));
    let swapped = swapped_in_on_the_same_inode(&target.join("file"), |path| {
        fs::write(path, "someone else's").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o640)).unwrap();
    });
    if !swapped {
        return skipped_without_reuse(&root);
    }

    let notes = undo_of(Some(JobKind::Permissions), items);

    assert_eq!(
        problems(&notes),
        vec![(ProblemCode::Changed, target.join("file"))]
    );
    assert_eq!(mode_of(&target.join("file")), 0o640);
}

#[test]
fn trash_undo_leaves_a_new_item_on_the_reused_inode_in_the_trash() {
    let root = scratch("reused-trash");
    let original = root.join("report.txt");
    fs::write(&original, "first").unwrap();
    let items = undoable(run(
        request(JobKind::Trash, vec![original.clone()], None),
        None,
    ));
    let Some(Undoable::Trashed(trashed)) = items.first() else {
        panic!("nothing went to the Trash: {items:?}");
    };
    let inside = trashed.trash.join("files").join(&trashed.name);
    let trashed_again = |path: &Path| {
        fs::write(&original, "second").unwrap();
        fs::rename(&original, path).unwrap();
    };
    if !swapped_in_on_the_same_inode(&inside, trashed_again) {
        return skipped_without_reuse(&root);
    }

    let notes = undo_of(Some(JobKind::Trash), items);

    assert_eq!(
        problems(&notes),
        vec![(ProblemCode::Changed, original.clone())]
    );
    assert!(!original.exists());
    assert_eq!(fs::read(&inside).unwrap(), b"second");
}

fn refused_here(path: &Path) -> Vec<Note> {
    let why = Untrashable::NoTrashHere("network places have no Trash here");
    noted_by(request(JobKind::Trash, Vec::new(), None), None, |work| {
        removing::refused_trash(
            work,
            path,
            &why,
            Fingerprint::read(path).ok().map(Removal::Whole),
        );
    })
}

#[test]
fn what_couldnt_be_trashed_is_deleted_only_while_it_is_the_same_item() {
    let root = scratch("trashless");
    let report = root.join("Report");
    let notes = root.join("Notes");
    fs::write(&report, "first draft").unwrap();
    fs::write(&notes, "notes").unwrap();
    let refused: Vec<Note> = [&report, &notes]
        .into_iter()
        .flat_map(|path| refused_here(path))
        .collect();
    assert_eq!(
        problems(&refused),
        vec![
            (ProblemCode::NoTrashHere, report.clone()),
            (ProblemCode::NoTrashHere, notes.clone())
        ]
    );
    let items = undoable(refused);
    assert!(items.iter().all(Undoable::deletes_for_good));
    fs::remove_file(&report).unwrap();
    fs::write(&report, "a colleague's new report").unwrap();

    let deleted = undo_of(Some(JobKind::Trash), items);

    assert_eq!(
        problems(&deleted),
        vec![(ProblemCode::Changed, report.clone())]
    );
    assert_eq!(fs::read(&report).unwrap(), b"a colleague's new report");
    assert!(!notes.exists());
}

#[test]
fn a_forever_set_is_used_once_only_by_its_window_and_never_by_ctrl_z() {
    let root = scratch("forever-token");
    let path = root.join("Report");
    fs::write(&path, "x").unwrap();
    let forever = || UndoPlan {
        undoes: Some(JobKind::Trash),
        items: undoable(refused_here(&path)),
    };
    let put_back = UndoPlan {
        undoes: Some(JobKind::Trash),
        items: vec![Undoable::Made {
            path: path.clone(),
            print: Fingerprint::read(&path).unwrap(),
            folder: false,
        }],
    };
    let now = tokio::time::Instant::now();
    let mut book = UndoBook::default();
    book.keep(JobId(1), Some("w1".into()), put_back, now);
    book.keep(JobId(1), Some("w1".into()), forever(), now);
    book.keep(JobId(2), None, forever(), now);

    let undo = book.token_of(JobId(1), now).unwrap().to_string();
    let (token, count) = book.forever_of(JobId(1), now).unwrap();
    let token = token.to_string();
    assert_eq!(count, 1);
    assert_ne!(token, undo);
    assert_eq!(book.latest_of("w1", now), Some(undo.as_str()));
    assert_eq!(book.forever_of(JobId(2), now), None);
    assert!(book.take(&token, Some("w2"), now).is_none());
    assert!(book.take(&token, None, now).is_none());
    assert!(book.take(&token, Some("w1"), now).is_some());
    assert!(book.take(&token, Some("w1"), now).is_none());
    assert_eq!(book.forever_of(JobId(1), now), None);
    assert_eq!(book.token_of(JobId(1), now), Some(undo.as_str()));
}

#[test]
fn undoing_a_copy_on_a_drive_whose_trash_cant_be_made_offers_to_delete_it_as_made() {
    if rustix::process::getuid().is_root() {
        return;
    }
    let root = scratch("copy-trash-unmade");
    let source = root.join("Report");
    fs::write(&source, "draft").unwrap();
    let copy = root.join("into/Report");
    let items = copied(&root, &source);
    let locked = root.dir("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    let plan = UndoPlan {
        undoes: Some(JobKind::Copy),
        items,
    };

    let notes = noted_trashing_into(
        Some(TrashPlace::Drive {
            top: locked.clone(),
        }),
        request(JobKind::Undo, Vec::new(), None),
        Some(plan),
        worker::run,
    );
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

    assert_eq!(
        problems(&notes),
        vec![(ProblemCode::NoTrashHere, copy.clone())]
    );
    let forever = undoable(notes);
    assert!(matches!(
        forever.as_slice(),
        [Undoable::Forever {
            removal: Removal::AsMade(_),
            ..
        }]
    ));
    assert!(copy.exists());
    let deleted = undo_of(Some(JobKind::Copy), forever);
    assert!(problems(&deleted).is_empty());
    assert!(!copy.exists());
    assert!(source.exists());
}

#[test]
fn undoing_a_move_across_drives_journals_the_folder_its_pieces_go_in() {
    let Some(place) = elsewhere("undo-across-journaled") else {
        return;
    };
    let from = place.scratch.dir("from");
    fs::create_dir_all(from.join("Trip")).unwrap();
    fs::write(from.join("Trip/a.jpg"), "a").unwrap();
    let moved = run(
        request(JobKind::Move, vec![from.join("Trip")], Some(&place.folder)),
        None,
    );
    let plan = Arc::new(UndoPlan {
        undoes: Some(JobKind::Move),
        items: undoable(moved),
    });
    let journals = place.scratch.dir("journals");

    let (work, _noted, _owner) = tests::work(request(JobKind::Undo, Vec::new(), None), None);
    let work = work.for_job(Some((journals.clone(), 1.0)), Some(Arc::clone(&plan)));
    work.begin_journal();
    undoing::undo_all(&work, &plan).unwrap();

    assert_eq!(fs::read_to_string(from.join("Trip/a.jpg")).unwrap(), "a");
    assert_eq!(temp_folders_journaled(&journals).first(), Some(&from));
}

#[test]
fn undoing_a_move_across_drives_never_merges_into_a_folder_that_took_the_old_name() {
    let Some(place) = elsewhere("undo-across-taken") else {
        return;
    };
    let trip = place.scratch.dir("from/Trip");
    fs::write(trip.join("a.jpg"), "a").unwrap();
    let moved = request(JobKind::Move, vec![trip.clone()], Some(&place.folder));
    let items = undoable(run(moved, None));
    fs::create_dir(&trip).unwrap();
    fs::write(trip.join("b.jpg"), "b").unwrap();

    let notes = undo_of(Some(JobKind::Move), items);

    assert_eq!(problems(&notes), [(ProblemCode::Exists, trip.clone())]);
    assert_eq!(names_in(&trip), ["b.jpg"]);
    assert_eq!(names_in(&place.folder.join("Trip")), ["a.jpg"]);
}

fn moved_except_an_unreadable_file(place: &Elsewhere) -> (PathBuf, Vec<Undoable>) {
    let trip = place.scratch.dir("from/Trip");
    let unreadable = trip.join("b.jpg");
    fs::write(trip.join("a.jpg"), "a").unwrap();
    fs::write(&unreadable, "b").unwrap();
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();
    let moved = request(JobKind::Move, vec![trip.clone()], Some(&place.folder));
    let items = undoable(run(moved, None));
    assert_eq!(names_in(&trip), ["b.jpg"]);
    (trip, items)
}

#[test]
fn undoing_a_partly_failed_move_across_drives_merges_back_into_the_folder_it_left() {
    let Some(place) = elsewhere("undo-across-left") else {
        return;
    };
    let (trip, items) = moved_except_an_unreadable_file(&place);

    let notes = undo_of(Some(JobKind::Move), items);

    assert!(problems(&notes).is_empty(), "{notes:?}");
    assert_eq!(names_in(&trip), ["a.jpg", "b.jpg"]);
    assert!(names_in(&place.folder).is_empty());
}

#[test]
fn undoing_a_retried_move_across_drives_brings_back_what_both_tries_moved() {
    let Some(place) = elsewhere("undo-across-retried") else {
        return;
    };
    let (trip, mut items) = moved_except_an_unreadable_file(&place);
    fs::set_permissions(trip.join("b.jpg"), fs::Permissions::from_mode(0o644)).unwrap();
    let retry = Request {
        retrying: true,
        on_clash: Some(ClashAnswer::Skip),
        ..request(JobKind::Move, vec![trip.clone()], Some(&place.folder))
    };
    items.extend(undoable(run(retry, None)));
    assert!(!trip.exists());

    let notes = undo_of(Some(JobKind::Move), items);

    assert!(problems(&notes).is_empty(), "{notes:?}");
    assert_eq!(names_in(&trip), ["a.jpg", "b.jpg"]);
    assert!(names_in(&place.folder).is_empty());
}

fn two_trips(from: &Path, into: &Path) -> (PathBuf, PathBuf) {
    let (ours, theirs) = (from.join("Trip"), into.join("Trip"));
    fs::create_dir_all(ours.join("day/empty")).unwrap();
    fs::create_dir_all(ours.join("new/deep")).unwrap();
    fs::create_dir_all(theirs.join("day/empty")).unwrap();
    for (name, text) in [
        ("a", "a"),
        ("day/b", "b"),
        ("day/c", "c"),
        ("new/deep/d", "d"),
    ] {
        fs::write(ours.join(name), text).unwrap();
    }
    fs::write(theirs.join("day/b"), "old b").unwrap();
    fs::set_permissions(ours.join("day"), fs::Permissions::from_mode(0o710)).unwrap();
    (ours, theirs)
}

fn came_back_as_it_was(ours: &Path, theirs: &Path) {
    assert_eq!(names_in(ours), ["a", "day", "new"]);
    assert_eq!(names_in(&ours.join("day")), ["b", "c", "empty"]);
    assert_eq!(names_in(&ours.join("new/deep")), ["d"]);
    assert_eq!(fs::read_to_string(ours.join("day/b")).unwrap(), "b");
    assert_eq!(mode_of(&ours.join("day")), 0o710);
    assert_eq!(names_in(theirs), ["day"]);
    assert_eq!(names_in(&theirs.join("day")), ["b", "empty"]);
    assert_eq!(fs::read_to_string(theirs.join("day/b")).unwrap(), "old b");
}

#[test]
fn undoing_a_move_into_a_folder_of_the_same_name_makes_the_emptied_folders_again() {
    let scratch = scratch("emptied");
    let near = scratch.0.join("into");
    let mut targets = vec![near.clone()];
    let elsewhere = elsewhere("undo-emptied-across");
    targets.extend(elsewhere.iter().map(|place| place.folder.clone()));
    for into in targets {
        let (ours, theirs) = two_trips(&scratch.dir("from"), &into);
        let numbered_goes_back = into == near;
        if !numbered_goes_back {
            fs::remove_file(theirs.join("day/b")).unwrap();
        }
        let moved = Request {
            on_clash: Some(ClashAnswer::KeepBoth),
            ..request(JobKind::Move, vec![ours.clone()], Some(&into))
        };
        let items = undoable(run(moved, None));
        assert!(!ours.exists());

        let notes = undo_of(Some(JobKind::Move), items);

        assert!(problems(&notes).is_empty(), "{notes:?}");
        if !numbered_goes_back {
            fs::write(theirs.join("day/b"), "old b").unwrap();
        }
        came_back_as_it_was(&ours, &theirs);
    }
}

#[test]
fn undoing_a_retried_merge_across_drives_makes_the_emptied_folders_again() {
    let Some(place) = elsewhere("undo-emptied-retried") else {
        return;
    };
    let (ours, theirs) = two_trips(&place.scratch.dir("from"), &place.folder);
    fs::remove_file(theirs.join("day/b")).unwrap();
    for name in ["day/c", "new/deep/d"] {
        fs::set_permissions(ours.join(name), fs::Permissions::from_mode(0o000)).unwrap();
    }
    let moved = request(JobKind::Move, vec![ours.clone()], Some(&place.folder));
    let mut items = undoable(run(moved, None));
    for name in ["day/c", "new/deep/d"] {
        fs::set_permissions(ours.join(name), fs::Permissions::from_mode(0o644)).unwrap();
    }
    let retry = Request {
        retrying: true,
        ..request(JobKind::Move, vec![ours.clone()], Some(&place.folder))
    };
    items.extend(undoable(run(retry, None)));
    assert!(!ours.exists());

    let notes = undo_of(Some(JobKind::Move), items);

    assert!(problems(&notes).is_empty(), "{notes:?}");
    fs::write(theirs.join("day/b"), "old b").unwrap();
    came_back_as_it_was(&ours, &theirs);
}

#[test]
fn undoing_a_move_across_drives_makes_no_second_copy_of_what_is_still_in_both() {
    let Some(place) = elsewhere("undo-across-both") else {
        return;
    };
    let from = place.scratch.dir("from");
    let (file, trip) = (from.join("a.jpg"), place.scratch.dir("from/Trip"));
    fs::write(&file, "a").unwrap();
    fs::write(trip.join("b.jpg"), "b").unwrap();
    fs::write(trip.join("c.jpg"), "c").unwrap();
    fs::set_permissions(trip.join("c.jpg"), fs::Permissions::from_mode(0o000)).unwrap();
    let sources = vec![file.clone(), trip.clone()];
    let moved = request(JobKind::Move, sources, Some(&place.folder));
    let items = undoable(run(moved, None));
    fs::write(&file, "edited a").unwrap();
    fs::write(trip.join("b.jpg"), "edited b").unwrap();

    let notes = undo_of(Some(JobKind::Move), items);

    assert_eq!(
        problems(&notes),
        [
            (ProblemCode::Exists, file.clone()),
            (ProblemCode::Exists, trip.clone())
        ]
    );
    assert_eq!(names_in(&from), ["Trip", "a.jpg"]);
    assert_eq!(names_in(&trip), ["b.jpg", "c.jpg"]);
    assert_eq!(fs::read_to_string(&file).unwrap(), "edited a");
    assert_eq!(
        fs::read_to_string(place.folder.join("Trip/b.jpg")).unwrap(),
        "b"
    );
}
