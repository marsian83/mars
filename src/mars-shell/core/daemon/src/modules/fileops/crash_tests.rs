use std::env;
use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use super::super::files::trash::{self, TrashPlace};
use super::job::JobKind;
use super::tests::Scratch;
use super::undo_tests::{noted_trashing_into, request};
use super::worker;

const CHILD_ROOT: &str = "MARS_CRASH_ROOT";
const GOING: &str = "going-now";
const KILLS: u32 = 80;
const KILLED_MID_WAY_AT_LEAST: u32 = 50;

pub(super) const ITEMS: usize = 600;

pub(super) fn child_root() -> Option<PathBuf> {
    env::var_os(CHILD_ROOT).map(PathBuf::from)
}

pub(super) fn going() {
    let mut out = std::io::stdout();
    writeln!(out, "{GOING}").unwrap();
    out.flush().unwrap();
}

fn run_child(test: &str, root: &Path, kill_after: Option<Duration>) -> (bool, Duration) {
    let mut child = Command::new(env::current_exe().unwrap())
        .args([test, "--exact", "--ignored", "--nocapture"])
        .env(CHILD_ROOT, root)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    while !line.contains(GOING) {
        line.clear();
        assert!(
            out.read_line(&mut line).unwrap() > 0,
            "the child never began"
        );
    }
    let began = Instant::now();
    if let Some(delay) = kill_after {
        thread::sleep(delay);
        child.kill().unwrap();
    }
    std::io::copy(&mut out, &mut std::io::sink()).unwrap();
    let finished = child.wait().unwrap().success();
    (finished, began.elapsed())
}

pub(super) fn killed_again_and_again(
    test: &str,
    arranged: impl Fn(&Path),
    checked: impl Fn(&Path),
) {
    let test = test.split_once("::").unwrap().1;
    let whole = Scratch::new("crash-whole");
    arranged(&whole);
    let (finished, mut took) = run_child(test, &whole, None);
    assert!(finished);
    checked(&whole);
    let mut mid_way = 0;
    for kill in 0..KILLS {
        let scratch = Scratch::new(&format!("crash-{kill}"));
        arranged(&scratch);
        let share = f64::from((kill * 37 + 11) % KILLS) / f64::from(KILLS);
        let (finished, ran) = run_child(test, &scratch, Some(took.mul_f64(share)));
        if finished {
            took = took.min(ran);
        }
        mid_way += u32::from(!finished);
        checked(&scratch);
    }
    eprintln!("{test}: {mid_way} of {KILLS} killed mid way, a whole run takes {took:?}");
    assert!(mid_way >= KILLED_MID_WAY_AT_LEAST, "{mid_way}");
}

pub(super) fn name(item: usize) -> String {
    format!("item-{item:03}.txt")
}

pub(super) fn filled(folder: &Path, word: &str) -> Vec<PathBuf> {
    fs::create_dir_all(folder).unwrap();
    (0..ITEMS)
        .map(|item| {
            let path = folder.join(name(item));
            fs::write(&path, format!("{word} {item}")).unwrap();
            path
        })
        .collect()
}

pub(super) fn holds(path: &Path, word: &str, item: usize) -> bool {
    fs::read_to_string(path).is_ok_and(|text| text == format!("{word} {item}"))
}

pub(super) fn names_in(folder: &Path) -> Vec<String> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

pub(super) fn place(top: &Path) -> TrashPlace {
    TrashPlace::Drive {
        top: top.to_path_buf(),
    }
}

pub(super) fn assert_in_place_or_trashed(top: &Path, folder: &str, word: &str) {
    let trash = trash::own_drive_trash(top);
    for item in 0..ITEMS {
        let name = name(item);
        let stayed = holds(&top.join(folder).join(&name), word, item);
        let trashed = holds(&trash.join("files").join(&name), word, item);
        assert!(
            stayed != trashed,
            "{name}: stayed {stayed}, trashed {trashed}"
        );
        if trashed {
            let info = fs::read_to_string(trash.join(format!("info/{name}.trashinfo"))).unwrap();
            assert!(
                info.contains(&format!("\nPath={folder}/{name}\n")),
                "{info}"
            );
        }
    }
    let infos = names_in(&trash.join("info"));
    for entry in names_in(&trash.join("files")) {
        assert!(infos.contains(&format!("{entry}.trashinfo")), "{entry}");
    }
    for info in infos {
        let name = info.strip_suffix(".trashinfo").unwrap();
        let has_its_file = trash.join("files").join(name).exists();
        let left_behind = top.join(folder).join(name).exists();
        assert!(has_its_file || left_behind, "{info}");
    }
}

#[test]
#[ignore = "kills its own child processes: cargo test -- --ignored killed_while"]
fn killed_while_trashing_loses_nothing() {
    let test = concat!(module_path!(), "::killed_while_trashing_loses_nothing");
    if let Some(root) = child_root() {
        let top = root.join("top");
        let sources = (0..ITEMS).map(|item| top.join("folder").join(name(item)));
        let request = request(JobKind::Trash, sources.collect(), None);
        noted_trashing_into(Some(place(&top)), request, None, |work| {
            going();
            worker::run(work);
        });
        return;
    }
    killed_again_and_again(
        test,
        |root| {
            filled(&root.join("top/folder"), "kept");
        },
        |root| assert_in_place_or_trashed(&root.join("top"), "folder", "kept"),
    );
}
