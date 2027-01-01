use std::fs;
use std::path::{Path, PathBuf};

use super::super::files::trash;
use super::crash_tests::{
    ITEMS, child_root, filled, going, holds, killed_again_and_again, name, names_in, place,
};
use super::job::{ClashAnswer, JobKind};
use super::journal;
use super::tests;
use super::worker;

fn assert_old_and_new_are_findable(root: &Path) {
    let cut = journal::cut_off_jobs(&root.join("journal"));
    assert!(cut.len() <= 1, "{cut:?}");
    let (from, into) = (root.join("from"), root.join("top/into"));
    let trash = trash::own_drive_trash(&root.join("top"));
    let in_folder = names_in(&into);
    let infos = names_in(&trash.join("info"));
    for item in 0..ITEMS {
        let name = name(item);
        let target = into.join(&name);
        assert!(holds(&from.join(&name), "new", item), "{name}");
        let replaced = holds(&target, "new", item);
        assert!(replaced || holds(&target, "old", item), "{name}");
        if replaced {
            let beside = into.join(name.replace(".txt", " 2.txt"));
            let trashed = holds(&trash.join("files").join(&name), "old", item);
            assert!(trashed != holds(&beside, "old", item), "{name}");
            if trashed {
                let info =
                    fs::read_to_string(trash.join(format!("info/{name}.trashinfo"))).unwrap();
                assert!(info.contains(&format!("\nPath=into/{name}\n")), "{info}");
            }
        }
    }
    assert!(
        in_folder.iter().all(|name| !name.contains(".mars-")),
        "{in_folder:?}"
    );
    for entry in names_in(&trash.join("files")) {
        assert!(infos.contains(&format!("{entry}.trashinfo")), "{entry}");
    }
    for info in infos {
        let name = info.strip_suffix(".trashinfo").unwrap();
        assert!(
            trash.join("files").join(name).exists() || into.join(name).exists(),
            "{info}"
        );
    }
}

#[test]
#[ignore = "kills its own child processes: cargo test -- --ignored killed_while"]
fn killed_while_replacing_keeps_every_old_file_findable() {
    let test = concat!(
        module_path!(),
        "::killed_while_replacing_keeps_every_old_file_findable"
    );
    if let Some(root) = child_root() {
        let sources: Vec<_> = (0..ITEMS)
            .map(|item| root.join("from").join(name(item)))
            .collect();
        let sources: Vec<&Path> = sources.iter().map(PathBuf::as_path).collect();
        let mut copy = tests::request(JobKind::Copy, &sources, Some(&root.join("top/into")));
        copy.on_clash = Some(ClashAnswer::Replace);
        let (work, _noted, _owner) = tests::work(copy, None);
        let work = work
            .trashing_into(place(&root.join("top")))
            .for_job(Some((root.join("journal"), 0.0)), None);
        going();
        worker::run(&work);
        return;
    }
    killed_again_and_again(
        test,
        |root| {
            filled(&root.join("from"), "new");
            filled(&root.join("top/into"), "old");
        },
        assert_old_and_new_are_findable,
    );
}
