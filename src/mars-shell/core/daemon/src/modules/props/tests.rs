use std::fs;
use std::io::Write;
use std::ops::ControlFlow;
use std::os::fd::AsFd;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use serde_json::json;

use super::details::Reader;
use super::ownership::Ownership;
use super::permissions;
use super::request::Request;
use super::size_walk::{Counts, Sizer, Totals, walk};
use crate::util::jobs::{StopFlag, StopOnDrop};
use crate::util::tree_walk::{Descend, Entry, FOLDER_FLAGS, Mounts, TreeVisitor, walk_inside};

struct Tree(PathBuf);

impl Tree {
    fn new(name: &str) -> Tree {
        let root = std::env::temp_dir().join(format!("mars-props-{}-{name}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(&root).unwrap();
        Tree(root)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn file(&self, name: &str, bytes: usize) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, vec![b'x'; bytes]).unwrap();
        path
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        fs::set_permissions(self.path("closed"), fs::Permissions::from_mode(0o755)).ok();
        fs::remove_dir_all(&self.0).ok();
    }
}

fn measure(roots: &[&Path]) -> Totals {
    let counts = Counts::default();
    walk(roots, &counts, &StopOnDrop::default().flag());
    counts.totals()
}

fn mode_of(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

fn change(tree: &Tree, request: serde_json::Value) -> permissions::Outcome {
    let mut request = request;
    request["paths"] = json!([tree.0.join("target")]);
    permissions::apply(
        &Request::parse(&request).unwrap(),
        &Ownership::of_this_user(),
    )
    .unwrap()
}

#[test]
fn the_walk_counts_a_hard_link_once_and_a_symlink_as_itself() {
    let tree = Tree::new("links");
    let original = tree.file("a/one", 100);
    fs::hard_link(&original, tree.path("a/two")).unwrap();
    symlink("..", tree.path("a/loop")).unwrap();
    symlink(tree.path("a"), tree.path("b-link")).unwrap();
    let totals = measure(&[&tree.path("a")]);
    assert_eq!(totals.files, 2);
    assert_eq!(totals.bytes, 100 + 2);
    assert_eq!(totals.folders, 0);
    assert_eq!(totals.unreadable, 0);
    let through_link = measure(&[&tree.path("b-link")]);
    assert_eq!((through_link.files, through_link.folders), (1, 0));
}

#[test]
fn a_sparse_file_is_large_but_takes_little_disk() {
    let tree = Tree::new("sparse");
    let path = tree.path("big");
    let mut file = fs::File::create(&path).unwrap();
    file.set_len(1 << 30).unwrap();
    file.write_all(&[1; 4096]).unwrap();
    drop(file);
    let totals = measure(&[&path]);
    assert_eq!(totals.bytes, 1 << 30);
    assert!(totals.on_disk < 1 << 20, "{}", totals.on_disk);
}

#[test]
fn a_closed_folder_is_unreadable_and_subfolders_are_counted() {
    let tree = Tree::new("closed");
    tree.file("open/deep/f", 10);
    tree.file("closed/g", 10);
    fs::set_permissions(tree.path("closed"), fs::Permissions::from_mode(0o000)).unwrap();
    let totals = measure(&[&tree.0]);
    assert_eq!(totals.folders, 3);
    assert_eq!(totals.files, 1);
    assert_eq!(totals.unreadable, 1);
}

#[test]
fn a_stopped_walk_reads_nothing_more() {
    let tree = Tree::new("stop");
    for index in 0..2000 {
        tree.file(&format!("d{}/f{index}", index % 20), 1);
    }
    let counts = Counts::default();
    let owner = StopOnDrop::default();
    let stop: StopFlag = owner.flag();
    drop(owner);
    walk(&[&tree.0], &counts, &stop);
    assert_eq!(counts.totals().entries(), 0);
}

struct StopsAfter<'run> {
    sizer: Sizer<'run>,
    stop: &'run StopFlag,
    entries_left: usize,
}

impl TreeVisitor for StopsAfter<'_> {
    type Stop = ();

    fn entered(&mut self, entry: &Entry<'_>) -> ControlFlow<(), Descend> {
        if self.entries_left == 0 {
            self.stop.set();
        }
        self.entries_left = self.entries_left.saturating_sub(1);
        self.sizer.entered(entry)
    }

    fn unreadable(&mut self, path: &Path) {
        self.sizer.unreadable(path);
    }
}

#[test]
fn a_walk_stopped_midway_counts_nothing_after_the_stop() {
    let tree = Tree::new("midway");
    for index in 0..200 {
        tree.file(&format!("d{}/f{index}", index % 10), 1);
    }
    let counts = Counts::default();
    let owner = StopOnDrop::default();
    let stop = owner.flag();
    let mut stopping = StopsAfter {
        sizer: Sizer::new(&counts, &stop, Vec::new()),
        stop: &stop,
        entries_left: 25,
    };
    let root = rustix::fs::open(&tree.0, FOLDER_FLAGS, rustix::fs::Mode::empty()).unwrap();
    let walked = walk_inside(root.as_fd(), &tree.0, Mounts::StayOnDevice, &mut stopping);
    assert!(walked.is_break());
    assert_eq!(counts.totals().entries(), 25);
    assert!(measure(&[&tree.0]).entries() > 25);
}

#[test]
fn details_describe_a_link_a_fifo_and_a_missing_path() {
    let tree = Tree::new("details");
    let file = tree.file("f", 3);
    symlink(&file, tree.path("l")).unwrap();
    rustix::fs::mknodat(
        rustix::fs::CWD,
        tree.path("p"),
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::from_raw_mode(0o600),
        0,
    )
    .unwrap();
    let answer = Reader::now().answer(&[tree.path("l"), tree.path("p"), tree.path("none")]);
    let entries = answer["details"].as_array().unwrap();
    assert_eq!(entries[0]["link_target"], file.to_string_lossy().as_ref());
    assert_eq!(entries[0]["mine"], true);
    assert_eq!(entries[0]["kind"], "link");
    assert_eq!(entries[1]["mode"], "0600");
    assert_eq!(entries[1]["kind"], "other");
    assert_eq!(
        entries[1]["access"],
        json!({"owner": "write", "group": "none", "other": "none"})
    );
    assert_eq!(entries[1]["runnable"], false);
    assert_eq!(entries[1]["link_target"], json!(null));
    assert_eq!(entries[2]["error"], "not_found");
    assert!(
        entries[0]["groups"]
            .as_array()
            .is_some_and(|groups| !groups.is_empty())
    );
}

#[test]
fn runnable_is_refused_on_a_folder() {
    let tree = Tree::new("runnable-folder");
    tree.file("target/inner", 1);
    let request =
        Request::parse(&json!({"paths": [tree.path("target")], "runnable": false})).unwrap();
    let refused = permissions::apply(&request, &Ownership::of_this_user()).unwrap_err();
    assert_eq!(refused.code, "bad_request");
    assert_ne!(mode_of(&tree.path("target")) & 0o100, 0);
}

#[test]
fn permissions_change_one_class_or_the_whole_mode() {
    let tree = Tree::new("mode");
    let target = tree.file("target", 1);
    fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();
    let outcome = change(&tree, json!({"runnable": true}));
    assert_eq!(outcome.changed, 1);
    assert_eq!(mode_of(&target), 0o755);
    change(&tree, json!({"set": {"who": "group", "level": "write"}}));
    assert_eq!(mode_of(&target), 0o775);
    change(&tree, json!({"mode": "0640"}));
    assert_eq!(mode_of(&target), 0o640);
    let unchanged = change(&tree, json!({"mode": "0640"}));
    assert_eq!(unchanged.changed, 0);
}

#[test]
fn special_bits_stay_as_they_were() {
    let tree = Tree::new("special");
    let target = tree.file("target", 1);
    fs::set_permissions(&target, fs::Permissions::from_mode(0o2755)).unwrap();
    change(&tree, json!({"mode": "0600"}));
    assert_eq!(mode_of(&target), 0o2600);
    let refused = Request::parse(&json!({"paths": ["/x"], "mode": "4755"}));
    assert!(refused.is_err());
}

#[test]
fn a_link_is_skipped_and_its_target_stays() {
    let tree = Tree::new("link");
    let real = tree.file("real", 1);
    fs::set_permissions(&real, fs::Permissions::from_mode(0o644)).unwrap();
    symlink(&real, tree.path("target")).unwrap();
    let outcome = change(&tree, json!({"mode": "0600"}));
    assert_eq!((outcome.changed, outcome.skipped), (0, 1));
    assert_eq!(mode_of(&real), 0o644);
}

#[test]
fn another_users_group_is_refused() {
    let tree = Tree::new("group");
    tree.file("target", 1);
    let owner = Ownership::of_this_user();
    let foreign = (1..u32::MAX).find(|gid| !owner.is_in_group(*gid)).unwrap();
    let request = Request::parse(&json!({"paths": [tree.path("target")], "group": foreign}));
    let refused = permissions::apply(&request.unwrap(), &owner).unwrap_err();
    assert_eq!(refused.code, "denied");
}

#[test]
fn files_not_owned_are_refused() {
    let not_ours = "/etc/passwd";
    let mode_it_has = format!("{:04o}", mode_of(Path::new(not_ours)));
    let request = Request::parse(&json!({"paths": [not_ours], "mode": mode_it_has})).unwrap();
    let refused = permissions::apply(&request, &Ownership::of_this_user()).unwrap_err();
    assert_eq!(refused.code, "denied");
}

#[test]
fn everything_inside_keeps_running_on_the_files_that_ran() {
    let tree = Tree::new("inside");
    let program = tree.file("program", 1);
    let notes = tree.file("notes", 1);
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(&notes, fs::Permissions::from_mode(0o644)).unwrap();
    let request = Request::parse(&json!({
        "paths": [tree.0],
        "recursive": {"owner": "write", "group": "read", "other": "none"},
    }))
    .unwrap();
    let wanted = |path: &Path| request.wanted(&rustix::fs::lstat(path).unwrap());
    assert_eq!(wanted(&program), 0o750);
    assert_eq!(wanted(&notes), 0o640);
}
